use std::fmt;
use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};

use serde_json::Value;

use crate::boundary::{AccessError, EXCLUDED_DIR_NAME, VaultRoot};

/// `.obsidian` 中允许受控读写的 JSON 配置文件。
pub const WHITELISTED_CONFIG_FILES: [&str; 5] = [
    "app.json",
    "appearance.json",
    "hotkeys.json",
    "core-plugins.json",
    "workspace.json",
];

#[derive(Debug)]
pub enum ObsidianConfigError {
    Access(AccessError),
    NotAllowed(PathBuf),
    Io(io::Error),
    Json(serde_json::Error),
}

impl fmt::Display for ObsidianConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Access(error) => write!(f, "{error}"),
            Self::NotAllowed(path) => write!(f, "不允许访问配置：{}", path.display()),
            Self::Io(error) => write!(f, "{error}"),
            Self::Json(error) => write!(f, "配置不是合法 JSON：{error}"),
        }
    }
}

impl std::error::Error for ObsidianConfigError {}

impl From<io::Error> for ObsidianConfigError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

impl From<serde_json::Error> for ObsidianConfigError {
    fn from(error: serde_json::Error) -> Self {
        Self::Json(error)
    }
}

impl From<AccessError> for ObsidianConfigError {
    fn from(error: AccessError) -> Self {
        Self::Access(error)
    }
}

/// 校验 `.obsidian` 内的相对路径是否在白名单范围内（不允许 `plugins/`）。
pub fn is_whitelisted_config(relative: &Path) -> bool {
    let names: Vec<String> = match normal_components(relative) {
        Some(names) => names,
        None => return false,
    };
    match names.iter().map(String::as_str).collect::<Vec<_>>().as_slice() {
        [file] if WHITELISTED_CONFIG_FILES.contains(file) => true,
        ["snippets", file] => file.ends_with(".css") && file.len() > ".css".len(),
        ["themes", theme, file] => {
            !theme.is_empty() && *file == "theme.css"
        }
        _ => false,
    }
}

fn normal_components(path: &Path) -> Option<Vec<String>> {
    if path.is_absolute() {
        return None;
    }
    let mut names = Vec::new();
    for component in path.components() {
        match component {
            Component::Normal(name) => names.push(name.to_str()?.to_owned()),
            _ => return None,
        }
    }
    (!names.is_empty()).then_some(names)
}

impl VaultRoot {
    /// 解析白名单 `.obsidian` 配置文件路径；不存在时返回 `Ok(None)` 用于读取。
    pub fn resolve_obsidian_config(&self, relative: &Path) -> Result<PathBuf, ObsidianConfigError> {
        if !is_whitelisted_config(relative) {
            return Err(ObsidianConfigError::NotAllowed(relative.to_path_buf()));
        }
        let root = self.canonical_root();
        let config_root = root.join(EXCLUDED_DIR_NAME);
        let target = config_root.join(relative);
        let metadata = match fs::symlink_metadata(&target) {
            Ok(metadata) => Some(metadata),
            Err(error) if error.kind() == io::ErrorKind::NotFound => None,
            Err(error) => return Err(ObsidianConfigError::Io(error)),
        };
        if let Some(metadata) = &metadata
            && metadata.file_type().is_symlink()
        {
            return Err(ObsidianConfigError::Access(AccessError::Excluded));
        }
        if metadata.is_none() {
            return Ok(target);
        }
        let actual = fs::canonicalize(&target)?;
        if !actual.starts_with(root) || is_excluded_config(&actual, root) {
            return Err(ObsidianConfigError::Access(AccessError::Excluded));
        }
        Ok(actual)
    }

    /// 读取白名单 `.obsidian` 配置文件；文件不存在时返回 `Ok(None)`。
    pub fn read_obsidian_json(
        &self,
        relative: &Path,
    ) -> Result<Option<Value>, ObsidianConfigError> {
        let Some(text) = self.read_obsidian_text(relative)? else {
            return Ok(None);
        };
        Ok(Some(serde_json::from_str(&text)?))
    }

    /// 写入白名单 `.obsidian` JSON 配置文件，先写临时文件再替换。
    pub fn write_obsidian_json(
        &self,
        relative: &Path,
        value: &Value,
    ) -> Result<(), ObsidianConfigError> {
        let text = serde_json::to_string_pretty(value)?;
        self.write_obsidian_text(relative, &text)
    }

    /// 读取白名单 `.obsidian` 文本文件（JSON 或 CSS）；不存在时返回 `Ok(None)`。
    pub fn read_obsidian_text(
        &self,
        relative: &Path,
    ) -> Result<Option<String>, ObsidianConfigError> {
        if !is_whitelisted_config(relative) {
            return Err(ObsidianConfigError::NotAllowed(relative.to_path_buf()));
        }
        let target = self.canonical_root().join(EXCLUDED_DIR_NAME).join(relative);
        let metadata = match fs::symlink_metadata(&target) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(ObsidianConfigError::Io(error)),
        };
        if !metadata.is_file() {
            return Err(ObsidianConfigError::NotAllowed(relative.to_path_buf()));
        }
        let actual = self.resolve_obsidian_config(relative)?;
        Ok(Some(fs::read_to_string(actual)?))
    }

    /// 写入白名单 `.obsidian` 文本文件，自动创建父目录。
    pub fn write_obsidian_text(
        &self,
        relative: &Path,
        text: &str,
    ) -> Result<(), ObsidianConfigError> {
        if !is_whitelisted_config(relative) {
            return Err(ObsidianConfigError::NotAllowed(relative.to_path_buf()));
        }
        let root = self.canonical_root();
        let config_root = root.join(EXCLUDED_DIR_NAME);
        fs::create_dir_all(&config_root)?;
        let config_root_actual = fs::canonicalize(&config_root)?;
        if config_root_actual != config_root && !config_root_actual.starts_with(root) {
            return Err(ObsidianConfigError::Access(AccessError::OutsideRoot));
        }
        let target = config_root.join(relative);
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)?;
            let parent_actual = fs::canonicalize(parent)?;
            if !parent_actual.starts_with(&config_root_actual) {
                return Err(ObsidianConfigError::Access(AccessError::OutsideRoot));
            }
        }
        if let Ok(metadata) = fs::symlink_metadata(&target)
            && metadata.file_type().is_symlink()
        {
            return Err(ObsidianConfigError::Access(AccessError::Excluded));
        }
        let temporary = temporary_path(&target);
        fs::write(&temporary, text)?;
        if let Err(error) = fs::rename(&temporary, &target) {
            let _ = fs::remove_file(&temporary);
            return Err(ObsidianConfigError::Io(error));
        }
        Ok(())
    }
}

fn is_excluded_config(actual: &Path, root: &Path) -> bool {
    let config_root = root.join(EXCLUDED_DIR_NAME);
    !matches!(actual.strip_prefix(&config_root), Ok(rest) if is_whitelisted_config(rest))
}

fn temporary_path(target: &Path) -> PathBuf {
    let mut name = target.as_os_str().to_owned();
    name.push(".tmp");
    PathBuf::from(name)
}
