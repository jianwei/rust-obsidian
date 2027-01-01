use std::fmt;
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use crate::boundary::{AccessError, VaultRoot, is_excluded_path};

#[derive(Debug)]
pub enum FileError {
    Access(AccessError),
    InvalidName(String),
    AlreadyExists(PathBuf),
    NotFound(PathBuf),
    Io(io::Error),
}

impl fmt::Display for FileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Access(error) => write!(f, "{error}"),
            Self::InvalidName(reason) => write!(f, "名称不可用：{reason}"),
            Self::AlreadyExists(path) => write!(f, "{} 已存在", path.display()),
            Self::NotFound(path) => write!(f, "{} 不存在", path.display()),
            Self::Io(error) => write!(f, "{error}"),
        }
    }
}

impl std::error::Error for FileError {}

impl From<AccessError> for FileError {
    fn from(error: AccessError) -> Self {
        Self::Access(error)
    }
}

impl From<io::Error> for FileError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

impl VaultRoot {
    /// 在指定目录下新建 Markdown 笔记；名称缺少扩展名时补全 `.md`。
    pub fn create_note(&self, directory: &Path, name: &str) -> Result<PathBuf, FileError> {
        let file_name = markdown_file_name(name)?;
        let directory_actual = self.resolve_directory(directory)?;
        let target = directory_actual.join(&file_name);
        reject_existing(&target)?;
        write_new_file(&target, b"")?;
        let relative_directory = normalized_relative(directory);
        Ok(relative_directory.join(file_name))
    }

    /// 在知识库内重命名或移动文件、目录。目标位置不能已存在，且必须仍在库内。
    pub fn rename_entry(&self, from: &Path, to: &Path) -> Result<PathBuf, FileError> {
        if is_excluded_path(from) || is_excluded_path(to) {
            return Err(FileError::Access(AccessError::Excluded));
        }
        if normalized_relative(from).as_os_str().is_empty() {
            return Err(FileError::InvalidName("不能重命名知识库根目录".to_owned()));
        }
        let from_lexical = self.root_join_validated(from)?;
        let metadata = fs::symlink_metadata(&from_lexical).map_err(|error| {
            if error.kind() == io::ErrorKind::NotFound {
                FileError::NotFound(from.to_path_buf())
            } else {
                FileError::Io(error)
            }
        })?;
        if metadata.file_type().is_symlink() {
            return Err(FileError::InvalidName("不支持重命名符号链接".to_owned()));
        }
        let from_actual = self.resolve(from)?;
        if from_actual == self.canonical_root() {
            return Err(FileError::InvalidName("不能重命名知识库根目录".to_owned()));
        }
        if is_excluded_path(to) {
            return Err(FileError::Access(AccessError::Excluded));
        }
        let to_relative = normalized_relative(to);
        let to_name = to_relative
            .file_name()
            .and_then(|name| name.to_str())
            .ok_or_else(|| FileError::InvalidName("缺少目标名称".to_owned()))?;
        validate_name(to_name)?;
        let target_parent_relative = to_relative.parent().unwrap_or_else(|| Path::new(""));
        let target_parent_actual = self.resolve_directory(target_parent_relative)?;
        if target_parent_actual.starts_with(&from_actual) {
            return Err(FileError::InvalidName("不能移动到自身目录内".to_owned()));
        }
        let target_actual = target_parent_actual.join(to_name);
        reject_existing(&target_actual)?;
        fs::rename(&from_actual, &target_actual)?;
        let relative_parent = normalized_relative(target_parent_relative);
        Ok(relative_parent.join(to_name))
    }

    /// 删除知识库内的文件或目录；拒绝知识库根目录与符号链接。
    pub fn delete_entry(&self, relative: &Path) -> Result<(), FileError> {
        if is_excluded_path(relative) {
            return Err(FileError::Access(AccessError::Excluded));
        }
        let relative = normalized_relative(relative);
        if relative.as_os_str().is_empty() {
            return Err(FileError::InvalidName("不能删除知识库根目录".to_owned()));
        }
        let actual = self.root_join_validated(&relative)?;
        let metadata = fs::symlink_metadata(&actual).map_err(|error| {
            if error.kind() == io::ErrorKind::NotFound {
                FileError::NotFound(relative.to_path_buf())
            } else {
                FileError::Io(error)
            }
        })?;
        if actual == self.canonical_root() {
            return Err(FileError::InvalidName("不能删除知识库根目录".to_owned()));
        }
        if metadata.file_type().is_symlink() {
            return Err(FileError::InvalidName("不支持删除符号链接".to_owned()));
        }
        if metadata.is_dir() {
            fs::remove_dir_all(&actual)?;
        } else {
            fs::remove_file(&actual)?;
        }
        Ok(())
    }

    /// 把外部文件复制进指定目录；重名时自动追加序号，不覆盖已有文件。
    pub fn import_file(&self, directory: &Path, source: &Path) -> Result<PathBuf, FileError> {
        let bytes = fs::read(source)?;
        let directory_actual = self.resolve_directory(directory)?;
        let original_name = source
            .file_name()
            .and_then(|name| name.to_str())
            .ok_or_else(|| FileError::InvalidName("缺少文件名".to_owned()))?;
        validate_name(original_name)?;
        let mut attempt = 0u32;
        loop {
            let candidate_name = deduped_name(original_name, attempt);
            let target = directory_actual.join(&candidate_name);
            match OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&target)
            {
                Ok(mut file) => {
                    if let Err(error) = file.write_all(&bytes).and_then(|_| file.sync_all()) {
                        let _ = fs::remove_file(&target);
                        return Err(FileError::Io(error));
                    }
                    return Ok(normalized_relative(directory).join(candidate_name));
                }
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                    attempt += 1;
                    if attempt > 10_000 {
                        return Err(FileError::AlreadyExists(target));
                    }
                }
                Err(error) => return Err(FileError::Io(error)),
            }
        }
    }

    fn resolve_directory(&self, relative: &Path) -> Result<PathBuf, FileError> {
        let actual = self.resolve(relative)?;
        if !actual.is_dir() {
            return Err(FileError::InvalidName("目标不是目录".to_owned()));
        }
        Ok(actual)
    }

    fn root_join_validated(&self, relative: &Path) -> Result<PathBuf, FileError> {
        if relative.is_absolute() {
            return Err(FileError::Access(AccessError::OutsideRoot));
        }
        let mut joined = self.canonical_root().to_path_buf();
        for component in relative.components() {
            match component {
                std::path::Component::Normal(name) => joined.push(name),
                std::path::Component::CurDir => {}
                _ => return Err(FileError::Access(AccessError::OutsideRoot)),
            }
        }
        let parent = joined
            .parent()
            .map(Path::to_path_buf)
            .ok_or(FileError::Access(AccessError::OutsideRoot))?;
        let parent_actual = self.resolve(&parent)?;
        let name = joined
            .file_name()
            .ok_or_else(|| FileError::InvalidName("缺少文件名".to_owned()))?;
        Ok(parent_actual.join(name))
    }
}

fn normalized_relative(path: &Path) -> PathBuf {
    path.components()
        .filter(|component| matches!(component, std::path::Component::Normal(_)))
        .collect()
}

fn validate_name(name: &str) -> Result<(), FileError> {
    if name.is_empty()
        || name == "."
        || name == ".."
        || name.contains('/')
        || name.contains('\\')
        || name.contains('\0')
    {
        return Err(FileError::InvalidName(
            "名称不能为空或包含路径分隔符".to_owned(),
        ));
    }
    if name.eq_ignore_ascii_case(".obsidian") {
        return Err(FileError::InvalidName("名称与排除目录冲突".to_owned()));
    }
    Ok(())
}

fn markdown_file_name(name: &str) -> Result<String, FileError> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return Err(FileError::InvalidName("名称不能为空".to_owned()));
    }
    let with_extension = if trimmed.to_lowercase().ends_with(".md") {
        trimmed.to_owned()
    } else {
        format!("{trimmed}.md")
    };
    validate_name(&with_extension)?;
    Ok(with_extension)
}

fn reject_existing(target: &Path) -> Result<(), FileError> {
    match fs::symlink_metadata(target) {
        Ok(_) => Err(FileError::AlreadyExists(target.to_path_buf())),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(FileError::Io(error)),
    }
}

fn write_new_file(target: &Path, bytes: &[u8]) -> Result<(), FileError> {
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(target)?;
    if let Err(error) = file.write_all(bytes).and_then(|_| file.sync_all()) {
        let _ = fs::remove_file(target);
        return Err(FileError::Io(error));
    }
    Ok(())
}

fn deduped_name(original: &str, attempt: u32) -> String {
    if attempt == 0 {
        return original.to_owned();
    }
    let path = Path::new(original);
    let stem = path
        .file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .unwrap_or_default();
    match path.extension().and_then(|extension| extension.to_str()) {
        Some(extension) => format!("{stem} {attempt}.{extension}"),
        None => format!("{stem} {attempt}"),
    }
}
