use std::fs;
use std::path::Path;

use serde_json::json;
use tempfile::tempdir;
use vault::{ObsidianConfigError, VaultRoot, is_whitelisted_config};

fn vault() -> (tempfile::TempDir, VaultRoot) {
    let dir = tempdir().unwrap();
    let vault = VaultRoot::open(dir.path()).unwrap();
    (dir, vault)
}

#[test]
fn whitelist_accepts_only_known_config_files_and_css_locations() {
    for allowed in [
        "app.json",
        "appearance.json",
        "hotkeys.json",
        "core-plugins.json",
        "workspace.json",
        "snippets/custom.css",
        "themes/MyTheme/theme.css",
    ] {
        assert!(is_whitelisted_config(Path::new(allowed)), "{allowed}");
    }
    for denied in [
        "",
        "plugins/manifest.json",
        "plugins/obsidian-git/main.js",
        "snippets/nested/a.css",
        "snippets/a.txt",
        "themes/MyTheme/other.css",
        "themes/theme.css",
        "../app.json",
        "snippets/../app.json",
        "/etc/passwd",
        "sub/app.json",
        "app.json/extra",
    ] {
        assert!(!is_whitelisted_config(Path::new(denied)), "{denied}");
    }
}

#[test]
fn missing_config_returns_none() {
    let (_dir, vault) = vault();
    assert_eq!(vault.read_obsidian_json(Path::new("app.json")).unwrap(), None);
    assert_eq!(vault.read_obsidian_text(Path::new("appearance.json")).unwrap(), None);
}

#[test]
fn json_config_round_trips_and_creates_obsidian_directory() {
    let (dir, vault) = vault();
    let value = json!({
        "theme": "obsidian",
        "accentColor": "#123456",
        "enabledCssSnippets": ["custom"]
    });
    vault
        .write_obsidian_json(Path::new("appearance.json"), &value)
        .unwrap();

    assert!(dir.path().join(".obsidian/appearance.json").is_file());
    let loaded = vault
        .read_obsidian_json(Path::new("appearance.json"))
        .unwrap()
        .unwrap();
    assert_eq!(loaded, value);

    let entries: Vec<_> = fs::read_dir(dir.path().join(".obsidian"))
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    assert_eq!(entries, vec![std::ffi::OsString::from("appearance.json")]);
}

#[test]
fn css_snippets_and_theme_files_can_be_written_and_read() {
    let (_dir, vault) = vault();
    vault
        .write_obsidian_text(Path::new("snippets/custom.css"), "body { --accent: red; }")
        .unwrap();
    assert_eq!(
        vault
            .read_obsidian_text(Path::new("snippets/custom.css"))
            .unwrap()
            .as_deref(),
        Some("body { --accent: red; }")
    );

    vault
        .write_obsidian_text(Path::new("themes/MyTheme/theme.css"), ".theme-dark {}")
        .unwrap();
    assert_eq!(
        vault
            .read_obsidian_text(Path::new("themes/MyTheme/theme.css"))
            .unwrap()
            .as_deref(),
        Some(".theme-dark {}")
    );
}

#[test]
fn non_whitelisted_config_paths_are_rejected() {
    let (dir, vault) = vault();
    let plugins = Path::new("plugins/manifest.json");
    assert!(matches!(
        vault.read_obsidian_json(plugins),
        Err(ObsidianConfigError::NotAllowed(_))
    ));
    assert!(matches!(
        vault.write_obsidian_json(plugins, &json!({})),
        Err(ObsidianConfigError::NotAllowed(_))
    ));
    assert!(matches!(
        vault.write_obsidian_text(Path::new("../逃出.json"), "{}"),
        Err(ObsidianConfigError::NotAllowed(_))
    ));
    assert!(!dir.path().join(".obsidian/plugins/manifest.json").exists());
    assert!(!dir.path().join("逃出.json").exists());
}

#[test]
fn corrupt_json_returns_parse_error() {
    let (dir, vault) = vault();
    fs::create_dir_all(dir.path().join(".obsidian")).unwrap();
    fs::write(dir.path().join(".obsidian/app.json"), "{ 非法 JSON").unwrap();
    assert!(matches!(
        vault.read_obsidian_json(Path::new("app.json")),
        Err(ObsidianConfigError::Json(_))
    ));
}

#[cfg(unix)]
#[test]
fn symlinked_config_file_is_rejected() {
    use std::os::unix::fs::symlink;
    let (dir, vault) = vault();
    let outside = tempdir().unwrap();
    let outside_file = outside.path().join("secret.json");
    fs::write(&outside_file, "{\"secret\": true}").unwrap();
    fs::create_dir_all(dir.path().join(".obsidian")).unwrap();
    symlink(&outside_file, dir.path().join(".obsidian/app.json")).unwrap();

    assert!(vault.read_obsidian_json(Path::new("app.json")).is_err());
    assert!(vault.write_obsidian_json(Path::new("app.json"), &json!({"x": 1})).is_err());
    assert_eq!(fs::read_to_string(&outside_file).unwrap(), "{\"secret\": true}");
}

#[cfg(unix)]
#[test]
fn symlinked_obsidian_directory_cannot_redirect_writes_outside_vault() {
    use std::os::unix::fs::symlink;
    let (dir, vault) = vault();
    let outside = tempdir().unwrap();
    symlink(outside.path(), dir.path().join(".obsidian")).unwrap();

    assert!(matches!(
        vault.write_obsidian_json(Path::new("appearance.json"), &json!({})),
        Err(ObsidianConfigError::Access(_))
    ));
    assert!(!outside.path().join("appearance.json").exists());
}
