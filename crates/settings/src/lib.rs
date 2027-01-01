use std::env;
use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

pub const APP_DIR_NAME: &str = "rust-obsidian";
pub const DATA_DIR_ENV: &str = "RUST_OBSIDIAN_DATA_DIR";
const MAX_RECENT_VAULTS: usize = 10;

#[derive(Debug)]
pub enum SettingsError {
    NoDataDirectory,
    Io(io::Error),
    Json(serde_json::Error),
}

impl fmt::Display for SettingsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoDataDirectory => f.write_str("无法确定应用数据目录"),
            Self::Io(error) => write!(f, "{error}"),
            Self::Json(error) => write!(f, "{error}"),
        }
    }
}

impl std::error::Error for SettingsError {}

impl From<io::Error> for SettingsError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

impl From<serde_json::Error> for SettingsError {
    fn from(error: serde_json::Error) -> Self {
        Self::Json(error)
    }
}

/// 本机应用数据目录。配置保存在知识库之外，不在知识库中创建配置文件。
#[derive(Debug, Clone)]
pub struct AppDirs {
    data_dir: PathBuf,
}

impl AppDirs {
    pub fn new(data_dir: impl Into<PathBuf>) -> Self {
        Self {
            data_dir: data_dir.into(),
        }
    }

    pub fn resolve() -> Result<Self, SettingsError> {
        if let Some(overridden) = env::var_os(DATA_DIR_ENV) {
            return Ok(Self::new(PathBuf::from(overridden)));
        }
        let data_dir = dirs::data_dir().ok_or(SettingsError::NoDataDirectory)?;
        Ok(Self::new(data_dir.join(APP_DIR_NAME)))
    }

    pub fn data_dir(&self) -> &Path {
        &self.data_dir
    }

    pub fn global_settings_path(&self) -> PathBuf {
        self.data_dir.join("settings.json")
    }

    /// 每个知识库按规范根路径的本机标识独立保存状态。
    pub fn vault_state_path(&self, vault_root: &Path) -> PathBuf {
        self.data_dir
            .join("vaults")
            .join(format!("{}.json", vault_id(vault_root)))
    }

    pub fn draft_path(&self, note_path: &Path) -> PathBuf {
        self.data_dir
            .join("drafts")
            .join(format!("{}.json", vault_id(note_path)))
    }

    /// 保存自动恢复草稿；草稿只在应用私有目录，不写入笔记目录。
    pub fn save_draft(&self, draft: &Draft) -> Result<(), SettingsError> {
        save(&self.draft_path(&draft.note_path), draft)
    }

    pub fn load_draft(&self, note_path: &Path) -> Option<Draft> {
        let draft: Draft = load(&self.draft_path(note_path));
        (draft.note_path == note_path).then_some(draft)
    }

    pub fn clear_draft(&self, note_path: &Path) -> Result<(), SettingsError> {
        match fs::remove_file(self.draft_path(note_path)) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(SettingsError::Io(error)),
        }
    }
}

/// 未保存内容的恢复草稿。
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Draft {
    pub note_path: PathBuf,
    pub text: String,
    pub base_hash: u64,
    pub base_len: u64,
}

/// 本机知识库标识，基于规范根路径生成，库移动后按新库处理。
pub fn vault_id(vault_root: &Path) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in vault_root.to_string_lossy().as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("{hash:016x}")
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct GlobalSettings {
    pub recent_vaults: Vec<PathBuf>,
}

impl GlobalSettings {
    pub fn remember_vault(&mut self, vault_root: &Path) {
        self.recent_vaults.retain(|path| path != vault_root);
        self.recent_vaults.insert(0, vault_root.to_path_buf());
        self.recent_vaults.truncate(MAX_RECENT_VAULTS);
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct VaultState {
    pub last_opened_note: Option<PathBuf>,
}

/// 读取配置。文件缺失或内容损坏时返回默认值，不阻止应用启动。
pub fn load<T: DeserializeOwned + Default>(path: &Path) -> T {
    fs::read(path)
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

/// 先写临时文件再替换目标，避免中断时留下半写入的配置。
pub fn save<T: Serialize>(path: &Path, value: &T) -> Result<(), SettingsError> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut temporary = path.as_os_str().to_owned();
    temporary.push(".tmp");
    let temporary = PathBuf::from(temporary);
    let bytes = serde_json::to_vec_pretty(value)?;
    fs::write(&temporary, bytes)?;
    fs::rename(&temporary, path)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
