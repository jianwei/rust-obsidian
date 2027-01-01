use editor::{EditError, Editor, ViewMode};

#[test]
fn empty_insert_is_noop() {
    let mut editor = Editor::new("内容");
    assert!(editor.insert_text("").is_none());
    assert_eq!(editor.text(), "内容");
    assert!(!editor.is_dirty());
}

#[test]
fn replace_text_clamps_range_and_places_cursor_after_insert() {
    let mut editor = Editor::new("abc");
    let edit = editor.replace_text(1..99, "XY").unwrap();
    assert_eq!(edit.inserted, "XY");
    assert_eq!(editor.text(), "aXY");
    assert_eq!(editor.selection().cursor(), 3);
}

#[test]
fn replace_out_of_bounds_returns_error_and_keeps_content() {
    let mut editor = Editor::new("abc");
    assert!(matches!(
        editor.replace(0..5, "x"),
        Err(EditError::RangeOutOfBounds { .. })
    ));
    assert_eq!(editor.text(), "abc");
}

#[test]
fn backspace_deletes_selection_or_previous_grapheme() {
    let mut editor = Editor::new("abcdef");
    editor.select_range(1..4);
    editor.backspace().unwrap();
    assert_eq!(editor.text(), "aef");
    assert_eq!(editor.selection().cursor(), 1);

    editor.set_cursor(0);
    assert!(editor.backspace().is_none());
    assert_eq!(editor.text(), "aef");
}

#[test]
fn delete_forward_removes_selection_or_next_character() {
    let mut editor = Editor::new("abcdef");
    editor.select_range(1..3);
    editor.delete_forward().unwrap();
    assert_eq!(editor.text(), "adef");

    editor.set_cursor(editor.text().chars().count());
    assert!(editor.delete_forward().is_none());
    assert_eq!(editor.text(), "adef");
}

#[test]
fn select_to_select_all_and_selected_text_agree() {
    let mut editor = Editor::new("hello world");
    editor.set_cursor(2);
    editor.select_to(5);
    assert_eq!(editor.selected_text().as_deref(), Some("llo"));
    editor.select_all();
    assert_eq!(editor.selected_text().as_deref(), Some("hello world"));
    editor.set_cursor(3);
    assert_eq!(editor.selected_text(), None);
}

#[test]
fn cursor_and_selection_positions_clamp_to_buffer_length() {
    let mut editor = Editor::new("abc");
    editor.set_cursor(99);
    assert_eq!(editor.selection().cursor(), 3);
    editor.select_range(2..99);
    assert_eq!(editor.selection().range(), 2..3);
    let reversed = std::ops::Range { start: 5, end: 2 };
    editor.select_range(reversed);
    assert_eq!(editor.selection().range(), 2..2);
}

#[test]
fn line_start_and_end_moves_target_current_line() {
    let mut editor = Editor::new("第一行\n第二行");
    editor.set_cursor(4);
    editor.move_to_line_start(false);
    assert_eq!(editor.selection().cursor(), 4);
    editor.move_to_line_end(false);
    assert_eq!(editor.selection().cursor(), 7);
}

#[test]
fn horizontal_and_vertical_moves_do_not_change_text() {
    let mut editor = Editor::new("甲乙\n丙丁");
    editor.set_cursor(0);
    editor.move_right(true);
    editor.move_down(true);
    assert_eq!(editor.selection().range(), 0..4);
    assert_eq!(editor.text(), "甲乙\n丙丁");
    editor.move_left(true);
    assert_eq!(editor.selection().range(), 0..3);
    editor.move_up(false);
    assert_eq!(editor.selection().cursor(), 0);
}

#[test]
fn undo_and_redo_return_none_without_history() {
    let mut editor = Editor::new("内容");
    assert!(editor.undo().is_none());
    assert!(editor.redo().is_none());
    assert_eq!(editor.text(), "内容");
}

#[test]
fn document_version_advances_with_each_edit() {
    let mut editor = Editor::new("段落");
    let before = editor.document_version();
    editor.set_cursor(2);
    editor.insert_text("新");
    assert!(editor.document_version() > before);
}

#[test]
fn mode_changes_do_not_mark_editor_dirty() {
    let mut editor = Editor::new("内容");
    editor.set_mode(ViewMode::LivePreview);
    editor.set_mode(ViewMode::Reading);
    assert_eq!(editor.mode(), ViewMode::Reading);
    assert!(!editor.is_dirty());
}
