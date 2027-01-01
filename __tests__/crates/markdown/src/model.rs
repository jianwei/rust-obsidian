use markdown::{Block, InlineKind, parse, plain_text_of_inlines};

#[test]
fn title_uses_first_top_level_level_one_heading() {
    let document = parse("## 第一节\n\n# 真正的标题\n\n# 第二个一级标题\n");
    assert_eq!(document.title().as_deref(), Some("真正的标题"));

    let without_title = parse("## 只有二级\n\n> # 引用里的标题\n");
    assert_eq!(without_title.title(), None);
}

#[test]
fn plain_text_collects_content_across_block_kinds() {
    let source = "---\nkey: value\n---\n\n# 标题\n\n段落一 **加粗** 和 [[目标|别名]]\n\n> 引用\n\n- 列表项\n\n```\n代码\n```\n\n| 列 |\n| --- |\n| 格 |\n\n<div>html</div>\n";
    let document = parse(source);
    let plain = document.plain_text();
    for expected in [
        "key: value",
        "标题",
        "段落一 加粗 和 别名",
        "引用",
        "列表项",
        "代码",
        "列",
        "格",
        "<div>html</div>",
    ] {
        assert!(plain.contains(expected), "缺少片段 {expected}，实际：{plain}");
    }
}

#[test]
fn plain_text_of_inlines_handles_breaks_and_nested_formatting() {
    let document = parse("第一行\n第二行  \n第三行 *斜体* ~~删除~~ `代码` ![图](a.png)\n");
    let Block::Paragraph { content, .. } = &document.blocks[0] else {
        panic!("应为段落");
    };
    let text = plain_text_of_inlines(content);
    assert!(text.contains("第一行 第二行"));
    assert!(text.contains("第三行 斜体 删除 代码 图"));
}

#[test]
fn source_and_source_mut_report_block_positions() {
    let mut document = parse("# 标题\n\n> 引用\n\n- 项\n");
    let heading_source = document.blocks[0].source();
    assert_eq!((heading_source.start_line, heading_source.end_line), (1, 1));
    assert_eq!(document.blocks[1].source().start_line, 3);
    assert_eq!(document.blocks[2].source().start_line, 5);

    *document.blocks[0].source_mut() = markdown::SourcePos {
        start_line: 10,
        start_column: 1,
        end_line: 10,
        end_column: 3,
    };
    assert_eq!(document.blocks[0].source().start_line, 10);
}

#[test]
fn section_ignores_headings_inside_code_blocks() {
    let document = parse("## 小节\n\n正文\n\n```\n# 假标题\n```\n\n## 下一节\n");
    let section = document.section("小节").expect("应找到小节");
    let kinds: Vec<&str> = section
        .blocks
        .iter()
        .map(|block| match block {
            Block::Paragraph { .. } => "paragraph",
            Block::CodeBlock { .. } => "code",
            _ => "other",
        })
        .collect();
    assert_eq!(kinds, vec!["paragraph", "code"]);
}

#[test]
fn inline_kinds_carry_expected_literals() {
    let document = parse("`字面` <b>行内</b> [链接](https://example.com) ![替代](图.png)\n");
    let Block::Paragraph { content, .. } = &document.blocks[0] else {
        panic!("应为段落");
    };
    assert_eq!(content[0].kind, InlineKind::Code("字面".to_owned()));
    assert!(
        content
            .iter()
            .any(|inline| matches!(&inline.kind, InlineKind::Html(html) if html.contains("<b>")))
    );
    assert!(content.iter().any(|inline| matches!(
        &inline.kind,
        InlineKind::Link { url, content } if url == "https://example.com" && content[0].plain_text() == "链接"
    )));
    assert!(content.iter().any(|inline| matches!(
        &inline.kind,
        InlineKind::Image { url, alt } if url == "图.png" && alt[0].plain_text() == "替代"
    )));
}
