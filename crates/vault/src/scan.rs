use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use crate::boundary::{AccessError, EXCLUDED_DIR_NAME, VaultRoot};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntryKind {
    Folder,
    Markdown,
    Attachment,
}

#[derive(Debug, Clone)]
pub struct VaultEntry {
    /// 相对知识库根的路径。
    pub relative: PathBuf,
    pub kind: EntryKind,
    pub modified: Option<SystemTime>,
}

#[derive(Debug, Clone, Default)]
pub struct VaultListing {
    entries: Vec<VaultEntry>,
}

impl VaultListing {
    pub fn entries(&self) -> &[VaultEntry] {
        &self.entries
    }

    pub fn notes(&self) -> impl Iterator<Item = &VaultEntry> {
        self.entries
            .iter()
            .filter(|entry| entry.kind == EntryKind::Markdown)
    }

    pub fn folders(&self) -> impl Iterator<Item = &VaultEntry> {
        self.entries
            .iter()
            .filter(|entry| entry.kind == EntryKind::Folder)
    }
}

/// 遍历知识库可见文件。跳过 `.obsidian` 子树且不进入目录，不跟随符号链接。
pub fn scan_vault(vault: &VaultRoot) -> Result<VaultListing, AccessError> {
    let mut entries = Vec::new();
    collect_entries(vault.canonical_root(), Path::new(""), &mut entries)?;
    entries.sort_by(|left, right| left.relative.cmp(&right.relative));
    Ok(VaultListing { entries })
}

fn collect_entries(
    directory: &Path,
    relative_base: &Path,
    entries: &mut Vec<VaultEntry>,
) -> Result<(), AccessError> {
    for entry in read_directory(directory)? {
        let entry = entry?;
        let file_name = entry.file_name();
        if file_name.to_str().is_some_and(|name| {
            name.eq_ignore_ascii_case(EXCLUDED_DIR_NAME)
        }) {
            continue;
        }
        let file_type = entry.file_type()?;
        if file_type.is_symlink() {
            continue;
        }
        let relative = relative_base.join(&file_name);
        let absolute = entry.path();
        let modified = entry.metadata().ok().and_then(|meta| meta.modified().ok());
        let kind = if file_type.is_dir() {
            EntryKind::Folder
        } else if is_markdown_file(&file_name) {
            EntryKind::Markdown
        } else {
            EntryKind::Attachment
        };
        entries.push(VaultEntry {
            relative: relative.clone(),
            kind,
            modified,
        });
        if file_type.is_dir() {
            collect_entries(&absolute, &relative, entries)?;
        }
    }
    Ok(())
}

fn read_directory(directory: &Path) -> Result<Vec<io::Result<fs::DirEntry>>, AccessError> {
    let reader = fs::read_dir(directory)?;
    Ok(reader.collect())
}

fn is_markdown_file(file_name: &std::ffi::OsStr) -> bool {
    Path::new(file_name)
        .extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| extension.eq_ignore_ascii_case("md"))
}
