use std::fs;
use std::path::{Path, PathBuf};

use knowledge::{LibraryIndex, LinkResolution};
use tempfile::tempdir;
use vault::{VaultRoot, scan_vault};

fn vault_with(notes: &[(&str, &str)]) -> (tempfile::TempDir, VaultRoot) {
    let dir = tempdir().unwrap();
    for (relative, content) in notes {
        let path = dir.path().join(relative);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(path, content).unwrap();
    }
    let vault = VaultRoot::open(dir.path()).unwrap();
    (dir, vault)
}

fn index_of(vault: &VaultRoot) -> LibraryIndex {
    LibraryIndex::from_vault(vault, &scan_vault(vault).unwrap())
}

#[test]
fn build_skips_notes_whose_content_cannot_be_loaded() {
    let notes = vec![PathBuf::from("可读.md"), PathBuf::from("丢失.md")];
    let index = LibraryIndex::build(&notes, |relative| {
        (relative == Path::new("可读.md")).then(|| "# 可读\n\n#标签\n".to_owned())
    });
    assert_eq!(index.notes().count(), 1);
    assert!(index.note(Path::new("可读.md")).is_some());
    assert!(index.note(Path::new("丢失.md")).is_none());
}

#[test]
fn note_meta_records_title_tags_links_and_headings() {
    let source = "# 一级标题\n\n#标签 和 [[目标]]\n\n## 小节\n";
    let notes = vec![PathBuf::from("目录/我的笔记.md")];
    let index = LibraryIndex::build(&notes, |_| Some(source.to_owned()));
    let meta = index.note(Path::new("目录/我的笔记.md")).unwrap();
    assert_eq!(meta.title, "我的笔记");
    assert_eq!(meta.tags, vec!["标签"]);
    assert_eq!(meta.links, vec!["目标"]);
    let headings: Vec<(&str, usize)> = meta
        .headings
        .iter()
        .map(|heading| (heading.text.as_str(), heading.line))
        .collect();
    assert_eq!(headings, vec![("一级标题", 1), ("小节", 5)]);
}

#[test]
fn notes_are_iterated_in_path_order() {
    let index = LibraryIndex::build(
        &[
            PathBuf::from("b.md"),
            PathBuf::from("dir/c.md"),
            PathBuf::from("a.md"),
        ],
        |_| Some(String::new()),
    );
    let order: Vec<PathBuf> = index.notes().map(|note| note.relative.clone()).collect();
    assert_eq!(
        order,
        vec![
            PathBuf::from("a.md"),
            PathBuf::from("b.md"),
            PathBuf::from("dir/c.md")
        ]
    );
}

#[test]
fn tags_are_sorted_by_count_then_name_and_merged_case_insensitively() {
    let notes = vec![
        PathBuf::from("一.md"),
        PathBuf::from("二.md"),
        PathBuf::from("三.md"),
    ];
    let index = LibraryIndex::build(&notes, |relative| {
        Some(match relative.to_string_lossy().as_ref() {
            "一.md" => "#Alpha #beta\n".to_owned(),
            "二.md" => "#alpha #Beta #shared\n".to_owned(),
            _ => "#shared\n".to_owned(),
        })
    });
    let tags = index.tags();
    assert_eq!(
        tags,
        vec![
            ("Alpha".to_owned(), 2),
            ("beta".to_owned(), 2),
            ("shared".to_owned(), 2),
        ]
    );
}

#[test]
fn notes_with_tag_matches_case_insensitively() {
    let (_dir, vault) = vault_with(&[("a.md", "#Work\n"), ("b.md", "#work\n"), ("c.md", "无")]);
    let index = index_of(&vault);
    let matched: Vec<PathBuf> = index
        .notes_with_tag("WORK")
        .into_iter()
        .map(|note| note.relative.clone())
        .collect();
    assert_eq!(matched, vec![PathBuf::from("a.md"), PathBuf::from("b.md")]);
}

#[test]
fn resolve_link_handles_titles_paths_case_and_md_suffix() {
    let (_dir, vault) = vault_with(&[
        ("Note.md", ""),
        ("sub/other.md", ""),
        ("sub/deep/third.md", ""),
    ]);
    let index = index_of(&vault);
    assert!(matches!(
        index.resolve_link("Note"),
        LinkResolution::Unique(path) if path == Path::new("Note.md")
    ));
    assert!(matches!(
        index.resolve_link(" note.md "),
        LinkResolution::Unique(path) if path == Path::new("Note.md")
    ));
    assert!(matches!(
        index.resolve_link("sub/other"),
        LinkResolution::Unique(path) if path == Path::new("sub/other.md")
    ));
    assert!(matches!(
        index.resolve_link("deep/third"),
        LinkResolution::Unique(path) if path == Path::new("sub/deep/third.md")
    ));
    assert_eq!(index.resolve_link(""), LinkResolution::Missing);
    assert_eq!(index.resolve_link("   "), LinkResolution::Missing);
    assert_eq!(index.resolve_link("不存在"), LinkResolution::Missing);
}

#[test]
fn ambiguous_titles_are_not_resolved_as_unique() {
    let (_dir, vault) = vault_with(&[
        ("甲/同名.md", "一"),
        ("乙/同名.md", "二"),
        ("引用.md", "[[同名]]"),
    ]);
    let index = index_of(&vault);
    assert!(matches!(
        index.resolve_link("同名"),
        LinkResolution::Ambiguous(paths) if paths.len() == 2
    ));
    assert!(
        index
            .backlinks(std::path::Path::new("甲/同名.md"))
            .is_empty()
    );
}

#[test]
fn backlinks_list_unique_sources_and_ignore_self_references() {
    let (_dir, vault) = vault_with(&[
        ("a.md", "[[b]] [[b|别名]]"),
        ("b.md", "[[b]]"),
        ("c.md", "[[不存在]]"),
        ("sub/d.md", "[[b#小节]]"),
    ]);
    let index = index_of(&vault);
    let backlinks: Vec<PathBuf> = index
        .backlinks(Path::new("b.md"))
        .into_iter()
        .map(|note| note.relative.clone())
        .collect();
    assert_eq!(
        backlinks,
        vec![PathBuf::from("a.md"), PathBuf::from("sub/d.md")]
    );
}

#[test]
fn from_vault_indexes_only_existing_notes() {
    let (_dir, vault) = vault_with(&[("甲.md", "# 甲\n\n#主题\n"), ("乙.md", "[[甲]]\n")]);
    let index = index_of(&vault);
    assert_eq!(index.notes().count(), 2);
    assert_eq!(index.tags(), vec![("主题".to_owned(), 1)]);
}
