use markdown::{Block, InlineKind, parse};

fn callout_of(source: &str) -> (markdown::Callout, Vec<Block>) {
    let document = parse(source);
    let Some(Block::Quote {
        blocks, callout, ..
    }) = document.blocks.into_iter().next()
    else {
        panic!("首个块应为引用");
    };
    (callout.expect("应识别为 Callout"), blocks)
}

fn paragraph_text(blocks: &[Block]) -> Vec<String> {
    blocks
        .iter()
        .filter_map(|block| match block {
            Block::Paragraph { content, .. } => Some(
                content
                    .iter()
                    .map(|inline| match &inline.kind {
                        InlineKind::Text(text) | InlineKind::Code(text) => text.clone(),
                        other => format!("{other:?}"),
                    })
                    .collect(),
            ),
            _ => None,
        })
        .collect()
}

#[test]
fn callout_kind_is_lowercased_and_default_title_is_capitalized() {
    for (source, kind, title) in [
        ("> [!note]\n> 内容\n", "note", "Note"),
        ("> [!WARNING]\n> 内容\n", "warning", "Warning"),
        ("> [! Tip ]\n> 内容\n", "tip", "Tip"),
        ("> [!My-Type]\n> 内容\n", "my-type", "My-type"),
        ("> [!提醒]\n> 内容\n", "提醒", "提醒"),
    ] {
        let (callout, blocks) = callout_of(source);
        assert_eq!(callout.kind, kind, "来源：{source}");
        assert_eq!(callout.title, title, "来源：{source}");
        assert_eq!(paragraph_text(&blocks), vec!["内容".to_owned()]);
    }
}

#[test]
fn explicit_title_is_trimmed_and_fold_markers_are_stripped() {
    let (callout, _) = callout_of("> [!info]  自定义标题  \n> 内容\n");
    assert_eq!(callout.title, "自定义标题");

    for marker in ["+", "-"] {
        let source = format!("> [!info]{marker} 折叠标题\n> 内容\n");
        let (callout, blocks) = callout_of(&source);
        assert_eq!(callout.kind, "info");
        assert_eq!(callout.title, "折叠标题");
        assert_eq!(paragraph_text(&blocks), vec!["内容".to_owned()]);
    }

    let (callout, _) = callout_of("> [!tip]-\n> 内容\n");
    assert_eq!(callout.title, "Tip");
}

#[test]
fn callout_content_can_span_multiple_blocks() {
    let (callout, blocks) = callout_of("> [!note] 标题\n>\n> 第一段\n>\n> - 项目一\n> - 项目二\n");
    assert_eq!(callout.title, "标题");
    assert_eq!(paragraph_text(&blocks), vec!["第一段".to_owned()]);
    assert!(blocks.iter().any(|block| matches!(block, Block::List { .. })));
}

#[test]
fn marker_without_content_produces_no_blocks() {
    let (callout, blocks) = callout_of("> [!tip]\n");
    assert_eq!(callout.kind, "tip");
    assert!(blocks.is_empty());
}

#[test]
fn invalid_markers_leave_plain_quote_untouched() {
    for source in [
        "> 普通引用\n",
        "> [!]\n",
        "> [!含 空格]\n",
        "> 前置文字 [!note]\n",
    ] {
        let document = parse(source);
        let Block::Quote { callout, blocks, .. } = &document.blocks[0] else {
            panic!("应为引用");
        };
        assert!(callout.is_none(), "来源：{source}");
        assert_eq!(paragraph_text(blocks).len(), 1, "来源：{source}");
    }
}

#[test]
fn nested_callout_inside_quote_is_parsed_recursively() {
    let document = parse("> 外层\n>\n> > [!note] 内层\n> > 内容\n");
    let Block::Quote { blocks, callout, .. } = &document.blocks[0] else {
        panic!("应为引用");
    };
    assert!(callout.is_none());
    assert!(blocks.iter().any(|block| matches!(
        block,
        Block::Quote {
            callout: Some(inner),
            ..
        } if inner.kind == "note" && inner.title == "内层"
    )));
}

#[test]
fn paragraph_source_starts_after_the_marker_line() {
    let document = parse("> [!note] 标题\n> 正文\n");
    let Block::Quote { blocks, .. } = &document.blocks[0] else {
        panic!("应为引用");
    };
    let Block::Paragraph { content, source } = &blocks[0] else {
        panic!("应为段落");
    };
    assert_eq!(source.start_line, 2);
    assert_eq!(content[0].source.start_line, 2);
    assert_eq!(content[0].source.start_column, 3);
}
