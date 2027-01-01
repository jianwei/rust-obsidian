use markdown::{Block, InlineKind, ListKind, SourcePos, parse};

fn paragraph_text(block: &Block) -> String {
    match block {
        Block::Paragraph { content, .. } => content
            .iter()
            .map(|inline| match &inline.kind {
                InlineKind::Text(text) => text.clone(),
                other => format!("{other:?}"),
            })
            .collect(),
        other => panic!("期望段落，实际为 {other:?}"),
    }
}

#[test]
fn extracts_headings_and_paragraphs_with_source_positions() {
    let document = parse("# 标题\n\n正文段落\n");

    assert_eq!(document.blocks.len(), 2);
    let Block::Heading {
        level,
        content,
        source,
    } = &document.blocks[0]
    else {
        panic!("首个块应为标题");
    };
    assert_eq!(*level, 1);
    assert_eq!(content.len(), 1);
    assert_eq!(content[0].kind, InlineKind::Text("标题".to_owned()));
    assert_eq!(
        *source,
        SourcePos {
            start_line: 1,
            start_column: 1,
            end_line: 1,
            end_column: 4,
        }
    );

    let Block::Paragraph { source, .. } = &document.blocks[1] else {
        panic!("第二个块应为段落");
    };
    assert_eq!(
        *source,
        SourcePos {
            start_line: 3,
            start_column: 1,
            end_line: 3,
            end_column: 4,
        }
    );
}

#[test]
fn source_columns_count_unicode_characters() {
    let document = parse("你好 **重点**\n");

    let Block::Paragraph { source, .. } = &document.blocks[0] else {
        panic!("应为段落");
    };
    // “你好 **重点**”共 9 个字符，按字符计数而不是 UTF-8 字节。
    assert_eq!(source.start_column, 1);
    assert_eq!(source.end_column, 9);
}

#[test]
fn parses_inline_formatting() {
    let document =
        parse("**粗体** *斜体* ~~删除~~ `代码` [链接](https://example.com) ![图](a.png)");
    let Block::Paragraph { content, .. } = &document.blocks[0] else {
        panic!("应为段落");
    };

    assert!(matches!(
        &content[0].kind,
        InlineKind::Strong(children) if children[0].plain_text() == "粗体"
    ));
    assert!(matches!(
        &content[2].kind,
        InlineKind::Emphasis(children) if children[0].plain_text() == "斜体"
    ));
    assert!(matches!(
        &content[4].kind,
        InlineKind::Strikethrough(children) if children[0].plain_text() == "删除"
    ));
    assert_eq!(content[6].kind, InlineKind::Code("代码".into()));
    assert!(matches!(
        &content[8].kind,
        InlineKind::Link { url, content } if url == "https://example.com" && content[0].plain_text() == "链接"
    ));
    assert!(matches!(
        &content[10].kind,
        InlineKind::Image { url, alt } if url == "a.png" && alt[0].plain_text() == "图"
    ));
}

#[test]
fn parses_code_block_with_language() {
    let document = parse("```rust\nfn main() {}\n```\n");

    let Block::CodeBlock {
        language, literal, ..
    } = &document.blocks[0]
    else {
        panic!("应为代码块");
    };
    assert_eq!(language.as_deref(), Some("rust"));
    assert_eq!(literal, "fn main() {}\n");
}

#[test]
fn parses_lists_and_task_items() {
    let document = parse("- 第一项\n- 第二项\n\n1. 有序\n\n- [x] 已完成\n- [ ] 未完成\n");

    let Block::List { kind, items, .. } = &document.blocks[0] else {
        panic!("应为无序列表");
    };
    assert_eq!(*kind, ListKind::Unordered);
    assert_eq!(items.len(), 2);
    assert_eq!(items[0].task, None);
    assert_eq!(paragraph_text(&items[0].blocks[0]), "第一项");

    let Block::List { kind, .. } = &document.blocks[1] else {
        panic!("应为有序列表");
    };
    assert_eq!(*kind, ListKind::Ordered { start: 1 });

    let Block::List { items, .. } = &document.blocks[2] else {
        panic!("应为任务列表");
    };
    assert_eq!(items[0].task, Some(true));
    assert_eq!(items[1].task, Some(false));
}

#[test]
fn parses_tables() {
    let document = parse("| 名称 | 数值 |\n| --- | --- |\n| 甲 | 1 |\n");

    let Block::Table { header, rows, .. } = &document.blocks[0] else {
        panic!("应为表格");
    };
    assert_eq!(header.len(), 2);
    assert_eq!(header[0][0].kind, InlineKind::Text("名称".into()));
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0][1][0].kind, InlineKind::Text("1".into()));
}

#[test]
fn parses_quotes_and_thematic_breaks() {
    let document = parse("> 引用\n\n---\n");

    let Block::Quote { blocks, .. } = &document.blocks[0] else {
        panic!("应为引用");
    };
    assert_eq!(paragraph_text(&blocks[0]), "引用");
    assert!(matches!(document.blocks[1], Block::ThematicBreak { .. }));
}

#[test]
fn parses_quote_as_callout_with_explicit_and_default_titles() {
    let document = parse("> [!note] 自定义标题\n> 第一段\n>\n> - 列表项\n");

    let Block::Quote {
        blocks, callout, ..
    } = &document.blocks[0]
    else {
        panic!("应为引用");
    };
    let callout = callout.as_ref().expect("应识别为 Callout");
    assert_eq!(callout.kind, "note");
    assert_eq!(callout.title, "自定义标题");
    assert_eq!(blocks.len(), 2);
    assert_eq!(paragraph_text(&blocks[0]), "第一段");
    assert!(matches!(blocks[1], Block::List { .. }));

    let default_title = parse("> [!WARNING]\n> 注意\n");
    let Block::Quote { blocks, callout, .. } = &default_title.blocks[0] else {
        panic!("应为引用");
    };
    let callout = callout.as_ref().expect("应识别为 Callout");
    assert_eq!(callout.kind, "warning");
    assert_eq!(callout.title, "Warning");
    assert_eq!(paragraph_text(&blocks[0]), "注意");
}

#[test]
fn callout_marker_alone_leaves_no_content_and_plain_quote_stays_plain() {
    let document = parse("> [!tip]\n");
    let Block::Quote {
        blocks, callout, ..
    } = &document.blocks[0]
    else {
        panic!("应为引用");
    };
    let callout = callout.as_ref().expect("应识别为 Callout");
    assert_eq!(callout.kind, "tip");
    assert_eq!(callout.title, "Tip");
    assert!(blocks.is_empty());

    let plain = parse("> 普通引用\n");
    let Block::Quote {
        blocks, callout, ..
    } = &plain.blocks[0]
    else {
        panic!("应为引用");
    };
    assert!(callout.is_none());
    assert_eq!(paragraph_text(&blocks[0]), "普通引用");
}

#[test]
fn callout_keeps_inline_content_after_marker_line() {
    let document = parse("> [!info]- 折叠标题\n> 内容 **加粗**\n");

    let Block::Quote {
        blocks, callout, ..
    } = &document.blocks[0]
    else {
        panic!("应为引用");
    };
    let callout = callout.as_ref().expect("应识别为 Callout");
    assert_eq!(callout.kind, "info");
    assert_eq!(callout.title, "折叠标题");
    let Block::Paragraph { content, source } = &blocks[0] else {
        panic!("应为段落");
    };
    assert_eq!(content[0].kind, InlineKind::Text("内容 ".into()));
    assert!(matches!(content[1].kind, InlineKind::Strong(_)));
    assert_eq!(source.start_line, 2);
    assert_eq!(content[0].source.start_line, 2);
}

#[test]
fn section_returns_blocks_until_next_heading_of_same_or_higher_level() {
    let document = parse("# 一\n\n甲\n\n## 小节\n\n乙\n\n### 更深\n\n丙\n\n## 下一节\n\n丁\n");
    let section = document.section("小节").expect("应找到标题");
    let texts: Vec<String> = section
        .blocks
        .iter()
        .map(|block| match block {
            Block::Heading { content, .. } => format!("#{}", content[0].plain_text()),
            other => paragraph_text(other),
        })
        .collect();
    assert_eq!(texts, vec!["乙", "#更深", "丙"]);

    assert!(document.section("不存在的标题").is_none());
    let empty = parse("# 标题\n");
    assert!(empty.section("标题").expect("应找到标题").blocks.is_empty());

    let case_insensitive = parse("## My Section\n\n内容\n");
    assert_eq!(
        case_insensitive
            .section("  my section ")
            .expect("忽略大小写与空白")
            .blocks
            .len(),
        1
    );
}

#[test]
fn captures_front_matter_without_rendering_it_as_markdown() {
    let document = parse("---\ntitle: 测试\n---\n\n正文\n");

    let Block::FrontMatter { literal, .. } = &document.blocks[0] else {
        panic!("首个块应为 FrontMatter");
    };
    assert!(literal.contains("title: 测试"));
    assert!(matches!(document.blocks[1], Block::Paragraph { .. }));
}

#[test]
fn extracts_title_and_plain_text() {
    let document = parse("# 我的笔记\n\n第一段 **加粗**。\n\n- 列表项\n");

    assert_eq!(document.title().as_deref(), Some("我的笔记"));
    let plain = document.plain_text();
    assert!(plain.contains("第一段 加粗。"));
    assert!(plain.contains("列表项"));
}

#[test]
fn parses_wiki_links_with_alias_heading_and_embed() {
    let document = parse("见 [[笔记乙]]、[[目标|别名]]、[[带标题#小节]] 和 ![[嵌入]]。");
    let Block::Paragraph { content, .. } = &document.blocks[0] else {
        panic!("应为段落");
    };
    let links: Vec<markdown::WikiLink> = content
        .iter()
        .filter_map(|inline| match &inline.kind {
            markdown::InlineKind::WikiLink(link) => Some(link.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(links.len(), 4);
    assert_eq!(links[0].target, "笔记乙");
    assert_eq!(links[0].label, "笔记乙");
    assert!(!links[0].embed);
    assert_eq!(links[1].target, "目标");
    assert_eq!(links[1].label, "别名");
    assert_eq!(links[2].target, "带标题");
    assert_eq!(links[2].heading.as_deref(), Some("小节"));
    assert!(links[3].embed);
    assert_eq!(links[3].target, "嵌入");

    let wiki_inline = content
        .iter()
        .find(|inline| matches!(inline.kind, markdown::InlineKind::WikiLink(_)))
        .unwrap();
    assert_eq!(wiki_inline.source.start_line, 1);
    assert_eq!(wiki_inline.source.start_column, 3);
    assert_eq!(wiki_inline.source.end_column, 9);
}

#[test]
fn parses_soft_and_hard_breaks() {
    let document = parse("第一行\n第二行  \n第三行\n");
    let Block::Paragraph { content, .. } = &document.blocks[0] else {
        panic!("应为段落");
    };
    assert!(content.iter().any(|inline| inline.kind == InlineKind::SoftBreak));
    assert!(content.iter().any(|inline| matches!(inline.kind, InlineKind::HardBreak)));
}

#[test]
fn parses_html_blocks_and_inline_html() {
    let document = parse("<div>\n块级 HTML\n</div>\n\n段落含 <span>行内</span>。\n");
    let Block::HtmlBlock { literal, .. } = &document.blocks[0] else {
        panic!("应为 HTML 块");
    };
    assert!(literal.contains("<div>"));
    let Block::Paragraph { content, .. } = &document.blocks[1] else {
        panic!("应为段落");
    };
    assert!(content
        .iter()
        .any(|inline| matches!(inline.kind, InlineKind::Html(_))));
}

#[test]
fn parses_nested_lists_and_quotes() {
    let document = parse("- 外层\n  - 内层\n\n> 引用里的\n>\n> - 列表\n");
    let Block::List { items, .. } = &document.blocks[0] else {
        panic!("应为列表");
    };
    assert!(matches!(items[0].blocks[1], Block::List { .. }));

    let Block::Quote { blocks, callout, .. } = &document.blocks[1] else {
        panic!("应为引用");
    };
    assert!(callout.is_none());
    assert!(blocks.iter().any(|block| matches!(block, Block::List { .. })));
}

#[test]
fn code_block_without_language_keeps_none_and_literal() {
    let document = parse("```\n纯文本\n```\n");
    let Block::CodeBlock {
        language, literal, ..
    } = &document.blocks[0]
    else {
        panic!("应为代码块");
    };
    assert!(language.is_none());
    assert_eq!(literal, "纯文本\n");
}
