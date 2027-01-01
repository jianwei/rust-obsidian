use std::fs;
use std::path::{Path, PathBuf};

use knowledge::{LibraryIndex, LinkResolution, analyze, search_vault};
use markdown::parse;
use tempfile::tempdir;
use vault::VaultRoot;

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

fn all_notes(vault: &VaultRoot) -> Vec<PathBuf> {
    let listing = vault::scan_vault(vault).unwrap();
    listing
        .notes()
        .map(|entry| entry.relative.clone())
        .collect()
}

#[test]
fn analyzes_frontmatter_tags_inline_tags_and_wikilinks() {
    let source = "---\ntags:\n  - 项目\n  - \"日志\"\n---\n\n正文 #灵感 #项目 和 [[另一篇]]、[[目标|别名]]、[[带标题#小节]]。\n\n`#代码内不算`\n\n```\n#围栏内不算\n[[也不算]]\n```\n";
    let document = parse(source);
    let analysis = analyze(source, &document);

    assert_eq!(analysis.tags, vec!["项目", "日志", "灵感"]);
    assert_eq!(analysis.links, vec!["另一篇", "目标", "带标题"]);
    assert_eq!(analysis.headings, Vec::new());
}

#[test]
fn inline_tags_require_boundary_and_skip_urls_and_inline_code() {
    let source = "颜色 #fff 与 #123 不算，网址 https://example.com/#section 不算，`#跳过`，有效 #工作/子项。\n";
    let analysis = analyze(source, &parse(source));
    assert!(analysis.tags.contains(&"fff".to_owned()));
    assert!(!analysis.tags.contains(&"123".to_owned()));
    assert!(!analysis.tags.contains(&"section".to_owned()));
    assert!(!analysis.tags.contains(&"跳过".to_owned()));
    assert!(analysis.tags.contains(&"工作/子项".to_owned()));
}

#[test]
fn collects_outline_headings_in_order() {
    let source = "# 一级\n\n正文\n\n## 二级\n\n### 三级\n";
    let analysis = analyze(source, &parse(source));
    let outline: Vec<(u8, &str, usize)> = analysis
        .headings
        .iter()
        .map(|heading| (heading.level, heading.text.as_str(), heading.line))
        .collect();
    assert_eq!(
        outline,
        vec![(1, "一级", 1), (2, "二级", 5), (3, "三级", 7)]
    );
}

#[test]
fn library_indexes_tags_backlinks_and_link_resolution() {
    let (dir, vault) = vault_with(&[
        ("甲.md", "# 甲\n\n链接到 [[乙]] 和 [[乙|别名]]\n"),
        ("乙.md", "# 乙\n\n#主题\n"),
        ("子目录/丙.md", "# 丙\n\n#主题 指回 [[甲]]\n"),
    ]);
    let _ = dir;
    let notes = all_notes(&vault);
    let index = LibraryIndex::from_vault(&vault, &vault::scan_vault(&vault).unwrap());

    assert_eq!(index.notes().count(), 3);
    let tags = index.tags();
    assert_eq!(tags[0].0, "主题");
    assert_eq!(tags[0].1, 2);
    let tagged: Vec<PathBuf> = index
        .notes_with_tag("主题")
        .into_iter()
        .map(|note| note.relative.clone())
        .collect();
    assert_eq!(
        tagged,
        vec![PathBuf::from("乙.md"), PathBuf::from("子目录/丙.md")]
    );

    let backlinks: Vec<PathBuf> = index
        .backlinks(std::path::Path::new("乙.md"))
        .into_iter()
        .map(|note| note.relative.clone())
        .collect();
    assert_eq!(backlinks, vec![PathBuf::from("甲.md")]);

    assert!(matches!(
        index.resolve_link("乙"),
        LinkResolution::Unique(path) if path == Path::new("乙.md")
    ));
    assert!(matches!(
        index.resolve_link("子目录/丙.md"),
        LinkResolution::Unique(path) if path == Path::new("子目录/丙.md")
    ));
    assert_eq!(index.resolve_link("不存在"), LinkResolution::Missing);
    let _ = notes;
}

#[test]
fn ambiguous_titles_are_not_resolved_as_unique() {
    let (_dir, vault) = vault_with(&[
        ("甲/同名.md", "一"),
        ("乙/同名.md", "二"),
        ("引用.md", "[[同名]]"),
    ]);
    let index = LibraryIndex::from_vault(&vault, &vault::scan_vault(&vault).unwrap());
    assert!(matches!(
        index.resolve_link("同名"),
        LinkResolution::Ambiguous(_)
    ));
    assert!(
        index
            .backlinks(std::path::Path::new("甲/同名.md"))
            .is_empty()
    );
}

#[test]
fn search_matches_title_and_content_discarding_excluded_directory() {
    let (dir, vault) = vault_with(&[
        ("索引.md", "# 索引\n\n这里有 关键 词。\n"),
        ("标题含关键词.md", "正文。\n"),
        ("其他.md", "无关内容。\n"),
        (".obsidian/秘密.md", "关键 词 不应出现"),
    ]);
    let notes = all_notes(&vault);
    let hits = search_vault(&vault, &notes, "关键 词");

    let titles: Vec<&str> = hits.iter().map(|hit| hit.title.as_str()).collect();
    assert!(titles.contains(&"索引"));
    assert!(!titles.contains(&"其他"));
    assert!(!titles.contains(&"秘密"));
    assert!(hits[0].title_matched || hits[0].title == "索引");
    let content_hit = hits.iter().find(|hit| hit.title == "索引").unwrap();
    assert!(content_hit.snippet.contains("关键"));
    let _ = dir;
}

#[test]
fn search_returns_empty_for_blank_query_and_handles_case_insensitivity() {
    let (_dir, vault) = vault_with(&[("Note.md", "Hello 世界\n")]);
    let notes = all_notes(&vault);
    assert!(search_vault(&vault, &notes, "   ").is_empty());
    let hits = search_vault(&vault, &notes, "hello");
    assert_eq!(hits.len(), 1);
    assert!(!hits[0].title_matched);
    assert!(hits[0].snippet.to_lowercase().contains("hello"));
}
