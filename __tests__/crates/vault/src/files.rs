use std::fs;
use std::path::{Path, PathBuf};

use tempfile::tempdir;
use vault::{AccessError, FileError, VaultRoot};

fn vault_with_files() -> (tempfile::TempDir, VaultRoot) {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("甲.md"), "内容").unwrap();
    fs::create_dir_all(dir.path().join("子目录")).unwrap();
    fs::write(dir.path().join("子目录/乙.md"), "乙").unwrap();
    fs::create_dir_all(dir.path().join(".obsidian")).unwrap();
    fs::write(dir.path().join(".obsidian/app.json"), "{}").unwrap();
    let vault = VaultRoot::open(dir.path()).unwrap();
    (dir, vault)
}

#[test]
fn create_note_adds_extension_and_writes_empty_file() {
    let (dir, vault) = vault_with_files();
    let relative = vault.create_note(Path::new("子目录"), "新笔记").unwrap();
    assert_eq!(relative, PathBuf::from("子目录/新笔记.md"));
    assert_eq!(fs::read(dir.path().join("子目录/新笔记.md")).unwrap(), b"");
}

#[test]
fn create_note_trims_name_and_keeps_existing_markdown_extension() {
    let (_dir, vault) = vault_with_files();
    let trimmed = vault.create_note(Path::new(""), "  带空格  ").unwrap();
    assert_eq!(trimmed, PathBuf::from("带空格.md"));
    let uppercase = vault.create_note(Path::new(""), "MyNote.MD").unwrap();
    assert_eq!(uppercase, PathBuf::from("MyNote.MD"));
}

#[test]
fn create_note_rejects_duplicates_invalid_names_and_excluded_dirs() {
    let (_dir, vault) = vault_with_files();
    assert!(matches!(
        vault.create_note(Path::new(""), "甲"),
        Err(FileError::AlreadyExists(_))
    ));
    for name in ["", "   ", "../逃逸", "a/b", "a\\b"] {
        assert!(
            matches!(
                vault.create_note(Path::new(""), name),
                Err(FileError::InvalidName(_)) | Err(FileError::Access(_))
            ),
            "名称 {name:?} 应被拒绝"
        );
    }
    assert!(matches!(
        vault.create_note(Path::new(".obsidian"), "新建"),
        Err(FileError::Access(AccessError::Excluded))
    ));
}

#[test]
fn create_note_rejects_missing_directory_and_file_target() {
    let (_dir, vault) = vault_with_files();
    assert!(matches!(
        vault.create_note(Path::new("不存在"), "新笔记"),
        Err(FileError::Access(_))
    ));
    assert!(matches!(
        vault.create_note(Path::new("甲.md"), "新笔记"),
        Err(FileError::InvalidName(_))
    ));
}

#[test]
fn rename_moves_entry_and_keeps_content() {
    let (dir, vault) = vault_with_files();
    let renamed = vault
        .rename_entry(Path::new("甲.md"), Path::new("子目录/改名.md"))
        .unwrap();
    assert_eq!(renamed, PathBuf::from("子目录/改名.md"));
    assert!(!dir.path().join("甲.md").exists());
    assert_eq!(
        fs::read_to_string(dir.path().join("子目录/改名.md")).unwrap(),
        "内容"
    );
}

#[test]
fn rename_directory_works_and_rejects_moving_into_itself() {
    let (dir, vault) = vault_with_files();
    let renamed = vault
        .rename_entry(Path::new("子目录"), Path::new("新目录"))
        .unwrap();
    assert_eq!(renamed, PathBuf::from("新目录"));
    assert!(dir.path().join("新目录/乙.md").exists());

    assert!(matches!(
        vault.rename_entry(Path::new("新目录"), Path::new("新目录/内部")),
        Err(FileError::InvalidName(_))
    ));
}

#[test]
fn rename_rejects_existing_target_and_excluded_paths() {
    let (_dir, vault) = vault_with_files();
    assert!(matches!(
        vault.rename_entry(Path::new("甲.md"), Path::new("子目录/乙.md")),
        Err(FileError::AlreadyExists(_))
    ));
    assert!(matches!(
        vault.rename_entry(Path::new("甲.md"), Path::new(".obsidian/甲.md")),
        Err(FileError::Access(AccessError::Excluded))
    ));
    assert!(matches!(
        vault.rename_entry(Path::new(".obsidian/app.json"), Path::new("逃出.json")),
        Err(FileError::Access(AccessError::Excluded))
    ));
}

#[test]
fn rename_rejects_missing_source_root_and_outside_paths() {
    let (_dir, vault) = vault_with_files();
    assert!(matches!(
        vault.rename_entry(Path::new("不存在.md"), Path::new("新.md")),
        Err(FileError::NotFound(_))
    ));
    assert!(matches!(
        vault.rename_entry(Path::new(""), Path::new("新.md")),
        Err(FileError::InvalidName(_))
    ));
    assert!(matches!(
        vault.rename_entry(Path::new("/etc/hosts"), Path::new("新.md")),
        Err(FileError::Access(AccessError::OutsideRoot))
    ));
}

#[test]
fn delete_removes_files_and_directories_but_not_root() {
    let (dir, vault) = vault_with_files();
    vault.delete_entry(Path::new("甲.md")).unwrap();
    assert!(!dir.path().join("甲.md").exists());
    vault.delete_entry(Path::new("子目录")).unwrap();
    assert!(!dir.path().join("子目录").exists());
    assert!(matches!(
        vault.delete_entry(Path::new("")),
        Err(FileError::InvalidName(_))
    ));
    assert!(matches!(
        vault.delete_entry(Path::new("不存在.md")),
        Err(FileError::NotFound(_))
    ));
}

#[test]
fn delete_rejects_excluded_and_outside_paths() {
    let (_dir, vault) = vault_with_files();
    assert!(matches!(
        vault.delete_entry(Path::new(".obsidian/app.json")),
        Err(FileError::Access(AccessError::Excluded))
    ));
    let outside = tempdir().unwrap();
    let outside_file = outside.path().join("外部.md");
    fs::write(&outside_file, "外部内容").unwrap();
    assert!(vault.delete_entry(&outside_file).is_err());
    assert!(outside_file.exists(), "库外文件不应被删除");
}

#[cfg(unix)]
#[test]
fn rename_and_delete_reject_symlinks() {
    use std::os::unix::fs::symlink;
    let (dir, vault) = vault_with_files();
    symlink(dir.path().join("甲.md"), dir.path().join("链接.md")).unwrap();
    assert!(matches!(
        vault.rename_entry(Path::new("链接.md"), Path::new("改名.md")),
        Err(FileError::InvalidName(_))
    ));
    assert!(matches!(
        vault.delete_entry(Path::new("链接.md")),
        Err(FileError::InvalidName(_))
    ));
}

#[test]
fn import_file_copies_with_deduped_name() {
    let (dir, vault) = vault_with_files();
    let outside = tempdir().unwrap();
    let source = outside.path().join("素材.md");
    fs::write(&source, "外部内容").unwrap();

    let first = vault.import_file(Path::new(""), &source).unwrap();
    assert_eq!(first, PathBuf::from("素材.md"));
    let second = vault.import_file(Path::new(""), &source).unwrap();
    assert_eq!(second, PathBuf::from("素材 1.md"));
    let third = vault.import_file(Path::new(""), &source).unwrap();
    assert_eq!(third, PathBuf::from("素材 2.md"));
    assert_eq!(
        fs::read_to_string(dir.path().join("素材.md")).unwrap(),
        "外部内容"
    );
}

#[test]
fn import_file_into_subdirectory_preserves_extension_and_appends_index() {
    let (dir, vault) = vault_with_files();
    let outside = tempdir().unwrap();
    let source = outside.path().join("报告.pdf");
    fs::write(&source, [1u8, 2, 3]).unwrap();

    let first = vault.import_file(Path::new("子目录"), &source).unwrap();
    assert_eq!(first, PathBuf::from("子目录/报告.pdf"));
    let second = vault.import_file(Path::new("子目录"), &source).unwrap();
    assert_eq!(second, PathBuf::from("子目录/报告 1.pdf"));
    assert_eq!(fs::read(dir.path().join("子目录/报告.pdf")).unwrap(), [1, 2, 3]);
}

#[test]
fn import_file_rejects_excluded_directory_and_missing_source() {
    let (_dir, vault) = vault_with_files();
    let outside = tempdir().unwrap();
    let source = outside.path().join("素材.md");
    fs::write(&source, "内容").unwrap();

    assert!(matches!(
        vault.import_file(Path::new(".obsidian"), &source),
        Err(FileError::Access(AccessError::Excluded))
    ));
    assert!(matches!(
        vault.import_file(Path::new(""), &outside.path().join("不存在.md")),
        Err(FileError::Io(_))
    ));
}
