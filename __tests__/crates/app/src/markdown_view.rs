use std::fs;
use std::path::{Path, PathBuf};

use markdown::{Block, InlineKind, ListItem, ListKind, SourcePos, WikiLink, parse};
use rust_obsidian::markdown_view::{
    NoteLocation, contains_wikilink, is_image_target, list_marker, raw_wikilink,
    resolve_embed_asset, standalone_embed,
};
use vault::VaultRoot;

fn wikilink_of(source: &str) -> (Block, WikiLink) {
    let document = parse(source);
    let block = document.blocks[0].clone();
    let link = match &block {
        Block::Paragraph { content, .. } => content
            .iter()
            .find_map(|inline| match &inline.kind {
                InlineKind::WikiLink(link) => Some(link.clone()),
                _ => None,
            })
            .expect("应包含 WikiLink"),
        other => panic!("应为段落，实际为 {other:?}"),
    };
    (block, link)
}

fn vault_with(files: &[(&str, &str)]) -> (tempfile::TempDir, VaultRoot) {
    let dir = tempfile::tempdir().unwrap();
    for (relative, content) in files {
        let path = dir.path().join(relative);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(path, content).unwrap();
    }
    let vault = VaultRoot::open(dir.path()).unwrap();
    (dir, vault)
}

#[test]
fn standalone_embed_requires_single_embed_inline() {
    let (block, _) = wikilink_of("![[笔记乙]]\n");
    assert!(standalone_embed(&block).is_some());

    let (with_text, _) = wikilink_of("前言 ![[笔记乙]]\n");
    assert!(standalone_embed(&with_text).is_none());

    let (plain_link, _) = wikilink_of("[[笔记乙]]\n");
    assert!(standalone_embed(&plain_link).is_none());
}

#[test]
fn standalone_embed_ignores_surrounding_whitespace_and_lists_other_blocks() {
    let document = parse("  ![[笔记乙]]  \n");
    assert!(standalone_embed(&document.blocks[0]).is_some());

    let heading = parse("# ![[笔记乙]]\n");
    assert!(standalone_embed(&heading.blocks[0]).is_none());
}

#[test]
fn raw_wikilink_keeps_alias_heading_and_embed_prefix() {
    let (_, embed) = wikilink_of("![[目标#小节|别名]]\n");
    assert_eq!(raw_wikilink(&embed), "![[目标#小节|别名]]");

    let (_, plain) = wikilink_of("![[目标#小节]]\n");
    assert_eq!(raw_wikilink(&plain), "![[目标#小节]]");

    let (_, simple) = wikilink_of("[[目标]]\n");
    assert_eq!(raw_wikilink(&simple), "[[目标]]");

    let (_, heading_only) = wikilink_of("[[#小节]]\n");
    assert_eq!(raw_wikilink(&heading_only), "[[#小节]]");
}

#[test]
fn image_target_detection_uses_extension() {
    assert!(is_image_target("附图.PNG"));
    assert!(is_image_target("附件/图 1.jpeg"));
    assert!(is_image_target(" Diagram.SVG "));
    assert!(!is_image_target("笔记"));
    assert!(!is_image_target("包含点.的笔记名"));
    assert!(!is_image_target(""));
}

#[test]
fn list_marker_formats_tasks_bullets_and_ordered_items() {
    let item = |task: Option<bool>| ListItem {
        blocks: Vec::new(),
        task,
        source: SourcePos {
            start_line: 1,
            start_column: 1,
            end_line: 1,
            end_column: 1,
        },
    };
    assert_eq!(list_marker(ListKind::Unordered, 0, &item(Some(true))), "☑");
    assert_eq!(list_marker(ListKind::Unordered, 0, &item(Some(false))), "☐");
    assert_eq!(list_marker(ListKind::Unordered, 2, &item(None)), "•");
    assert_eq!(
        list_marker(ListKind::Ordered { start: 3 }, 1, &item(None)),
        "4."
    );
}

#[test]
fn contains_wikilink_searches_nested_formatting() {
    let document = parse("**加粗里的 [[链接]]**\n");
    let Block::Paragraph { content, .. } = &document.blocks[0] else {
        panic!("应为段落");
    };
    assert!(contains_wikilink(content));

    let plain = parse("普通段落\n");
    let Block::Paragraph { content, .. } = &plain.blocks[0] else {
        panic!("应为段落");
    };
    assert!(!contains_wikilink(content));
}

#[test]
fn vault_location_resolves_assets_relative_to_note_directory() {
    let (dir, vault) = vault_with(&[("子目录/图.png", "png")]);
    let location = NoteLocation::Vault {
        vault,
        note_directory: PathBuf::from("子目录"),
    };
    let resolved = location.resolve_asset("图.png").unwrap();
    assert_eq!(
        resolved,
        fs::canonicalize(dir.path().join("子目录/图.png")).unwrap()
    );
}

#[test]
fn location_rejects_remote_urls_and_escapes() {
    let (dir, vault) = vault_with(&[("子目录/图.png", "png")]);
    let location = NoteLocation::Vault {
        vault,
        note_directory: PathBuf::from("子目录"),
    };
    assert_eq!(
        location.resolve_asset("https://example.com/a.png"),
        Err("远程图片暂不加载".to_owned())
    );
    assert_eq!(
        location.resolve_asset("data:text/plain,abc"),
        Err("远程图片暂不加载".to_owned())
    );
    let outside = tempfile::tempdir().unwrap();
    fs::write(outside.path().join("外部.png"), "x").unwrap();
    let escape = format!("../../../{}/外部.png", outside.path().file_name().unwrap().to_string_lossy());
    assert!(location.resolve_asset(&escape).is_err());
    assert!(dir.path().exists());
}

#[test]
fn single_file_location_resolves_assets_next_to_the_file() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("图.png"), "png").unwrap();
    let location = NoteLocation::SingleFile {
        directory: dir.path().to_path_buf(),
    };
    let resolved = location.resolve_asset("图.png").unwrap();
    assert_eq!(
        resolved,
        fs::canonicalize(dir.path().join("图.png")).unwrap()
    );
    assert!(location.resolve_asset("不存在.png").is_err());
}

#[test]
fn resolve_embed_asset_falls_back_to_vault_root() {
    let (dir, vault) = vault_with(&[("根图片.png", "png")]);
    let location = NoteLocation::Vault {
        vault,
        note_directory: PathBuf::from("子目录"),
    };
    let resolved = resolve_embed_asset(&location, "根图片.png").unwrap();
    assert_eq!(
        resolved,
        fs::canonicalize(dir.path().join("根图片.png")).unwrap()
    );
    assert!(resolve_embed_asset(&location, "不存在.png").is_err());
}

#[test]
fn resolve_embed_asset_prefers_note_directory_then_root() {
    let (dir, vault) = vault_with(&[("子目录/同名.png", "local"), ("同名.png", "root")]);
    let location = NoteLocation::Vault {
        vault,
        note_directory: PathBuf::from("子目录"),
    };
    let resolved = resolve_embed_asset(&location, "同名.png").unwrap();
    assert_eq!(
        resolved,
        fs::canonicalize(dir.path().join("子目录/同名.png")).unwrap()
    );
}

#[test]
fn resolve_embed_asset_supports_single_file_mode() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("图.png"), "png").unwrap();
    let location = NoteLocation::SingleFile {
        directory: dir.path().to_path_buf(),
    };
    let resolved = resolve_embed_asset(&location, "图.png").unwrap();
    assert_eq!(
        resolved,
        fs::canonicalize(dir.path().join("图.png")).unwrap()
    );
    assert!(Path::new(&resolved).is_file());
}
