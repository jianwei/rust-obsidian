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

#[cfg(test)]
mod tests {
    use super::*;

    fn vault_with_obsidian() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("笔记.md"), "# 笔记").unwrap();
        fs::write(dir.path().join("图片.png"), [0u8; 4]).unwrap();
        fs::write(dir.path().join("notes.obsidian.md"), "# 相似名称笔记").unwrap();
        fs::create_dir_all(dir.path().join(".obsidian/plugins")).unwrap();
        fs::write(dir.path().join(".obsidian/app.json"), "{}").unwrap();
        fs::write(dir.path().join(".obsidian/plugins/x.js"), "同目录文件").unwrap();
        fs::create_dir_all(dir.path().join("子目录/.obsidian")).unwrap();
        fs::write(dir.path().join("子目录/内页.md"), "正文").unwrap();
        fs::write(dir.path().join("子目录/.obsidian/hidden.md"), "不应读取").unwrap();
        dir
    }

    #[test]
    fn scan_lists_notes_folders_and_attachments() {
        let dir = vault_with_obsidian();
        let vault = VaultRoot::open(dir.path()).unwrap();
        let listing = scan_vault(&vault).unwrap();

        let relative: Vec<PathBuf> = listing
            .entries()
            .iter()
            .map(|entry| entry.relative.clone())
            .collect();
        assert!(relative.contains(&PathBuf::from("笔记.md")));
        assert!(relative.contains(&PathBuf::from("图片.png")));
        assert!(relative.contains(&PathBuf::from("子目录")));
        assert!(relative.contains(&PathBuf::from("子目录/内页.md")));
        assert!(relative.contains(&PathBuf::from("notes.obsidian.md")));

        let image = listing
            .entries()
            .iter()
            .find(|entry| entry.relative == Path::new("图片.png"))
            .unwrap();
        assert_eq!(image.kind, EntryKind::Attachment);
        let notes: Vec<&VaultEntry> = listing.notes().collect();
        assert_eq!(notes.len(), 3);
        assert!(listing.folders().any(|entry| entry.relative == Path::new("子目录")));
    }

    #[test]
    fn scan_never_enters_excluded_directory() {
        let dir = vault_with_obsidian();
        let sentinel = dir.path().join(".obsidian");
        let mut permissions = fs::metadata(&sentinel).unwrap().permissions();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            permissions.set_mode(0o000);
            fs::set_permissions(&sentinel, permissions).unwrap();
        }

        let vault = VaultRoot::open(dir.path()).unwrap();
        let listing = scan_vault(&vault).unwrap();

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mut restore = fs::metadata(&sentinel).unwrap().permissions();
            restore.set_mode(0o755);
            fs::set_permissions(&sentinel, restore).unwrap();
        }
        assert!(listing
            .entries()
            .iter()
            .all(|entry| !entry.relative.starts_with(".obsidian") && !entry
                .relative
                .components()
                .any(|component| component.as_os_str() == ".obsidian")));
    }

    #[cfg(unix)]
    #[test]
    fn scan_skips_symlinks() {
        use std::os::unix::fs::symlink;
        let dir = vault_with_obsidian();
        let outside = tempfile::tempdir().unwrap();
        fs::write(outside.path().join("外部.md"), "外部").unwrap();
        symlink(outside.path(), dir.path().join("外部目录")).unwrap();
        symlink(dir.path().join("笔记.md"), dir.path().join("链接.md")).unwrap();

        let vault = VaultRoot::open(dir.path()).unwrap();
        let listing = scan_vault(&vault).unwrap();

        assert!(listing
            .entries()
            .iter()
            .all(|entry| entry.relative != Path::new("外部目录")
                && entry.relative != Path::new("链接.md")));
    }
}
