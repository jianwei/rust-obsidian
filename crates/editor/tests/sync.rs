use editor::Editor;

fn char_index_of(text: &str, needle: &str) -> usize {
    let byte_index = text.find(needle).expect("测试文本应包含目标片段");
    text[..byte_index].chars().count()
}

fn settle(editor: &mut Editor) {
    if editor.needs_full_parse() {
        let version = editor.revision();
        let document = markdown::parse(&editor.text());
        assert!(editor.accept_full_parse(version, document));
    }
    assert!(editor.is_document_current());
    assert_eq!(editor.document(), &markdown::parse(&editor.text()));
}

#[test]
fn paragraph_edit_updates_layout_without_full_reparse() {
    let mut editor = Editor::new("# 标题\n\n第一段正文。\n\n> 引用块\n- 列表项\n");
    editor.set_cursor(char_index_of(&editor.text(), "正文"));
    editor.insert_text("新");
    assert!(!editor.needs_full_parse());
    assert!(editor.is_document_current());
    assert_eq!(editor.document(), &markdown::parse(&editor.text()));
}

#[test]
fn setext_underline_turns_paragraph_into_heading_locally() {
    let mut editor = Editor::new("标题\n\n第二段\n");
    let end_of_first = 2;
    editor.set_cursor(end_of_first);
    editor.insert_text("\n===");
    settle(&mut editor);
    assert_eq!(editor.document(), &markdown::parse(&editor.text()));
    assert!(matches!(
        editor.document().blocks[0],
        markdown::Block::Heading { level: 1, .. }
    ));
}

#[test]
fn line_shifts_propagate_to_following_complex_blocks() {
    let mut editor = Editor::new("开头段落\n\n> 引用第一行\n> 引用第二行\n\n- 甲\n  - 乙\n");
    editor.set_cursor(2);
    editor.insert_text("\n\n插入的段落");
    settle(&mut editor);
    assert_eq!(editor.document(), &markdown::parse(&editor.text()));
}

#[test]
fn deleting_entire_paragraph_removes_block() {
    let mut editor = Editor::new("第一段\n\n第二段\n");
    editor.select_range(0..3);
    editor.backspace();
    settle(&mut editor);
    assert_eq!(editor.document(), &markdown::parse(&editor.text()));
    assert_eq!(editor.document().blocks.len(), 1);
}

#[test]
fn edits_inside_code_fence_or_list_queue_full_parse() {
    for source in ["```rust\nfn main() {}\n```\n", "- 项目一\n- 项目二\n"] {
        let mut editor = Editor::new(source);
        let needle = if source.contains("项目") {
            "项目"
        } else {
            "main"
        };
        let position = char_index_of(source, needle);
        editor.set_cursor(position);
        editor.insert_text("改");
        assert!(editor.needs_full_parse());
        settle(&mut editor);
    }
}

#[test]
fn front_matter_and_reference_definitions_force_full_parse() {
    let mut editor = Editor::new("---\ntitle: 测试\n---\n\n正文\n");
    let position = char_index_of(&editor.text(), "测试");
    editor.set_cursor(position);
    editor.insert_text("新");
    assert!(editor.needs_full_parse());
    settle(&mut editor);

    let mut editor = Editor::new("正文引用 [链接][id]\n\n[id]: https://example.com\n");
    editor.set_cursor(0);
    editor.insert_text("前");
    assert!(editor.needs_full_parse());
    settle(&mut editor);
}

#[test]
fn inserting_reference_definition_falls_back_to_full_parse() {
    let mut editor = Editor::new("一段普通正文\n");
    editor.set_cursor(0);
    editor.insert_text("[a]: https://example.com\n");
    assert!(editor.needs_full_parse());
    settle(&mut editor);
}

#[test]
fn stale_full_parse_result_is_rejected() {
    let mut editor = Editor::new("- 列表\n");
    editor.set_cursor(1);
    editor.insert_text("a");
    assert!(editor.needs_full_parse());

    let stale_version = editor.revision();
    let stale_text = editor.text();
    editor.insert_text("b");
    let current_version = editor.revision();
    assert_ne!(stale_version, current_version);

    let stale_document = markdown::parse(&stale_text);
    assert!(!editor.accept_full_parse(stale_version, stale_document));
    assert!(editor.needs_full_parse());

    let current = markdown::parse(&editor.text());
    assert!(editor.accept_full_parse(current_version, current));
    assert!(!editor.needs_full_parse());
    assert_eq!(editor.document(), &markdown::parse(&editor.text()));
}

#[test]
fn undo_and_redo_resync_document() {
    let mut editor = Editor::new("第一段\n\n第二段\n");
    editor.set_cursor(1);
    editor.insert_text("修改");
    assert_eq!(editor.document(), &markdown::parse(&editor.text()));

    editor.undo().unwrap();
    settle(&mut editor);
    editor.redo().unwrap();
    settle(&mut editor);
    assert_eq!(editor.document(), &markdown::parse(&editor.text()));
}

#[test]
fn multi_line_paste_across_blocks_equals_full_parse_after_settling() {
    let mut editor = Editor::new("第一段\n\n第二段\n");
    editor.select_range(0..3);
    editor.insert_text("新一\n\n新二\n\n新三");
    settle(&mut editor);
    assert_eq!(editor.document(), &markdown::parse(&editor.text()));
    assert_eq!(editor.document().blocks.len(), 4);
}

#[test]
fn edit_turning_paragraph_into_list_falls_back_and_matches_full_parse() {
    let mut editor = Editor::new("普通段落\n\n后续段落\n");
    editor.set_cursor(0);
    editor.insert_text("- ");
    settle(&mut editor);
    assert!(matches!(
        editor.document().blocks[0],
        markdown::Block::List { .. }
    ));
    assert_eq!(editor.document(), &markdown::parse(&editor.text()));
}

#[test]
fn appending_at_end_of_last_block_without_trailing_newline_stays_consistent() {
    let mut editor = Editor::new("# 标题\n\n最后一段");
    let end = editor.text().chars().count();
    editor.set_cursor(end);
    editor.insert_text("续写");
    assert!(!editor.needs_full_parse());
    assert_eq!(editor.document(), &markdown::parse(&editor.text()));
}
