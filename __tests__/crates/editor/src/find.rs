use editor::{Editor, FindOptions, find_matches};

fn ranges(text: &str, query: &str, options: FindOptions) -> Vec<(usize, usize)> {
    find_matches(text, query, options)
        .unwrap()
        .into_iter()
        .map(|range| (range.start, range.end))
        .collect()
}

fn selected(editor: &Editor, text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let range = editor.selection().range();
    chars[range].iter().collect()
}

#[test]
fn literal_find_is_case_insensitive_by_default_and_respects_option() {
    assert_eq!(
        ranges("Hello hello HELLO", "hello", FindOptions::default()),
        vec![(0, 5), (6, 11), (12, 17)]
    );
    assert_eq!(
        ranges(
            "Hello hello HELLO",
            "hello",
            FindOptions {
                case_sensitive: true,
                ..FindOptions::default()
            }
        ),
        vec![(6, 11)]
    );
}

#[test]
fn literal_find_returns_character_ranges_for_unicode() {
    assert_eq!(
        ranges("你好，世界，你好", "你好", FindOptions::default()),
        vec![(0, 2), (6, 8)]
    );
    assert_eq!(
        ranges("Äpfel äpfel", "äpfel", FindOptions::default()),
        vec![(0, 5), (6, 11)]
    );
}

#[test]
fn whole_word_filters_partial_matches() {
    assert_eq!(
        ranges(
            "cat category cat_1 concat cat",
            "cat",
            FindOptions {
                whole_word: true,
                ..FindOptions::default()
            }
        ),
        vec![(0, 3), (26, 29)]
    );
}

#[test]
fn regex_find_supports_patterns_and_case_option() {
    let options = FindOptions {
        use_regex: true,
        ..FindOptions::default()
    };
    assert_eq!(ranges("a1 b22 c333", "[a-z]\\d+", options), vec![(0, 2), (3, 6), (7, 11)]);
    assert_eq!(
        ranges(
            "Foo foo",
            "Foo",
            FindOptions {
                use_regex: true,
                case_sensitive: true,
                whole_word: false
            }
        ),
        vec![(0, 3)]
    );
    assert_eq!(
        ranges(
            "Foo foo",
            "Foo",
            FindOptions {
                use_regex: true,
                ..FindOptions::default()
            }
        ),
        vec![(0, 3), (4, 7)]
    );
}

#[test]
fn regex_skips_empty_matches_and_reports_invalid_patterns() {
    let options = FindOptions {
        use_regex: true,
        ..FindOptions::default()
    };
    assert_eq!(ranges("ab", "x*", options), Vec::<(usize, usize)>::new());
    assert!(find_matches("abc", "(", options).is_err());
}

#[test]
fn empty_query_or_empty_text_has_no_matches() {
    assert_eq!(ranges("abc", "", FindOptions::default()), vec![]);
    assert_eq!(ranges("", "abc", FindOptions::default()), vec![]);
}

#[test]
fn editor_select_next_match_moves_forward_and_wraps() {
    let mut editor = Editor::new("one two one two");
    editor.set_cursor(0);
    let first = editor
        .select_next_match("two", FindOptions::default(), true)
        .unwrap()
        .unwrap();
    assert_eq!(first, 4..7);
    assert_eq!(selected(&editor, "one two one two"), "two");

    let second = editor
        .select_next_match("two", FindOptions::default(), true)
        .unwrap()
        .unwrap();
    assert_eq!(second, 12..15);

    let wrapped = editor
        .select_next_match("two", FindOptions::default(), true)
        .unwrap()
        .unwrap();
    assert_eq!(wrapped, 4..7);
}

#[test]
fn editor_select_next_match_moves_backward_and_wraps() {
    let mut editor = Editor::new("one two one two");
    editor.set_cursor(editor.text().chars().count());
    let last = editor
        .select_next_match("two", FindOptions::default(), false)
        .unwrap()
        .unwrap();
    assert_eq!(last, 12..15);

    let earlier = editor
        .select_next_match("two", FindOptions::default(), false)
        .unwrap()
        .unwrap();
    assert_eq!(earlier, 4..7);
}

#[test]
fn editor_select_next_match_returns_none_when_nothing_matches() {
    let mut editor = Editor::new("abc");
    assert_eq!(
        editor
            .select_next_match("zzz", FindOptions::default(), true)
            .unwrap(),
        None
    );
}

#[test]
fn replace_all_replaces_every_match_in_one_edit() {
    let mut editor = Editor::new("foo bar foo baz foo");
    let count = editor
        .replace_all("foo", "X", FindOptions::default())
        .unwrap();
    assert_eq!(count, 3);
    assert_eq!(editor.text(), "X bar X baz X");

    editor.undo().unwrap();
    assert_eq!(editor.text(), "foo bar foo baz foo");
}

#[test]
fn replace_all_returns_zero_when_nothing_matches() {
    let mut editor = Editor::new("abc");
    let before = editor.revision();
    assert_eq!(
        editor
            .replace_all("zzz", "X", FindOptions::default())
            .unwrap(),
        0
    );
    assert_eq!(editor.revision(), before);
    assert_eq!(editor.text(), "abc");
}

#[test]
fn replace_all_supports_regex_replacement_text() {
    let mut editor = Editor::new("a1 b22");
    let count = editor
        .replace_all(
            "[a-z]\\d+",
            "N",
            FindOptions {
                use_regex: true,
                ..FindOptions::default()
            },
        )
        .unwrap();
    assert_eq!(count, 2);
    assert_eq!(editor.text(), "N N");
}

#[test]
fn replace_all_with_same_text_is_noop() {
    let mut editor = Editor::new("aaa");
    let before = editor.revision();
    let count = editor
        .replace_all("a", "a", FindOptions::default())
        .unwrap();
    assert_eq!(count, 0);
    assert_eq!(editor.revision(), before);
}
