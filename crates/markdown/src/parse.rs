use comrak::nodes::{ListType, Node, NodeValue};
use comrak::{Arena, Options, parse_document as comrak_parse_document};

use std::ops::Range;

use crate::callout::{Callout, parse_callout_header};
use crate::model::{
    Block, Document, Inline, InlineKind, ListItem, ListKind, SourcePos, plain_text_of_inlines,
};
use crate::wiki::find_wiki_links;

/// 解析 Markdown 文本为带源码范围的文档模型。
pub fn parse(source: &str) -> Document {
    let arena = Arena::new();
    let options = parser_options();
    let root = comrak_parse_document(&arena, source, &options);
    Document {
        blocks: parse_child_blocks(root),
    }
}

fn parser_options() -> Options<'static> {
    let mut options = Options::default();
    options.extension.strikethrough = true;
    options.extension.table = true;
    options.extension.tasklist = true;
    options.extension.front_matter_delimiter = Some("---".to_owned());
    options.parse.sourcepos_chars = true;
    options
}

fn parse_child_blocks(node: Node) -> Vec<Block> {
    node.children()
        .filter_map(|node| parse_block(node))
        .collect()
}

fn parse_block(node: Node) -> Option<Block> {
    let source = source_of(node);
    let data = node.data();
    match &data.value {
        NodeValue::Heading(heading) => Some(Block::Heading {
            level: heading.level,
            content: parse_inlines(node),
            source,
        }),
        NodeValue::Paragraph => Some(Block::Paragraph {
            content: parse_inlines(node),
            source,
        }),
        NodeValue::CodeBlock(code) => Some(Block::CodeBlock {
            language: language_of(&code.info),
            literal: code.literal.clone(),
            source,
        }),
        NodeValue::BlockQuote => Some(parse_quote(node, source)),
        NodeValue::List(list) => Some(Block::List {
            kind: list_kind(list),
            items: node.children().map(|node| parse_list_item(node)).collect(),
            source,
        }),
        NodeValue::Table(_) => Some(parse_table(node, source)),
        NodeValue::ThematicBreak(_) => Some(Block::ThematicBreak { source }),
        NodeValue::FrontMatter(literal) => Some(Block::FrontMatter {
            literal: literal.clone(),
            source,
        }),
        NodeValue::HtmlBlock(html) => Some(Block::HtmlBlock {
            literal: html.literal.clone(),
            source,
        }),
        _ => fallback_block(node, source),
    }
}

fn list_kind(list: &comrak::nodes::NodeList) -> ListKind {
    match list.list_type {
        ListType::Bullet => ListKind::Unordered,
        ListType::Ordered => ListKind::Ordered { start: list.start },
    }
}

fn parse_list_item(node: Node) -> ListItem {
    let source = source_of(node);
    let task = match &node.data().value {
        NodeValue::TaskItem(item) => Some(item.symbol.is_some()),
        _ => None,
    };
    ListItem {
        blocks: parse_child_blocks(node),
        task,
        source,
    }
}

fn parse_quote(node: Node, source: SourcePos) -> Block {
    let mut blocks = parse_child_blocks(node);
    let callout = strip_callout_marker(&mut blocks);
    Block::Quote {
        blocks,
        callout,
        source,
    }
}

/// 从引用块首段中取出 `[!type]` 标记，并移除标记所在的整行；返回 Callout 信息。
fn strip_callout_marker(blocks: &mut Vec<Block>) -> Option<Callout> {
    let Block::Paragraph {
        content,
        source: paragraph_source,
    } = blocks.first_mut()?
    else {
        return None;
    };
    let Inline {
        kind: InlineKind::Text(text),
        source: inline_source,
    } = content.first_mut()?
    else {
        return None;
    };
    let header = parse_callout_header(text)?;
    let chars: Vec<char> = text.chars().collect();
    let consumed = header.consumed_chars.min(chars.len());
    let rest: String = chars[consumed..].iter().collect();
    let next_source = advance_position(*inline_source, &chars[..consumed]);
    if rest.is_empty() {
        content.remove(0);
        while matches!(
            content.first().map(|inline| &inline.kind),
            Some(InlineKind::SoftBreak | InlineKind::HardBreak)
        ) {
            content.remove(0);
        }
    } else {
        *text = rest;
        *inline_source = next_source;
    }
    match content.first() {
        Some(first) => {
            paragraph_source.start_line = first.source.start_line;
            paragraph_source.start_column = first.source.start_column;
        }
        None => {
            blocks.remove(0);
        }
    }
    Some(header.callout)
}

fn advance_position(source: SourcePos, consumed: &[char]) -> SourcePos {
    let mut start_line = source.start_line;
    let mut start_column = source.start_column;
    for ch in consumed {
        if *ch == '\n' {
            start_line += 1;
            start_column = 1;
        } else {
            start_column += 1;
        }
    }
    SourcePos {
        start_line,
        start_column,
        ..source
    }
}

fn parse_table(node: Node, source: SourcePos) -> Block {
    let mut rows: Vec<Vec<Vec<Inline>>> = node.children().map(|row| parse_table_row(row)).collect();
    let header = if rows.is_empty() {
        Vec::new()
    } else {
        rows.remove(0)
    };
    Block::Table {
        header,
        rows,
        source,
    }
}

fn parse_table_row(node: Node) -> Vec<Vec<Inline>> {
    node.children().map(|cell| parse_inlines(cell)).collect()
}

fn parse_inlines(parent: Node) -> Vec<Inline> {
    parent.children().flat_map(parse_inline).collect()
}

fn parse_inline(node: Node) -> Vec<Inline> {
    let source = source_of(node);
    if let NodeValue::Text(text) = &node.data().value {
        return expand_wiki_links(text, source);
    }
    parse_inline_kind(node)
        .map(|kind| vec![Inline { kind, source }])
        .unwrap_or_default()
}

/// 把 Text 节点按 WikiLink 拆分；包含转义字符时保留纯文本以保证源码范围准确。
fn expand_wiki_links(text: &str, source: SourcePos) -> Vec<Inline> {
    if !text.contains("[[") || text.contains('\\') || text.contains('&') {
        return vec![Inline {
            kind: InlineKind::Text(text.to_owned()),
            source,
        }];
    }
    let links = find_wiki_links(text);
    if links.is_empty() {
        return vec![Inline {
            kind: InlineKind::Text(text.to_owned()),
            source,
        }];
    }
    let chars: Vec<char> = text.chars().collect();
    let mut inlines = Vec::new();
    let mut cursor = 0;
    for (range, link) in links {
        if range.start > cursor {
            inlines.push(text_inline(&chars, source, cursor..range.start));
        }
        inlines.push(Inline {
            kind: InlineKind::WikiLink(link),
            source: span_of(source, &chars, range.clone()),
        });
        cursor = range.end;
    }
    if cursor < chars.len() {
        inlines.push(text_inline(&chars, source, cursor..chars.len()));
    }
    inlines
}

fn text_inline(chars: &[char], source: SourcePos, range: Range<usize>) -> Inline {
    Inline {
        kind: InlineKind::Text(chars[range.clone()].iter().collect()),
        source: span_of(source, chars, range),
    }
}

fn span_of(start: SourcePos, chars: &[char], range: Range<usize>) -> SourcePos {
    let (start_line, start_column) = position_of(start, chars, range.start);
    let last = range.end.saturating_sub(1).max(range.start);
    let (end_line, end_column) = position_of(start, chars, last);
    SourcePos {
        start_line,
        start_column,
        end_line,
        end_column,
    }
}

fn position_of(start: SourcePos, chars: &[char], index: usize) -> (usize, usize) {
    let mut line = start.start_line;
    let mut column = start.start_column;
    for ch in &chars[..index.min(chars.len())] {
        if *ch == '\n' {
            line += 1;
            column = 1;
        } else {
            column += 1;
        }
    }
    (line, column)
}

fn parse_inline_kind(node: Node) -> Option<InlineKind> {
    let data = node.data();
    match &data.value {
        NodeValue::Text(text) => Some(InlineKind::Text(text.to_string())),
        NodeValue::Code(code) => Some(InlineKind::Code(code.literal.clone())),
        NodeValue::Emph(_) => Some(InlineKind::Emphasis(parse_inlines(node))),
        NodeValue::Strong(_) => Some(InlineKind::Strong(parse_inlines(node))),
        NodeValue::Strikethrough(_) => Some(InlineKind::Strikethrough(parse_inlines(node))),
        NodeValue::Link(link) => Some(InlineKind::Link {
            url: link.url.clone(),
            content: parse_inlines(node),
        }),
        NodeValue::Image(link) => Some(InlineKind::Image {
            url: link.url.clone(),
            alt: parse_inlines(node),
        }),
        NodeValue::SoftBreak => Some(InlineKind::SoftBreak),
        NodeValue::LineBreak => Some(InlineKind::HardBreak),
        NodeValue::HtmlInline(html) => Some(InlineKind::Html(html.clone())),
        _ => fallback_inline_kind(node),
    }
}

fn fallback_inline_kind(node: Node) -> Option<InlineKind> {
    let children = parse_inlines(node);
    if children.is_empty() {
        None
    } else {
        Some(InlineKind::Text(plain_text_of_inlines(&children)))
    }
}

/// 未知块级节点降级为纯段落，避免内容丢失。
fn fallback_block(node: Node, source: SourcePos) -> Option<Block> {
    let content = parse_inlines(node);
    if content.is_empty() {
        return None;
    }
    Some(Block::Paragraph { content, source })
}

fn language_of(info: &str) -> Option<String> {
    info.split_whitespace().next().map(str::to_owned)
}

fn source_of(node: Node) -> SourcePos {
    let sourcepos = node.data().sourcepos;
    SourcePos {
        start_line: sourcepos.start.line,
        start_column: sourcepos.start.column,
        end_line: sourcepos.end.line,
        end_column: sourcepos.end.column,
    }
}
