use std::fs;
use std::path::Path;

use rust_obsidian::workspace::{file_title, resolve_chosen_path};
use vault::VaultRoot;

#[test]
fn file_title_strips_only_the_last_extension() {
    assert_eq!(file_title(Path::new("笔记.md")), "笔记");
    assert_eq!(file_title(Path::new("目录/次级/计划.v2.md")), "计划.v2");
}

#[test]
fn file_title_handles_paths_without_extension_and_directories() {
    assert_eq!(file_title(Path::new("子目录")), "子目录");
    assert_eq!(file_title(Path::new("子目录/无扩展名")), "无扩展名");
}

fn vault_with_dirs() -> (tempfile::TempDir, VaultRoot) {
    let dir = tempfile::tempdir().unwrap();
    fs::create_dir_all(dir.path().join("子目录")).unwrap();
    fs::write(dir.path().join("文件.md"), "内容").unwrap();
    fs::create_dir_all(dir.path().join(".obsidian")).unwrap();
    let vault = VaultRoot::open(dir.path()).unwrap();
    (dir, vault)
}

#[test]
fn chosen_path_in_vault_root_resolves_parent_and_name() {
    let (dir, vault) = vault_with_dirs();
    let chosen = dir.path().join("新笔记.md");
    let (parent, name) = resolve_chosen_path(&vault, &chosen).unwrap();
    assert_eq!(parent, vault.canonical_root());
    assert_eq!(name, "新笔记.md");
}

#[test]
fn chosen_path_in_existing_subdirectory_resolves_canonical_parent() {
    let (dir, vault) = vault_with_dirs();
    let chosen = dir.path().join("子目录").join("改名.md");
    let (parent, name) = resolve_chosen_path(&vault, &chosen).unwrap();
    assert_eq!(
        parent,
        fs::canonicalize(dir.path().join("子目录")).unwrap()
    );
    assert_eq!(name, "改名.md");
}

#[test]
fn chosen_path_outside_vault_or_missing_directory_is_rejected() {
    let (dir, vault) = vault_with_dirs();
    let outside = tempfile::tempdir().unwrap();
    let outside_error = resolve_chosen_path(&vault, &outside.path().join("笔记.md")).unwrap_err();
    assert!(outside_error.contains("只能在当前知识库内操作"));

    let missing_parent = dir.path().join("不存在目录").join("笔记.md");
    let missing_error = resolve_chosen_path(&vault, &missing_parent).unwrap_err();
    assert!(missing_error.contains("只能在当前知识库内操作"));

    let excluded = dir.path().join(".obsidian").join("笔记.md");
    let excluded_error = resolve_chosen_path(&vault, &excluded).unwrap_err();
    assert!(excluded_error.contains("只能在当前知识库内操作"));
}

#[test]
fn chosen_path_whose_parent_is_a_file_is_rejected() {
    let (dir, vault) = vault_with_dirs();
    let chosen = dir.path().join("文件.md").join("内层.md");
    let error = resolve_chosen_path(&vault, &chosen).unwrap_err();
    assert_eq!(error, "目标位置不是目录");
}
