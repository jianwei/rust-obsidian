mod buffer;
mod commands;
mod find;
mod markdown_sync;
pub mod preview;
mod selection;

use markdown::Document;

pub use buffer::{AppliedEdit, Buffer, EditError, MAX_HISTORY};
pub use commands::{EditConfig, transform_heading};
pub use find::{FindError, FindOptions, find_matches};
pub use markdown_sync::MarkdownSync;
pub use selection::{Selection, column_of, cursor_left, cursor_right, cursor_vertical};

/// 同一份文本的三种视图。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ViewMode {
    #[default]
    Source,
    LivePreview,
    Reading,
}

/// 编辑器会话：文本缓冲区、选区、视图模式与解析同步。
pub struct Editor {
    buffer: Buffer,
    sync: MarkdownSync,
    selection: Selection,
    mode: ViewMode,
    desired_column: Option<usize>,
    config: EditConfig,
}

impl Editor {
    pub fn new(source: &str) -> Self {
        let buffer = Buffer::new(source);
        let sync = MarkdownSync::new(&buffer);
        Self {
            buffer,
            sync,
            selection: Selection::at(0),
            mode: ViewMode::Source,
            desired_column: None,
            config: EditConfig::default(),
        }
    }

    /// 以未保存状态载入内容，用于恢复草稿。
    pub fn new_modified(source: &str) -> Self {
        let mut editor = Self::new(source);
        editor.buffer.mark_modified();
        editor
    }

    pub fn buffer(&self) -> &Buffer {
        &self.buffer
    }

    pub fn document(&self) -> &Document {
        self.sync.document()
    }

    pub fn is_document_current(&self) -> bool {
        !self.sync.needs_full_parse()
    }

    /// 解析文档每次变化都会递增，用于缓存与文档内容对应的派生数据。
    pub fn document_version(&self) -> u64 {
        self.sync.version()
    }

    pub fn mode(&self) -> ViewMode {
        self.mode
    }

    pub fn set_mode(&mut self, mode: ViewMode) {
        self.mode = mode;
    }

    pub fn selection(&self) -> Selection {
        self.selection
    }

    pub fn is_dirty(&self) -> bool {
        self.buffer.is_dirty()
    }

    pub fn mark_saved(&mut self) {
        self.buffer.mark_saved();
    }

    pub fn text(&self) -> String {
        self.buffer.text()
    }

    pub fn revision(&self) -> u64 {
        self.buffer.revision()
    }

    /// 用新文本替换指定范围，并同步解析结果。
    pub fn replace(
        &mut self,
        range: std::ops::Range<usize>,
        replacement: &str,
    ) -> Result<Option<AppliedEdit>, EditError> {
        let edit = self.buffer.replace(range, replacement)?;
        if let Some(edit) = &edit {
            self.sync.apply_edit(edit, &self.buffer);
        }
        Ok(edit)
    }

    pub fn insert_text(&mut self, text: &str) -> Option<AppliedEdit> {
        if text.is_empty() {
            return None;
        }
        let range = self.selection.range();
        let edit = self.replace(range.clone(), text).ok().flatten()?;
        self.selection
            .collapse_to(range.start + text.chars().count());
        self.desired_column = None;
        Some(edit)
    }

    /// 用新文本替换指定范围并把光标放到插入内容之后。
    pub fn replace_text(
        &mut self,
        range: std::ops::Range<usize>,
        replacement: &str,
    ) -> Option<AppliedEdit> {
        let start = range.start.min(self.buffer.len_chars());
        let end = range.end.min(self.buffer.len_chars()).max(start);
        let edit = self.replace(start..end, replacement).ok().flatten()?;
        self.selection
            .collapse_to(start + replacement.chars().count());
        self.desired_column = None;
        Some(edit)
    }

    pub fn backspace(&mut self) -> Option<AppliedEdit> {
        let range = if self.selection.is_empty() {
            let cursor = self.selection.cursor();
            let previous = selection::cursor_left(&self.buffer, cursor);
            previous..cursor
        } else {
            self.selection.range()
        };
        if range.is_empty() {
            return None;
        }
        let edit = self.replace(range.clone(), "").ok().flatten()?;
        self.selection.collapse_to(range.start);
        self.desired_column = None;
        Some(edit)
    }

    pub fn delete_forward(&mut self) -> Option<AppliedEdit> {
        let range = if self.selection.is_empty() {
            let cursor = self.selection.cursor();
            let next = selection::cursor_right(&self.buffer, cursor);
            cursor..next
        } else {
            self.selection.range()
        };
        if range.is_empty() {
            return None;
        }
        let edit = self.replace(range.clone(), "").ok().flatten()?;
        self.selection.collapse_to(range.start);
        self.desired_column = None;
        Some(edit)
    }

    pub fn insert_newline(&mut self) -> Option<AppliedEdit> {
        self.end_typing_group();
        if self.config.smart_lists
            && let Some(edit) = self.smart_list_newline()
        {
            return Some(edit);
        }
        self.insert_text("\n")
    }

    pub fn end_typing_group(&mut self) {
        self.buffer.end_typing_group();
    }

    pub fn undo(&mut self) -> Option<AppliedEdit> {
        let edit = self.buffer.undo()?;
        self.sync.apply_edit(&edit, &self.buffer);
        self.selection.collapse_to(edit.start);
        self.desired_column = None;
        Some(edit)
    }

    pub fn redo(&mut self) -> Option<AppliedEdit> {
        let edit = self.buffer.redo()?;
        self.sync.apply_edit(&edit, &self.buffer);
        let end = edit.start + edit.inserted.chars().count();
        self.selection.collapse_to(end);
        self.desired_column = None;
        Some(edit)
    }

    pub fn move_left(&mut self, extend: bool) {
        self.selection.move_horizontal(&self.buffer, false, extend);
        self.desired_column = None;
    }

    pub fn move_right(&mut self, extend: bool) {
        self.selection.move_horizontal(&self.buffer, true, extend);
        self.desired_column = None;
    }

    pub fn move_up(&mut self, extend: bool) {
        let column = self
            .selection
            .move_vertical(&self.buffer, false, extend, self.desired_column);
        self.desired_column = Some(column);
    }

    pub fn move_down(&mut self, extend: bool) {
        let column = self
            .selection
            .move_vertical(&self.buffer, true, extend, self.desired_column);
        self.desired_column = Some(column);
    }

    pub fn move_to_line_start(&mut self, extend: bool) {
        self.selection.move_to_line_start(&self.buffer, extend);
        self.desired_column = None;
    }

    pub fn move_to_line_end(&mut self, extend: bool) {
        self.selection.move_to_line_end(&self.buffer, extend);
        self.desired_column = None;
    }

    pub fn select_all(&mut self) {
        self.selection.select_all(self.buffer.len_chars());
        self.desired_column = None;
    }

    pub fn set_cursor(&mut self, position: usize) {
        let position = position.min(self.buffer.len_chars());
        self.selection.collapse_to(position);
        self.desired_column = None;
    }

    pub fn select_to(&mut self, position: usize) {
        let position = position.min(self.buffer.len_chars());
        self.selection.extend_to(position);
        self.desired_column = None;
    }

    pub fn selected_text(&self) -> Option<String> {
        let range = self.selection.range();
        if range.is_empty() {
            None
        } else {
            Some(self.buffer.slice(range))
        }
    }

    pub fn select_range(&mut self, range: std::ops::Range<usize>) {
        let end = range.end.min(self.buffer.len_chars());
        let start = range.start.min(end);
        self.selection = Selection::new(start, end);
        self.desired_column = None;
    }

    pub fn needs_full_parse(&self) -> bool {
        self.sync.needs_full_parse()
    }

    /// 接收后台完整解析结果；版本过期时丢弃。
    pub fn accept_full_parse(&mut self, version: u64, document: Document) -> bool {
        self.sync.accept_full_parse(document, version, &self.buffer)
    }
}
