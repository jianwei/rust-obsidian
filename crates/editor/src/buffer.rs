use std::ops::Range;

use ropey::Rope;

const MAX_HISTORY: usize = 1024;

/// 一次文本替换的完整描述，同时用于撤销、重做和解析同步。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppliedEdit {
    /// 替换起点，按 Unicode 字符计数。
    pub start: usize,
    /// 被移除的文本。
    pub removed: String,
    /// 写入的新文本。
    pub inserted: String,
    pub old_revision: u64,
    pub new_revision: u64,
}

impl AppliedEdit {
    pub fn inserted_chars(&self) -> usize {
        self.inserted.chars().count()
    }

    pub fn removed_chars(&self) -> usize {
        self.removed.chars().count()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EditError {
    RangeOutOfBounds {
        start: usize,
        end: usize,
        len: usize,
    },
    RangeReversed {
        start: usize,
        end: usize,
    },
}

impl std::fmt::Display for EditError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::RangeOutOfBounds { start, end, len } => {
                write!(f, "编辑范围 {start}..{end} 超出文本长度 {len}")
            }
            Self::RangeReversed { start, end } => write!(f, "编辑范围 {start}..{end} 起点大于终点"),
        }
    }
}

impl std::error::Error for EditError {}

#[derive(Debug, Clone)]
struct HistoryEdit {
    start: usize,
    removed: String,
    inserted: String,
}

/// 以字符索引定位文本的缓冲区，支持撤销、重做和保存状态跟踪。
pub struct Buffer {
    text: Rope,
    revision: u64,
    history: Vec<HistoryEdit>,
    position: usize,
    saved_position: Option<usize>,
    typing_group_open: bool,
}

impl Buffer {
    pub fn new(source: &str) -> Self {
        Self {
            text: Rope::from_str(source),
            revision: 0,
            history: Vec::new(),
            position: 0,
            saved_position: Some(0),
            typing_group_open: false,
        }
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn len_chars(&self) -> usize {
        self.text.len_chars()
    }

    pub fn line_count(&self) -> usize {
        self.text.len_lines()
    }

    pub fn text(&self) -> String {
        self.text.to_string()
    }

    pub fn slice(&self, range: Range<usize>) -> String {
        self.text.slice(range).to_string()
    }

    pub fn line_of(&self, char_idx: usize) -> usize {
        self.text.char_to_line(char_idx.min(self.len_chars()))
    }

    /// 全部文本的 UTF-16 长度。
    pub fn utf16_len(&self) -> usize {
        self.text.chars().map(char::len_utf16).sum()
    }

    pub fn char_to_utf16(&self, char_idx: usize) -> usize {
        let char_idx = char_idx.min(self.len_chars());
        self.text.chars().take(char_idx).map(char::len_utf16).sum()
    }

    pub fn utf16_to_char(&self, utf16_idx: usize) -> usize {
        let mut utf16_offset = 0;
        for (char_idx, ch) in self.text.chars().enumerate() {
            if utf16_offset >= utf16_idx {
                return char_idx;
            }
            utf16_offset += ch.len_utf16();
        }
        self.len_chars()
    }

    /// 指定行在缓冲区中的字符起始位置。
    pub fn line_start(&self, line_idx: usize) -> usize {
        self.text.line_to_char(line_idx.min(self.line_count()))
    }

    /// 指定行的文本，不含行尾换行符。
    pub fn line(&self, line_idx: usize) -> String {
        let start = self.line_start(line_idx);
        let end = self.line_end(line_idx);
        self.text.slice(start..end).to_string()
    }

    /// 指定行最后一个内容字符之后的位置，不含行尾换行符。
    pub fn line_end(&self, line_idx: usize) -> usize {
        if line_idx + 1 >= self.line_count() {
            return self.len_chars();
        }
        let mut end = self.line_start(line_idx + 1);
        if end > 0 && self.text.char(end - 1) == '\n' {
            end -= 1;
        }
        if end > 0 && self.text.char(end - 1) == '\r' {
            end -= 1;
        }
        end
    }

    pub fn is_dirty(&self) -> bool {
        self.saved_position != Some(self.position)
    }

    pub fn mark_saved(&mut self) {
        self.saved_position = Some(self.position);
    }

    /// 将当前内容标记为未保存，用于把草稿内容恢复为编辑状态。
    pub fn mark_modified(&mut self) {
        self.saved_position = None;
    }

    pub fn can_undo(&self) -> bool {
        self.position > 0
    }

    pub fn can_redo(&self) -> bool {
        self.position < self.history.len()
    }

    /// 结束连续输入分组，后续插入成为独立的撤销步骤。
    pub fn end_typing_group(&mut self) {
        self.typing_group_open = false;
    }

    /// 将 `range` 替换为 `replacement`。空操作返回 `Ok(None)`。
    pub fn replace(
        &mut self,
        range: Range<usize>,
        replacement: &str,
    ) -> Result<Option<AppliedEdit>, EditError> {
        self.validate_range(&range)?;
        if range.is_empty() && replacement.is_empty() {
            return Ok(None);
        }
        let removed = self.text.slice(range.clone()).to_string();
        let old_revision = self.revision;
        let should_coalesce = self.can_coalesce(&range, replacement);
        self.apply_to_rope(&range, replacement);
        self.record_edit(range.start, removed.clone(), replacement, should_coalesce);
        self.revision += 1;
        Ok(Some(AppliedEdit {
            start: range.start,
            removed,
            inserted: replacement.to_owned(),
            old_revision,
            new_revision: self.revision,
        }))
    }

    pub fn undo(&mut self) -> Option<AppliedEdit> {
        if self.position == 0 {
            return None;
        }
        let edit = self.history[self.position - 1].clone();
        let removed_chars = edit.inserted.chars().count();
        let range = edit.start..edit.start + removed_chars;
        let old_revision = self.revision;
        self.apply_to_rope(&range, &edit.removed);
        self.position -= 1;
        self.revision += 1;
        self.typing_group_open = false;
        Some(AppliedEdit {
            start: edit.start,
            removed: edit.inserted,
            inserted: edit.removed,
            old_revision,
            new_revision: self.revision,
        })
    }

    pub fn redo(&mut self) -> Option<AppliedEdit> {
        if self.position == self.history.len() {
            return None;
        }
        let edit = self.history[self.position].clone();
        let removed_chars = edit.removed.chars().count();
        let range = edit.start..edit.start + removed_chars;
        let old_revision = self.revision;
        self.apply_to_rope(&range, &edit.inserted);
        self.position += 1;
        self.revision += 1;
        self.typing_group_open = false;
        Some(AppliedEdit {
            start: edit.start,
            removed: edit.removed,
            inserted: edit.inserted,
            old_revision,
            new_revision: self.revision,
        })
    }

    fn validate_range(&self, range: &Range<usize>) -> Result<(), EditError> {
        if range.start > range.end {
            return Err(EditError::RangeReversed {
                start: range.start,
                end: range.end,
            });
        }
        if range.end > self.len_chars() {
            return Err(EditError::RangeOutOfBounds {
                start: range.start,
                end: range.end,
                len: self.len_chars(),
            });
        }
        Ok(())
    }

    fn can_coalesce(&self, range: &Range<usize>, replacement: &str) -> bool {
        let is_single_character = replacement.chars().count() == 1 && !replacement.contains('\n');
        if !self.typing_group_open || !range.is_empty() || !is_single_character {
            return false;
        }
        self.history.last().is_some_and(|last| {
            let end = last.start + last.inserted.chars().count();
            last.removed.is_empty() && end == range.start
        })
    }

    fn apply_to_rope(&mut self, range: &Range<usize>, replacement: &str) {
        self.text.remove(range.clone());
        if !replacement.is_empty() {
            self.text.insert(range.start, replacement);
        }
    }

    fn record_edit(&mut self, start: usize, removed: String, inserted: &str, coalesce: bool) {
        if coalesce && let Some(last) = self.history.last_mut() {
            last.inserted.push_str(inserted);
            if self.saved_position == Some(self.position) {
                self.saved_position = None;
            }
            self.typing_group_open = true;
            return;
        }
        self.history.truncate(self.position);
        if self
            .saved_position
            .is_some_and(|saved| saved > self.position)
        {
            self.saved_position = None;
        }
        self.history.push(HistoryEdit {
            start,
            removed,
            inserted: inserted.to_owned(),
        });
        self.position += 1;
        if self.history.len() > MAX_HISTORY {
            self.history.remove(0);
            self.position -= 1;
            self.saved_position = self
                .saved_position
                .and_then(|saved| if saved == 0 { None } else { Some(saved - 1) });
        }
        self.typing_group_open = inserted.chars().count() == 1 && !inserted.contains('\n');
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replace_updates_text_and_marks_dirty() {
        let mut buffer = Buffer::new("你好，世界\n");
        let edit = buffer.replace(3..5, "Markdown").unwrap().unwrap();

        assert_eq!(buffer.text(), "你好，Markdown\n");
        assert_eq!(edit.removed, "世界");
        assert_eq!(edit.inserted, "Markdown");
        assert!(buffer.is_dirty());
        assert_eq!(edit.old_revision, 0);
        assert_eq!(edit.new_revision, 1);
    }

    #[test]
    fn rejects_out_of_bounds_and_reversed_ranges() {
        let mut buffer = Buffer::new("abc");
        assert!(matches!(
            buffer.replace(2..5, "x"),
            Err(EditError::RangeOutOfBounds { .. })
        ));
        let reversed = std::ops::Range { start: 3, end: 1 };
        assert!(matches!(
            buffer.replace(reversed, "x"),
            Err(EditError::RangeReversed { .. })
        ));
        assert_eq!(buffer.text(), "abc");
        assert!(!buffer.is_dirty());
    }

    #[test]
    fn empty_edit_is_noop() {
        let mut buffer = Buffer::new("abc");
        assert!(buffer.replace(1..1, "").unwrap().is_none());
        assert_eq!(buffer.revision(), 0);
        assert!(!buffer.is_dirty());
    }

    #[test]
    fn undo_and_redo_restore_text_and_revision() {
        let mut buffer = Buffer::new("原始");
        buffer.replace(2..2, "文本").unwrap();
        assert_eq!(buffer.text(), "原始文本");

        let undone = buffer.undo().unwrap();
        assert_eq!(buffer.text(), "原始");
        assert_eq!(undone.removed, "文本");
        assert_eq!(undone.inserted, "");
        assert!(!buffer.is_dirty());

        let redone = buffer.redo().unwrap();
        assert_eq!(buffer.text(), "原始文本");
        assert!(buffer.is_dirty());
        assert!(redone.new_revision > undone.new_revision);
    }

    #[test]
    fn consecutive_single_character_typing_forms_one_undo_group() {
        let mut buffer = Buffer::new("");
        for (index, ch) in "abc".chars().enumerate() {
            buffer.replace(index..index, &ch.to_string()).unwrap();
        }
        assert_eq!(buffer.text(), "abc");

        buffer.undo().unwrap();
        assert_eq!(buffer.text(), "");
        assert!(!buffer.can_undo());
        assert!(buffer.can_redo());
    }

    #[test]
    fn newline_and_group_boundary_split_undo_steps() {
        let mut buffer = Buffer::new("");
        buffer.replace(0..0, "a").unwrap();
        buffer.replace(1..1, "\n").unwrap();
        buffer.replace(2..2, "b").unwrap();
        assert_eq!(buffer.text(), "a\nb");

        buffer.undo().unwrap();
        assert_eq!(buffer.text(), "a\n");
        buffer.undo().unwrap();
        assert_eq!(buffer.text(), "a");
        buffer.undo().unwrap();
        assert_eq!(buffer.text(), "");
    }

    #[test]
    fn end_typing_group_splits_insertions() {
        let mut buffer = Buffer::new("");
        buffer.replace(0..0, "a").unwrap();
        buffer.end_typing_group();
        buffer.replace(1..1, "b").unwrap();

        buffer.undo().unwrap();
        assert_eq!(buffer.text(), "a");
    }

    #[test]
    fn new_edit_after_undo_discards_redo_stack() {
        let mut buffer = Buffer::new("one");
        buffer.replace(3..3, " two").unwrap();
        buffer.undo().unwrap();
        buffer.replace(3..3, " three").unwrap();

        assert!(!buffer.can_redo());
        assert_eq!(buffer.text(), "one three");
    }

    #[test]
    fn undo_to_saved_state_clears_dirty_flag() {
        let mut buffer = Buffer::new("base");
        buffer.replace(4..4, " line").unwrap();
        buffer.mark_saved();
        assert!(!buffer.is_dirty());

        buffer.replace(9..9, "!").unwrap();
        assert!(buffer.is_dirty());
        buffer.undo().unwrap();
        assert!(!buffer.is_dirty());

        buffer.undo().unwrap();
        assert!(buffer.is_dirty());
    }

    #[test]
    fn saving_after_undo_discards_dirty_when_history_truncated() {
        let mut buffer = Buffer::new("");
        buffer.replace(0..0, "a").unwrap();
        buffer.end_typing_group();
        buffer.replace(1..1, "b").unwrap();
        buffer.mark_saved();
        buffer.undo().unwrap();
        buffer.replace(1..1, "c").unwrap();

        assert!(buffer.is_dirty());
        assert_eq!(buffer.text(), "ac");
    }

    #[test]
    fn line_helpers_handle_lf_crlf_and_trailing_newline() {
        let buffer = Buffer::new("第一行\r\n第二行\n第三行");
        assert_eq!(buffer.line_count(), 3);
        assert_eq!(buffer.line(0), "第一行");
        assert_eq!(buffer.line(1), "第二行");
        assert_eq!(buffer.line(2), "第三行");
        assert_eq!(buffer.line_of(0), 0);
        assert_eq!(buffer.line_of(8), 1);
    }

    #[test]
    fn history_is_bounded() {
        let mut buffer = Buffer::new("");
        for index in 0..(MAX_HISTORY + 10) {
            buffer.end_typing_group();
            buffer.replace(index..index, &format!("{index}")).unwrap();
        }
        let mut undos = 0;
        while buffer.undo().is_some() {
            undos += 1;
        }
        assert_eq!(undos, MAX_HISTORY);
    }
}

#[cfg(test)]
mod utf16_tests {
    use super::*;

    #[test]
    fn utf16_offsets_account_for_surrogate_pairs() {
        let buffer = Buffer::new("a👨‍👩‍👧b");
        assert_eq!(buffer.char_to_utf16(0), 0);
        assert_eq!(buffer.char_to_utf16(1), 1);
        assert_eq!(buffer.char_to_utf16(6), 9);
        assert_eq!(buffer.utf16_len(), 10);
        assert_eq!(buffer.utf16_to_char(1), 1);
        assert_eq!(buffer.utf16_to_char(9), 6);
    }
}
