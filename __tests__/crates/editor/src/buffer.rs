use editor::{Buffer, EditError, MAX_HISTORY};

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

#[test]
fn utf16_conversions_clamp_out_of_range_offsets() {
    let buffer = Buffer::new("ab");
    assert_eq!(buffer.utf16_to_char(99), buffer.len_chars());
    assert_eq!(buffer.char_to_utf16(99), buffer.utf16_len());
}

#[test]
fn slice_and_len_chars_use_character_indexes() {
    let buffer = Buffer::new("你好世界");
    assert_eq!(buffer.len_chars(), 4);
    assert_eq!(buffer.slice(1..3), "好世");
    assert!(buffer.slice(0..0).is_empty());
}

#[test]
fn line_start_and_end_exclude_line_breaks() {
    let buffer = Buffer::new("abc\ndef");
    assert_eq!(buffer.line_count(), 2);
    assert_eq!(buffer.line_start(0), 0);
    assert_eq!(buffer.line_end(0), 3);
    assert_eq!(buffer.line_start(1), 4);
    assert_eq!(buffer.line_end(1), 7);
}

#[test]
fn undo_and_redo_are_unavailable_without_history() {
    let mut buffer = Buffer::new("内容");
    assert!(!buffer.can_undo());
    assert!(!buffer.can_redo());
    assert!(buffer.undo().is_none());
    assert!(buffer.redo().is_none());
}

#[test]
fn mark_modified_marks_clean_buffer_dirty() {
    let mut buffer = Buffer::new("内容");
    assert!(!buffer.is_dirty());
    buffer.mark_modified();
    assert!(buffer.is_dirty());
    buffer.mark_saved();
    assert!(!buffer.is_dirty());
}
