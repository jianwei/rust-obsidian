use editor::{EditConfig, Editor, transform_heading};

fn selected(editor: &Editor, text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let range = editor.selection().range();
    chars[range].iter().collect()
}

#[test]
fn toggle_bold_wraps_and_unwraps_selection() {
    let mut editor = Editor::new("hello world");
    editor.select_range(0..5);
    editor.toggle_bold().unwrap();
    assert_eq!(editor.text(), "**hello** world");
    assert_eq!(selected(&editor, &editor.text()), "hello");

    editor.toggle_bold().unwrap();
    assert_eq!(editor.text(), "hello world");
    assert_eq!(selected(&editor, &editor.text()), "hello");
}

#[test]
fn toggle_wrap_unwraps_when_selection_is_already_surrounded() {
    let mut editor = Editor::new("**bold**");
    editor.select_range(0..8);
    editor.toggle_bold().unwrap();
    assert_eq!(editor.text(), "bold");
    assert_eq!(selected(&editor, &editor.text()), "bold");

    let mut inner = Editor::new("**bold**");
    inner.select_range(2..6);
    inner.toggle_bold().unwrap();
    assert_eq!(inner.text(), "bold");
}

#[test]
fn toggle_wrap_with_empty_selection_inserts_marker_pair() {
    let mut editor = Editor::new("ab");
    editor.set_cursor(1);
    editor.toggle_bold().unwrap();
    assert_eq!(editor.text(), "a****b");
    assert_eq!(editor.selection().cursor(), 3);
}

#[test]
fn toggle_markers_for_italic_strike_highlight_and_code() {
    for (method, marker) in [
        (Editor::toggle_italic as fn(&mut Editor) -> Option<editor::AppliedEdit>, "*"),
        (Editor::toggle_strikethrough, "~~"),
        (Editor::toggle_highlight, "=="),
        (Editor::toggle_inline_code, "`"),
    ] {
        let mut editor = Editor::new("text");
        editor.select_range(0..4);
        method(&mut editor).unwrap();
        assert_eq!(editor.text(), format!("{marker}text{marker}"));
    }
}

#[test]
fn set_heading_adds_changes_and_removes_prefix() {
    let mut editor = Editor::new("标题\n#标签");
    editor.set_cursor(0);
    editor.set_heading(Some(2)).unwrap();
    assert_eq!(editor.text().lines().next(), Some("## 标题"));

    editor.set_cursor(2);
    editor.set_heading(Some(3)).unwrap();
    assert_eq!(editor.text().lines().next(), Some("### 标题"));

    editor.set_cursor(0);
    editor.set_heading(None).unwrap();
    assert_eq!(editor.text().lines().next(), Some("标题"));

    let transformed = transform_heading("  ## 旧标题", Some(1));
    assert_eq!(transformed, "  # 旧标题");
    assert_eq!(transform_heading("## 标题", None), "标题");
    assert_eq!(transform_heading("#标签", Some(2)), "## #标签");
}

#[test]
fn set_heading_applies_to_all_selected_lines() {
    let mut editor = Editor::new("第一行\n第二行");
    editor.select_all();
    editor.set_heading(Some(2)).unwrap();
    assert_eq!(editor.text(), "## 第一行\n## 第二行");
}

#[test]
fn toggle_quote_adds_and_removes_quote_prefix() {
    let mut editor = Editor::new("引用");
    editor.set_cursor(0);
    editor.toggle_quote().unwrap();
    assert_eq!(editor.text(), "> 引用");

    editor.select_all();
    editor.toggle_quote().unwrap();
    assert_eq!(editor.text(), "引用");
}

#[test]
fn toggle_bullet_list_converts_selected_lines_both_ways() {
    let mut editor = Editor::new("甲\n乙");
    editor.select_all();
    editor.toggle_bullet_list().unwrap();
    assert_eq!(editor.text(), "- 甲\n- 乙");

    editor.select_all();
    editor.toggle_bullet_list().unwrap();
    assert_eq!(editor.text(), "甲\n乙");
}

#[test]
fn toggle_numbered_list_assigns_incrementing_numbers_and_removes() {
    let mut editor = Editor::new("甲\n乙\n丙");
    editor.select_all();
    editor.toggle_numbered_list().unwrap();
    assert_eq!(editor.text(), "1. 甲\n2. 乙\n3. 丙");

    editor.select_all();
    editor.toggle_numbered_list().unwrap();
    assert_eq!(editor.text(), "甲\n乙\n丙");
}

#[test]
fn toggle_task_list_adds_checkbox_and_strips_it_back() {
    let mut editor = Editor::new("待办\n另一项");
    editor.select_all();
    editor.toggle_task_list().unwrap();
    assert_eq!(editor.text(), "- [ ] 待办\n- [ ] 另一项");

    editor.select_all();
    editor.toggle_task_list().unwrap();
    assert_eq!(editor.text(), "待办\n另一项");
}

#[test]
fn list_toggles_preserve_indentation() {
    let mut editor = Editor::new("  - 项");
    editor.set_cursor(4);
    editor.toggle_numbered_list().unwrap();
    assert_eq!(editor.text(), "  1. 项");
}

#[test]
fn insert_callout_prepends_template_before_current_line() {
    let mut editor = Editor::new("提示内容");
    editor.set_cursor(2);
    editor.insert_callout("warning").unwrap();
    assert_eq!(editor.text(), "> [!warning]\n> 提示内容");
    assert_eq!(editor.selection().cursor(), "> [!warning]\n> ".chars().count());

    let mut empty_kind = Editor::new("");
    empty_kind.insert_callout("  ").unwrap();
    assert_eq!(empty_kind.text(), "> [!note]\n> ");
}

#[test]
fn indent_and_outdent_lines_with_spaces() {
    let mut editor = Editor::new("甲\n乙");
    editor.select_all();
    editor.indent_lines().unwrap();
    assert_eq!(editor.text(), "    甲\n    乙");

    editor.select_all();
    editor.outdent_lines().unwrap();
    assert_eq!(editor.text(), "甲\n乙");
}

#[test]
fn indent_and_outdent_lines_with_tabs_and_tab_size() {
    let mut editor = Editor::new("甲");
    editor.set_config(EditConfig {
        indent_with_tabs: true,
        ..EditConfig::default()
    });
    editor.indent_lines().unwrap();
    assert_eq!(editor.text(), "\t甲");
    editor.outdent_lines().unwrap();
    assert_eq!(editor.text(), "甲");

    let mut spaces = Editor::new("   甲");
    spaces.set_config(EditConfig {
        tab_size: 2,
        ..EditConfig::default()
    });
    spaces.outdent_lines().unwrap();
    assert_eq!(spaces.text(), " 甲");
}

#[test]
fn smart_newline_continues_bullet_task_and_ordered_lists() {
    let mut editor = Editor::new("- 项目");
    editor.set_cursor(editor.text().chars().count());
    editor.insert_newline();
    assert_eq!(editor.text(), "- 项目\n- ");
    assert_eq!(editor.selection().cursor(), 7);

    let mut task = Editor::new("- [ ] 任务");
    task.set_cursor(task.text().chars().count());
    task.insert_newline();
    assert_eq!(task.text(), "- [ ] 任务\n- [ ] ");

    let mut ordered = Editor::new("3. 第三项");
    ordered.set_cursor(ordered.text().chars().count());
    ordered.insert_newline();
    assert_eq!(ordered.text(), "3. 第三项\n4. ");

    let mut nested = Editor::new("  - 子项");
    nested.set_cursor(nested.text().chars().count());
    nested.insert_newline();
    assert_eq!(nested.text(), "  - 子项\n  - ");
}

#[test]
fn smart_newline_exits_empty_list_item() {
    let mut editor = Editor::new("- ");
    editor.set_cursor(2);
    editor.insert_newline();
    assert_eq!(editor.text(), "");
    assert_eq!(editor.selection().cursor(), 0);
}

#[test]
fn smart_newline_falls_back_to_plain_newline_outside_lists() {
    let mut editor = Editor::new("普通段落");
    editor.set_cursor(editor.text().chars().count());
    editor.insert_newline();
    assert_eq!(editor.text(), "普通段落\n");
}

#[test]
fn smart_lists_can_be_disabled() {
    let mut editor = Editor::new("- 项目");
    editor.set_config(EditConfig {
        smart_lists: false,
        ..EditConfig::default()
    });
    editor.set_cursor(editor.text().chars().count());
    editor.insert_newline();
    assert_eq!(editor.text(), "- 项目\n");
}

#[test]
fn auto_pair_inserts_matching_closer_and_moves_cursor_between() {
    let mut editor = Editor::new("");
    editor.insert_char_auto_paired('(').unwrap();
    assert_eq!(editor.text(), "()");
    assert_eq!(editor.selection().cursor(), 1);
}

#[test]
fn auto_pair_skips_over_existing_closer() {
    let mut editor = Editor::new("");
    editor.insert_char_auto_paired('"').unwrap();
    assert_eq!(editor.text(), "\"\"");
    assert_eq!(editor.selection().cursor(), 1);
    assert!(editor.insert_char_auto_paired('"').is_none());
    assert_eq!(editor.text(), "\"\"");
    assert_eq!(editor.selection().cursor(), 2);
}

#[test]
fn auto_pair_wraps_selection() {
    let mut editor = Editor::new("abc");
    editor.select_range(0..3);
    editor.insert_char_auto_paired('[').unwrap();
    assert_eq!(editor.text(), "[abc]");
    assert_eq!(selected(&editor, &editor.text()), "abc");
}

#[test]
fn auto_pair_can_be_disabled_and_passes_through_plain_characters() {
    let mut editor = Editor::new("");
    editor.set_config(EditConfig {
        auto_pair: false,
        ..EditConfig::default()
    });
    editor.insert_char_auto_paired('(').unwrap();
    assert_eq!(editor.text(), "(");

    let mut plain = Editor::new("");
    plain.insert_char_auto_paired('a').unwrap();
    assert_eq!(plain.text(), "a");
}

#[test]
fn default_config_matches_obsidian_defaults() {
    let config = EditConfig::default();
    assert!(!config.indent_with_tabs);
    assert_eq!(config.tab_size, 4);
    assert!(config.smart_lists);
    assert!(config.auto_pair);
    assert_eq!(config.indent_unit(), "    ");
}
