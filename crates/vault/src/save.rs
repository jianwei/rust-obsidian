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
