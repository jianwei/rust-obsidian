use std::collections::HashSet;

use rust_obsidian::commands::{
    BUILTIN_COMMANDS, Hotkey, Keymap, Modifiers, command, default_hotkeys,
    parse_obsidian_hotkeys, search_commands,
};
use serde_json::json;

#[test]
fn builtin_command_ids_are_unique_and_discoverable() {
    let mut ids = HashSet::new();
    for spec in BUILTIN_COMMANDS {
        assert!(!spec.title.is_empty());
        assert!(!spec.category.is_empty());
        assert!(ids.insert(spec.id), "重复命令 id：{}", spec.id);
        assert_eq!(command(spec.id).map(|found| found.id), Some(spec.id));
    }
    assert!(command("不存在:command").is_none());
}

#[test]
fn default_hotkeys_resolve_to_existing_commands() {
    let keymap = Keymap::new(default_hotkeys(), Vec::new());
    assert_eq!(
        keymap.resolve(&Hotkey::new(Modifiers::PRIMARY, "s")),
        Some("app:save")
    );
    assert_eq!(
        keymap.resolve(&Hotkey::new(Modifiers::PRIMARY, "2")),
        Some("app:view-reading")
    );
    assert_eq!(
        keymap.resolve(&Hotkey::new(Modifiers::PRIMARY.with_shift(), "o")),
        Some("app:open-vault")
    );
    assert!(keymap.conflicts().is_empty());
    for (id, _) in default_hotkeys() {
        assert!(command(id).is_some(), "默认键位引用了未知命令 {id}");
    }
}

#[test]
fn user_overrides_replace_defaults_and_can_add_bindings() {
    let overrides = vec![
        ("app:save".to_owned(), vec![Hotkey::new(Modifiers::PRIMARY, "p")]),
        (
            "editor:toggle-highlight".to_owned(),
            vec![Hotkey::new(Modifiers::PRIMARY.with_shift(), "h")],
        ),
    ];
    let keymap = Keymap::new(default_hotkeys(), overrides);
    assert_eq!(
        keymap.resolve(&Hotkey::new(Modifiers::PRIMARY, "s")),
        None
    );
    assert_eq!(
        keymap.resolve(&Hotkey::new(Modifiers::PRIMARY, "p")),
        Some("app:save")
    );
    assert_eq!(
        keymap.resolve(&Hotkey::new(Modifiers::PRIMARY.with_shift(), "h")),
        Some("editor:toggle-highlight")
    );
    assert_eq!(
        keymap.resolve(&Hotkey::new(Modifiers::PRIMARY, "b")),
        Some("editor:toggle-bold")
    );
}

#[test]
fn keymap_reports_conflicting_bindings() {
    let mut keymap = Keymap::default();
    let hotkey = Hotkey::new(Modifiers::PRIMARY, "k");
    keymap.bind("app:save", hotkey.clone());
    keymap.bind("app:open-file", hotkey.clone());
    let conflicts = keymap.conflicts();
    assert_eq!(conflicts.len(), 1);
    assert_eq!(conflicts[0].0, hotkey);
    assert_eq!(
        conflicts[0].1,
        vec!["app:open-file".to_owned(), "app:save".to_owned()]
    );
}

#[test]
fn parses_obsidian_hotkeys_json() {
    let json = json!({
        "app:save": [
            { "modifiers": ["Mod", "Shift"], "key": "S" },
            { "modifiers": ["Alt"], "key": "ArrowUp" }
        ],
        "editor:toggle-bold": [
            { "modifiers": ["Mod"], "key": "" }
        ],
        "editor:toggle-italic": [
            { "modifiers": ["Ctrl", "Alt"], "key": "I" }
        ]
    });
    let parsed = parse_obsidian_hotkeys(&json).unwrap();
    let save = parsed
        .iter()
        .find(|(id, _)| id == "app:save")
        .expect("包含 save");
    assert_eq!(save.1.len(), 2);
    assert_eq!(
        save.1[0],
        Hotkey::new(Modifiers::PRIMARY.with_shift(), "s")
    );
    assert_eq!(
        save.1[1],
        Hotkey {
            modifiers: Modifiers {
                primary: false,
                shift: false,
                alt: true,
            },
            key: "arrowup".to_owned(),
        }
    );
    let bold = parsed
        .iter()
        .find(|(id, _)| id == "editor:toggle-bold")
        .unwrap();
    assert!(bold.1.is_empty());
    let italic = parsed
        .iter()
        .find(|(id, _)| id == "editor:toggle-italic")
        .unwrap();
    assert_eq!(
        italic.1[0],
        Hotkey::new(Modifiers::PRIMARY.with_alt(), "i")
    );
}

#[test]
fn invalid_obsidian_hotkeys_shape_returns_error() {
    assert!(parse_obsidian_hotkeys(&json!([])).is_err());
    assert!(parse_obsidian_hotkeys(&json!({"app:save": "Mod+S"})).is_err());
}

#[test]
fn command_palette_filters_by_title_category_and_id() {
    let all = search_commands(BUILTIN_COMMANDS, "");
    assert_eq!(all.len(), BUILTIN_COMMANDS.len());

    let bold = search_commands(BUILTIN_COMMANDS, "粗体");
    assert_eq!(bold[0].id, "editor:toggle-bold");

    let editor = search_commands(BUILTIN_COMMANDS, "编辑器 粗体");
    assert_eq!(editor.len(), 1);
    assert_eq!(editor[0].id, "editor:toggle-bold");

    let by_id = search_commands(BUILTIN_COMMANDS, "editor:indent");
    assert_eq!(by_id[0].id, "editor:indent");

    assert!(search_commands(BUILTIN_COMMANDS, "不存在的命令").is_empty());
}

#[test]
fn command_palette_ranks_exact_and_prefix_matches_first() {
    let exact = search_commands(BUILTIN_COMMANDS, "源码模式");
    assert_eq!(exact[0].id, "app:view-source");
    let prefix = search_commands(BUILTIN_COMMANDS, "打开");
    assert!(prefix.len() >= 3);
    assert!(prefix.iter().all(|command| command.title.starts_with("打开")));
}
