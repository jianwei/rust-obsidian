use editor::Editor;

#[test]
fn insert_replaces_selection_and_moves_cursor() {
    let mut editor = Editor::new("hello world");
    editor.select_range(6..11);
    editor.insert_text("rust");

    assert_eq!(editor.text(), "hello rust");
    assert_eq!(editor.selection().cursor(), 10);
    assert!(editor.is_dirty());
}

#[test]
fn typing_single_characters_undo_together() {
    let mut editor = Editor::new("");
    for ch in "笔记a".chars() {
        editor.insert_text(&ch.to_string());
    }
    assert_eq!(editor.text(), "笔记a");

    editor.undo().unwrap();
    assert_eq!(editor.text(), "");
    assert_eq!(editor.selection().cursor(), 0);
}

#[test]
fn newline_breaks_undo_group_and_backspace_joins_lines() {
    let mut editor = Editor::new("第一行");
    editor.move_to_line_end(false);
    editor.insert_newline();
    editor.insert_text("第二行");
    assert_eq!(editor.text(), "第一行\n第二行");

    editor.backspace();
    assert_eq!(editor.text(), "第一行\n第二");
    editor.backspace();
    assert_eq!(editor.text(), "第一行\n第");
    editor.move_to_line_start(false);
    editor.backspace();
    assert_eq!(editor.text(), "第一行第");

    editor.undo().unwrap();
    assert_eq!(editor.text(), "第一行\n第");
}

#[test]
fn delete_forward_removes_line_break_at_line_end() {
    let mut editor = Editor::new("上\n下");
    editor.set_cursor(1);
    editor.delete_forward();
    assert_eq!(editor.text(), "上下");
}

#[test]
fn vertical_movement_keeps_column_across_short_line() {
    let mut editor = Editor::new("第一行内容\n短\n更长的第三行");
    editor.set_cursor(4);
    editor.move_down(false);
    assert_eq!(editor.selection().cursor(), 7);
    editor.move_down(false);
    assert_eq!(editor.selection().cursor(), 12);
    editor.move_up(false);
    assert_eq!(editor.selection().cursor(), 7);
}

#[test]
fn shift_movement_extends_selection_and_copy_returns_range() {
    let mut editor = Editor::new("abcdef");
    editor.set_cursor(1);
    editor.move_right(true);
    editor.move_right(true);
    assert_eq!(editor.selected_text().as_deref(), Some("bc"));

    editor.insert_text("X");
    assert_eq!(editor.text(), "aXdef");
}

#[test]
fn redo_after_undo_restores_text() {
    let mut editor = Editor::new("abc");
    editor.set_cursor(3);
    editor.insert_text("d");
    editor.undo().unwrap();
    assert_eq!(editor.text(), "abc");
    editor.redo().unwrap();
    assert_eq!(editor.text(), "abcd");
    assert_eq!(editor.selection().cursor(), 4);
}

#[test]
fn mode_switches_without_touching_text() {
    let mut editor = Editor::new("# 标题");
    assert_eq!(editor.mode(), editor::ViewMode::Source);
    editor.set_mode(editor::ViewMode::Reading);
    assert_eq!(editor.mode(), editor::ViewMode::Reading);
    assert_eq!(editor.text(), "# 标题");
}

#[test]
fn crlf_text_keeps_line_motion_consistent() {
    let mut editor = Editor::new("甲\r\n乙\r\n丙");
    editor.move_down(false);
    assert_eq!(editor.selection().cursor(), 3);
    editor.move_down(false);
    assert_eq!(editor.selection().cursor(), 6);
    editor.move_to_line_start(false);
    assert_eq!(editor.selection().cursor(), 6);
}

#[test]
fn draft_editor_starts_dirty_and_clears_after_mark_saved() {
    let mut editor = Editor::new_modified("恢复的草稿");
    assert!(editor.is_dirty());
    editor.mark_saved();
    assert!(!editor.is_dirty());
    assert_eq!(editor.selection().cursor(), 0);
}
