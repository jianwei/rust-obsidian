use editor::preview::{
    PreviewKind, PreviewLine, PreviewStyle, build_preview_items, build_preview_line,
};
use markdown::parse;

fn preview_line(source: &str, cursor: usize) -> PreviewLine {
    let document = parse(source);
    let items = build_preview_items(source, &document);
    let line_text = source.lines().next().unwrap_or("");
    build_preview_line(line_text, 0, &items, cursor)
}

fn style_at(line: &PreviewLine, display_char: usize) -> PreviewStyle {
    line.runs
        .iter()
        .find(|run| run.range.contains(&display_char))
        .map(|run| run.style)
        .unwrap_or_default()
}

fn char_index_of(text: &str, needle: &str) -> usize {
    let byte_index = text.find(needle).expect("文本应包含目标片段");
    text[..byte_index].chars().count()
}

#[test]
fn inline_markers_hidden_and_styled_when_cursor_outside() {
    let source = "这是 **重点** 和 [链接](https://example.com) 和 `代码` 和 ![图](a.png)";
    let line = preview_line(source, 0);

    assert_eq!(line.text, "这是 重点 和 链接 和 代码 和 图");

    let strong_at = char_index_of(&line.text, "重点");
    let strong = style_at(&line, strong_at);
    assert!(strong.strong);
    assert!(!strong.link);

    let link_at = char_index_of(&line.text, "链接");
    assert!(style_at(&line, link_at).link);

    let code_at = char_index_of(&line.text, "代码");
    assert!(style_at(&line, code_at).code);

    let image_at = char_index_of(&line.text, "图");
    assert!(style_at(&line, image_at).link);
}

#[test]
fn cursor_inside_node_reveals_its_raw_markers_only() {
    let source = "这是 **重点** 和 [链接](https://example.com)";
    let cursor = char_index_of(source, "重");
    let line = preview_line(source, cursor);

    assert_eq!(line.text, "这是 **重点** 和 链接");
    assert!(!style_at(&line, cursor).strong);
}

#[test]
fn heading_marker_hidden_outside_block_and_shown_inside() {
    let source = "# 标题\n\n正文";
    let document = parse(source);
    let items = build_preview_items(source, &document);

    let raw = build_preview_line("# 标题", 0, &items, 0);
    assert_eq!(raw.text, "# 标题");
    assert!(style_at(&raw, 0).heading == 0);

    let rendered = build_preview_line("# 标题", 0, &items, 8);
    assert_eq!(rendered.text, "标题");
    assert_eq!(style_at(&rendered, 0).heading, 1);
    assert!(style_at(&rendered, 0).strong);
}

#[test]
fn mapping_skips_hidden_markers_for_cursor_and_click() {
    let source = "a **b** c";
    let line = preview_line(source, 0);
    assert_eq!(line.text, "a b c");
    // 原始 “a **b** c”：b 位于原始索引 4，显示索引 2。
    assert_eq!(line.display_index(4), 2);
    // 点击显示文本中 b 之后（显示边界 3）落在原始空格位置 7。
    assert_eq!(line.original_index(3), 7);
    assert_eq!(line.original_index(0), 0);
}

#[test]
fn backticks_and_setext_underline_are_hidden() {
    let source = "标题\n===\n";
    let document = parse(source);
    let items = build_preview_items(source, &document);
    assert!(
        items
            .iter()
            .any(|item| matches!(item.kind, PreviewKind::Hidden))
    );
    let rendered = build_preview_line("标题", 0, &items, 99);
    assert_eq!(rendered.text, "标题");
    assert_eq!(style_at(&rendered, 0).heading, 1);

    let code_source = "看 `值` 结束";
    let code_line = preview_line(code_source, 0);
    assert_eq!(code_line.text, "看 值 结束");
    assert!(style_at(&code_line, 2).code);
}

#[test]
fn wiki_links_render_label_and_reveal_raw_when_cursor_inside() {
    let source = "见 [[笔记乙]] 和 [[目标|别名]] 和 ![[嵌入]]";
    let document = parse(source);
    let items = build_preview_items(source, &document);

    let rendered = build_preview_line(source, 0, &items, 0);
    assert_eq!(rendered.text, "见 笔记乙 和 别名 和 嵌入");
    let alias_at = char_index_of(&rendered.text, "别名");
    assert!(style_at(&rendered, alias_at).link);

    let inside = char_index_of(source, "笔");
    let revealed = build_preview_line(source, 0, &items, inside);
    assert_eq!(revealed.text, "见 [[笔记乙]] 和 别名 和 嵌入");
    assert!(!style_at(&revealed, inside).link);
}

#[test]
fn headings_carry_level_and_bold_style() {
    let source = "## 二级标题\n\n正文";
    let document = parse(source);
    let items = build_preview_items(source, &document);
    let rendered = build_preview_line("## 二级标题", 0, &items, 99);
    assert_eq!(rendered.text, "二级标题");
    let style = style_at(&rendered, 0);
    assert_eq!(style.heading, 2);
    assert!(style.strong);
}

#[test]
fn nested_inline_styles_are_merged() {
    let style = style_at(&preview_line("***重点***", 99), 0);
    assert!(style.strong);
    assert!(style.emphasis);
    assert!(!style.strikethrough);

    let strikethrough = style_at(&preview_line("~~删除~~", 99), 0);
    assert!(strikethrough.strikethrough);
    assert!(!strikethrough.strong);
}

#[test]
fn inline_styles_inside_quotes_lists_and_tables_are_applied() {
    let quote = "> **重点**";
    let quote_line = preview_line(quote, 0);
    assert_eq!(quote_line.text, "> 重点");
    assert!(style_at(&quote_line, 2).strong);

    let list = "- ~~完成~~";
    let list_line = preview_line(list, 0);
    assert_eq!(list_line.text, "- 完成");
    assert!(style_at(&list_line, 2).strikethrough);

    let table = "| **标题** | `代码` |\n| --- | --- |\n| 甲 | 乙 |";
    let document = parse(table);
    let items = build_preview_items(table, &document);
    let row = build_preview_line("| **标题** | `代码` |", 0, &items, 0);
    assert_eq!(row.text, "| 标题 | 代码 |");
    assert!(style_at(&row, 2).strong);
    assert!(style_at(&row, 8).code);
}

#[test]
fn cursor_at_owner_boundary_reveals_raw_markers() {
    let source = "**b**";
    let document = parse(source);
    let items = build_preview_items(source, &document);
    let raw = build_preview_line(source, 0, &items, 5);
    assert_eq!(raw.text, "**b**");
    assert!(!style_at(&raw, 2).strong);
}

#[test]
fn link_and_image_only_style_visible_labels() {
    let source = "见 [链接](https://example.com) 与 ![说明](a.png)";
    let line = preview_line(source, 0);
    assert_eq!(line.text, "见 链接 与 说明");
    let link_at = char_index_of(&line.text, "链接");
    assert!(style_at(&line, link_at).link);
    let image_at = char_index_of(&line.text, "说明");
    assert!(style_at(&line, image_at).link);
    let plain_at = char_index_of(&line.text, "见");
    assert!(!style_at(&line, plain_at).link);
}
