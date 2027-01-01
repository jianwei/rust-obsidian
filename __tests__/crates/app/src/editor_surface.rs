use editor::preview::{build_preview_items, build_preview_line};
use markdown::parse;
use rust_obsidian::editor_surface::{LineMapping, char_to_byte_index, utf16_offset_to_char};

#[test]
fn identity_mapping_is_bijective_and_clamps_overflow() {
    let mapping = LineMapping::identity(3);
    for index in 0..=3 {
        assert_eq!(mapping.display_index(index), index);
        assert_eq!(mapping.original_index(index), index);
    }
    assert_eq!(mapping.display_index(10), 3);
    assert_eq!(mapping.original_index(10), 3);
}

#[test]
fn mapping_built_from_preview_skips_hidden_markers() {
    let source = "a **b** c";
    let document = parse(source);
    let items = build_preview_items(source, &document);
    let line = build_preview_line(source, 0, &items, 0);
    assert_eq!(line.text, "a b c");

    let mapping = LineMapping::from_preview(&line);
    assert_eq!(mapping.display_char_len, 5);
    assert_eq!(mapping.display_index(4), 2);
    assert_eq!(mapping.original_index(3), 7);
    assert_eq!(mapping.display_index(99), 5);
}

#[test]
fn utf16_offset_conversion_handles_ascii_and_overflow() {
    assert_eq!(utf16_offset_to_char("abc", 0), 0);
    assert_eq!(utf16_offset_to_char("abc", 2), 2);
    assert_eq!(utf16_offset_to_char("abc", 3), 3);
    assert_eq!(utf16_offset_to_char("abc", 99), 3);
    assert_eq!(utf16_offset_to_char("", 0), 0);
}

#[test]
fn utf16_offset_conversion_handles_surrogate_pairs() {
    assert_eq!(utf16_offset_to_char("a🙂b", 0), 0);
    assert_eq!(utf16_offset_to_char("a🙂b", 1), 1);
    assert_eq!(utf16_offset_to_char("a🙂b", 3), 2);
    assert_eq!(utf16_offset_to_char("a🙂b", 4), 3);
}

#[test]
fn char_to_byte_index_maps_multibyte_text() {
    assert_eq!(char_to_byte_index("a你b", 0), 0);
    assert_eq!(char_to_byte_index("a你b", 1), 1);
    assert_eq!(char_to_byte_index("a你b", 2), 4);
    assert_eq!(char_to_byte_index("a你b", 3), 5);
    assert_eq!(char_to_byte_index("a你b", 99), 5);
    assert_eq!(char_to_byte_index("", 0), 0);
}
