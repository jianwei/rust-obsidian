use std::fs;
use std::path::Path;

#[cfg(unix)]
use std::os::unix::fs::symlink;
use tempfile::TempDir;
use vault::{AccessError, VaultRoot, is_excluded_path, resolve_single_file};

fn vault_with_note() -> TempDir {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("note.md"), "# 标题").unwrap();
    fs::create_dir_all(dir.path().join(".obsidian")).unwrap();
    fs::write(dir.path().join(".obsidian/app.json"), "{}").unwrap();
    fs::create_dir_all(dir.path().join("子目录")).unwrap();
    fs::write(dir.path().join("子目录/内页.md"), "正文").unwrap();
    dir
}

#[test]
fn excluded_path_matches_only_exact_component() {
    assert!(is_excluded_path(Path::new("/vault/.obsidian/app.json")));
    assert!(is_excluded_path(Path::new("子目录/.OBSIDIAN/x.md")));
    assert!(!is_excluded_path(Path::new("/vault/notes.obsidian.md")));
    assert!(!is_excluded_path(Path::new("/vault/.obsidian-notes/a.md")));
    assert!(!is_excluded_path(Path::new("/vault/.obsidianx/a.md")));
}

#[test]
fn resolve_accepts_notes_inside_vault() {
    let dir = vault_with_note();
    let vault = VaultRoot::open(dir.path()).unwrap();

    let note = vault.resolve(Path::new("note.md")).unwrap();
    assert_eq!(note, vault.canonical_root().join("note.md"));

    let nested = vault.resolve(Path::new("子目录/内页.md")).unwrap();
    assert!(nested.starts_with(vault.canonical_root()));
}

#[test]
fn resolve_rejects_excluded_requests() {
    let dir = vault_with_note();
    let vault = VaultRoot::open(dir.path()).unwrap();

    for request in [".obsidian", ".obsidian/app.json", "子目录/.obsidian/x.md"] {
        assert!(matches!(
            vault.resolve(Path::new(request)),
            Err(AccessError::Excluded)
        ));
    }
}

#[test]
fn resolve_allows_relative_parent_within_vault_and_rejects_escape() {
    let dir = vault_with_note();
    let outside = tempfile::tempdir().unwrap();
    fs::write(outside.path().join("outside.md"), "外部").unwrap();
    let vault = VaultRoot::open(dir.path()).unwrap();

    let inside = vault.resolve(Path::new("子目录/../note.md")).unwrap();
    assert_eq!(inside, vault.canonical_root().join("note.md"));

    let escape_to_sibling = dir
        .path()
        .parent()
        .unwrap()
        .join(outside.path().file_name().unwrap())
        .join("outside.md");
    assert!(matches!(
        vault.resolve(&escape_to_sibling),
        Err(AccessError::OutsideRoot)
    ));
    assert!(matches!(
        vault.resolve(Path::new("/etc/hosts")),
        Err(AccessError::OutsideRoot)
    ));
}

#[cfg(unix)]
#[test]
fn resolve_rejects_symlink_into_excluded_dir() {
    let dir = vault_with_note();
    let vault = VaultRoot::open(dir.path()).unwrap();
    symlink(dir.path().join(".obsidian"), dir.path().join("看起来普通")).unwrap();

    assert!(matches!(
        vault.resolve(Path::new("看起来普通/app.json")),
        Err(AccessError::Excluded)
    ));
}

#[cfg(unix)]
#[test]
fn resolve_rejects_symlink_escaping_vault() {
    let dir = vault_with_note();
    let outside = tempfile::tempdir().unwrap();
    fs::write(outside.path().join("secret.md"), "外部文件").unwrap();
    let vault = VaultRoot::open(dir.path()).unwrap();
    symlink(outside.path(), dir.path().join("外部目录")).unwrap();

    assert!(matches!(
        vault.resolve(Path::new("外部目录/secret.md")),
        Err(AccessError::OutsideRoot)
    ));
}

#[test]
fn vault_root_cannot_be_excluded_dir_or_inside_it() {
    let dir = vault_with_note();

    assert!(matches!(
        VaultRoot::open(&dir.path().join(".obsidian")),
        Err(AccessError::Excluded)
    ));
    fs::create_dir_all(dir.path().join(".obsidian/sub")).unwrap();
    assert!(matches!(
        VaultRoot::open(&dir.path().join(".obsidian/sub")),
        Err(AccessError::Excluded)
    ));
}

#[test]
fn vault_root_rejects_file_path() {
    let dir = vault_with_note();
    assert!(matches!(
        VaultRoot::open(&dir.path().join("note.md")),
        Err(AccessError::NotADirectory(_))
    ));
}

#[cfg(unix)]
#[test]
fn single_file_rejects_excluded_locations() {
    let dir = vault_with_note();
    let direct = dir.path().join(".obsidian/app.json");

    assert!(matches!(
        resolve_single_file(&direct),
        Err(AccessError::Excluded)
    ));

    symlink(&direct, dir.path().join("间接.md")).unwrap();
    assert!(matches!(
        resolve_single_file(&dir.path().join("间接.md")),
        Err(AccessError::Excluded)
    ));
}

#[test]
fn single_file_accepts_normal_note() {
    let dir = vault_with_note();
    let resolved = resolve_single_file(&dir.path().join("note.md")).unwrap();
    assert!(resolved.ends_with("note.md"));
}

#[test]
fn resolve_missing_file_reports_io_error() {
    let dir = vault_with_note();
    let vault = VaultRoot::open(dir.path()).unwrap();
    assert!(matches!(
        vault.resolve(Path::new("不存在.md")),
        Err(AccessError::Io(_))
    ));
}

#[test]
fn vault_root_open_rejects_missing_directory() {
    let dir = vault_with_note();
    assert!(matches!(
        VaultRoot::open(&dir.path().join("不存在")),
        Err(AccessError::Io(_))
    ));
}

#[test]
fn access_errors_explain_themselves() {
    assert_eq!(AccessError::Excluded.to_string(), "该位置不在应用访问范围内");
    assert_eq!(AccessError::OutsideRoot.to_string(), "该位置不在当前知识库内");
    assert_eq!(
        AccessError::NotADirectory(Path::new("/x").to_path_buf()).to_string(),
        "/x 不是目录"
    );
}
