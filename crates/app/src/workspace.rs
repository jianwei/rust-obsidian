use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use gpui::{
    AnyElement, App, ClickEvent, Context, Entity, FontWeight, Render, SharedString, Window, div,
    prelude::*, px,
};
use editor::{Editor, ViewMode};
use gpui::ExternalPaths;
use notify::{EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use knowledge::{LibraryIndex, LinkResolution, SearchHit, collect_headings, search_vault};
use settings::{Draft, VaultState, load, save};
use vault::{FileBaseline, VaultEntry, VaultListing, VaultRoot, scan_vault};

use crate::AppState;
use crate::editor_surface::EditorSurface;
use crate::search_box::SearchBox;
use crate::markdown_view::{NoteLocation, render_document};
use crate::theme::Palette;

const SIDEBAR_WIDTH: f32 = 220.;
const NOTE_LIST_WIDTH: f32 = 260.;
const AUTOSAVE_DELAY: Duration = Duration::from_millis(800);

#[derive(Debug, Clone)]
pub enum OpenTarget {
    Empty,
    Vault(PathBuf),
    SingleFile(PathBuf),
}

enum Source {
    Empty,
    Vault {
        vault: VaultRoot,
        state_path: PathBuf,
    },
    SingleFile {
        path: PathBuf,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SidePanel {
    Outline,
    Backlinks,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum SaveStatus {
    Saved,
    Dirty,
    Conflict,
    Failed(String),
}

pub struct Workspace {
    source: Source,
    listing: VaultListing,
    loading: bool,
    selected_folder: Option<PathBuf>,
    selected_note: Option<PathBuf>,
    location: Option<NoteLocation>,
    note_path: Option<PathBuf>,
    surface: Option<Entity<EditorSurface>>,
    baseline: Option<FileBaseline>,
    save_status: SaveStatus,
    pending_recovery: Option<Draft>,
    autosave_generation: u64,
    parse_in_flight: Option<u64>,
    library: LibraryIndex,
    library_generation: u64,
    selected_tag: Option<String>,
    side_panel: Option<SidePanel>,
    search: Entity<SearchBox>,
    search_generation: u64,
    search_query: String,
    search_results: Option<Vec<SearchHit>>,
    searching: bool,
    note_relative: Option<PathBuf>,
    pending_delete: Option<PathBuf>,
    watcher: Option<RecommendedWatcher>,
    watch_counter: Option<Arc<AtomicU64>>,
    watched_dirs: Vec<PathBuf>,
    focus_pending: bool,
    last_opened_note: Option<PathBuf>,
    status_message: Option<String>,
    window_title: String,
}

impl Workspace {
    pub fn new(target: OpenTarget, cx: &mut Context<Self>) -> Self {
        let workspace_handle = cx.entity().downgrade();
        let search = cx.new(|cx| SearchBox::new(workspace_handle, cx));
        let mut workspace = Self {
            source: Source::Empty,
            listing: VaultListing::default(),
            loading: false,
            selected_folder: None,
            selected_note: None,
            location: None,
            note_path: None,
            surface: None,
            baseline: None,
            save_status: SaveStatus::Saved,
            pending_recovery: None,
            autosave_generation: 0,
            parse_in_flight: None,
            library: LibraryIndex::default(),
            library_generation: 0,
            selected_tag: None,
            side_panel: None,
            search,
            search_generation: 0,
            search_query: String::new(),
            search_results: None,
            searching: false,
            note_relative: None,
            pending_delete: None,
            watcher: None,
            watch_counter: None,
            watched_dirs: Vec::new(),
            focus_pending: false,
            last_opened_note: None,
            status_message: None,
            window_title: "rust-obsidian".to_owned(),
        };
        match target {
            OpenTarget::Empty => {}
            OpenTarget::Vault(path) => workspace.open_vault(path, cx),
            OpenTarget::SingleFile(path) => workspace.open_single_file(path, cx),
        }
        workspace
    }

    fn open_vault(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        let vault = match VaultRoot::open(&path) {
            Ok(vault) => vault,
            Err(error) => {
                self.status_message = Some(format!("无法打开知识库：{error}"));
                return;
            }
        };
        let canonical_root = vault.canonical_root().to_path_buf();
        let state_path = {
            let state = cx.global_mut::<AppState>();
            state.global_settings.remember_vault(&canonical_root);
            let saved = save(&state.dirs.global_settings_path(), &state.global_settings);
            if let Err(error) = saved {
                eprintln!("无法保存全局设置：{error}");
            }
            state.dirs.vault_state_path(&canonical_root)
        };

        let last_state: VaultState = load(&state_path);
        self.last_opened_note = last_state.last_opened_note;
        self.search.update(cx, |search, cx| search.reset(cx));
        self.search_query.clear();
        self.search_results = None;
        self.searching = false;
        self.search_generation = self.search_generation.wrapping_add(1);
        self.window_title = format!("{} — rust-obsidian", file_title(&canonical_root));
        self.source = Source::Vault {
            vault: vault.clone(),
            state_path,
        };
        self.loading = true;

        cx.spawn(async move |this, cx| {
            let vault_for_scan = vault.clone();
            let result: Result<(VaultListing, LibraryIndex), vault::AccessError> = cx
                .background_spawn(async move {
                    let listing = scan_vault(&vault_for_scan)?;
                    let library = LibraryIndex::from_vault(&vault_for_scan, &listing);
                    Ok((listing, library))
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.loading = false;
                match result {
                    Ok((listing, library)) => {
                        this.listing = listing;
                        this.library = library;
                        this.start_watcher(cx);
                        crate::app_state::trace_startup(
                            "index_ready",
                            cx.global::<AppState>().started,
                        );
                        let last = this.last_opened_note.take();
                        if let Some(last) = last.filter(|note| this.has_note(note)) {
                            this.open_note(last, cx);
                            return;
                        }
                    }
                    Err(error) => {
                        this.status_message = Some(format!("无法扫描知识库：{error}"));
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn open_single_file(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        let resolved = match vault::resolve_single_file(&path) {
            Ok(resolved) => resolved,
            Err(error) => {
                self.status_message = Some(format!("无法打开文件：{error}"));
                return;
            }
        };
        match vault::read_single_file(&resolved) {
            Ok((text, baseline)) => {
                let location = NoteLocation::SingleFile {
                    directory: resolved
                        .parent()
                        .map(Path::to_path_buf)
                        .unwrap_or_default(),
                };
                self.selected_note = Some(resolved.clone());
                self.window_title = format!("{} — rust-obsidian", file_title(&resolved));
                self.source = Source::SingleFile {
                    path: resolved.clone(),
                };
                self.begin_editing(resolved, None, location, text, baseline, cx);
            }
            Err(error) => {
                self.status_message = Some(format!("无法读取文件：{error}"));
            }
        }
    }

    fn has_note(&self, relative: &Path) -> bool {
        self.listing
            .notes()
            .any(|note| note.relative == relative)
    }

    fn open_note(&mut self, relative: PathBuf, cx: &mut Context<Self>) {
        self.save_note(false, cx);
        let (vault, state_path) = match &self.source {
            Source::Vault { vault, state_path } => (vault.clone(), state_path.clone()),
            _ => return,
        };
        let absolute = match vault.resolve(&relative) {
            Ok(absolute) => absolute,
            Err(error) => {
                self.status_message = Some(format!("无法读取 {}：{error}", relative.display()));
                cx.notify();
                return;
            }
        };
        match vault.read_text(&relative) {
            Ok((text, baseline)) => {
                let note_directory = relative
                    .parent()
                    .map(Path::to_path_buf)
                    .unwrap_or_default();
                let location = NoteLocation::Vault {
                    vault: vault.clone(),
                    note_directory,
                };
                self.selected_note = Some(relative.clone());
                self.status_message = None;
                self.begin_editing(absolute, Some(relative.clone()), location, text, baseline, cx);
                if let Err(error) = save(
                    &state_path,
                    &VaultState {
                        last_opened_note: Some(relative),
                    },
                ) {
                    eprintln!("无法保存知识库状态：{error}");
                }
                cx.notify();
            }
            Err(error) => {
                self.status_message =
                    Some(format!("无法读取 {}：{error}", relative.display()));
                cx.notify();
            }
        }
    }

    fn begin_editing(
        &mut self,
        note_path: PathBuf,
        relative: Option<PathBuf>,
        location: NoteLocation,
        text: String,
        baseline: FileBaseline,
        cx: &mut Context<Self>,
    ) {
        let mode = self.current_mode(cx);
        let mut editor = Editor::new(&text);
        editor.set_mode(mode);
        let dirs = cx.global::<AppState>().dirs.clone();
        self.pending_recovery = match dirs.load_draft(&note_path) {
            Some(draft) if draft.text == text => {
                let _ = dirs.clear_draft(&note_path);
                None
            }
            draft => draft,
        };
        let workspace = cx.entity().downgrade();
        let surface = cx.new(|cx| EditorSurface::new(editor, workspace, cx));
        self.surface = Some(surface);
        self.note_path = Some(note_path);
        self.note_relative = relative;
        self.baseline = Some(baseline);
        self.location = Some(location);
        self.save_status = SaveStatus::Saved;
        self.parse_in_flight = None;
        self.autosave_generation = self.autosave_generation.wrapping_add(1);
        self.focus_pending = true;
        cx.notify();
    }

    pub(crate) fn on_editor_changed(&mut self, cx: &mut Context<Self>) {
        let Some(surface) = &self.surface else {
            return;
        };
        let dirty = surface.read(cx).editor().is_dirty();
        if dirty {
            if self.save_status != SaveStatus::Conflict {
                self.save_status = SaveStatus::Dirty;
                self.schedule_autosave(cx);
            }
            self.write_draft(cx);
        } else if self.save_status != SaveStatus::Conflict {
            self.save_status = SaveStatus::Saved;
            self.autosave_generation = self.autosave_generation.wrapping_add(1);
            self.clear_draft(cx);
        }
        self.ensure_document_current(cx);
        cx.notify();
    }

    fn write_draft(&self, cx: &mut Context<Self>) {
        let (Some(note_path), Some(baseline), Some(surface)) =
            (&self.note_path, self.baseline, &self.surface)
        else {
            return;
        };
        let draft = Draft {
            note_path: note_path.clone(),
            text: surface.read(cx).editor().text(),
            base_hash: baseline.hash,
            base_len: baseline.len,
        };
        let dirs = cx.global::<AppState>().dirs.clone();
        if let Err(error) = dirs.save_draft(&draft) {
            eprintln!("无法保存恢复草稿：{error}");
        }
    }

    fn schedule_autosave(&mut self, cx: &mut Context<Self>) {
        self.autosave_generation = self.autosave_generation.wrapping_add(1);
        let generation = self.autosave_generation;
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(AUTOSAVE_DELAY).await;
            let _ = this.update(cx, |this, cx| {
                if this.autosave_generation == generation {
                    this.save_note(false, cx);
                }
            });
        })
        .detach();
    }

    fn save_note(&mut self, force: bool, cx: &mut Context<Self>) {
        let (Some(path), Some(surface)) = (self.note_path.clone(), self.surface.clone()) else {
            return;
        };
        if !force
            && (self.save_status == SaveStatus::Conflict
                || !surface.read(cx).editor().is_dirty())
        {
            return;
        }
        let text = surface.read(cx).editor().text();
        let mut baseline = self.baseline;
        if force {
            baseline = self.current_disk_baseline(&path);
        }
        let Some(baseline) = baseline else {
            return;
        };
        let result = match &self.source {
            Source::Vault { vault, .. } => vault.save_text(&path, &text, &baseline),
            Source::SingleFile { .. } => vault::save_single_file(&path, &text, &baseline),
            Source::Empty => return,
        };
        match result {
            Ok(new_baseline) => {
                self.baseline = Some(new_baseline);
                surface.update(cx, |surface, _| surface.mark_saved());
                self.save_status = SaveStatus::Saved;
                self.autosave_generation = self.autosave_generation.wrapping_add(1);
                self.clear_draft(cx);
                self.refresh_library(cx);
            }
            Err(vault::SaveError::Conflict) => {
                self.save_status = SaveStatus::Conflict;
            }
            Err(error) => {
                self.save_status = SaveStatus::Failed(error.to_string());
            }
        }
        cx.notify();
    }

    fn current_disk_baseline(&mut self, path: &Path) -> Option<FileBaseline> {
        let result = match &self.source {
            Source::Vault { vault, .. } => vault.read_text(path).map(|(_, baseline)| baseline),
            Source::SingleFile { .. } => {
                vault::read_single_file(path).map(|(_, baseline)| baseline)
            }
            Source::Empty => return None,
        };
        match result {
            Ok(baseline) => Some(baseline),
            Err(error) => {
                self.save_status = SaveStatus::Failed(error.to_string());
                None
            }
        }
    }

    fn clear_draft(&self, cx: &mut Context<Self>) {
        let Some(note_path) = &self.note_path else {
            return;
        };
        let dirs = cx.global::<AppState>().dirs.clone();
        if let Err(error) = dirs.clear_draft(note_path) {
            eprintln!("无法清理恢复草稿：{error}");
        }
    }

    fn overwrite_conflict(&mut self, cx: &mut Context<Self>) {
        self.save_note(true, cx);
    }

    fn reload_from_disk(&mut self, cx: &mut Context<Self>) {
        let Some(path) = self.note_path.clone() else {
            return;
        };
        let reading = match &self.source {
            Source::Vault { vault, .. } => vault.read_text(&path),
            Source::SingleFile { .. } => vault::read_single_file(&path),
            Source::Empty => return,
        };
        match reading {
            Ok((text, baseline)) => {
                self.baseline = Some(baseline);
                let mode = self.current_mode(cx);
                if let Some(surface) = &self.surface {
                    surface.update(cx, |surface, cx| {
                        let mut editor = Editor::new(&text);
                        editor.set_mode(mode);
                        surface.replace_editor(editor, cx);
                    });
                }
                self.save_status = SaveStatus::Saved;
                self.clear_draft(cx);
                self.autosave_generation = self.autosave_generation.wrapping_add(1);
                self.refresh_library(cx);
                cx.notify();
            }
            Err(error) => {
                self.save_status = SaveStatus::Failed(error.to_string());
                cx.notify();
            }
        }
    }

    fn restore_draft(&mut self, cx: &mut Context<Self>) {
        let Some(draft) = self.pending_recovery.take() else {
            return;
        };
        self.baseline = Some(FileBaseline {
            len: draft.base_len,
            hash: draft.base_hash,
        });
        let mode = self.current_mode(cx);
        if let Some(surface) = &self.surface {
            surface.update(cx, |surface, cx| {
                let mut editor = Editor::new_modified(&draft.text);
                editor.set_mode(mode);
                surface.replace_editor(editor, cx);
            });
        }
        self.save_status = SaveStatus::Dirty;
        self.ensure_document_current(cx);
        self.schedule_autosave(cx);
        cx.notify();
    }

    fn discard_draft(&mut self, cx: &mut Context<Self>) {
        self.pending_recovery = None;
        self.clear_draft(cx);
        cx.notify();
    }

    fn refresh_listing(&mut self, cx: &mut Context<Self>) {
        let Source::Vault { vault, .. } = &self.source else {
            return;
        };
        let vault = vault.clone();
        cx.spawn(async move |this, cx| {
            let vault_for_scan = vault.clone();
            let result: Result<(VaultListing, LibraryIndex), vault::AccessError> = cx
                .background_spawn(async move {
                    let listing = scan_vault(&vault_for_scan)?;
                    let library = LibraryIndex::from_vault(&vault_for_scan, &listing);
                    Ok((listing, library))
                })
                .await;
            let _ = this.update(cx, |this, cx| match result {
                Ok((listing, library)) => {
                    this.listing = listing;
                    this.library = library;
                    if let Some(folder) = &this.selected_folder
                        && !this.listing.folders().any(|entry| &entry.relative == folder)
                    {
                        this.selected_folder = None;
                    }
                    this.start_watcher(cx);
                    cx.notify();
                }
                Err(error) => {
                    this.status_message = Some(format!("无法刷新知识库：{error}"));
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn start_watcher(&mut self, cx: &mut Context<Self>) {
        let Source::Vault { vault, .. } = &self.source else {
            return;
        };
        let root = vault.canonical_root().to_path_buf();
        let mut desired_dirs = vec![root.clone()];
        for folder in self.listing.folders() {
            desired_dirs.push(root.join(&folder.relative));
        }
        if !self.watched_dirs.is_empty() && self.watched_dirs == desired_dirs {
            return;
        }
        let counter = Arc::new(AtomicU64::new(0));
        let callback_counter = counter.clone();
        let mut watcher = match notify::recommended_watcher(
            move |result: Result<notify::Event, notify::Error>| {
                let Ok(event) = result else {
                    return;
                };
                if matches!(event.kind, EventKind::Access(_)) {
                    return;
                }
                if event
                    .paths
                    .iter()
                    .any(|path| !vault::is_excluded_path(path))
                {
                    callback_counter.fetch_add(1, Ordering::SeqCst);
                }
            },
        ) {
            Ok(watcher) => watcher,
            Err(error) => {
                eprintln!("无法启动文件监听：{error}");
                return;
            }
        };
        for directory in &desired_dirs {
            if let Err(error) = watcher.watch(directory, RecursiveMode::NonRecursive) {
                eprintln!("无法监听 {}：{error}", directory.display());
            }
        }
        let first_start = self.watcher.is_none();
        self.watcher = Some(watcher);
        self.watch_counter = Some(counter);
        self.watched_dirs = desired_dirs;
        if first_start {
            cx.spawn(async move |this, cx| {
                let mut last = 0u64;
                loop {
                    cx.background_executor()
                        .timer(Duration::from_millis(350))
                        .await;
                    let Ok(Some(counter)) =
                        this.update(cx, |workspace, _| workspace.watch_counter.clone())
                    else {
                        break;
                    };
                    let current = counter.load(Ordering::SeqCst);
                    if current != last {
                        last = current;
                        let _ = this.update(cx, |workspace, cx| workspace.on_external_change(cx));
                    }
                }
            })
            .detach();
        }
    }

    fn on_external_change(&mut self, cx: &mut Context<Self>) {
        let Source::Vault { vault, .. } = &self.source else {
            return;
        };
        let vault = vault.clone();
        self.refresh_listing(cx);
        let Some(relative) = self.note_relative.clone() else {
            return;
        };
        match vault.read_text(&relative) {
            Ok((_, disk_baseline)) => {
                if self.baseline == Some(disk_baseline) {
                    return;
                }
                let dirty = self
                    .surface
                    .as_ref()
                    .is_some_and(|surface| surface.read(cx).editor().is_dirty());
                if dirty {
                    if self.save_status != SaveStatus::Conflict {
                        self.save_status = SaveStatus::Conflict;
                        cx.notify();
                    }
                } else {
                    self.reload_from_disk(cx);
                }
            }
            Err(_) => {
                if let Some(path) = &self.note_path {
                    self.status_message = Some(format!("{} 已不存在或被移动", path.display()));
                    cx.notify();
                }
            }
        }
    }

    fn new_note(&mut self, cx: &mut Context<Self>) {
        let Source::Vault { vault, .. } = &self.source else {
            return;
        };
        let vault = vault.clone();
        let directory_relative = self.selected_folder.clone().unwrap_or_default();
        let start_directory = vault.canonical_root().join(&directory_relative);
        let receiver = cx.prompt_for_new_path(&start_directory, Some("未命名.md"));
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(path))) = receiver.await else {
                return;
            };
            let _ = this.update(cx, |this, cx| {
                this.finish_new_note(vault, path, cx);
            });
        })
        .detach();
    }

    fn finish_new_note(&mut self, vault: VaultRoot, chosen: PathBuf, cx: &mut Context<Self>) {
        let Some((parent_actual, name)) = self.split_chosen_path(&vault, &chosen) else {
            return;
        };
        let relative_parent = match parent_actual.strip_prefix(vault.canonical_root()) {
            Ok(relative) => relative.to_path_buf(),
            Err(_) => {
                self.status_message = Some("只能在当前知识库内新建笔记".to_owned());
                cx.notify();
                return;
            }
        };
        match vault.create_note(&relative_parent, &name) {
            Ok(relative) => {
                self.status_message = None;
                self.selected_tag = None;
                self.selected_folder = relative
                    .parent()
                    .filter(|parent| !parent.as_os_str().is_empty())
                    .map(Path::to_path_buf);
                self.refresh_listing(cx);
                self.open_note(relative, cx);
            }
            Err(error) => {
                self.status_message = Some(format!("无法新建笔记：{error}"));
                cx.notify();
            }
        }
    }

    fn rename_note(&mut self, cx: &mut Context<Self>) {
        let vault = match &self.source {
            Source::Vault { vault, .. } => vault.clone(),
            _ => return,
        };
        let Some(relative) = self.note_relative.clone() else {
            self.status_message = Some("请先选择要重命名的笔记".to_owned());
            cx.notify();
            return;
        };
        self.save_note(false, cx);
        let absolute = vault.canonical_root().join(&relative);
        let directory = absolute
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| vault.canonical_root().to_path_buf());
        let suggested = absolute
            .file_name()
            .map(|name| name.to_string_lossy().into_owned());
        let receiver = cx.prompt_for_new_path(&directory, suggested.as_deref());
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(path))) = receiver.await else {
                return;
            };
            let _ = this.update(cx, |this, cx| {
                this.finish_rename_note(vault, relative.clone(), path, cx);
            });
        })
        .detach();
    }

    fn finish_rename_note(
        &mut self,
        vault: VaultRoot,
        old_relative: PathBuf,
        chosen: PathBuf,
        cx: &mut Context<Self>,
    ) {
        let Some((parent_actual, name)) = self.split_chosen_path(&vault, &chosen) else {
            return;
        };
        let relative_parent = match parent_actual.strip_prefix(vault.canonical_root()) {
            Ok(relative) => relative.to_path_buf(),
            Err(_) => {
                self.status_message = Some("只能重命名到当前知识库内".to_owned());
                cx.notify();
                return;
            }
        };
        let target_relative = relative_parent.join(&name);
        if target_relative == old_relative {
            return;
        }
        match vault.rename_entry(&old_relative, &target_relative) {
            Ok(new_relative) => {
                if self.note_relative.as_deref() == Some(old_relative.as_path()) {
                    let dirs = cx.global::<AppState>().dirs.clone();
                    let _ = dirs.clear_draft(&vault.canonical_root().join(&old_relative));
                    self.selected_note = Some(new_relative.clone());
                    self.open_note(new_relative, cx);
                } else {
                    self.refresh_listing(cx);
                    cx.notify();
                }
            }
            Err(error) => {
                self.status_message = Some(format!("无法重命名：{error}"));
                cx.notify();
            }
        }
    }

    fn split_chosen_path(&mut self, vault: &VaultRoot, chosen: &Path) -> Option<(PathBuf, String)> {
        match resolve_chosen_path(vault, chosen) {
            Ok(result) => Some(result),
            Err(message) => {
                self.status_message = Some(message);
                None
            }
        }
    }

    fn request_delete(&mut self, cx: &mut Context<Self>) {
        let Some(relative) = self.note_relative.clone() else {
            self.status_message = Some("请先选择要删除的笔记".to_owned());
            cx.notify();
            return;
        };
        self.pending_delete = Some(relative);
        cx.notify();
    }

    fn confirm_delete(&mut self, cx: &mut Context<Self>) {
        let Some(relative) = self.pending_delete.take() else {
            return;
        };
        let Source::Vault { vault, .. } = &self.source else {
            return;
        };
        let vault = vault.clone();
        let note_path = self.note_path.clone();
        match vault.delete_entry(&relative) {
            Ok(()) => {
                if self.note_relative.as_deref() == Some(relative.as_path()) {
                    self.surface = None;
                    self.note_path = None;
                    self.note_relative = None;
                    self.location = None;
                    self.baseline = None;
                    self.selected_note = None;
                    self.save_status = SaveStatus::Saved;
                    self.window_title = "rust-obsidian".to_owned();
                    if let Some(note_path) = note_path {
                        let dirs = cx.global::<AppState>().dirs.clone();
                        let _ = dirs.clear_draft(&note_path);
                    }
                }
                self.status_message = None;
                self.refresh_listing(cx);
                cx.notify();
            }
            Err(error) => {
                self.status_message = Some(format!("无法删除：{error}"));
                cx.notify();
            }
        }
    }

    fn cancel_delete(&mut self, cx: &mut Context<Self>) {
        self.pending_delete = None;
        cx.notify();
    }

    fn import_dropped_paths(&mut self, paths: &[PathBuf], cx: &mut Context<Self>) {
        let Source::Vault { vault, .. } = &self.source else {
            return;
        };
        let vault = vault.clone();
        let directory = self.selected_folder.clone().unwrap_or_default();
        let mut imported = Vec::new();
        let mut failures = Vec::new();
        for path in paths {
            if path.is_dir() {
                continue;
            }
            match vault.import_file(&directory, path) {
                Ok(relative) => imported.push(relative),
                Err(error) => failures.push(format!("{}：{error}", path.display())),
            }
        }
        if !imported.is_empty() {
            self.selected_tag = None;
            let first_note = imported
                .iter()
                .find(|relative| {
                    relative
                        .extension()
                        .is_some_and(|extension| extension.eq_ignore_ascii_case("md"))
                })
                .cloned();
            self.status_message = Some(format!("已导入 {} 个文件", imported.len()));
            self.refresh_listing(cx);
            if let Some(relative) = first_note {
                self.open_note(relative, cx);
            }
        }
        if !failures.is_empty() {
            self.status_message = Some(format!("导入失败：{}", failures.join("；")));
        }
        cx.notify();
    }

    fn refresh_library(&mut self, cx: &mut Context<Self>) {
        let Source::Vault { vault, .. } = &self.source else {
            return;
        };
        let vault = vault.clone();
        let notes: Vec<PathBuf> = self
            .listing
            .notes()
            .map(|entry| entry.relative.clone())
            .collect();
        self.library_generation = self.library_generation.wrapping_add(1);
        let generation = self.library_generation;
        cx.spawn(async move |this, cx| {
            let library = cx
                .background_spawn(async move {
                    LibraryIndex::build(&notes, |relative| {
                        vault.read_text(relative).ok().map(|(text, _)| text)
                    })
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.library_generation == generation {
                    this.library = library;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub(crate) fn on_search_query_changed(&mut self, cx: &mut Context<Self>) {
        let query = self.search.read(cx).text();
        if query == self.search_query {
            return;
        }
        self.search_query = query;
        self.search_generation = self.search_generation.wrapping_add(1);
        let generation = self.search_generation;
        let trimmed = self.search_query.trim().to_owned();
        if trimmed.is_empty() {
            self.searching = false;
            self.search_results = None;
            cx.notify();
            return;
        }
        self.searching = true;
        self.search_results = None;
        cx.notify();
        let Source::Vault { vault, .. } = &self.source else {
            self.searching = false;
            self.search_results = Some(Vec::new());
            cx.notify();
            return;
        };
        let vault = vault.clone();
        let notes: Vec<PathBuf> = self
            .listing
            .notes()
            .map(|entry| entry.relative.clone())
            .collect();
        cx.spawn(async move |this, cx| {
            let hits = cx
                .background_spawn(async move { search_vault(&vault, &notes, &trimmed) })
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.search_generation == generation {
                    this.searching = false;
                    this.search_results = Some(hits);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub(crate) fn on_search_submit(&mut self, cx: &mut Context<Self>) {
        let Some(first) = self
            .search_results
            .as_ref()
            .and_then(|hits| hits.first())
            .cloned()
        else {
            return;
        };
        self.open_note(first.relative, cx);
    }

    fn toggle_panel(&mut self, panel: SidePanel, cx: &mut Context<Self>) {
        self.side_panel = (self.side_panel != Some(panel)).then_some(panel);
        cx.notify();
    }

    pub(crate) fn open_wikilink(
        &mut self,
        target: &str,
        heading: Option<&str>,
        cx: &mut Context<Self>,
    ) {
        let target = target.trim();
        if target.is_empty() {
            if let Some(heading) = heading {
                self.jump_to_heading(heading, cx);
            }
            return;
        }
        match self.library.resolve_link(target) {
            LinkResolution::Unique(path) => {
                self.open_note(path, cx);
                if let Some(heading) = heading {
                    self.jump_to_heading(heading, cx);
                }
            }
            LinkResolution::Ambiguous(paths) => {
                let names: Vec<String> = paths
                    .iter()
                    .map(|path| path.display().to_string())
                    .collect();
                self.status_message =
                    Some(format!("链接「{target}」匹配到多个笔记：{}", names.join("、")));
                cx.notify();
            }
            LinkResolution::Missing => {
                self.status_message = Some(format!("未找到笔记：{target}"));
                cx.notify();
            }
        }
    }

    fn jump_to_heading(&mut self, heading: &str, cx: &mut Context<Self>) {
        let Some(surface) = &self.surface else {
            return;
        };
        let line = surface
            .read(cx)
            .editor()
            .document()
            .blocks
            .iter()
            .find_map(|block| match block {
                markdown::Block::Heading {
                    content, source, ..
                } if markdown::plain_text_of_inlines(content)
                    .trim()
                    .eq_ignore_ascii_case(heading.trim()) =>
                {
                    Some(source.start_line)
                }
                _ => None,
            });
        if let Some(line) = line {
            self.jump_to_line(line, cx);
        } else {
            self.status_message = Some(format!("未找到标题：{heading}"));
            cx.notify();
        }
    }

    fn jump_to_line(&mut self, line: usize, cx: &mut Context<Self>) {
        let Some(surface) = &self.surface else {
            return;
        };
        surface.update(cx, |surface, cx| {
            if surface.mode() == ViewMode::Reading {
                surface.set_mode(ViewMode::LivePreview, cx);
            }
            let position = surface.editor().buffer().line_start(line.saturating_sub(1));
            surface.set_cursor_from_jump(position, cx);
        });
        self.focus_pending = true;
        cx.notify();
    }

    fn current_mode(&self, cx: &App) -> ViewMode {
        self.surface
            .as_ref()
            .map(|surface| surface.read(cx).mode())
            .unwrap_or(ViewMode::LivePreview)
    }

    fn set_mode(&mut self, mode: ViewMode, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(surface) = &self.surface {
            surface.update(cx, |surface, cx| {
                surface.set_mode(mode, cx);
                if mode != ViewMode::Reading {
                    surface.focus(window, cx);
                }
            });
        }
        cx.notify();
    }

    fn ensure_document_current(&mut self, cx: &mut Context<Self>) {
        let Some(surface) = &self.surface else {
            return;
        };
        let (needs, version, text) = {
            let surface = surface.read(cx);
            let editor = surface.editor();
            let needs = editor.needs_full_parse();
            let version = editor.revision();
            let text = if needs { editor.text() } else { String::new() };
            (needs, version, text)
        };
        if !needs || self.parse_in_flight == Some(version) {
            return;
        }
        self.parse_in_flight = Some(version);
        cx.spawn(async move |this, cx| {
            let document = cx.background_spawn(async move { markdown::parse(&text) }).await;
            let _ = this.update(cx, |this, cx| {
                this.parse_in_flight = None;
                if let Some(surface) = &this.surface {
                    surface.update(cx, |surface, _| surface.accept_full_parse(version, document));
                }
                this.ensure_document_current(cx);
                cx.notify();
            });
        })
        .detach();
    }

    fn visible_notes(&self) -> Vec<&VaultEntry> {
        let tag_filter: Option<Vec<PathBuf>> = self.selected_tag.as_ref().map(|tag| {
            self.library
                .notes_with_tag(tag)
                .into_iter()
                .map(|note| note.relative.clone())
                .collect()
        });
        self.listing
            .notes()
            .filter(|entry| {
                let folder_matches = match &self.selected_folder {
                    None => true,
                    Some(folder) => entry.relative.starts_with(folder),
                };
                let tag_matches = match &tag_filter {
                    None => true,
                    Some(notes) => notes.contains(&entry.relative),
                };
                folder_matches && tag_matches
            })
            .collect()
    }

    fn render_toolbar(&self, palette: Palette, cx: &mut Context<Self>) -> AnyElement {
        let mode = self.surface.as_ref().map(|surface| surface.read(cx).mode());
        let mut actions = div().flex().flex_row().gap_2();
        if let Some(mode) = mode {
            actions = actions
                .child(listener_button(
                    "mode-live-preview",
                    "实时预览",
                    mode == ViewMode::LivePreview,
                    palette,
                    cx,
                    |this, window, cx| this.set_mode(ViewMode::LivePreview, window, cx),
                ))
                .child(listener_button(
                    "mode-source",
                    "源码",
                    mode == ViewMode::Source,
                    palette,
                    cx,
                    |this, window, cx| this.set_mode(ViewMode::Source, window, cx),
                ))
                .child(listener_button(
                    "mode-reading",
                    "阅读",
                    mode == ViewMode::Reading,
                    palette,
                    cx,
                    |this, window, cx| this.set_mode(ViewMode::Reading, window, cx),
                ))
                .child(listener_button(
                    "save-note",
                    "保存",
                    false,
                    palette,
                    cx,
                    |this, _window, cx| this.save_note(false, cx),
                ))
                .child(listener_button(
                    "panel-outline",
                    "大纲",
                    self.side_panel == Some(SidePanel::Outline),
                    palette,
                    cx,
                    |this, _window, cx| this.toggle_panel(SidePanel::Outline, cx),
                ));
            if matches!(self.source, Source::Vault { .. }) {
                actions = actions.child(listener_button(
                    "panel-backlinks",
                    "反向链接",
                    self.side_panel == Some(SidePanel::Backlinks),
                    palette,
                    cx,
                    |this, _window, cx| this.toggle_panel(SidePanel::Backlinks, cx),
                ));
            }
        }
        actions = actions
            .child(action_button(
                "open-vault",
                "打开知识库",
                palette,
                |_, _, cx| crate::open_vault_dialog(cx),
            ))
            .child(action_button(
                "open-file",
                "打开文件",
                palette,
                |_, _, cx| crate::open_file_dialog(cx),
            ));
        let mut title = div().flex().flex_row().items_center().gap_2().child(
            div()
                .font_weight(FontWeight::BOLD)
                .child(self.window_title.clone()),
        );
        if let Some(label) = self.save_status_label() {
            title = title.child(
                div()
                    .text_size(px(12.))
                    .text_color(palette.muted_text)
                    .child(label),
            );
        }
        div()
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .px_4()
            .py_2()
            .bg(palette.sidebar)
            .border_b_1()
            .border_color(palette.border)
            .child(title)
            .child(actions)
            .into_any_element()
    }

    fn save_status_label(&self) -> Option<String> {
        match &self.save_status {
            SaveStatus::Saved => None,
            SaveStatus::Dirty => Some("未保存".to_owned()),
            SaveStatus::Conflict => Some("外部修改冲突".to_owned()),
            SaveStatus::Failed(message) => Some(format!("保存失败：{message}")),
        }
    }

    fn render_sidebar(&self, palette: Palette, cx: &mut Context<Self>) -> AnyElement {
        let mut sidebar = div()
            .id("sidebar")
            .w(px(SIDEBAR_WIDTH))
            .h_full()
            .flex_none()
            .flex()
            .flex_col()
            .gap_1()
            .p_2()
            .bg(palette.sidebar)
            .border_r_1()
            .border_color(palette.border)
            .overflow_y_scroll()
            .child(self.search.clone());

        match &self.source {
            Source::Vault { .. } => {
                sidebar = sidebar.child(self.nav_item(
                    SharedString::from("all-notes"),
                    "全部笔记".to_owned(),
                    0,
                    self.selected_folder.is_none() && self.selected_tag.is_none(),
                    palette,
                    cx,
                    |this, cx| {
                        this.selected_folder = None;
                        this.selected_tag = None;
                        cx.notify();
                    },
                ));
                if self.loading {
                    sidebar = sidebar.child(muted_text("正在扫描知识库…", palette));
                }
                for (index, folder) in self.listing.folders().enumerate() {
                    let relative = folder.relative.clone();
                    let depth = folder.relative.components().count().saturating_sub(1);
                    let selected =
                        self.selected_folder.as_deref() == Some(folder.relative.as_path());
                    let label = folder
                        .relative
                        .file_name()
                        .map(|name| name.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    sidebar = sidebar.child(self.nav_item(
                        SharedString::from(format!("folder-{index}")),
                        label,
                        depth,
                        selected,
                        palette,
                        cx,
                        move |this, cx| {
                            this.selected_folder = Some(relative.clone());
                            this.selected_tag = None;
                            cx.notify();
                        },
                    ));
                }
                let tags = self.library.tags();
                if !tags.is_empty() {
                    sidebar = sidebar.child(muted_text("标签", palette));
                    for (index, (tag, count)) in tags.into_iter().enumerate() {
                        let selected = self
                            .selected_tag
                            .as_deref()
                            .is_some_and(|current| current.eq_ignore_ascii_case(&tag));
                        let clicked = tag.clone();
                        sidebar = sidebar.child(self.nav_item(
                            SharedString::from(format!("tag-{index}")),
                            format!("#{tag}  {count}"),
                            0,
                            selected,
                            palette,
                            cx,
                            move |this, cx| {
                                this.selected_tag = Some(clicked.clone());
                                this.selected_folder = None;
                                cx.notify();
                            },
                        ));
                    }
                }
            }
            Source::SingleFile { .. } => {
                sidebar = sidebar.child(muted_text("单文件模式", palette));
                sidebar = sidebar.child(muted_text("未打开知识库", palette));
            }
            Source::Empty => {
                sidebar = sidebar.child(muted_text("尚未打开知识库", palette));
            }
        }
        sidebar.into_any_element()
    }

    fn nav_item(
        &self,
        id: SharedString,
        label: String,
        depth: usize,
        selected: bool,
        palette: Palette,
        cx: &mut Context<Self>,
        on_click: impl Fn(&mut Self, &mut Context<Self>) + 'static,
    ) -> AnyElement {
        let mut item = div()
            .id(id)
            .w_full()
            .flex()
            .flex_row()
            .items_center()
            .rounded_md()
            .cursor_pointer()
            .pl(px(8. + depth as f32 * 14.))
            .pr_2()
            .py_1()
            .text_size(px(13.))
            .text_color(palette.text)
            .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                on_click(this, cx);
            }))
            .child(label);
        item = if selected {
            item.bg(palette.selected)
        } else {
            item.hover(|style| style.bg(palette.hover))
        };
        item.into_any_element()
    }

    fn render_note_list(&self, palette: Palette, cx: &mut Context<Self>) -> AnyElement {
        let mut list = div()
            .id("note-list")
            .w(px(NOTE_LIST_WIDTH))
            .h_full()
            .flex_none()
            .flex()
            .flex_col()
            .gap_1()
            .p_2()
            .bg(palette.background)
            .border_r_1()
            .border_color(palette.border)
            .overflow_y_scroll();

        if matches!(self.source, Source::Vault { .. }) {
            list = list.child(
                div()
                    .flex()
                    .flex_row()
                    .gap_1()
                    .child(listener_button(
                        "new-note",
                        "新建",
                        false,
                        palette,
                        cx,
                        |this, _window, cx| this.new_note(cx),
                    ))
                    .child(listener_button(
                        "rename-note",
                        "重命名",
                        false,
                        palette,
                        cx,
                        |this, _window, cx| this.rename_note(cx),
                    ))
                    .child(listener_button(
                        "delete-note",
                        "删除",
                        false,
                        palette,
                        cx,
                        |this, _window, cx| this.request_delete(cx),
                    )),
            );
        }

        if !self.search_query.trim().is_empty() {
            if self.searching {
                list = list.child(muted_text("正在搜索…", palette));
            } else if let Some(hits) = &self.search_results {
                if hits.is_empty() {
                    list = list.child(muted_text("没有匹配的笔记", palette));
                }
                for (index, hit) in hits.iter().enumerate() {
                    let relative = hit.relative.clone();
                    let selected = self.note_relative.as_deref() == Some(hit.relative.as_path());
                    list = list.child(self.note_item(
                        SharedString::from(format!("search-hit-{index}")),
                        hit.title.clone(),
                        Some(hit.snippet.clone()),
                        selected,
                        palette,
                        cx,
                        move |this, cx| this.open_note(relative.clone(), cx),
                    ));
                }
            }
            return list.into_any_element();
        }

        match &self.source {
            Source::Vault { .. } => {
                for (index, note) in self.visible_notes().into_iter().enumerate() {
                    let selected =
                        self.selected_note.as_deref() == Some(note.relative.as_path());
                    let relative = note.relative.clone();
                    let subtitle = note
                        .relative
                        .parent()
                        .map(|parent| parent.to_string_lossy().into_owned())
                        .filter(|parent| !parent.is_empty());
                    list = list.child(self.note_item(
                        SharedString::from(format!("note-{index}")),
                        file_title(&note.relative),
                        subtitle,
                        selected,
                        palette,
                        cx,
                        move |this, cx| this.open_note(relative.clone(), cx),
                    ));
                }
                if !self.loading && self.visible_notes().is_empty() {
                    list = list.child(muted_text("没有可显示的笔记", palette));
                }
            }
            Source::SingleFile { path } => {
                list = list.child(self.note_item(
                    SharedString::from("single-file"),
                    file_title(path),
                    Some(path.display().to_string()),
                    true,
                    palette,
                    cx,
                    |_, _| {},
                ));
            }
            Source::Empty => {}
        }
        list.into_any_element()
    }

    fn note_item(
        &self,
        id: SharedString,
        title: String,
        subtitle: Option<String>,
        selected: bool,
        palette: Palette,
        cx: &mut Context<Self>,
        on_click: impl Fn(&mut Self, &mut Context<Self>) + 'static,
    ) -> AnyElement {
        let mut item = div()
            .id(id)
            .w_full()
            .flex()
            .flex_col()
            .gap_1()
            .rounded_md()
            .cursor_pointer()
            .px_2()
            .py_1()
            .text_color(palette.text)
            .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                on_click(this, cx);
            }))
            .child(div().text_size(px(14.)).child(title));
        if let Some(subtitle) = subtitle {
            item = item.child(
                div()
                    .text_size(px(11.))
                    .text_color(palette.muted_text)
                    .child(subtitle),
            );
        }
        item = if selected {
            item.bg(palette.selected)
        } else {
            item.hover(|style| style.bg(palette.hover))
        };
        item.into_any_element()
    }

    fn render_content(&self, palette: Palette, cx: &mut Context<Self>) -> AnyElement {
        let mut content = div()
            .flex_1()
            .h_full()
            .min_w(px(0.))
            .flex()
            .flex_col()
            .bg(palette.background)
            .overflow_hidden();

        if let Some(message) = &self.status_message {
            content = content.child(banner(message.clone(), palette));
        }
        if self.pending_recovery.is_some() {
            content = content.child(self.recovery_banner(palette, cx));
        }
        if self.save_status == SaveStatus::Conflict {
            content = content.child(self.conflict_banner(palette, cx));
        }
        if let Some(relative) = &self.pending_delete {
            content = content.child(banner_with_actions(
                format!(
                    "确认删除「{}」？此操作无法撤销。",
                    file_title(relative)
                ),
                palette,
                vec![
                    listener_button(
                        "confirm-delete",
                        "确认删除",
                        false,
                        palette,
                        cx,
                        |this, _window, cx| this.confirm_delete(cx),
                    ),
                    listener_button(
                        "cancel-delete",
                        "取消",
                        false,
                        palette,
                        cx,
                        |this, _window, cx| this.cancel_delete(cx),
                    ),
                ],
            ));
        }

        let mode = self
            .surface
            .as_ref()
            .map(|surface| surface.read(cx).mode());
        match (&self.surface, &self.location, mode) {
            (Some(surface), Some(location), Some(ViewMode::Reading)) => {
                let document = surface.read(cx).editor().document().clone();
                let location = location.clone();
                content = content.child(
                    div()
                        .id("document-scroll")
                        .flex_1()
                        .overflow_y_scroll()
                        .px_8()
                        .py_6()
                        .child(render_document(
                            &document,
                            &location,
                            palette,
                            Some(&self.library),
                            self.note_relative.as_deref(),
                            cx,
                        )),
                );
            }
            (Some(surface), _, _) => {
                content = content
                    .child(div().flex_1().min_h(px(0.)).child(surface.clone()));
            }
            _ => {
                content = content.child(
                    div()
                        .flex_1()
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_color(palette.muted_text)
                        .child(self.empty_state_hint()),
                );
            }
        }
        if let Some(panel) = self.side_panel {
            return div()
                .flex()
                .flex_row()
                .flex_1()
                .min_h(px(0.))
                .child(content)
                .child(self.render_side_panel(panel, palette, cx))
                .into_any_element();
        }
        content.into_any_element()
    }

    fn render_side_panel(
        &self,
        panel: SidePanel,
        palette: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mut body = div()
            .id("side-panel")
            .w(px(260.))
            .h_full()
            .flex_none()
            .flex()
            .flex_col()
            .gap_1()
            .p_2()
            .bg(palette.sidebar)
            .border_l_1()
            .border_color(palette.border)
            .overflow_y_scroll();
        let title = match panel {
            SidePanel::Outline => "大纲",
            SidePanel::Backlinks => "反向链接",
        };
        body = body.child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .child(div().font_weight(FontWeight::BOLD).child(title))
                .child(listener_button(
                    "close-panel",
                    "关闭",
                    false,
                    palette,
                    cx,
                    |this, _window, cx| {
                        this.side_panel = None;
                        cx.notify();
                    },
                )),
        );
        match panel {
            SidePanel::Outline => {
                let headings: Vec<knowledge::HeadingEntry> = self
                    .surface
                    .as_ref()
                    .map(|surface| collect_headings(surface.read(cx).editor().document()))
                    .unwrap_or_default();
                if headings.is_empty() {
                    body = body.child(muted_text("当前笔记没有标题", palette));
                }
                for (index, heading) in headings.into_iter().enumerate() {
                    let line = heading.line;
                    let label = if heading.text.is_empty() {
                        "(无标题)".to_owned()
                    } else {
                        heading.text
                    };
                    body = body.child(
                        div()
                            .id(format!("outline-{index}"))
                            .w_full()
                            .rounded_md()
                            .cursor_pointer()
                            .py_1()
                            .pl(px(8. + (heading.level.saturating_sub(1) as f32) * 12.))
                            .pr_2()
                            .text_size(px(13.))
                            .text_color(palette.text)
                            .hover(|style| style.bg(palette.hover))
                            .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                                this.jump_to_line(line, cx);
                            }))
                            .child(label),
                    );
                }
            }
            SidePanel::Backlinks => {
                let backlinks: Vec<PathBuf> = self
                    .note_relative
                    .as_ref()
                    .map(|relative| {
                        self.library
                            .backlinks(relative)
                            .into_iter()
                            .map(|note| note.relative.clone())
                            .collect()
                    })
                    .unwrap_or_default();
                if backlinks.is_empty() {
                    body = body.child(muted_text("没有笔记链接到当前笔记", palette));
                }
                for (index, relative) in backlinks.into_iter().enumerate() {
                    let title = file_title(&relative);
                    let click_path = relative.clone();
                    let subtitle = relative
                        .parent()
                        .map(|parent| parent.to_string_lossy().into_owned())
                        .filter(|parent| !parent.is_empty());
                    body = body.child(self.note_item(
                        SharedString::from(format!("backlink-{index}")),
                        title,
                        subtitle,
                        false,
                        palette,
                        cx,
                        move |this, cx| this.open_note(click_path.clone(), cx),
                    ));
                }
            }
        }
        body.into_any_element()
    }

    fn recovery_banner(&self, palette: Palette, cx: &mut Context<Self>) -> AnyElement {
        banner_with_actions(
            "发现未保存的草稿，可能来自上次异常退出。".to_owned(),
            palette,
            vec![
                listener_button(
                    "restore-draft",
                    "恢复草稿",
                    false,
                    palette,
                    cx,
                    |this, _window, cx| this.restore_draft(cx),
                ),
                listener_button(
                    "discard-draft",
                    "丢弃草稿",
                    false,
                    palette,
                    cx,
                    |this, _window, cx| this.discard_draft(cx),
                ),
            ],
        )
    }

    fn conflict_banner(&self, palette: Palette, cx: &mut Context<Self>) -> AnyElement {
        banner_with_actions(
            "文件已被外部修改，自动保存已暂停。".to_owned(),
            palette,
            vec![
                listener_button(
                    "overwrite-conflict",
                    "用本地内容覆盖",
                    false,
                    palette,
                    cx,
                    |this, _window, cx| this.overwrite_conflict(cx),
                ),
                listener_button(
                    "reload-conflict",
                    "载入磁盘内容",
                    false,
                    palette,
                    cx,
                    |this, _window, cx| this.reload_from_disk(cx),
                ),
            ],
        )
    }

    fn empty_state_hint(&self) -> String {
        match &self.source {
            Source::Empty => "使用「打开知识库」或「打开文件」开始阅读".to_owned(),
            Source::Vault { .. } if self.loading => "正在扫描知识库…".to_owned(),
            Source::Vault { .. } => "选择一篇笔记开始阅读".to_owned(),
            Source::SingleFile { .. } => "选择一篇笔记开始阅读".to_owned(),
        }
    }
}

impl Render for Workspace {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = Palette::for_appearance(window.appearance());
        window.set_window_title(&self.window_title);
        if std::mem::take(&mut self.focus_pending)
            && let Some(surface) = &self.surface
        {
            surface.update(cx, |surface, cx| surface.focus(window, cx));
        }

        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(palette.background)
            .text_color(palette.text)
            .on_action(cx.listener(|this, _: &crate::Save, _window, cx| {
                this.save_note(false, cx);
            }))
            .on_action(cx.listener(|this, _: &crate::ViewSource, window, cx| {
                this.set_mode(ViewMode::Source, window, cx);
            }))
            .on_action(cx.listener(|this, _: &crate::ViewReading, window, cx| {
                this.set_mode(ViewMode::Reading, window, cx);
            }))
            .on_drop(cx.listener(|this, paths: &ExternalPaths, _window, cx| {
                this.import_dropped_paths(paths.paths(), cx);
            }))
            .child(self.render_toolbar(palette, cx))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .flex_1()
                    .min_h(px(0.))
                    .child(self.render_sidebar(palette, cx))
                    .child(self.render_note_list(palette, cx))
                    .child(self.render_content(palette, cx)),
            )
    }
}

fn banner(message: String, palette: Palette) -> AnyElement {
    div()
        .px_4()
        .py_2()
        .bg(palette.sidebar)
        .border_b_1()
        .border_color(palette.border)
        .text_color(palette.muted_text)
        .child(message)
        .into_any_element()
}

fn banner_with_actions(
    message: String,
    palette: Palette,
    actions: Vec<AnyElement>,
) -> AnyElement {
    div()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap_4()
        .px_4()
        .py_2()
        .bg(palette.sidebar)
        .border_b_1()
        .border_color(palette.border)
        .text_color(palette.text)
        .child(message)
        .child(
            div()
                .flex()
                .flex_row()
                .gap_2()
                .children(actions),
        )
        .into_any_element()
}

fn listener_button(
    id: &'static str,
    label: &'static str,
    selected: bool,
    palette: Palette,
    cx: &mut Context<Workspace>,
    on_click: impl Fn(&mut Workspace, &mut Window, &mut Context<Workspace>) + 'static,
) -> AnyElement {
    let mut button = div()
        .id(id)
        .px_3()
        .py_1()
        .rounded_md()
        .border_1()
        .border_color(palette.border)
        .cursor_pointer()
        .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
            on_click(this, window, cx);
        }))
        .child(label);
    button = if selected {
        button.bg(palette.selected)
    } else {
        button.hover(|style| style.bg(palette.hover))
    };
    button.into_any_element()
}

fn action_button(
    id: &'static str,
    label: &'static str,
    palette: Palette,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> AnyElement {
    div()
        .id(id)
        .px_3()
        .py_1()
        .rounded_md()
        .border_1()
        .border_color(palette.border)
        .cursor_pointer()
        .hover(|style| style.bg(palette.hover))
        .on_click(on_click)
        .child(label)
        .into_any_element()
}

fn muted_text(label: &str, palette: Palette) -> AnyElement {
    div()
        .px_2()
        .py_1()
        .text_size(px(12.))
        .text_color(palette.muted_text)
        .child(label.to_owned())
        .into_any_element()
}

/// 校验平台选择对话框返回的路径：父目录必须可解析，文件名校验交给 vault。
pub fn resolve_chosen_path(
    vault: &VaultRoot,
    chosen: &Path,
) -> Result<(PathBuf, String), String> {
    let parent = chosen.parent().ok_or_else(|| "缺少目标目录".to_owned())?;
    let parent_actual = match vault.resolve(parent) {
        Ok(actual) if actual.is_dir() => actual,
        Ok(_) => return Err("目标位置不是目录".to_owned()),
        Err(error) => return Err(format!("只能在当前知识库内操作：{error}")),
    };
    let name = chosen
        .file_name()
        .ok_or_else(|| "缺少目标名称".to_owned())?
        .to_string_lossy()
        .into_owned();
    Ok((parent_actual, name))
}

pub fn file_title(path: &Path) -> String {
    path.file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.to_string_lossy().into_owned())
}
