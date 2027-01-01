use std::fs;
use std::path::{Path, PathBuf};

use vault::{EntryKind, VaultEntry, VaultListing, VaultRoot, scan_vault};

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

#[test]
fn empty_vault_produces_empty_listing() {
    let dir = tempfile::tempdir().unwrap();
    let vault = VaultRoot::open(dir.path()).unwrap();
    let listing = scan_vault(&vault).unwrap();
    assert!(listing.entries().is_empty());
    assert_eq!(listing.notes().count(), 0);
    assert_eq!(listing.folders().count(), 0);
}

#[test]
fn scan_sorts_entries_by_relative_path() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("b.md"), "").unwrap();
    fs::write(dir.path().join("a.md"), "").unwrap();
    fs::create_dir_all(dir.path().join("dir")).unwrap();
    fs::write(dir.path().join("dir/c.md"), "").unwrap();
    let vault = VaultRoot::open(dir.path()).unwrap();
    let listing = scan_vault(&vault).unwrap();
    let relative: Vec<PathBuf> = listing
        .entries()
        .iter()
        .map(|entry| entry.relative.clone())
        .collect();
    assert_eq!(
        relative,
        vec![
            PathBuf::from("a.md"),
            PathBuf::from("b.md"),
            PathBuf::from("dir"),
            PathBuf::from("dir/c.md"),
        ]
    );
}

#[test]
fn markdown_detection_is_case_insensitive_and_nested_folders_are_listed() {
    let dir = tempfile::tempdir().unwrap();
    fs::create_dir_all(dir.path().join("外层/内层")).unwrap();
    fs::write(dir.path().join("大写.MD"), "").unwrap();
    fs::write(dir.path().join("外层/内层/内页.md"), "").unwrap();
    fs::write(dir.path().join("外层/附件.txt"), "").unwrap();
    let vault = VaultRoot::open(dir.path()).unwrap();
    let listing = scan_vault(&vault).unwrap();

    let notes: Vec<PathBuf> = listing.notes().map(|entry| entry.relative.clone()).collect();
    assert_eq!(
        notes,
        vec![PathBuf::from("外层/内层/内页.md"), PathBuf::from("大写.MD")]
    );
    let folders: Vec<PathBuf> = listing
        .folders()
        .map(|entry| entry.relative.clone())
        .collect();
    assert!(folders.contains(&PathBuf::from("外层")));
    assert!(folders.contains(&PathBuf::from("外层/内层")));
}

#[test]
fn scanned_entries_carry_modification_time() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("a.md"), "内容").unwrap();
    let vault = VaultRoot::open(dir.path()).unwrap();
    let listing = scan_vault(&vault).unwrap();
    let note = listing
        .entries()
        .iter()
        .find(|entry| entry.relative == Path::new("a.md"))
        .unwrap();
    assert!(note.modified.is_some());
}

#[test]
fn default_listing_is_empty() {
    let listing = VaultListing::default();
    assert!(listing.entries().is_empty());
    assert_eq!(listing.notes().count(), 0);
    assert_eq!(listing.folders().count(), 0);
}
