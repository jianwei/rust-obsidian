use crate::callout::Callout;

/// 源码位置。行、列均从 1 开始，列按 Unicode 字符计数。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SourcePos {
    pub start_line: usize,
    pub start_column: usize,
    pub end_line: usize,
    pub end_column: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Document {
    pub blocks: Vec<Block>,
}

impl Document {
    /// 首个一级标题的纯文本，用作笔记标题。
    pub fn title(&self) -> Option<String> {
        self.blocks.iter().find_map(|block| match block {
            Block::Heading {
                level: 1, content, ..
            } => Some(plain_text_of_inlines(content)),
            _ => None,
        })
    }

    /// 文档的纯文本，供摘要和检索使用。
    pub fn plain_text(&self) -> String {
        let mut lines = Vec::new();
        collect_block_text(&self.blocks, &mut lines);
        lines.join("\n")
    }

    /// 提取指定标题下的内容块，直到下一个同级或更高级标题；标题匹配忽略大小写与首尾空白。
    pub fn section(&self, heading: &str) -> Option<Document> {
        let wanted = heading.trim();
        let heading_index = self.blocks.iter().position(|block| match block {
            Block::Heading { content, .. } => {
                plain_text_of_inlines(content).trim().eq_ignore_ascii_case(wanted)
            }
            _ => false,
        })?;
        let Block::Heading { level, .. } = &self.blocks[heading_index] else {
            return None;
        };
        let blocks = self.blocks[heading_index + 1..]
            .iter()
            .take_while(|block| !matches!(block, Block::Heading { level: next, .. } if next <= level))
            .cloned()
            .collect();
        Some(Document { blocks })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Block {
    Heading {
        level: u8,
        content: Vec<Inline>,
        source: SourcePos,
    },
    Paragraph {
        content: Vec<Inline>,
        source: SourcePos,
    },
    CodeBlock {
        language: Option<String>,
        literal: String,
        source: SourcePos,
    },
    Quote {
        blocks: Vec<Block>,
        /// Obsidian Callout 信息；普通引用为 `None`。
        callout: Option<Callout>,
        source: SourcePos,
    },
    List {
        kind: ListKind,
        items: Vec<ListItem>,
        source: SourcePos,
    },
    Table {
        header: Vec<Vec<Inline>>,
        rows: Vec<Vec<Vec<Inline>>>,
        source: SourcePos,
    },
    ThematicBreak {
        source: SourcePos,
    },
    FrontMatter {
        literal: String,
        source: SourcePos,
    },
    HtmlBlock {
        literal: String,
        source: SourcePos,
    },
}

impl Block {
    pub fn source(&self) -> SourcePos {
        match self {
            Self::Heading { source, .. }
            | Self::Paragraph { source, .. }
            | Self::CodeBlock { source, .. }
            | Self::Quote { source, .. }
            | Self::List { source, .. }
            | Self::Table { source, .. }
            | Self::ThematicBreak { source }
            | Self::FrontMatter { source, .. }
            | Self::HtmlBlock { source, .. } => *source,
        }
    }

    pub fn source_mut(&mut self) -> &mut SourcePos {
        match self {
            Self::Heading { source, .. }
            | Self::Paragraph { source, .. }
            | Self::CodeBlock { source, .. }
            | Self::Quote { source, .. }
            | Self::List { source, .. }
            | Self::Table { source, .. }
            | Self::ThematicBreak { source }
            | Self::FrontMatter { source, .. }
            | Self::HtmlBlock { source, .. } => source,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ListKind {
    Unordered,
    Ordered { start: usize },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListItem {
    pub blocks: Vec<Block>,
    /// `Some(true)` 为已完成任务，`Some(false)` 为未完成任务，`None` 为普通列表项。
    pub task: Option<bool>,
    pub source: SourcePos,
}

/// 内联节点及其源码范围。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Inline {
    pub kind: InlineKind,
    pub source: SourcePos,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InlineKind {
    Text(String),
    Code(String),
    Emphasis(Vec<Inline>),
    Strong(Vec<Inline>),
    Strikethrough(Vec<Inline>),
    Link { url: String, content: Vec<Inline> },
    WikiLink(crate::wiki::WikiLink),
    Image { url: String, alt: Vec<Inline> },
    SoftBreak,
    HardBreak,
    Html(String),
}

impl Inline {
    pub fn plain_text(&self) -> String {
        plain_text_of_inlines(std::slice::from_ref(self))
    }
}

pub fn plain_text_of_inlines(inlines: &[Inline]) -> String {
    let mut text = String::new();
    append_inline_text(inlines, &mut text);
    text
}

fn append_inline_text(inlines: &[Inline], out: &mut String) {
    for inline in inlines {
        match &inline.kind {
            InlineKind::Text(text) | InlineKind::Code(text) | InlineKind::Html(text) => {
                out.push_str(text)
            }
            InlineKind::Emphasis(children)
            | InlineKind::Strong(children)
            | InlineKind::Strikethrough(children)
            | InlineKind::Link {
                content: children, ..
            }
            | InlineKind::Image { alt: children, .. } => append_inline_text(children, out),
            InlineKind::WikiLink(link) => out.push_str(&link.label),
            InlineKind::SoftBreak => out.push(' '),
            InlineKind::HardBreak => out.push('\n'),
        }
    }
}

fn collect_block_text(blocks: &[Block], lines: &mut Vec<String>) {
    for block in blocks {
        match block {
            Block::Heading { content, .. } | Block::Paragraph { content, .. } => {
                lines.push(plain_text_of_inlines(content));
            }
            Block::CodeBlock { literal, .. }
            | Block::FrontMatter { literal, .. }
            | Block::HtmlBlock { literal, .. } => lines.push(literal.clone()),
            Block::Quote { blocks, .. } => collect_block_text(blocks, lines),
            Block::List { items, .. } => {
                for item in items {
                    collect_block_text(&item.blocks, lines);
                }
            }
            Block::Table { header, rows, .. } => {
                for cell in header {
                    lines.push(plain_text_of_inlines(cell));
                }
                for row in rows {
                    for cell in row {
                        lines.push(plain_text_of_inlines(cell));
                    }
                }
            }
            Block::ThematicBreak { .. } => {}
        }
    }
}
