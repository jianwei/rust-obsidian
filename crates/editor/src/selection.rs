use unicode_segmentation::UnicodeSegmentation;

use crate::buffer::Buffer;

/// 选区用两个字符索引表示：`anchor` 扩展时保持不动，`head` 随光标移动。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Selection {
    anchor: usize,
    head: usize,
}

impl Selection {
    pub fn new(anchor: usize, head: usize) -> Self {
        Self { anchor, head }
    }

    pub fn at(position: usize) -> Self {
        Self::new(position, position)
    }

    pub fn cursor(&self) -> usize {
        self.head
    }

    pub fn anchor(&self) -> usize {
        self.anchor
    }

    pub fn head(&self) -> usize {
        self.head
    }

    pub fn is_empty(&self) -> bool {
        self.anchor == self.head
    }

    pub fn range(&self) -> std::ops::Range<usize> {
        self.anchor.min(self.head)..self.anchor.max(self.head)
    }

    pub fn collapse_to(&mut self, position: usize) {
        self.anchor = position;
        self.head = position;
    }

    pub fn extend_to(&mut self, head: usize) {
        self.head = head;
    }

    pub fn clamp(&mut self, len: usize) {
        self.anchor = self.anchor.min(len);
        self.head = self.head.min(len);
    }

    pub fn select_all(&mut self, len: usize) {
        self.anchor = 0;
        self.head = len;
    }

    /// 左右移动：有选区时折叠到对应一端，否则按字素边界移动。
    pub fn move_horizontal(&mut self, buffer: &Buffer, forward: bool, extend: bool) {
        let range = self.range();
        if !extend && !self.is_empty() {
            let target = if forward { range.end } else { range.start };
            self.collapse_to(target);
            return;
        }
        let target = if forward {
            cursor_right(buffer, self.head)
        } else {
            cursor_left(buffer, self.head)
        };
        if extend {
            self.extend_to(target);
        } else {
            self.collapse_to(target);
        }
    }

    /// 上下移动：返回新的期望列，便于连续上下移动保持列位置。
    pub fn move_vertical(
        &mut self,
        buffer: &Buffer,
        forward: bool,
        extend: bool,
        desired_column: Option<usize>,
    ) -> usize {
        let head = self.head;
        let column = desired_column.unwrap_or_else(|| column_of(buffer, head));
        let (target, column) = cursor_vertical(buffer, head, forward, column);
        if extend {
            self.extend_to(target);
        } else {
            self.collapse_to(target);
        }
        column
    }

    pub fn move_to_line_start(&mut self, buffer: &Buffer, extend: bool) {
        let target = buffer.line_start(buffer.line_of(self.head));
        if extend {
            self.extend_to(target);
        } else {
            self.collapse_to(target);
        }
    }

    pub fn move_to_line_end(&mut self, buffer: &Buffer, extend: bool) {
        let line = buffer.line_of(self.head);
        let target = buffer.line_end(line);
        if extend {
            self.extend_to(target);
        } else {
            self.collapse_to(target);
        }
    }
}

pub fn cursor_left(buffer: &Buffer, index: usize) -> usize {
    let line = buffer.line_of(index);
    let start = buffer.line_start(line);
    if index > start {
        return start + grapheme_before(&buffer.line(line), index - start);
    }
    if line == 0 {
        return 0;
    }
    buffer.line_end(line - 1)
}

pub fn cursor_right(buffer: &Buffer, index: usize) -> usize {
    let line = buffer.line_of(index);
    let end = buffer.line_end(line);
    if index < end {
        return buffer.line_start(line)
            + grapheme_after(&buffer.line(line), index - buffer.line_start(line));
    }
    if line + 1 >= buffer.line_count() {
        return buffer.len_chars();
    }
    let next_start = buffer.line_start(line + 1);
    let mut next = index;
    while next < next_start
        && (buffer.slice(next..next + 1) == "\r" || buffer.slice(next..next + 1) == "\n")
    {
        next += 1;
    }
    next
}

/// 行内字符列；超过行尾时按行尾列处理，便于上下移动。
pub fn column_of(buffer: &Buffer, index: usize) -> usize {
    let line = buffer.line_of(index);
    index
        .saturating_sub(buffer.line_start(line))
        .min(buffer.line_end(line) - buffer.line_start(line))
}

fn cursor_vertical(
    buffer: &Buffer,
    index: usize,
    forward: bool,
    desired_column: usize,
) -> (usize, usize) {
    let line = buffer.line_of(index);
    let target_line = if forward {
        if line + 1 >= buffer.line_count() {
            return (index, desired_column);
        }
        line + 1
    } else {
        if line == 0 {
            return (index, desired_column);
        }
        line - 1
    };
    let line_text = buffer.line(target_line);
    let target_local = char_index_for_column(&line_text, desired_column);
    let target = buffer.line_start(target_line) + target_local;
    (target, desired_column)
}

fn char_index_for_column(line: &str, column: usize) -> usize {
    column.min(line.chars().count())
}

fn grapheme_before(line: &str, local_char: usize) -> usize {
    let mut char_offset = 0;
    for grapheme in line.graphemes(true) {
        let next = char_offset + grapheme.chars().count();
        if next >= local_char {
            return char_offset;
        }
        char_offset = next;
    }
    char_offset
}

fn grapheme_after(line: &str, local_char: usize) -> usize {
    let mut char_offset = 0;
    for grapheme in line.graphemes(true) {
        char_offset += grapheme.chars().count();
        if char_offset > local_char {
            return char_offset;
        }
    }
    line.chars().count()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn horizontal_moves_follow_graphemes_and_line_breaks() {
        let buffer = Buffer::new("a👨‍👩‍👧b\ncd");
        assert_eq!(cursor_right(&buffer, 0), 1);
        assert_eq!(cursor_right(&buffer, 1), 6);
        assert_eq!(cursor_right(&buffer, 6), 7);
        assert_eq!(cursor_right(&buffer, 7), 8);
        assert_eq!(cursor_left(&buffer, 6), 1);
        assert_eq!(cursor_left(&buffer, 8), 7);
        assert_eq!(cursor_left(&buffer, 7), 6);
    }

    #[test]
    fn vertical_moves_keep_desired_column() {
        let buffer = Buffer::new("长长的一行\n短\n更长的一行内容");
        let mut selection = Selection::at(3);
        let column = selection.move_vertical(&buffer, true, false, None);
        assert_eq!(column, 3);
        assert_eq!(selection.cursor(), buffer.line_start(1) + 1);

        let (target, column) = cursor_vertical(&buffer, buffer.line_start(1) + 1, true, column);
        assert_eq!(column, 3);
        assert_eq!(target, buffer.line_start(2) + 3);
    }

    #[test]
    fn shift_selection_keeps_anchor() {
        let buffer = Buffer::new("hello");
        let mut selection = Selection::at(2);
        selection.move_horizontal(&buffer, true, true);
        assert_eq!(selection.anchor(), 2);
        assert_eq!(selection.head(), 3);
        assert_eq!(selection.range(), 2..3);
    }

    #[test]
    fn collapse_moves_to_edge_of_selection() {
        let buffer = Buffer::new("hello");
        let mut selection = Selection::new(1, 4);
        selection.move_horizontal(&buffer, true, false);
        assert_eq!(selection.cursor(), 4);
        selection.collapse_to(3);
        assert!(selection.is_empty());
    }

    #[test]
    fn line_start_and_end_ignore_line_break() {
        let buffer = Buffer::new("第一行\r\n第二行");
        let mut selection = Selection::at(3);
        selection.move_to_line_end(&buffer, false);
        assert_eq!(selection.cursor(), 3);
        selection.move_to_line_start(&buffer, false);
        assert_eq!(selection.cursor(), 0);
    }
}
