use std::ops::Range;

use markdown::{Block, Document, Inline, InlineKind, ListItem, SourcePos, WikiLink};

/// 实时预览中的文字样式。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PreviewStyle {
    pub strong: bool,
    pub emphasis: bool,
    pub strikethrough: bool,
    pub code: bool,
    pub link: bool,
    pub heading: u8,
}

impl PreviewStyle {
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }

    fn merge(&mut self, other: PreviewStyle) {
        self.strong |= other.strong;
        self.emphasis |= other.emphasis;
        self.strikethrough |= other.strikethrough;
        self.code |= other.code;
        self.link |= other.link;
        self.heading = self.heading.max(other.heading);
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PreviewKind {
    /// 隐藏的 Markdown 标记字符。
    Hidden,
    Style(PreviewStyle),
}

/// 文档级预览装饰。光标位于 `owner` 范围内时该装饰不生效，显示原始标记。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreviewItem {
    pub start: usize,
    pub end: usize,
    pub owner: Range<usize>,
    pub kind: PreviewKind,
}

impl PreviewItem {
    pub fn reveals(&self, cursor: usize) -> bool {
        cursor >= self.owner.start && cursor <= self.owner.end
    }
}

/// 某一行按实时预览规则转换后的结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreviewLine {
    pub text: String,
    pub runs: Vec<PreviewRun>,
    /// 原始行内字符边界（0..=行字符数）到显示文本字符边界的映射。
    pub original_to_display: Vec<usize>,
    /// 显示文本字符边界到原始行内字符位置的映射。
    pub display_to_original: Vec<usize>,
}

impl PreviewLine {
    pub fn display_index(&self, local_original: usize) -> usize {
        self.original_to_display
            .get(local_original)
            .copied()
            .unwrap_or_else(|| self.text.chars().count())
    }

    pub fn original_index(&self, local_display: usize) -> usize {
        self.display_to_original
            .get(local_display)
            .copied()
            .unwrap_or_else(|| self.original_to_display.len().saturating_sub(1))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreviewRun {
    pub range: Range<usize>,
    pub style: PreviewStyle,
}

/// 根据文档结构构建实时预览装饰，装饰按源码字符位置排列。
pub fn build_preview_items(source: &str, document: &Document) -> Vec<PreviewItem> {
    Builder::new(source).build(document)
}

struct Builder<'a> {
    source: &'a str,
    char_bytes: Vec<usize>,
    line_starts: Vec<usize>,
    char_len: usize,
    items: Vec<PreviewItem>,
}

impl<'a> Builder<'a> {
    fn new(source: &'a str) -> Self {
        let mut char_bytes = Vec::with_capacity(source.len() + 1);
        let mut line_starts = vec![0];
        let mut char_len = 0;
        for (byte_index, ch) in source.char_indices() {
            char_bytes.push(byte_index);
            if ch == '\n' {
                line_starts.push(char_len + 1);
            }
            char_len += 1;
        }
        char_bytes.push(source.len());
        Self {
            source,
            char_bytes,
            line_starts,
            char_len,
            items: Vec::new(),
        }
    }

    fn build(mut self, document: &Document) -> Vec<PreviewItem> {
        self.walk_blocks(&document.blocks);
        self.items
    }

    fn range_of(&self, position: SourcePos) -> Range<usize> {
        let start = self.start_offset(position.start_line, position.start_column);
        let end = self.end_offset(position.end_line, position.end_column);
        start..end.max(start)
    }

    fn start_offset(&self, line: usize, column: usize) -> usize {
        let line_start = self
            .line_starts
            .get(line.saturating_sub(1))
            .copied()
            .unwrap_or(self.char_len);
        (line_start + column.saturating_sub(1)).min(self.char_len)
    }

    fn end_offset(&self, line: usize, column: usize) -> usize {
        let line_start = self
            .line_starts
            .get(line.saturating_sub(1))
            .copied()
            .unwrap_or(self.char_len);
        (line_start + column).min(self.char_len)
    }

    fn slice(&self, range: Range<usize>) -> &'a str {
        let start = self
            .char_bytes
            .get(range.start)
            .copied()
            .unwrap_or(self.source.len());
        let end = self
            .char_bytes
            .get(range.end)
            .copied()
            .unwrap_or(self.source.len());
        &self.source[start..end.max(start)]
    }
}

impl Builder<'_> {
    fn walk_blocks(&mut self, blocks: &[Block]) {
        for block in blocks {
            match block {
                Block::Heading {
                    level,
                    content,
                    source,
                } => {
                    let range = self.range_of(*source);
                    self.hide_heading_marker(range.clone());
                    let style = PreviewStyle {
                        heading: *level,
                        strong: true,
                        ..PreviewStyle::default()
                    };
                    self.push_style(range.clone(), range, style);
                    for inline in content {
                        self.walk_inline(inline);
                    }
                }
                Block::Paragraph { content, .. } => {
                    for inline in content {
                        self.walk_inline(inline);
                    }
                }
                Block::Quote { blocks, .. } => self.walk_blocks(blocks),
                Block::List { items, .. } => {
                    for item in items {
                        self.walk_list_item(item);
                    }
                }
                Block::Table { header, rows, .. } => {
                    for cell in header {
                        for inline in cell {
                            self.walk_inline(inline);
                        }
                    }
                    for row in rows {
                        for cell in row {
                            for inline in cell {
                                self.walk_inline(inline);
                            }
                        }
                    }
                }
                Block::CodeBlock { .. }
                | Block::ThematicBreak { .. }
                | Block::FrontMatter { .. }
                | Block::HtmlBlock { .. } => {}
            }
        }
    }

    fn walk_list_item(&mut self, item: &ListItem) {
        self.walk_blocks(&item.blocks);
    }

    fn hide_heading_marker(&mut self, range: Range<usize>) {
        let slice = self.slice(range.clone());
        let first_line = slice.split('\n').next().unwrap_or("");
        let trimmed = first_line.trim_start_matches([' ', '\t']);
        if trimmed.starts_with('#') {
            let leading = first_line.chars().count() - trimmed.chars().count();
            let hashes = trimmed.chars().take_while(|ch| *ch == '#').count();
            let rest = &trimmed[hashes..];
            let spaces = rest
                .chars()
                .take_while(|ch| *ch == ' ' || *ch == '\t')
                .count();
            let marker_end = range.start + leading + hashes + spaces;
            self.push_hidden(range.start..marker_end.min(range.end), range.clone());
        } else if let Some(newline) = slice.find('\n') {
            let underline_start = range.start + slice[..newline].chars().count() + 1;
            self.push_hidden(underline_start..range.end, range);
        }
    }

    fn walk_inline(&mut self, inline: &Inline) {
        let range = self.range_of(inline.source);
        let owner = range.clone();
        match &inline.kind {
            InlineKind::Text(_)
            | InlineKind::SoftBreak
            | InlineKind::HardBreak
            | InlineKind::Html(_) => {}
            InlineKind::Code(_) => self.hide_code_markers(range, owner),
            InlineKind::WikiLink(link) => self.hide_wiki_link(range, owner, link),
            InlineKind::Strong(children) => {
                let style = PreviewStyle {
                    strong: true,
                    ..PreviewStyle::default()
                };
                self.style_children(children, range, owner, style);
            }
            InlineKind::Emphasis(children) => {
                let style = PreviewStyle {
                    emphasis: true,
                    ..PreviewStyle::default()
                };
                self.style_children(children, range, owner, style);
            }
            InlineKind::Strikethrough(children) => {
                let style = PreviewStyle {
                    strikethrough: true,
                    ..PreviewStyle::default()
                };
                self.style_children(children, range, owner, style);
            }
            InlineKind::Link { content, .. } => {
                let style = PreviewStyle {
                    link: true,
                    ..PreviewStyle::default()
                };
                self.style_children(content, range, owner, style);
            }
            InlineKind::Image { alt, .. } => {
                if !alt.is_empty() {
                    let style = PreviewStyle {
                        link: true,
                        ..PreviewStyle::default()
                    };
                    self.style_children(alt, range, owner, style);
                }
            }
        }
    }
}

impl Builder<'_> {
    fn hide_wiki_link(&mut self, range: Range<usize>, owner: Range<usize>, link: &WikiLink) {
        let chars: Vec<char> = self.slice(range.clone()).chars().collect();
        let open = if link.embed { 3 } else { 2 };
        if chars.len() < open + 2 {
            return;
        }
        let inner = &chars[open..chars.len() - 2];
        let Some((start, end)) = visible_label_range(inner) else {
            return;
        };
        let label_start = range.start + open + start;
        let label_end = range.start + open + end;
        self.push_hidden(range.start..label_start, owner.clone());
        self.push_hidden(label_end..range.end, owner.clone());
        let style = PreviewStyle {
            link: true,
            ..PreviewStyle::default()
        };
        self.push_style(label_start..label_end, owner, style);
    }

    fn hide_code_markers(&mut self, range: Range<usize>, owner: Range<usize>) {
        let slice = self.slice(range.clone());
        let chars: Vec<char> = slice.chars().collect();
        let leading = chars.iter().take_while(|ch| **ch == '`').count();
        let trailing = chars.iter().rev().take_while(|ch| **ch == '`').count();
        if leading == 0 || leading + trailing > chars.len() {
            return;
        }
        let content_start = range.start + leading;
        let content_end = range.end - trailing;
        if content_start >= content_end {
            return;
        }
        self.push_hidden(range.start..content_start, owner.clone());
        self.push_hidden(content_end..range.end, owner.clone());
        let style = PreviewStyle {
            code: true,
            ..PreviewStyle::default()
        };
        self.push_style(content_start..content_end, owner, style);
    }

    fn style_children(
        &mut self,
        children: &[Inline],
        range: Range<usize>,
        owner: Range<usize>,
        style: PreviewStyle,
    ) {
        let child_ranges: Vec<Range<usize>> = children
            .iter()
            .map(|child| self.range_of(child.source))
            .collect();
        self.hide_gaps(range.clone(), &child_ranges, owner.clone());
        self.push_style(range, owner, style);
        for child in children {
            self.walk_inline(child);
        }
    }

    fn hide_gaps(&mut self, range: Range<usize>, children: &[Range<usize>], owner: Range<usize>) {
        let mut cursor = range.start;
        for child in children {
            let child_start = child.start.clamp(range.start, range.end);
            let child_end = child.end.clamp(child_start, range.end);
            if child_start > cursor {
                self.push_hidden(cursor..child_start, owner.clone());
            }
            cursor = cursor.max(child_end);
        }
        if cursor < range.end {
            self.push_hidden(cursor..range.end, owner);
        }
    }

    fn push_hidden(&mut self, range: Range<usize>, owner: Range<usize>) {
        self.push_item(range, owner, PreviewKind::Hidden);
    }

    fn push_style(&mut self, range: Range<usize>, owner: Range<usize>, style: PreviewStyle) {
        self.push_item(range, owner, PreviewKind::Style(style));
    }

    fn push_item(&mut self, range: Range<usize>, owner: Range<usize>, kind: PreviewKind) {
        let start = range.start.min(self.char_len);
        let end = range.end.min(self.char_len);
        if start >= end {
            return;
        }
        self.items.push(PreviewItem {
            start,
            end,
            owner,
            kind,
        });
    }
}

/// 按实时预览规则转换一行文本；光标位于某个节点范围内时该节点显示原始标记。
pub fn build_preview_line(
    line_text: &str,
    line_start: usize,
    items: &[PreviewItem],
    cursor: usize,
) -> PreviewLine {
    let chars: Vec<char> = line_text.chars().collect();
    let len = chars.len();
    let line_end = line_start + len;
    let mut hidden = vec![false; len];
    let mut styles = vec![PreviewStyle::default(); len];
    for item in items {
        if item.start >= line_end || item.end <= line_start {
            continue;
        }
        if item.reveals(cursor) {
            continue;
        }
        let start = item.start.max(line_start) - line_start;
        let end = item.end.min(line_end) - line_start;
        if start >= end {
            continue;
        }
        match &item.kind {
            PreviewKind::Hidden => hidden[start..end].fill(true),
            PreviewKind::Style(style) => {
                for slot in &mut styles[start..end] {
                    slot.merge(*style);
                }
            }
        }
    }

    let mut text = String::with_capacity(line_text.len());
    let mut original_to_display = vec![0usize; len + 1];
    let mut display_to_original = Vec::with_capacity(len + 1);
    let mut visible_styles = Vec::with_capacity(len);
    let mut visible_count = 0;
    for index in 0..len {
        original_to_display[index] = visible_count;
        if hidden[index] {
            continue;
        }
        display_to_original.push(index);
        text.push(chars[index]);
        visible_styles.push(styles[index]);
        visible_count += 1;
    }
    original_to_display[len] = visible_count;
    display_to_original.push(len);

    let mut runs = Vec::new();
    let mut index = 0;
    while index < visible_styles.len() {
        let style = visible_styles[index];
        let start = index;
        while index < visible_styles.len() && visible_styles[index] == style {
            index += 1;
        }
        if !style.is_default() {
            runs.push(PreviewRun {
                range: start..index,
                style,
            });
        }
    }

    PreviewLine {
        text,
        runs,
        original_to_display,
        display_to_original,
    }
}

fn visible_label_range(inner: &[char]) -> Option<(usize, usize)> {
    if let Some(bar) = inner.iter().position(|ch| *ch == '|') {
        return trimmed_range(inner, bar + 1, inner.len());
    }
    let hash = inner.iter().position(|ch| *ch == '#');
    match hash {
        Some(hash) if inner[..hash].iter().all(|ch| ch.is_whitespace()) => {
            trimmed_range(inner, hash + 1, inner.len())
        }
        _ => {
            let raw_end = hash.unwrap_or(inner.len());
            trimmed_range(inner, 0, raw_end)
        }
    }
}

fn trimmed_range(chars: &[char], start: usize, end: usize) -> Option<(usize, usize)> {
    let segment = chars.get(start..end)?;
    let leading = segment.iter().take_while(|ch| ch.is_whitespace()).count();
    let trailing = segment.iter().rev().take_while(|ch| ch.is_whitespace()).count();
    let start = start + leading;
    let end = end.saturating_sub(trailing);
    (end > start).then_some((start, end))
}
