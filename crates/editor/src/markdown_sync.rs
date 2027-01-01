use std::ops::Range;

use markdown::{Block, Document, Inline, InlineKind, SourcePos, parse};

use crate::buffer::{AppliedEdit, Buffer};

/// 文档解析结果与增量同步状态。
pub struct MarkdownSync {
    document: Document,
    /// 上次同步时源文本各行的起始字符位置。
    line_starts: Vec<usize>,
    line_count: usize,
    references_present: bool,
    pending_full_parse: bool,
    version: u64,
}

impl MarkdownSync {
    pub fn new(buffer: &Buffer) -> Self {
        let source = buffer.text();
        Self {
            document: parse(&source),
            line_starts: line_starts(buffer),
            line_count: buffer.line_count(),
            references_present: has_reference_definitions(&source),
            pending_full_parse: false,
            version: 0,
        }
    }

    pub fn document(&self) -> &Document {
        &self.document
    }

    pub fn needs_full_parse(&self) -> bool {
        self.pending_full_parse
    }

    pub fn version(&self) -> u64 {
        self.version
    }

    /// 尝试只重解析受影响块。返回 `false` 时调用方需排队全量解析。
    pub fn apply_edit(&mut self, edit: &AppliedEdit, buffer: &Buffer) -> bool {
        if self.pending_full_parse || self.references_present {
            self.pending_full_parse = true;
            return false;
        }
        match self.try_local_update(edit, buffer) {
            Some(document) => {
                self.document = document;
                self.version += 1;
                self.refresh_source_metadata(buffer);
                true
            }
            None => {
                self.pending_full_parse = true;
                false
            }
        }
    }

    /// 只接收与当前文本版本一致的完整解析结果。返回文档是否发生变化。
    pub fn accept_full_parse(&mut self, document: Document, version: u64, buffer: &Buffer) -> bool {
        if version != buffer.revision() {
            return false;
        }
        let changed = document != self.document;
        self.document = document;
        self.version += 1;
        self.pending_full_parse = false;
        self.refresh_source_metadata(buffer);
        self.references_present = has_reference_definitions(&buffer.text());
        changed
    }

    fn refresh_source_metadata(&mut self, buffer: &Buffer) {
        self.line_starts = line_starts(buffer);
        self.line_count = buffer.line_count();
    }

    fn try_local_update(&mut self, edit: &AppliedEdit, buffer: &Buffer) -> Option<Document> {
        let edit_range = edit.start..edit.start + edit.removed_chars();
        let block_index = self.block_containing(edit_range.clone())?;
        let block = &self.document.blocks[block_index];
        if !is_simple_block(block) {
            return None;
        }
        let block_source = block.source();
        let slice_line_start = block_source.start_line - 1;
        let slice_line_end_exclusive = block_source.end_line;
        let old_line_delta = buffer.line_count() as isize - self.line_count as isize;
        let new_end_line = slice_line_end_exclusive as isize + old_line_delta;
        if new_end_line < slice_line_start as isize {
            return None;
        }
        let new_end_line = new_end_line as usize;
        let slice_start = buffer.line_start(slice_line_start);
        let slice_end = if new_end_line >= buffer.line_count() {
            buffer.len_chars()
        } else {
            buffer.line_start(new_end_line)
        };
        if slice_start > slice_end {
            return None;
        }
        let slice_text = buffer.slice(slice_start..slice_end);
        if block_index == 0 && slice_text.starts_with("---") {
            return None;
        }
        if has_reference_definitions(&slice_text) {
            return None;
        }
        let mut parsed_blocks = parse(&slice_text).blocks;
        if parsed_blocks.iter().any(|block| !is_simple_block(block)) {
            return None;
        }
        let line_offset = slice_line_start as isize;
        for block in &mut parsed_blocks {
            shift_block_lines(block, line_offset);
        }
        let mut blocks = Vec::with_capacity(self.document.blocks.len());
        blocks.extend_from_slice(&self.document.blocks[..block_index]);
        blocks.extend(parsed_blocks);
        for block in &mut self.document.blocks[block_index + 1..] {
            let mut block = block.clone();
            shift_block_lines(&mut block, old_line_delta);
            blocks.push(block);
        }
        Some(Document { blocks })
    }

    fn block_containing(&self, range: Range<usize>) -> Option<usize> {
        self.document.blocks.iter().position(|block| {
            let char_range = self.block_char_range(block);
            range.start >= char_range.start && range.end <= char_range.end
        })
    }

    fn block_char_range(&self, block: &Block) -> Range<usize> {
        let source = block.source();
        let start = line_start_at(&self.line_starts, source.start_line - 1)
            + source.start_column.saturating_sub(1);
        let end = line_start_at(&self.line_starts, source.end_line - 1) + source.end_column;
        start..end
    }
}

/// 只重解析可以独立成块的顶层简单块；容器和围栏等结构交给全量解析。
fn is_simple_block(block: &Block) -> bool {
    matches!(
        block,
        Block::Heading { .. } | Block::Paragraph { .. } | Block::ThematicBreak { .. }
    )
}

fn line_start_at(line_starts: &[usize], line_idx: usize) -> usize {
    line_starts.get(line_idx).copied().unwrap_or_default()
}

fn line_starts(buffer: &Buffer) -> Vec<usize> {
    (0..buffer.line_count())
        .map(|line| buffer.line_start(line))
        .collect()
}

fn has_reference_definitions(source: &str) -> bool {
    source.lines().any(|line| {
        let trimmed = line.trim_start();
        trimmed.starts_with('[') && trimmed.contains("]:")
    })
}

fn shift_block_lines(block: &mut Block, delta: isize) {
    shift_source(block.source_mut(), delta);
    match block {
        Block::Heading { content, .. } | Block::Paragraph { content, .. } => {
            shift_inlines(content, delta);
        }
        Block::Table { header, rows, .. } => {
            for cell in header {
                shift_inlines(cell, delta);
            }
            for row in rows {
                for cell in row {
                    shift_inlines(cell, delta);
                }
            }
        }
        Block::Quote { blocks, .. } => {
            for block in blocks {
                shift_block_lines(block, delta);
            }
        }
        Block::List { items, .. } => {
            for item in items {
                shift_source(&mut item.source, delta);
                for block in &mut item.blocks {
                    shift_block_lines(block, delta);
                }
            }
        }
        _ => {}
    }
}

fn shift_inlines(inlines: &mut [Inline], delta: isize) {
    for inline in inlines {
        shift_source(&mut inline.source, delta);
        match &mut inline.kind {
            InlineKind::Emphasis(children)
            | InlineKind::Strong(children)
            | InlineKind::Strikethrough(children)
            | InlineKind::Link {
                content: children, ..
            }
            | InlineKind::Image { alt: children, .. } => shift_inlines(children, delta),
            _ => {}
        }
    }
}

fn shift_source(source: &mut SourcePos, delta: isize) {
    source.start_line = shift_line(source.start_line, delta);
    source.end_line = shift_line(source.end_line, delta);
}

fn shift_line(line: usize, delta: isize) -> usize {
    (line as isize + delta).max(1) as usize
}
