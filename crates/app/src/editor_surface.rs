use std::ops::Range;

use editor::preview::{
    PreviewItem, PreviewLine, PreviewRun, PreviewStyle, build_preview_items, build_preview_line,
};
use editor::{AppliedEdit, Editor, ViewMode};
use gpui::{
    App, Bounds, ClipboardItem, Context, CursorStyle, Element, ElementId, ElementInputHandler,
    Entity, EntityInputHandler, FocusHandle, Focusable, Font, FontStyle, FontWeight,
    GlobalElementId, Hsla, InspectorElementId, LayoutId, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, PaintQuad, Pixels, Point, ScrollDelta, ScrollEvent, ShapedLine,
    StrikethroughStyle, Style, TextAlign, TextRun, TextStyle, UTF16Selection, UnderlineStyle,
    WeakEntity, Window, actions, div, fill, point, prelude::*, px, relative, size,
};

use crate::theme::Palette;
use crate::workspace::Workspace;

const PADDING_X: f32 = 24.;
const PADDING_Y: f32 = 16.;

actions!(
    note_editor,
    [
        EditorBackspace,
        EditorDelete,
        EditorLeft,
        EditorRight,
        EditorUp,
        EditorDown,
        EditorSelectLeft,
        EditorSelectRight,
        EditorSelectUp,
        EditorSelectDown,
        EditorSelectAll,
        EditorHome,
        EditorEnd,
        EditorEnter,
        EditorPaste,
        EditorCut,
        EditorCopy,
        EditorUndo,
        EditorRedo,
        EditorToggleBold,
        EditorToggleItalic,
        EditorToggleStrikethrough,
        EditorToggleHighlight,
        EditorToggleInlineCode,
        EditorToggleBlockquote,
        EditorToggleBulletList,
        EditorToggleNumberedList,
        EditorToggleChecklist,
        EditorIndent,
        EditorOutdent,
        EditorInsertCallout,
    ]
);

/// 原始行内字符边界与显示文本字符边界的双向映射。
#[derive(Debug, Clone)]
pub struct LineMapping {
    pub original_to_display: Vec<usize>,
    pub display_to_original: Vec<usize>,
    pub display_char_len: usize,
}

impl LineMapping {
    pub fn identity(len: usize) -> Self {
        Self {
            original_to_display: (0..=len).collect(),
            display_to_original: (0..=len).collect(),
            display_char_len: len,
        }
    }

    pub fn from_preview(preview: &PreviewLine) -> Self {
        Self {
            original_to_display: preview.original_to_display.clone(),
            display_to_original: preview.display_to_original.clone(),
            display_char_len: preview.text.chars().count(),
        }
    }

    pub fn display_index(&self, original: usize) -> usize {
        self.original_to_display
            .get(original)
            .copied()
            .unwrap_or(self.display_char_len)
            .min(self.display_char_len)
    }

    pub fn original_index(&self, display: usize) -> usize {
        self.display_to_original
            .get(display)
            .copied()
            .unwrap_or_else(|| self.original_to_display.len().saturating_sub(1))
    }
}

#[derive(Clone)]
pub struct SurfaceLine {
    pub index: usize,
    pub shaped: ShapedLine,
    pub mapping: LineMapping,
}

/// 可见行的排版缓存，用于鼠标定位与输入法候选框定位。
pub struct SurfaceLayout {
    pub content_origin: Point<Pixels>,
    pub line_height: Pixels,
    pub first_line: usize,
    pub lines: Vec<SurfaceLine>,
}

pub struct EditorSurface {
    editor: Editor,
    focus_handle: FocusHandle,
    workspace: WeakEntity<Workspace>,
    marked_range: Option<Range<usize>>,
    scroll_top: f32,
    scroll_left: f32,
    is_selecting: bool,
    last_layout: Option<SurfaceLayout>,
    preview_items: Option<(u64, Vec<PreviewItem>)>,
}

impl EditorSurface {
    pub fn new(editor: Editor, workspace: WeakEntity<Workspace>, cx: &mut Context<Self>) -> Self {
        Self {
            editor,
            focus_handle: cx.focus_handle(),
            workspace,
            marked_range: None,
            scroll_top: 0.,
            scroll_left: 0.,
            is_selecting: false,
            last_layout: None,
            preview_items: None,
        }
    }

    pub fn editor(&self) -> &Editor {
        &self.editor
    }

    pub fn mode(&self) -> ViewMode {
        self.editor.mode()
    }

    pub fn set_mode(&mut self, mode: ViewMode, cx: &mut Context<Self>) {
        self.editor.set_mode(mode);
        cx.notify();
    }

    pub fn mark_saved(&mut self) {
        self.editor.mark_saved();
    }

    pub fn accept_full_parse(&mut self, version: u64, document: markdown::Document) -> bool {
        self.editor.accept_full_parse(version, document)
    }

    pub fn focus(&self, window: &mut Window, cx: &mut App) {
        window.focus(&self.focus_handle, cx);
    }

    /// 从大纲、反向链接或 WikiLink 跳转后移动光标；下一次渲染时聚焦编辑器。
    pub fn set_cursor_from_jump(&mut self, position: usize, cx: &mut Context<Self>) {
        self.editor.end_typing_group();
        self.editor.set_cursor(position);
        cx.notify();
    }

    pub fn replace_editor(&mut self, editor: Editor, cx: &mut Context<Self>) {
        self.editor = editor;
        self.marked_range = None;
        self.scroll_top = 0.;
        self.scroll_left = 0.;
        self.last_layout = None;
        self.preview_items = None;
        cx.notify();
    }

    fn notify_workspace(&self, cx: &mut Context<Self>) {
        let _ = self
            .workspace
            .update(cx, |workspace, cx| workspace.on_editor_changed(cx));
    }

    fn after_edit(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        edit: Option<AppliedEdit>,
    ) {
        if edit.is_some() {
            self.notify_workspace(cx);
        }
        window.notify_text_input_changed(&self.focus_handle);
        window.notify_text_selection_changed(&self.focus_handle);
        cx.notify();
    }

    fn utf16_to_char(&self, offset: usize) -> usize {
        self.editor.buffer().utf16_to_char(offset)
    }

    fn char_to_utf16(&self, offset: usize) -> usize {
        self.editor.buffer().char_to_utf16(offset)
    }

    fn char_range_from_utf16(&self, range: &Range<usize>) -> Range<usize> {
        self.utf16_to_char(range.start)..self.utf16_to_char(range.end)
    }

    fn char_range_to_utf16(&self, range: &Range<usize>) -> Range<usize> {
        self.char_to_utf16(range.start)..self.char_to_utf16(range.end)
    }
}

impl EditorSurface {
    fn clamp_char_range(&self, range: Range<usize>) -> Range<usize> {
        let len = self.editor.buffer().len_chars();
        let start = range.start.min(len);
        let end = range.end.min(len).max(start);
        start..end
    }

    fn char_index_for_point(&self, position: Point<Pixels>) -> Option<usize> {
        let layout = self.last_layout.as_ref()?;
        let buffer = self.editor.buffer();
        let relative_y = (position.y - layout.content_origin.y).as_f32();
        let line_offset = (relative_y / layout.line_height.as_f32()).floor();
        if line_offset < 0. {
            return Some(buffer.line_start(layout.first_line));
        }
        let target_line = layout.first_line + line_offset as usize;
        let entry = layout.lines.iter().find(|line| line.index == target_line);
        let line = match entry {
            Some(line) => line,
            None => {
                let last = layout.lines.last()?;
                return Some(buffer.line_end(last.index));
            }
        };
        let local_x = position.x - layout.content_origin.x;
        let byte_index = line.shaped.closest_index_for_x(local_x);
        let display_chars = line.shaped.text[..byte_index.min(line.shaped.text.len())]
            .chars()
            .count()
            .min(line.mapping.display_char_len);
        let original_local = line.mapping.original_index(display_chars);
        let line_start = buffer.line_start(line.index);
        let line_end = buffer.line_end(line.index);
        Some((line_start + original_local).min(line_end))
    }
}

impl EntityInputHandler for EditorSurface {
    fn text_for_range(
        &mut self,
        range_utf16: Range<usize>,
        actual_range: &mut Option<Range<usize>>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<String> {
        let range = self.clamp_char_range(self.char_range_from_utf16(&range_utf16));
        actual_range.replace(self.char_range_to_utf16(&range));
        Some(self.editor.buffer().slice(range))
    }

    fn selected_text_range(
        &mut self,
        _ignore_disabled_input: bool,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        let selection = self.editor.selection();
        Some(UTF16Selection {
            range: self.char_range_to_utf16(&selection.range()),
            reversed: selection.anchor() > selection.head(),
        })
    }

    fn set_selected_text_range(
        &mut self,
        range_utf16: Range<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range = self.clamp_char_range(self.char_range_from_utf16(&range_utf16));
        self.editor.select_range(range);
        window.notify_text_selection_changed(&self.focus_handle);
        cx.notify();
    }

    fn text_length_utf16(
        &mut self,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<usize> {
        Some(self.editor.buffer().utf16_len())
    }

    fn marked_text_range(
        &self,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Range<usize>> {
        self.marked_range
            .as_ref()
            .map(|range| self.char_range_to_utf16(range))
    }

    fn unmark_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.marked_range = None;
        window.notify_text_input_changed(&self.focus_handle);
        cx.notify();
    }

    fn replace_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let plain_typing = range_utf16.is_none();
        let range = range_utf16
            .map(|range| self.clamp_char_range(self.char_range_from_utf16(&range)))
            .or_else(|| self.marked_range.clone())
            .unwrap_or_else(|| self.editor.selection().range());
        let edit = if plain_typing && self.marked_range.is_none() && new_text.chars().count() == 1
        {
            let ch = new_text.chars().next().expect("单字符");
            self.editor.insert_char_auto_paired(ch)
        } else {
            self.editor.replace_text(range, new_text)
        };
        self.marked_range = None;
        self.after_edit(window, cx, edit);
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        new_selected_range_utf16: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range = range_utf16
            .map(|range| self.clamp_char_range(self.char_range_from_utf16(&range)))
            .or_else(|| self.marked_range.clone())
            .unwrap_or_else(|| self.editor.selection().range());
        let start = range.start;
        let edit = self.editor.replace_text(range, new_text);
        let inserted_chars = new_text.chars().count();
        self.marked_range = if new_text.is_empty() {
            None
        } else {
            Some(start..start + inserted_chars)
        };
        if let Some(selected) = new_selected_range_utf16 {
            let local_start = utf16_offset_to_char(new_text, selected.start);
            let local_end = utf16_offset_to_char(new_text, selected.end).max(local_start);
            self.editor
                .select_range(start + local_start..start + local_end);
        }
        self.after_edit(window, cx, edit);
    }

    fn bounds_for_range(
        &mut self,
        range_utf16: Range<usize>,
        _element_bounds: Bounds<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let layout = self.last_layout.as_ref()?;
        let range = self.clamp_char_range(self.char_range_from_utf16(&range_utf16));
        let buffer = self.editor.buffer();
        let start_line = buffer.line_of(range.start);
        let entry = layout.lines.iter().find(|line| line.index == start_line)?;
        let line_start = buffer.line_start(start_line);
        let start_local = range.start.saturating_sub(line_start);
        let end_local = range
            .end
            .min(buffer.line_end(start_line))
            .saturating_sub(line_start);
        let shaped = &entry.shaped;
        let start_byte = char_to_byte_index(&shaped.text, entry.mapping.display_index(start_local));
        let end_byte = char_to_byte_index(&shaped.text, entry.mapping.display_index(end_local));
        let left = layout.content_origin.x + shaped.x_for_index(start_byte.min(shaped.text.len()));
        let right = layout.content_origin.x + shaped.x_for_index(end_byte.min(shaped.text.len()));
        let top = layout.content_origin.y
            + layout.line_height * (start_line.saturating_sub(layout.first_line)) as f32;
        let bottom = top + layout.line_height;
        Some(Bounds::from_corners(
            point(left, top),
            point(right.max(left + px(1.)), bottom),
        ))
    }

    fn character_index_for_point(
        &mut self,
        position: Point<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<usize> {
        self.char_index_for_point(position)
            .map(|index| self.char_to_utf16(index))
    }
}

pub fn utf16_offset_to_char(text: &str, utf16_offset: usize) -> usize {
    let mut utf16_seen = 0;
    for (char_index, ch) in text.chars().enumerate() {
        if utf16_seen >= utf16_offset {
            return char_index;
        }
        utf16_seen += ch.len_utf16();
    }
    text.chars().count()
}

impl EditorSurface {
    fn backspace(&mut self, _: &EditorBackspace, window: &mut Window, cx: &mut Context<Self>) {
        let edit = self.editor.backspace();
        self.marked_range = None;
        self.after_edit(window, cx, edit);
    }

    fn delete(&mut self, _: &EditorDelete, window: &mut Window, cx: &mut Context<Self>) {
        let edit = self.editor.delete_forward();
        self.marked_range = None;
        self.after_edit(window, cx, edit);
    }

    fn enter(&mut self, _: &EditorEnter, window: &mut Window, cx: &mut Context<Self>) {
        let edit = self.editor.insert_newline();
        self.marked_range = None;
        self.after_edit(window, cx, edit);
    }

    fn apply_cursor_motion(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        motion: impl FnOnce(&mut Editor),
    ) {
        self.editor.end_typing_group();
        motion(&mut self.editor);
        window.notify_text_selection_changed(&self.focus_handle);
        cx.notify();
    }

    fn left(&mut self, _: &EditorLeft, window: &mut Window, cx: &mut Context<Self>) {
        self.apply_cursor_motion(window, cx, |editor| editor.move_left(false));
    }

    fn right(&mut self, _: &EditorRight, window: &mut Window, cx: &mut Context<Self>) {
        self.apply_cursor_motion(window, cx, |editor| editor.move_right(false));
    }

    fn up(&mut self, _: &EditorUp, window: &mut Window, cx: &mut Context<Self>) {
        self.apply_cursor_motion(window, cx, |editor| editor.move_up(false));
    }

    fn down(&mut self, _: &EditorDown, window: &mut Window, cx: &mut Context<Self>) {
        self.apply_cursor_motion(window, cx, |editor| editor.move_down(false));
    }

    fn select_left(&mut self, _: &EditorSelectLeft, window: &mut Window, cx: &mut Context<Self>) {
        self.apply_cursor_motion(window, cx, |editor| editor.move_left(true));
    }

    fn select_right(&mut self, _: &EditorSelectRight, window: &mut Window, cx: &mut Context<Self>) {
        self.apply_cursor_motion(window, cx, |editor| editor.move_right(true));
    }

    fn select_up(&mut self, _: &EditorSelectUp, window: &mut Window, cx: &mut Context<Self>) {
        self.apply_cursor_motion(window, cx, |editor| editor.move_up(true));
    }

    fn select_down(&mut self, _: &EditorSelectDown, window: &mut Window, cx: &mut Context<Self>) {
        self.apply_cursor_motion(window, cx, |editor| editor.move_down(true));
    }

    fn home(&mut self, _: &EditorHome, window: &mut Window, cx: &mut Context<Self>) {
        self.apply_cursor_motion(window, cx, |editor| editor.move_to_line_start(false));
    }

    fn end(&mut self, _: &EditorEnd, window: &mut Window, cx: &mut Context<Self>) {
        self.apply_cursor_motion(window, cx, |editor| editor.move_to_line_end(false));
    }

    fn select_all(&mut self, _: &EditorSelectAll, window: &mut Window, cx: &mut Context<Self>) {
        self.apply_cursor_motion(window, cx, |editor| editor.select_all());
    }

    fn copy(&mut self, _: &EditorCopy, _window: &mut Window, cx: &mut Context<Self>) {
        if let Some(text) = self.editor.selected_text() {
            cx.write_to_clipboard(ClipboardItem::new_string(text));
        }
    }

    fn cut(&mut self, _: &EditorCut, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(text) = self.editor.selected_text() {
            cx.write_to_clipboard(ClipboardItem::new_string(text));
            let edit = self.editor.backspace();
            self.marked_range = None;
            self.after_edit(window, cx, edit);
        }
    }

    fn paste(&mut self, _: &EditorPaste, window: &mut Window, cx: &mut Context<Self>) {
        let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) else {
            return;
        };
        let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
        let range = self.editor.selection().range();
        self.editor.end_typing_group();
        let edit = self.editor.replace_text(range, &normalized);
        self.marked_range = None;
        self.after_edit(window, cx, edit);
    }

    fn toggle_bold(&mut self, _: &EditorToggleBold, window: &mut Window, cx: &mut Context<Self>) {
        let edit = self.editor.toggle_bold();
        self.marked_range = None;
        self.after_edit(window, cx, edit);
    }

    fn toggle_italic(
        &mut self,
        _: &EditorToggleItalic,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let edit = self.editor.toggle_italic();
        self.marked_range = None;
        self.after_edit(window, cx, edit);
    }

    fn toggle_strikethrough(
        &mut self,
        _: &EditorToggleStrikethrough,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let edit = self.editor.toggle_strikethrough();
        self.marked_range = None;
        self.after_edit(window, cx, edit);
    }

    fn toggle_highlight(
        &mut self,
        _: &EditorToggleHighlight,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let edit = self.editor.toggle_highlight();
        self.marked_range = None;
        self.after_edit(window, cx, edit);
    }

    fn toggle_inline_code(
        &mut self,
        _: &EditorToggleInlineCode,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let edit = self.editor.toggle_inline_code();
        self.marked_range = None;
        self.after_edit(window, cx, edit);
    }

    fn toggle_blockquote(
        &mut self,
        _: &EditorToggleBlockquote,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let edit = self.editor.toggle_quote();
        self.marked_range = None;
        self.after_edit(window, cx, edit);
    }

    fn toggle_bullet_list(
        &mut self,
        _: &EditorToggleBulletList,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let edit = self.editor.toggle_bullet_list();
        self.marked_range = None;
        self.after_edit(window, cx, edit);
    }

    fn toggle_numbered_list(
        &mut self,
        _: &EditorToggleNumberedList,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let edit = self.editor.toggle_numbered_list();
        self.marked_range = None;
        self.after_edit(window, cx, edit);
    }

    fn toggle_checklist(
        &mut self,
        _: &EditorToggleChecklist,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let edit = self.editor.toggle_task_list();
        self.marked_range = None;
        self.after_edit(window, cx, edit);
    }

    fn indent(&mut self, _: &EditorIndent, window: &mut Window, cx: &mut Context<Self>) {
        let edit = self.editor.indent_lines();
        self.marked_range = None;
        self.after_edit(window, cx, edit);
    }

    fn outdent(&mut self, _: &EditorOutdent, window: &mut Window, cx: &mut Context<Self>) {
        let edit = self.editor.outdent_lines();
        self.marked_range = None;
        self.after_edit(window, cx, edit);
    }

    fn insert_callout(
        &mut self,
        _: &EditorInsertCallout,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let edit = self.editor.insert_callout("note");
        self.marked_range = None;
        self.after_edit(window, cx, edit);
    }

    fn undo(&mut self, _: &EditorUndo, window: &mut Window, cx: &mut Context<Self>) {
        let edit = self.editor.undo();
        self.marked_range = None;
        self.after_edit(window, cx, edit);
    }

    fn redo(&mut self, _: &EditorRedo, window: &mut Window, cx: &mut Context<Self>) {
        let edit = self.editor.redo();
        self.marked_range = None;
        self.after_edit(window, cx, edit);
    }

    fn try_open_wikilink(&self, char_index: usize, cx: &mut Context<Self>) -> bool {
        let buffer = self.editor.buffer();
        let line_index = buffer.line_of(char_index);
        let line_start = buffer.line_start(line_index);
        let line = buffer.line(line_index);
        let local = char_index.saturating_sub(line_start);
        let Some((_, link)) = markdown::wiki_link_at(&line, local) else {
            return false;
        };
        let target = link.target.clone();
        let heading = link.heading.clone();
        let _ = self.workspace.update(cx, |workspace, cx| {
            workspace.open_wikilink(&target, heading.as_deref(), cx);
        });
        true
    }

    fn on_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if event.button != MouseButton::Left {
            return;
        }
        window.focus(&self.focus_handle, cx);
        window.request_virtual_keyboard();
        self.editor.end_typing_group();
        let clicked = self.char_index_for_point(event.position);
        if (event.modifiers.platform || event.modifiers.control)
            && let Some(index) = clicked
            && self.try_open_wikilink(index, cx)
        {
            return;
        }
        self.is_selecting = true;
        if let Some(index) = clicked {
            if event.modifiers.shift {
                self.editor.select_to(index);
            } else {
                self.editor.set_cursor(index);
            }
            window.notify_text_selection_changed(&self.focus_handle);
        }
        cx.notify();
    }

    fn on_mouse_move(
        &mut self,
        event: &MouseMoveEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.is_selecting
            && let Some(index) = self.char_index_for_point(event.position)
        {
            self.editor.select_to(index);
            window.notify_text_selection_changed(&self.focus_handle);
            cx.notify();
        }
    }

    fn on_mouse_up(
        &mut self,
        _event: &MouseUpEvent,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) {
        self.is_selecting = false;
    }

    fn on_scroll_wheel(
        &mut self,
        event: &ScrollEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let delta = match event.delta {
            ScrollDelta::Pixels(delta) => delta,
            ScrollDelta::Lines(delta) => {
                let line_height = self
                    .last_layout
                    .as_ref()
                    .map(|layout| layout.line_height.as_f32())
                    .unwrap_or(22.);
                point(px(delta.x * 16.), px(delta.y * line_height))
            }
        };
        self.scroll_top = (self.scroll_top - delta.y.as_f32()).max(0.);
        self.scroll_left = (self.scroll_left - delta.x.as_f32()).max(0.);
        cx.notify();
    }
}

impl Focusable for EditorSurface {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

struct PrepaintState {
    lines: Vec<SurfaceLine>,
    origin: Point<Pixels>,
    line_height: Pixels,
    first_line: usize,
    selections: Vec<PaintQuad>,
    cursor: Option<PaintQuad>,
}

impl EditorSurface {
    fn compute_layout(&mut self, bounds: Bounds<Pixels>, window: &Window) -> PrepaintState {
        let style = window.text_style();
        let font_size = style.font_size.to_pixels(window.rem_size());
        let line_height = window.line_height();
        let line_height_px = line_height.as_f32();
        let viewport_width = (bounds.size.width.as_f32() - 2. * PADDING_X).max(1.);
        let viewport_height = (bounds.size.height.as_f32() - 2. * PADDING_Y).max(1.);

        let preview_active =
            self.editor.mode() == ViewMode::LivePreview && self.editor.is_document_current();
        if preview_active {
            let version = self.editor.document_version();
            if self.preview_items.as_ref().map(|(cached, _)| *cached) != Some(version) {
                let text = self.editor.text();
                let items = build_preview_items(&text, self.editor.document());
                self.preview_items = Some((version, items));
            }
        }
        let palette = Palette::for_appearance(window.appearance());
        let buffer = self.editor.buffer();
        let line_count = buffer.line_count();
        let selection = self.editor.selection();
        let selected = selection.range();
        let cursor = selection.head();
        let cursor_line = buffer.line_of(cursor);

        let cursor_top = cursor_line as f32 * line_height_px;
        if cursor_top < self.scroll_top {
            self.scroll_top = cursor_top;
        } else if cursor_top + line_height_px > self.scroll_top + viewport_height {
            self.scroll_top = cursor_top + line_height_px - viewport_height;
        }
        self.scroll_top = self.scroll_top.max(0.);

        let first_line = ((self.scroll_top / line_height_px).floor() as usize).min(line_count - 1);
        let visible_lines = (viewport_height / line_height_px).ceil() as usize + 1;
        let last_line = (first_line + visible_lines).min(line_count);

        let mut lines = Vec::with_capacity(last_line - first_line);
        for line_idx in first_line..last_line {
            let raw = buffer.line(line_idx);
            let original_chars = raw.chars().count();
            let (display_text, runs, mapping) = if preview_active {
                let items = self
                    .preview_items
                    .as_ref()
                    .map(|(_, items)| items.as_slice())
                    .unwrap_or(&[]);
                let preview = build_preview_line(&raw, buffer.line_start(line_idx), items, cursor);
                let mapping = LineMapping::from_preview(&preview);
                (preview.text, preview.runs, mapping)
            } else {
                (raw, Vec::new(), LineMapping::identity(original_chars))
            };
            let shaped = shape_line(window, display_text, font_size, &style, palette, &runs);
            lines.push(SurfaceLine {
                index: line_idx,
                shaped,
                mapping,
            });
        }

        let cursor_original_local = cursor
            .saturating_sub(buffer.line_start(cursor_line))
            .min(
                buffer
                    .line_end(cursor_line)
                    .saturating_sub(buffer.line_start(cursor_line)),
            );
        if let Some(line) = lines.iter().find(|line| line.index == cursor_line) {
            let display_local = line.mapping.display_index(cursor_original_local);
            let byte = char_to_byte_index(&line.shaped.text, display_local);
            let x = line.shaped.x_for_index(byte.min(line.shaped.text.len())).as_f32();
            if x < self.scroll_left {
                self.scroll_left = x;
            } else if x + 2. > self.scroll_left + viewport_width {
                self.scroll_left = x + 2. - viewport_width;
            }
            self.scroll_left = self.scroll_left.max(0.);
        }

        let origin = point(
            bounds.left() + px(PADDING_X - self.scroll_left),
            bounds.top() + px(PADDING_Y - self.scroll_top) + line_height * first_line,
        );

        let palette = Palette::for_appearance(window.appearance());
        let mut selections = Vec::new();
        for line in &lines {
            let line_idx = line.index;
            let shaped = &line.shaped;
            let line_start = buffer.line_start(line_idx);
            let line_end = buffer.line_end(line_idx);
            if selected.is_empty() || selected.end <= line_start || selected.start > line_end {
                continue;
            }
            let start_local = selected
                .start
                .saturating_sub(line_start)
                .min(line_end - line_start);
            let end_local = selected
                .end
                .saturating_sub(line_start)
                .min(line_end - line_start);
            let start_byte =
                char_to_byte_index(&shaped.text, line.mapping.display_index(start_local))
                    .min(shaped.text.len());
            let end_byte = char_to_byte_index(&shaped.text, line.mapping.display_index(end_local))
                .min(shaped.text.len());
            let mut x0 = shaped.x_for_index(start_byte);
            let mut x1 = shaped.x_for_index(end_byte);
            if selected.end > line_end {
                x1 += px(6.);
            }
            if x1 < x0 {
                std::mem::swap(&mut x0, &mut x1);
            }
            let y = origin.y + line_height * (line_idx - first_line) as f32;
            selections.push(fill(
                Bounds::new(
                    point(origin.x + x0, y),
                    size((x1 - x0).max(px(2.)), line_height),
                ),
                palette.selected,
            ));
        }

        let mut cursor_quad = None;
        if let Some(line) = lines.iter().find(|line| line.index == cursor_line) {
            let display_local = line.mapping.display_index(cursor_original_local);
            let byte = char_to_byte_index(&line.shaped.text, display_local)
                .min(line.shaped.text.len());
            let x = line.shaped.x_for_index(byte);
            let y = origin.y + line_height * (cursor_line - first_line) as f32;
            cursor_quad = Some(fill(
                Bounds::new(point(origin.x + x, y), size(px(2.), line_height)),
                style.color,
            ));
        }

        self.last_layout = Some(SurfaceLayout {
            content_origin: origin,
            line_height,
            first_line,
            lines: lines.clone(),
        });

        PrepaintState {
            lines,
            origin,
            line_height,
            first_line,
            selections,
            cursor: cursor_quad,
        }
    }
}

pub fn char_to_byte_index(text: &str, char_idx: usize) -> usize {
    text.char_indices()
        .nth(char_idx)
        .map(|(byte_index, _)| byte_index)
        .unwrap_or(text.len())
}

struct EditorElement {
    surface: Entity<EditorSurface>,
}

impl Element for EditorElement {
    type RequestLayoutState = ();
    type PrepaintState = PrepaintState;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        style.size.height = relative(1.).into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _state: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        let window_ref: &Window = window;
        self.surface.update(cx, |surface, _cx| {
            surface.compute_layout(bounds, window_ref)
        })
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _state: &mut Self::RequestLayoutState,
        prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let focus_handle = self.surface.read(cx).focus_handle.clone();
        window.handle_input(
            &focus_handle,
            ElementInputHandler::new(bounds, self.surface.clone()),
            cx,
        );
        for selection in prepaint.selections.drain(..) {
            window.paint_quad(selection);
        }
        for line in &prepaint.lines {
            let y =
                prepaint.origin.y + prepaint.line_height * (line.index - prepaint.first_line) as f32;
            let _ = line.shaped.paint(
                point(prepaint.origin.x, y),
                prepaint.line_height,
                TextAlign::Left,
                None,
                window,
                cx,
            );
        }
        if focus_handle.is_focused(window)
            && let Some(cursor) = prepaint.cursor.take()
        {
            window.paint_quad(cursor);
        }
    }
}

impl Render for EditorSurface {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = Palette::for_appearance(window.appearance());
        div()
            .size_full()
            .key_context("NoteEditor")
            .track_focus(&self.focus_handle)
            .cursor(CursorStyle::IBeam)
            .bg(palette.background)
            .text_color(palette.text)
            .font_family(monospace_font())
            .text_size(px(15.))
            .line_height(px(22.))
            .overflow_hidden()
            .on_action(cx.listener(Self::backspace))
            .on_action(cx.listener(Self::delete))
            .on_action(cx.listener(Self::enter))
            .on_action(cx.listener(Self::left))
            .on_action(cx.listener(Self::right))
            .on_action(cx.listener(Self::up))
            .on_action(cx.listener(Self::down))
            .on_action(cx.listener(Self::select_left))
            .on_action(cx.listener(Self::select_right))
            .on_action(cx.listener(Self::select_up))
            .on_action(cx.listener(Self::select_down))
            .on_action(cx.listener(Self::home))
            .on_action(cx.listener(Self::end))
            .on_action(cx.listener(Self::select_all))
            .on_action(cx.listener(Self::copy))
            .on_action(cx.listener(Self::cut))
            .on_action(cx.listener(Self::paste))
            .on_action(cx.listener(Self::undo))
            .on_action(cx.listener(Self::redo))
            .on_action(cx.listener(Self::toggle_bold))
            .on_action(cx.listener(Self::toggle_italic))
            .on_action(cx.listener(Self::toggle_strikethrough))
            .on_action(cx.listener(Self::toggle_highlight))
            .on_action(cx.listener(Self::toggle_inline_code))
            .on_action(cx.listener(Self::toggle_blockquote))
            .on_action(cx.listener(Self::toggle_bullet_list))
            .on_action(cx.listener(Self::toggle_numbered_list))
            .on_action(cx.listener(Self::toggle_checklist))
            .on_action(cx.listener(Self::indent))
            .on_action(cx.listener(Self::outdent))
            .on_action(cx.listener(Self::insert_callout))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::on_mouse_down))
            .on_mouse_move(cx.listener(Self::on_mouse_move))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_scroll(cx.listener(Self::on_scroll_wheel))
            .child(EditorElement {
                surface: cx.entity(),
            })
    }
}

fn monospace_font() -> &'static str {
    #[cfg(target_os = "macos")]
    {
        "Menlo"
    }
    #[cfg(not(target_os = "macos"))]
    {
        "Consolas"
    }
}

fn shape_line(
    window: &Window,
    text: String,
    font_size: Pixels,
    style: &TextStyle,
    palette: Palette,
    runs: &[PreviewRun],
) -> ShapedLine {
    if text.is_empty() {
        return ShapedLine::default();
    }
    let font = style.font();
    let text_runs = build_text_runs(&text, &font, style.color, palette, runs);
    window
        .text_system()
        .shape_line(text.into(), font_size, &text_runs, None)
}

fn build_text_runs(
    text: &str,
    base_font: &Font,
    base_color: Hsla,
    palette: Palette,
    runs: &[PreviewRun],
) -> Vec<TextRun> {
    let char_len = text.chars().count();
    if char_len == 0 {
        return Vec::new();
    }
    let mut segments: Vec<(Range<usize>, PreviewStyle)> = Vec::new();
    let mut cursor = 0;
    for run in runs {
        let start = run.range.start.min(char_len);
        let end = run.range.end.min(char_len);
        if start > cursor {
            segments.push((cursor..start, PreviewStyle::default()));
        }
        if end > start {
            segments.push((start..end, run.style));
            cursor = end;
        }
    }
    if cursor < char_len {
        segments.push((cursor..char_len, PreviewStyle::default()));
    }
    segments
        .into_iter()
        .filter_map(|(range, style)| text_run(text, base_font, base_color, palette, range, style))
        .collect()
}

fn text_run(
    text: &str,
    base_font: &Font,
    base_color: Hsla,
    palette: Palette,
    range: Range<usize>,
    style: PreviewStyle,
) -> Option<TextRun> {
    let start_byte = char_to_byte_index(text, range.start);
    let end_byte = char_to_byte_index(text, range.end);
    if end_byte <= start_byte {
        return None;
    }
    let mut font = base_font.clone();
    if style.strong || style.heading > 0 {
        font.weight = FontWeight::BOLD;
    }
    if style.emphasis {
        font.style = FontStyle::Italic;
    }
    Some(TextRun {
        len: end_byte - start_byte,
        font,
        color: if style.link {
            palette.accent
        } else {
            base_color
        },
        background_color: style.code.then_some(palette.code_background),
        underline: style.link.then_some(UnderlineStyle {
            thickness: px(1.),
            color: Some(palette.accent),
            wavy: false,
        }),
        strikethrough: style.strikethrough.then_some(StrikethroughStyle {
            thickness: px(1.),
            color: None,
        }),
    })
}
