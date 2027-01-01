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

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(unix)]
    use std::os::unix::fs::symlink;
    use tempfile::TempDir;

    fn vault_with_note() -> TempDir {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("note.md"), "# 标题").unwrap();
        fs::create_dir_all(dir.path().join(".obsidian")).unwrap();
        fs::write(dir.path().join(".obsidian/app.json"), "{}").unwrap();
        fs::create_dir_all(dir.path().join("子目录")).unwrap();
        fs::write(dir.path().join("子目录/内页.md"), "正文").unwrap();
        dir
    }

    #[test]
    fn excluded_path_matches_only_exact_component() {
        assert!(is_excluded_path(Path::new("/vault/.obsidian/app.json")));
        assert!(is_excluded_path(Path::new("子目录/.OBSIDIAN/x.md")));
        assert!(!is_excluded_path(Path::new("/vault/notes.obsidian.md")));
        assert!(!is_excluded_path(Path::new("/vault/.obsidian-notes/a.md")));
        assert!(!is_excluded_path(Path::new("/vault/.obsidianx/a.md")));
    }

    #[test]
    fn resolve_accepts_notes_inside_vault() {
        let dir = vault_with_note();
        let vault = VaultRoot::open(dir.path()).unwrap();

        let note = vault.resolve(Path::new("note.md")).unwrap();
        assert_eq!(note, vault.canonical_root().join("note.md"));

        let nested = vault.resolve(Path::new("子目录/内页.md")).unwrap();
        assert!(nested.starts_with(vault.canonical_root()));
    }

    #[test]
    fn resolve_rejects_excluded_requests() {
        let dir = vault_with_note();
        let vault = VaultRoot::open(dir.path()).unwrap();

        for request in [".obsidian", ".obsidian/app.json", "子目录/.obsidian/x.md"] {
            assert!(matches!(
                vault.resolve(Path::new(request)),
                Err(AccessError::Excluded)
            ));
        }
    }

    #[test]
    fn resolve_allows_relative_parent_within_vault_and_rejects_escape() {
        let dir = vault_with_note();
        let outside = tempfile::tempdir().unwrap();
        fs::write(outside.path().join("outside.md"), "外部").unwrap();
        let vault = VaultRoot::open(dir.path()).unwrap();

        let inside = vault.resolve(Path::new("子目录/../note.md")).unwrap();
        assert_eq!(inside, vault.canonical_root().join("note.md"));

        let escape_to_sibling = dir
            .path()
            .parent()
            .unwrap()
            .join(outside.path().file_name().unwrap())
            .join("outside.md");
        assert!(matches!(
            vault.resolve(&escape_to_sibling),
            Err(AccessError::OutsideRoot)
        ));
        assert!(matches!(
            vault.resolve(Path::new("/etc/hosts")),
            Err(AccessError::OutsideRoot)
        ));
    }

    #[cfg(unix)]
    #[test]
    fn resolve_rejects_symlink_into_excluded_dir() {
        let dir = vault_with_note();
        let vault = VaultRoot::open(dir.path()).unwrap();
        symlink(dir.path().join(".obsidian"), dir.path().join("看起来普通")).unwrap();

        assert!(matches!(
            vault.resolve(Path::new("看起来普通/app.json")),
            Err(AccessError::Excluded)
        ));
    }

    #[cfg(unix)]
    #[test]
    fn resolve_rejects_symlink_escaping_vault() {
        let dir = vault_with_note();
        let outside = tempfile::tempdir().unwrap();
        fs::write(outside.path().join("secret.md"), "外部文件").unwrap();
        let vault = VaultRoot::open(dir.path()).unwrap();
        symlink(outside.path(), dir.path().join("外部目录")).unwrap();

        assert!(matches!(
            vault.resolve(Path::new("外部目录/secret.md")),
            Err(AccessError::OutsideRoot)
        ));
    }

    #[test]
    fn vault_root_cannot_be_excluded_dir_or_inside_it() {
        let dir = vault_with_note();

        assert!(matches!(
            VaultRoot::open(&dir.path().join(".obsidian")),
            Err(AccessError::Excluded)
        ));
        fs::create_dir_all(dir.path().join(".obsidian/sub")).unwrap();
        assert!(matches!(
            VaultRoot::open(&dir.path().join(".obsidian/sub")),
            Err(AccessError::Excluded)
        ));
    }

    #[test]
    fn vault_root_rejects_file_path() {
        let dir = vault_with_note();
        assert!(matches!(
            VaultRoot::open(&dir.path().join("note.md")),
            Err(AccessError::NotADirectory(_))
        ));
    }

    #[cfg(unix)]
    #[test]
    fn single_file_rejects_excluded_locations() {
        let dir = vault_with_note();
        let direct = dir.path().join(".obsidian/app.json");

        assert!(matches!(
            resolve_single_file(&direct),
            Err(AccessError::Excluded)
        ));

        symlink(&direct, dir.path().join("间接.md")).unwrap();
        assert!(matches!(
            resolve_single_file(&dir.path().join("间接.md")),
            Err(AccessError::Excluded)
        ));
    }

    #[test]
    fn single_file_accepts_normal_note() {
        let dir = vault_with_note();
        let resolved = resolve_single_file(&dir.path().join("note.md")).unwrap();
        assert!(resolved.ends_with("note.md"));
    }
}
