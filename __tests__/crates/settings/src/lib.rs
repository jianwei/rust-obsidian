use std::fs;
use std::path::{Path, PathBuf};

use settings::{
    AppDirs, Draft, GlobalSettings, MAX_RECENT_VAULTS, VaultState, load, save, vault_id,
};

#[test]
fn settings_live_outside_vault() {
    let data = tempfile::tempdir().unwrap();
    let vault = tempfile::tempdir().unwrap();
    let dirs = AppDirs::new(data.path().join("app-data"));
    let mut settings = GlobalSettings::default();
    settings.remember_vault(vault.path());

    save(&dirs.global_settings_path(), &settings).unwrap();
    save(
        &dirs.vault_state_path(vault.path()),
        &VaultState {
            last_opened_note: Some(PathBuf::from("笔记.md")),
        },
    )
    .unwrap();

    assert_eq!(fs::read_dir(vault.path()).unwrap().count(), 0);
    let loaded: GlobalSettings = load(&dirs.global_settings_path());
    assert_eq!(loaded, settings);
}

#[test]
fn missing_or_corrupt_settings_fall_back_to_default() {
    let data = tempfile::tempdir().unwrap();
    let dirs = AppDirs::new(data.path());
    let missing: GlobalSettings = load(&dirs.global_settings_path());
    assert_eq!(missing, GlobalSettings::default());

    fs::write(dirs.global_settings_path(), "{ 不是合法 JSON").unwrap();
    let corrupt: GlobalSettings = load(&dirs.global_settings_path());
    assert_eq!(corrupt, GlobalSettings::default());
}

#[test]
fn remember_vault_moves_to_front_and_caps_history() {
    let mut settings = GlobalSettings::default();
    for index in 0..12 {
        settings.remember_vault(Path::new(&format!("/vaults/{index}")));
    }
    settings.remember_vault(Path::new("/vaults/5"));

    assert_eq!(settings.recent_vaults.len(), MAX_RECENT_VAULTS);
    assert_eq!(settings.recent_vaults[0], PathBuf::from("/vaults/5"));
    assert_eq!(
        settings
            .recent_vaults
            .iter()
            .filter(|path| path.ends_with("5"))
            .count(),
        1
    );
}

#[test]
fn draft_round_trips_and_is_isolated_per_note() {
    let data = tempfile::tempdir().unwrap();
    let dirs = AppDirs::new(data.path());
    let note = PathBuf::from("/vault/甲.md");
    let draft = Draft {
        note_path: note.clone(),
        text: "未保存内容".to_owned(),
        base_hash: 7,
        base_len: 12,
    };
    dirs.save_draft(&draft).unwrap();

    assert_eq!(dirs.load_draft(&note), Some(draft));
    assert_eq!(dirs.load_draft(Path::new("/vault/乙.md")), None);

    dirs.clear_draft(&note).unwrap();
    assert_eq!(dirs.load_draft(&note), None);
    dirs.clear_draft(&note).unwrap();
}

#[test]
fn vault_state_is_isolated_per_vault() {
    let dirs = AppDirs::new(Path::new("/tmp/app-data"));
    assert_ne!(
        dirs.vault_state_path(Path::new("/vaults/甲")),
        dirs.vault_state_path(Path::new("/vaults/乙"))
    );
    assert_eq!(vault_id(Path::new("/vaults/甲")).len(), 16);
}

#[test]
fn app_directories_keep_all_files_under_data_dir() {
    let dirs = AppDirs::new(Path::new("/data/rust-obsidian"));
    assert_eq!(dirs.data_dir(), Path::new("/data/rust-obsidian"));
    assert_eq!(
        dirs.global_settings_path(),
        PathBuf::from("/data/rust-obsidian/settings.json")
    );
    assert!(
        dirs.vault_state_path(Path::new("/vaults/甲"))
            .starts_with("/data/rust-obsidian/vaults")
    );
    assert!(
        dirs.draft_path(Path::new("/vaults/甲/笔记.md"))
            .starts_with("/data/rust-obsidian/drafts")
    );
}

#[test]
fn save_creates_missing_parent_directories_and_leaves_no_temporary_file() {
    let data = tempfile::tempdir().unwrap();
    let path = data.path().join("嵌套/目录/settings.json");
    save(&path, &GlobalSettings::default()).unwrap();

    assert!(path.is_file());
    let entries: Vec<_> = fs::read_dir(path.parent().unwrap())
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    assert_eq!(entries, vec![std::ffi::OsString::from("settings.json")]);
}

#[test]
fn save_overwrites_previous_value_atomically() {
    let data = tempfile::tempdir().unwrap();
    let path = data.path().join("settings.json");
    let first = GlobalSettings {
        recent_vaults: vec![PathBuf::from("/vaults/旧")],
    };
    let second = GlobalSettings {
        recent_vaults: vec![PathBuf::from("/vaults/新")],
    };
    save(&path, &first).unwrap();
    save(&path, &second).unwrap();

    let loaded: GlobalSettings = load(&path);
    assert_eq!(loaded, second);
}

#[test]
fn draft_saved_under_another_note_is_ignored_when_loading() {
    let data = tempfile::tempdir().unwrap();
    let dirs = AppDirs::new(data.path());
    let note_a = PathBuf::from("/vault/甲.md");
    let note_b = PathBuf::from("/vault/乙.md");
    let draft_for_a = Draft {
        note_path: note_a.clone(),
        text: "甲的内容".to_owned(),
        ..Draft::default()
    };
    save(&dirs.draft_path(&note_b), &draft_for_a).unwrap();

    assert_eq!(dirs.load_draft(&note_b), None);
    assert_eq!(dirs.load_draft(&note_a), None);
}

#[test]
fn vault_state_round_trips_and_missing_file_falls_back() {
    let data = tempfile::tempdir().unwrap();
    let dirs = AppDirs::new(data.path());
    let state_path = dirs.vault_state_path(Path::new("/vaults/甲"));
    let missing: VaultState = load(&state_path);
    assert_eq!(missing, VaultState::default());

    let state = VaultState {
        last_opened_note: Some(PathBuf::from("子目录/笔记.md")),
    };
    save(&state_path, &state).unwrap();
    let loaded: VaultState = load(&state_path);
    assert_eq!(loaded, state);
}

#[test]
fn vault_id_is_deterministic_and_distinguishes_paths() {
    assert_eq!(
        vault_id(Path::new("/vaults/甲")),
        vault_id(Path::new("/vaults/甲"))
    );
    assert_ne!(
        vault_id(Path::new("/vaults/甲")),
        vault_id(Path::new("/vaults/乙"))
    );
}
