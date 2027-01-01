mod app_state;
mod editor_surface;
mod markdown_view;
mod search_box;
mod theme;
mod workspace;

use std::path::PathBuf;

use gpui::{
    App, AppContext, Bounds, KeyBinding, Menu, MenuItem, PathPromptOptions, SharedString,
    SystemMenuType, WindowBounds, WindowOptions, actions, prelude::*, px, size,
};
use gpui_platform::application;
use editor_surface::{
    EditorBackspace, EditorCopy, EditorCut, EditorDelete, EditorDown, EditorEnd, EditorEnter,
    EditorHome, EditorLeft, EditorPaste, EditorRedo, EditorRight, EditorSelectAll,
    EditorSelectDown, EditorSelectLeft, EditorSelectRight, EditorSelectUp, EditorUndo, EditorUp,
};
use search_box::{
    SearchBackspace, SearchCopy, SearchCut, SearchDelete, SearchEnter, SearchLeft, SearchPaste,
    SearchRight, SearchSelectAll, SearchSelectLeft, SearchSelectRight,
};
use settings::{AppDirs, GlobalSettings, load};
use workspace::{OpenTarget, Workspace};

pub use app_state::AppState;

actions!(rust_obsidian, [OpenVault, OpenFile, Quit, Save, ViewSource, ViewReading]);

#[cfg(target_os = "macos")]
const KEY_OPEN_FILE: &str = "cmd-o";
#[cfg(not(target_os = "macos"))]
const KEY_OPEN_FILE: &str = "ctrl-o";
#[cfg(target_os = "macos")]
const KEY_OPEN_VAULT: &str = "cmd-shift-o";
#[cfg(not(target_os = "macos"))]
const KEY_OPEN_VAULT: &str = "ctrl-shift-o";
#[cfg(target_os = "macos")]
const KEY_QUIT: &str = "cmd-q";
#[cfg(not(target_os = "macos"))]
const KEY_QUIT: &str = "ctrl-q";
#[cfg(target_os = "macos")]
const KEY_SAVE: &str = "cmd-s";
#[cfg(not(target_os = "macos"))]
const KEY_SAVE: &str = "ctrl-s";
#[cfg(target_os = "macos")]
const KEY_VIEW_SOURCE: &str = "cmd-1";
#[cfg(not(target_os = "macos"))]
const KEY_VIEW_SOURCE: &str = "ctrl-1";
#[cfg(target_os = "macos")]
const KEY_VIEW_READING: &str = "cmd-2";
#[cfg(not(target_os = "macos"))]
const KEY_VIEW_READING: &str = "ctrl-2";
#[cfg(target_os = "macos")]
const KEY_SELECT_ALL: &str = "cmd-a";
#[cfg(not(target_os = "macos"))]
const KEY_SELECT_ALL: &str = "ctrl-a";
#[cfg(target_os = "macos")]
const KEY_COPY: &str = "cmd-c";
#[cfg(not(target_os = "macos"))]
const KEY_COPY: &str = "ctrl-c";
#[cfg(target_os = "macos")]
const KEY_CUT: &str = "cmd-x";
#[cfg(not(target_os = "macos"))]
const KEY_CUT: &str = "ctrl-x";
#[cfg(target_os = "macos")]
const KEY_PASTE: &str = "cmd-v";
#[cfg(not(target_os = "macos"))]
const KEY_PASTE: &str = "ctrl-v";
#[cfg(target_os = "macos")]
const KEY_UNDO: &str = "cmd-z";
#[cfg(not(target_os = "macos"))]
const KEY_UNDO: &str = "ctrl-z";
#[cfg(target_os = "macos")]
const KEY_REDO: &str = "cmd-shift-z";
#[cfg(not(target_os = "macos"))]
const KEY_REDO: &str = "ctrl-y";

fn main() {
    let started = std::time::Instant::now();
    let targets: Vec<PathBuf> = std::env::args_os().skip(1).map(PathBuf::from).collect();
    application().run(move |cx: &mut App| {
        let dirs = match AppDirs::resolve() {
            Ok(dirs) => dirs,
            Err(error) => {
                eprintln!("{error}");
                return;
            }
        };
        let global_settings: GlobalSettings = load(&dirs.global_settings_path());
        cx.set_global(AppState {
            dirs,
            global_settings,
            started,
        });
        cx.bind_keys(window_bindings());
        cx.bind_keys(editor_bindings());
        cx.bind_keys(search_bindings());
        cx.on_action(quit);
        cx.on_action(open_vault_action);
        cx.on_action(open_file_action);
        set_menus(cx);

        if targets.is_empty() {
            open_workspace_window(OpenTarget::Empty, cx);
        } else {
            for target in targets {
                open_target(target, cx);
            }
        }
        cx.activate(true);
    });
}

fn window_bindings() -> Vec<KeyBinding> {
    vec![
        KeyBinding::new(KEY_OPEN_FILE, OpenFile, None),
        KeyBinding::new(KEY_OPEN_VAULT, OpenVault, None),
        KeyBinding::new(KEY_QUIT, Quit, None),
        KeyBinding::new(KEY_SAVE, Save, None),
        KeyBinding::new(KEY_VIEW_SOURCE, ViewSource, None),
        KeyBinding::new(KEY_VIEW_READING, ViewReading, None),
    ]
}

fn editor_bindings() -> Vec<KeyBinding> {
    let context = Some("NoteEditor");
    vec![
        KeyBinding::new("backspace", EditorBackspace, context),
        KeyBinding::new("delete", EditorDelete, context),
        KeyBinding::new("enter", EditorEnter, context),
        KeyBinding::new("left", EditorLeft, context),
        KeyBinding::new("right", EditorRight, context),
        KeyBinding::new("up", EditorUp, context),
        KeyBinding::new("down", EditorDown, context),
        KeyBinding::new("shift-left", EditorSelectLeft, context),
        KeyBinding::new("shift-right", EditorSelectRight, context),
        KeyBinding::new("shift-up", EditorSelectUp, context),
        KeyBinding::new("shift-down", EditorSelectDown, context),
        KeyBinding::new("home", EditorHome, context),
        KeyBinding::new("end", EditorEnd, context),
        KeyBinding::new(KEY_SELECT_ALL, EditorSelectAll, context),
        KeyBinding::new(KEY_COPY, EditorCopy, context),
        KeyBinding::new(KEY_CUT, EditorCut, context),
        KeyBinding::new(KEY_PASTE, EditorPaste, context),
        KeyBinding::new(KEY_UNDO, EditorUndo, context),
        KeyBinding::new(KEY_REDO, EditorRedo, context),
    ]
}

fn search_bindings() -> Vec<KeyBinding> {
    let context = Some("SearchBox");
    vec![
        KeyBinding::new("backspace", SearchBackspace, context),
        KeyBinding::new("delete", SearchDelete, context),
        KeyBinding::new("left", SearchLeft, context),
        KeyBinding::new("right", SearchRight, context),
        KeyBinding::new("shift-left", SearchSelectLeft, context),
        KeyBinding::new("shift-right", SearchSelectRight, context),
        KeyBinding::new("enter", SearchEnter, context),
        KeyBinding::new(KEY_SELECT_ALL, SearchSelectAll, context),
        KeyBinding::new(KEY_COPY, SearchCopy, context),
        KeyBinding::new(KEY_CUT, SearchCut, context),
        KeyBinding::new(KEY_PASTE, SearchPaste, context),
    ]
}

fn set_menus(cx: &mut App) {
    cx.set_menus([
        Menu::new("rust-obsidian").items([
            MenuItem::os_submenu("Services", SystemMenuType::Services),
            MenuItem::separator(),
            MenuItem::action("退出 rust-obsidian", Quit),
        ]),
        Menu::new("文件").items([
            MenuItem::action("打开知识库…", OpenVault),
            MenuItem::action("打开文件…", OpenFile),
            MenuItem::separator(),
            MenuItem::action("保存", Save),
        ]),
        Menu::new("编辑").items([
            MenuItem::action("撤销", EditorUndo),
            MenuItem::action("重做", EditorRedo),
            MenuItem::separator(),
            MenuItem::action("剪切", EditorCut),
            MenuItem::action("复制", EditorCopy),
            MenuItem::action("粘贴", EditorPaste),
            MenuItem::action("全选", EditorSelectAll),
        ]),
        Menu::new("视图").items([
            MenuItem::action("源码模式", ViewSource),
            MenuItem::action("阅读模式", ViewReading),
        ]),
    ]);
}

fn quit(_: &Quit, cx: &mut App) {
    cx.quit();
}

fn open_vault_action(_: &OpenVault, cx: &mut App) {
    open_vault_dialog(cx);
}

fn open_file_action(_: &OpenFile, cx: &mut App) {
    open_file_dialog(cx);
}

pub fn open_vault_dialog(cx: &mut App) {
    let receiver = cx.prompt_for_paths(PathPromptOptions {
        files: false,
        directories: true,
        multiple: false,
        prompt: Some(SharedString::from("打开知识库")),
    });
    cx.spawn(async move |cx| {
        if let Ok(Ok(Some(paths))) = receiver.await {
            cx.update(|cx| {
                for path in paths {
                    open_workspace_window(OpenTarget::Vault(path), cx);
                }
            });
        }
    })
    .detach();
}

pub fn open_file_dialog(cx: &mut App) {
    let receiver = cx.prompt_for_paths(PathPromptOptions {
        files: true,
        directories: false,
        multiple: false,
        prompt: Some(SharedString::from("打开 Markdown 文件")),
    });
    cx.spawn(async move |cx| {
        if let Ok(Ok(Some(paths))) = receiver.await {
            cx.update(|cx| {
                for path in paths {
                    open_workspace_window(OpenTarget::SingleFile(path), cx);
                }
            });
        }
    })
    .detach();
}

fn open_target(path: PathBuf, cx: &mut App) {
    if path.is_dir() {
        open_workspace_window(OpenTarget::Vault(path), cx);
    } else {
        open_workspace_window(OpenTarget::SingleFile(path), cx);
    }
}

fn open_workspace_window(target: OpenTarget, cx: &mut App) {
    let started = cx.global::<AppState>().started;
    let bounds = Bounds::centered(None, size(px(1200.), px(800.)), cx);
    cx.open_window(
        WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            ..Default::default()
        },
        move |_window, cx| cx.new(|cx| Workspace::new(target, cx)),
    )
    .detach_and_log_err(cx);
    app_state::trace_startup("window_opened", started);
}
