use editor::{
    Buffer, Selection, column_of, cursor_left, cursor_right, cursor_vertical,
};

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

#[test]
fn cursor_moves_stop_at_buffer_edges() {
    let buffer = Buffer::new("甲\n乙");
    assert_eq!(cursor_left(&buffer, 0), 0);
    assert_eq!(cursor_right(&buffer, buffer.len_chars()), buffer.len_chars());
    assert_eq!(cursor_left(&buffer, 2), 1);
    assert_eq!(cursor_right(&buffer, 1), 2);
}

#[test]
fn vertical_moves_stay_in_place_at_first_and_last_line() {
    let buffer = Buffer::new("第一行\n第二行");
    assert_eq!(cursor_vertical(&buffer, 1, false, 1), (1, 1));
    let last_line_start = buffer.line_start(1);
    assert_eq!(
        cursor_vertical(&buffer, last_line_start + 1, true, 1),
        (last_line_start + 1, 1)
    );
}

#[test]
fn column_of_clamps_to_line_content_end() {
    let buffer = Buffer::new("短\n更长的行");
    assert_eq!(column_of(&buffer, 1), 1);
    assert_eq!(column_of(&buffer, buffer.len_chars()), 4);
}

#[test]
fn selection_range_is_ordered_and_clamps_to_length() {
    let mut selection = Selection::new(4, 1);
    assert_eq!(selection.range(), 1..4);
    assert!(!selection.is_empty());
    selection.extend_to(8);
    assert_eq!(selection.range(), 4..8);
    assert_eq!(selection.anchor(), 4);
    selection.clamp(5);
    assert_eq!(selection.anchor(), 4);
    assert_eq!(selection.head(), 5);
}

#[test]
fn select_all_covers_entire_buffer_and_extends_line_selection() {
    let buffer = Buffer::new("一行\n二行");
    let mut selection = Selection::at(1);
    selection.select_all(buffer.len_chars());
    assert_eq!(selection.range(), 0..buffer.len_chars());

    let mut line_selection = Selection::at(0);
    line_selection.move_to_line_end(&buffer, true);
    assert_eq!(line_selection.range(), 0..2);
}
