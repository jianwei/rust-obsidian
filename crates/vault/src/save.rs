use std::fmt;
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use crate::boundary::{AccessError, VaultRoot, resolve_single_file};

/// 文件内容基线：长度与内容哈希，用于检测外部修改。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FileBaseline {
    pub len: u64,
    pub hash: u64,
}

impl FileBaseline {
    pub fn of(bytes: &[u8]) -> Self {
        Self {
            len: bytes.len() as u64,
            hash: fnv1a(bytes),
        }
    }
}

fn fnv1a(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

#[derive(Debug)]
pub enum ReadError {
    Access(AccessError),
    NotUtf8(PathBuf),
    Io(io::Error),
}

impl fmt::Display for ReadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Access(error) => write!(f, "{error}"),
            Self::NotUtf8(path) => write!(f, "{} 不是有效的 UTF-8 文本", path.display()),
            Self::Io(error) => write!(f, "{error}"),
        }
    }
}

impl std::error::Error for ReadError {}

impl From<AccessError> for ReadError {
    fn from(error: AccessError) -> Self {
        Self::Access(error)
    }
}

impl From<io::Error> for ReadError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

#[derive(Debug)]
pub enum SaveError {
    /// 磁盘内容与基线不一致，文件已被其他程序修改。
    Conflict,
    Access(AccessError),
    Io(io::Error),
}

impl fmt::Display for SaveError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Conflict => f.write_str("文件已被外部修改"),
            Self::Access(error) => write!(f, "{error}"),
            Self::Io(error) => write!(f, "{error}"),
        }
    }
}

impl std::error::Error for SaveError {}

impl From<AccessError> for SaveError {
    fn from(error: AccessError) -> Self {
        Self::Access(error)
    }
}

impl From<io::Error> for SaveError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

impl VaultRoot {
    /// 读取知识库内笔记文本及其磁盘基线。
    pub fn read_text(&self, request: &Path) -> Result<(String, FileBaseline), ReadError> {
        let resolved = self.resolve(request)?;
        read_validated(&resolved)
    }

    /// 仅在磁盘基线未变化时原子替换笔记文本。
    pub fn save_text(
        &self,
        request: &Path,
        text: &str,
        baseline: &FileBaseline,
    ) -> Result<FileBaseline, SaveError> {
        let resolved = self.resolve(request)?;
        save_validated(&resolved, text, baseline)
    }
}

/// 单文件模式读取：路径与真实目标都必须位于允许范围内。
pub fn read_single_file(path: &Path) -> Result<(String, FileBaseline), ReadError> {
    let resolved = resolve_single_file(path)?;
    read_validated(&resolved)
}

/// 单文件模式保存：与知识库笔记共享同一基线检查与原子替换流程。
pub fn save_single_file(
    path: &Path,
    text: &str,
    baseline: &FileBaseline,
) -> Result<FileBaseline, SaveError> {
    let resolved = resolve_single_file(path)?;
    save_validated(&resolved, text, baseline)
}

fn read_validated(path: &Path) -> Result<(String, FileBaseline), ReadError> {
    let bytes = fs::read(path)?;
    let text =
        String::from_utf8(bytes.clone()).map_err(|_| ReadError::NotUtf8(path.to_path_buf()))?;
    Ok((text, FileBaseline::of(&bytes)))
}

fn save_validated(
    target: &Path,
    text: &str,
    baseline: &FileBaseline,
) -> Result<FileBaseline, SaveError> {
    verify_baseline(target, baseline)?;
    let temporary = write_temporary(target, text.as_bytes())?;
    if let Err(error) = verify_baseline(target, baseline) {
        let _ = fs::remove_file(&temporary);
        return Err(error);
    }
    if let Err(error) = fs::rename(&temporary, target) {
        let _ = fs::remove_file(&temporary);
        return Err(SaveError::Io(error));
    }
    Ok(FileBaseline::of(text.as_bytes()))
}

fn verify_baseline(target: &Path, baseline: &FileBaseline) -> Result<(), SaveError> {
    let bytes = fs::read(target)?;
    if FileBaseline::of(&bytes) == *baseline {
        Ok(())
    } else {
        Err(SaveError::Conflict)
    }
}

fn write_temporary(target: &Path, bytes: &[u8]) -> Result<PathBuf, SaveError> {
    let directory = target.parent().unwrap_or_else(|| Path::new("."));
    let file_name = target
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "note".to_owned());
    let process = std::process::id();
    for attempt in 0..100u32 {
        let candidate = directory.join(format!(".{file_name}.{process}.{attempt}.tmp"));
        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&candidate)
        {
            Ok(mut file) => {
                if let Err(error) = file.write_all(bytes).and_then(|_| file.sync_all()) {
                    let _ = fs::remove_file(&candidate);
                    return Err(SaveError::Io(error));
                }
                return Ok(candidate);
            }
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(SaveError::Io(error)),
        }
    }
    Err(SaveError::Io(io::Error::new(
        io::ErrorKind::AlreadyExists,
        "无法创建临时文件",
    )))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    fn vault_file(content: &str) -> (tempfile::TempDir, VaultRoot) {
        let dir = tempdir().unwrap();
        fs::write(dir.path().join("笔记.md"), content).unwrap();
        let vault = VaultRoot::open(dir.path()).unwrap();
        (dir, vault)
    }

    #[test]
    fn read_returns_text_and_baseline() {
        let (_dir, vault) = vault_file("# 标题\n");
        let (text, baseline) = vault.read_text(Path::new("笔记.md")).unwrap();
        assert_eq!(text, "# 标题\n");
        assert_eq!(baseline, FileBaseline::of("# 标题\n".as_bytes()));
    }

    #[test]
    fn read_rejects_invalid_utf8() {
        let dir = tempdir().unwrap();
        fs::write(dir.path().join("二进制.md"), [0xff, 0xfe, 0x00]).unwrap();
        let vault = VaultRoot::open(dir.path()).unwrap();
        assert!(matches!(
            vault.read_text(Path::new("二进制.md")),
            Err(ReadError::NotUtf8(_))
        ));
    }

    #[test]
    fn save_replaces_content_without_leaving_temporary_files() {
        let (dir, vault) = vault_file("旧内容\n");
        let (_, baseline) = vault.read_text(Path::new("笔记.md")).unwrap();
        let updated = vault
            .save_text(Path::new("笔记.md"), "新内容\n", &baseline)
            .unwrap();

        assert_eq!(
            fs::read_to_string(dir.path().join("笔记.md")).unwrap(),
            "新内容\n"
        );
        assert_eq!(updated, FileBaseline::of("新内容\n".as_bytes()));
        let entries: Vec<_> = fs::read_dir(dir.path())
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        assert_eq!(entries, vec![std::ffi::OsString::from("笔记.md")]);
    }

    #[test]
    fn save_detects_external_modification_and_keeps_file() {
        let (dir, vault) = vault_file("原始\n");
        let (_, baseline) = vault.read_text(Path::new("笔记.md")).unwrap();
        fs::write(dir.path().join("笔记.md"), "外部修改\n").unwrap();

        let result = vault.save_text(Path::new("笔记.md"), "本地修改\n", &baseline);
        assert!(matches!(result, Err(SaveError::Conflict)));
        assert_eq!(
            fs::read_to_string(dir.path().join("笔记.md")).unwrap(),
            "外部修改\n"
        );
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[test]
    fn successive_saves_use_previous_baseline() {
        let (_dir, vault) = vault_file("一\n");
        let (_, baseline) = vault.read_text(Path::new("笔记.md")).unwrap();
        let baseline = vault
            .save_text(Path::new("笔记.md"), "二\n", &baseline)
            .unwrap();
        let _ = vault
            .save_text(Path::new("笔记.md"), "三\n", &baseline)
            .unwrap();
        let (text, _) = vault.read_text(Path::new("笔记.md")).unwrap();
        assert_eq!(text, "三\n");
    }

    #[test]
    fn save_rejects_excluded_and_outside_paths() {
        let dir = tempdir().unwrap();
        fs::create_dir_all(dir.path().join(".obsidian")).unwrap();
        fs::write(dir.path().join(".obsidian/app.json"), "{}").unwrap();
        fs::write(dir.path().join("笔记.md"), "内容").unwrap();
        let vault = VaultRoot::open(dir.path()).unwrap();
        let baseline = FileBaseline::of(b"{}");

        assert!(matches!(
            vault.save_text(Path::new(".obsidian/app.json"), "x", &baseline),
            Err(SaveError::Access(AccessError::Excluded))
        ));
        assert_eq!(
            fs::read_to_string(dir.path().join(".obsidian/app.json")).unwrap(),
            "{}"
        );
    }

    #[test]
    fn single_file_save_detects_conflict() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("单文件.md");
        fs::write(&path, "甲").unwrap();
        let (_, baseline) = read_single_file(&path).unwrap();
        fs::write(&path, "乙").unwrap();
        assert!(matches!(
            save_single_file(&path, "丙", &baseline),
            Err(SaveError::Conflict)
        ));
        assert_eq!(fs::read_to_string(&path).unwrap(), "乙");
    }
}
