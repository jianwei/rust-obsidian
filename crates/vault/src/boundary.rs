use std::ffi::OsStr;
use std::fmt;
use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};

pub const EXCLUDED_DIR_NAME: &str = ".obsidian";

#[derive(Debug)]
pub enum AccessError {
    /// 请求路径或真实目标位于排除目录中。
    Excluded,
    /// 请求路径位于知识库根目录之外。
    OutsideRoot,
    /// 知识库根路径不是目录。
    NotADirectory(PathBuf),
    Io(io::Error),
}

impl fmt::Display for AccessError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Excluded => f.write_str("该位置不在应用访问范围内"),
            Self::OutsideRoot => f.write_str("该位置不在当前知识库内"),
            Self::NotADirectory(path) => write!(f, "{} 不是目录", path.display()),
            Self::Io(error) => write!(f, "{error}"),
        }
    }
}

impl std::error::Error for AccessError {}

impl From<io::Error> for AccessError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

/// 路径中任一分量为 `.obsidian` 时视为排除区域。只比较路径分量，不匹配相似字符串。
pub fn is_excluded_path(path: &Path) -> bool {
    path.components().any(|component| match component {
        Component::Normal(name) => is_excluded_name(name),
        _ => false,
    })
}

fn is_excluded_name(name: &OsStr) -> bool {
    name.to_str()
        .is_some_and(|name| name.eq_ignore_ascii_case(EXCLUDED_DIR_NAME))
}

/// 规范路径：解析符号链接和 `..`，再基于真实目标做边界判断。
fn canonicalize_existing(path: &Path) -> Result<PathBuf, AccessError> {
    Ok(fs::canonicalize(path)?)
}

/// 知识库根目录，统一执行文件边界策略。
#[derive(Debug, Clone)]
pub struct VaultRoot {
    canonical_root: PathBuf,
}

impl VaultRoot {
    pub fn open(path: &Path) -> Result<Self, AccessError> {
        if is_excluded_path(path) {
            return Err(AccessError::Excluded);
        }
        let canonical_root = fs::canonicalize(path)?;
        if is_excluded_path(&canonical_root) {
            return Err(AccessError::Excluded);
        }
        if !canonical_root.is_dir() {
            return Err(AccessError::NotADirectory(path.to_path_buf()));
        }
        Ok(Self { canonical_root })
    }

    pub fn canonical_root(&self) -> &Path {
        &self.canonical_root
    }

    /// 校验请求路径并返回其真实路径。请求路径与实际目标都必须在库内且不含排除目录。
    pub fn resolve(&self, request: &Path) -> Result<PathBuf, AccessError> {
        if is_excluded_path(request) {
            return Err(AccessError::Excluded);
        }
        let requested = if request.is_absolute() {
            request.to_path_buf()
        } else {
            self.canonical_root.join(request)
        };
        let actual = canonicalize_existing(&requested)?;
        self.ensure_inside(&actual)?;
        Ok(actual)
    }

    fn ensure_inside(&self, actual: &Path) -> Result<(), AccessError> {
        if is_excluded_path(actual) {
            return Err(AccessError::Excluded);
        }
        if !actual.starts_with(&self.canonical_root) {
            return Err(AccessError::OutsideRoot);
        }
        Ok(())
    }
}

/// 单文件模式：请求路径与真实目标都不能位于排除目录。
pub fn resolve_single_file(path: &Path) -> Result<PathBuf, AccessError> {
    if is_excluded_path(path) {
        return Err(AccessError::Excluded);
    }
    let actual = canonicalize_existing(path)?;
    if is_excluded_path(&actual) {
        return Err(AccessError::Excluded);
    }
    Ok(actual)
}
