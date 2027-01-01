use std::fs;
use std::path::Path;

use tempfile::tempdir;
use vault::{
    AccessError, FileBaseline, ReadError, SaveError, VaultRoot, read_single_file, save_single_file,
};

fn vault_file(content: &str) -> (tempfile::TempDir, VaultRoot) {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("笔记.md"), content).unwrap();
    let vault = VaultRoot::open(dir.path()).unwrap();
    (dir, vault)
}

#[test]
fn read_returns_text_and_baseline() {
    let (_dir, vault) = vault_file("# 标题\n");
    let (text, baseline) = vault.read_text(Path::new("笔记.md")).unwrap();
    assert_eq!(text, "# 标题\n");
    assert_eq!(baseline, FileBaseline::of("# 标题\n".as_bytes()));
}

#[test]
fn read_rejects_invalid_utf8() {
    let dir = tempdir().unwrap();
    fs::write(dir.path().join("二进制.md"), [0xff, 0xfe, 0x00]).unwrap();
    let vault = VaultRoot::open(dir.path()).unwrap();
    assert!(matches!(
        vault.read_text(Path::new("二进制.md")),
        Err(ReadError::NotUtf8(_))
    ));
}

#[test]
fn save_replaces_content_without_leaving_temporary_files() {
    let (dir, vault) = vault_file("旧内容\n");
    let (_, baseline) = vault.read_text(Path::new("笔记.md")).unwrap();
    let updated = vault
        .save_text(Path::new("笔记.md"), "新内容\n", &baseline)
        .unwrap();

    assert_eq!(
        fs::read_to_string(dir.path().join("笔记.md")).unwrap(),
        "新内容\n"
    );
    assert_eq!(updated, FileBaseline::of("新内容\n".as_bytes()));
    let entries: Vec<_> = fs::read_dir(dir.path())
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    assert_eq!(entries, vec![std::ffi::OsString::from("笔记.md")]);
}

#[test]
fn save_detects_external_modification_and_keeps_file() {
    let (dir, vault) = vault_file("原始\n");
    let (_, baseline) = vault.read_text(Path::new("笔记.md")).unwrap();
    fs::write(dir.path().join("笔记.md"), "外部修改\n").unwrap();

    let result = vault.save_text(Path::new("笔记.md"), "本地修改\n", &baseline);
    assert!(matches!(result, Err(SaveError::Conflict)));
    assert_eq!(
        fs::read_to_string(dir.path().join("笔记.md")).unwrap(),
        "外部修改\n"
    );
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
}

#[test]
fn successive_saves_use_previous_baseline() {
    let (_dir, vault) = vault_file("一\n");
    let (_, baseline) = vault.read_text(Path::new("笔记.md")).unwrap();
    let baseline = vault
        .save_text(Path::new("笔记.md"), "二\n", &baseline)
        .unwrap();
    let _ = vault
        .save_text(Path::new("笔记.md"), "三\n", &baseline)
        .unwrap();
    let (text, _) = vault.read_text(Path::new("笔记.md")).unwrap();
    assert_eq!(text, "三\n");
}

#[test]
fn save_rejects_excluded_and_outside_paths() {
    let dir = tempdir().unwrap();
    fs::create_dir_all(dir.path().join(".obsidian")).unwrap();
    fs::write(dir.path().join(".obsidian/app.json"), "{}").unwrap();
    fs::write(dir.path().join("笔记.md"), "内容").unwrap();
    let vault = VaultRoot::open(dir.path()).unwrap();
    let baseline = FileBaseline::of(b"{}");

    assert!(matches!(
        vault.save_text(Path::new(".obsidian/app.json"), "x", &baseline),
        Err(SaveError::Access(AccessError::Excluded))
    ));
    assert_eq!(
        fs::read_to_string(dir.path().join(".obsidian/app.json")).unwrap(),
        "{}"
    );
}

#[test]
fn single_file_save_detects_conflict() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("单文件.md");
    fs::write(&path, "甲").unwrap();
    let (_, baseline) = read_single_file(&path).unwrap();
    fs::write(&path, "乙").unwrap();
    assert!(matches!(
        save_single_file(&path, "丙", &baseline),
        Err(SaveError::Conflict)
    ));
    assert_eq!(fs::read_to_string(&path).unwrap(), "乙");
}

#[test]
fn single_file_round_trip_returns_updated_baseline() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("单文件.md");
    fs::write(&path, "初始").unwrap();
    let (text, baseline) = read_single_file(&path).unwrap();
    assert_eq!(text, "初始");

    let updated = save_single_file(&path, "修改后", &baseline).unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), "修改后");
    let (reloaded, reloaded_baseline) = read_single_file(&path).unwrap();
    assert_eq!(reloaded, "修改后");
    assert_eq!(reloaded_baseline, updated);
}

#[test]
fn single_file_read_rejects_invalid_utf8() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("二进制.md");
    fs::write(&path, [0xff, 0x00]).unwrap();
    assert!(matches!(read_single_file(&path), Err(ReadError::NotUtf8(_))));
}

#[test]
fn baseline_compares_length_and_content() {
    let a = FileBaseline::of(b"same");
    let b = FileBaseline::of(b"same");
    let different_same_length = FileBaseline::of(b"diff");
    let different_length = FileBaseline::of(b"longer");
    assert_eq!(a, b);
    assert_ne!(a, different_same_length);
    assert_ne!(a, different_length);
    assert_eq!(a.len, 4);
}

#[test]
fn read_missing_note_reports_io_error() {
    let (_dir, vault) = vault_file("内容");
    assert!(matches!(
        vault.read_text(Path::new("不存在.md")),
        Err(ReadError::Access(_))
    ));
}

#[test]
fn error_messages_describe_conflicts_and_encoding_failures() {
    assert_eq!(SaveError::Conflict.to_string(), "文件已被外部修改");
    let not_utf8 = ReadError::NotUtf8(Path::new("文件.md").to_path_buf());
    assert!(not_utf8.to_string().contains("不是有效的 UTF-8 文本"));
}
