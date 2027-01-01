use knowledge::{NoteAnalysis, analyze, collect_headings};
use markdown::{Block, parse};

#[test]
fn analyze_returns_empty_analysis_for_empty_document() {
    let source = "";
    let analysis = analyze(source, &parse(source));
    assert_eq!(analysis, NoteAnalysis::default());
}

#[test]
fn frontmatter_tags_support_inline_lists_and_quotes() {
    let source = "---\ntags: [项目, \"日志\", '#计划']\n---\n\n正文\n";
    let analysis = analyze(source, &parse(source));
    assert_eq!(analysis.tags, vec!["项目", "日志", "计划"]);
}

#[test]
fn frontmatter_tags_support_block_lists_and_stop_after_section() {
    let source = "---\ntags:\n  - 甲\n  - 乙\ntitle: 标题\n---\n\n#标签\n";
    let analysis = analyze(source, &parse(source));
    assert_eq!(analysis.tags, vec!["甲", "乙", "标签"]);
}

#[test]
fn tags_are_deduplicated_case_insensitively_and_keep_first_spelling() {
    let source = "#Note #note #NOTE\n";
    let analysis = analyze(source, &parse(source));
    assert_eq!(analysis.tags, vec!["Note"]);
}

#[test]
fn wikilinks_are_extracted_from_aliases_headings_and_embeds() {
    let source = "[[甲]] [[乙|别名]] [[丙#小节]] ![[丁]]\n";
    let analysis = analyze(source, &parse(source));
    assert_eq!(analysis.links, vec!["甲", "乙", "丙", "丁"]);
}

#[test]
fn wikilink_like_text_after_backslash_and_inside_code_is_ignored() {
    let source = "\\[[转义]] `[[行内代码]]`\n\n```\n[[围栏内]]\n```\n";
    let analysis = analyze(source, &parse(source));
    assert!(analysis.links.is_empty());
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
fn tags_after_supported_boundaries_are_recognized() {
    let source = "(#括号内) 和 #后面，以及 #末尾\n";
    let analysis = analyze(source, &parse(source));
    for expected in ["括号内", "后面", "末尾"] {
        assert!(
            analysis.tags.contains(&expected.to_owned()),
            "缺少标签 {expected}"
        );
    }
}

#[test]
fn collects_outline_headings_in_order() {
    let source = "# 一级\n\n正文\n\n## 二级\n\n### 三级\n";
    let document = parse(source);
    let headings = collect_headings(&document);
    let outline: Vec<(u8, &str, usize)> = headings
        .iter()
        .map(|heading| (heading.level, heading.text.as_str(), heading.line))
        .collect();
    assert_eq!(
        outline,
        vec![(1, "一级", 1), (2, "二级", 5), (3, "三级", 7)]
    );
    assert_eq!(analyze(source, &document).headings, headings);
}

#[test]
fn outline_uses_plain_text_of_formatted_headings() {
    let document = parse("# 含 **重点** 和 [[链接]]\n");
    let headings = collect_headings(&document);
    assert_eq!(headings.len(), 1);
    assert_eq!(headings[0].text, "含 重点 和 链接");
    assert!(matches!(document.blocks[0], Block::Heading { .. }));
}
