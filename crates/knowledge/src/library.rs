use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use markdown::parse;
use vault::{VaultListing, VaultRoot};

use crate::metadata::{HeadingEntry, analyze};

/// 单篇笔记的元数据。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NoteMeta {
    /// 相对知识库根的路径。
    pub relative: PathBuf,
    /// 由文件名得到的标题。
    pub title: String,
    pub tags: Vec<String>,
    /// WikiLink 指向的目标名称。
    pub links: Vec<String>,
    pub headings: Vec<HeadingEntry>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LinkResolution {
    Unique(PathBuf),
    Ambiguous(Vec<PathBuf>),
    Missing,
}

/// 知识库内存元数据索引：标签、链接与反向引用。不保存正文。
#[derive(Debug, Clone, Default)]
pub struct LibraryIndex {
    notes: BTreeMap<PathBuf, NoteMeta>,
}

impl LibraryIndex {
    /// 从已扫描的笔记路径构建索引；`load` 返回笔记正文。
    pub fn build<F>(notes: &[PathBuf], mut load: F) -> Self
    where
        F: FnMut(&Path) -> Option<String>,
    {
        let mut indexed = BTreeMap::new();
        for relative in notes {
            let Some(source) = load(relative) else {
                continue;
            };
            let document = parse(&source);
            let analysis = analyze(&source, &document);
            indexed.insert(
                relative.clone(),
                NoteMeta {
                    relative: relative.clone(),
                    title: title_of(relative),
                    tags: analysis.tags,
                    links: analysis.links,
                    headings: analysis.headings,
                },
            );
        }
        Self { notes: indexed }
    }

    pub fn from_vault(vault: &VaultRoot, listing: &VaultListing) -> Self {
        let notes: Vec<PathBuf> = listing
            .notes()
            .map(|entry| entry.relative.clone())
            .collect();
        Self::build(&notes, |relative| {
            vault.read_text(relative).ok().map(|(text, _baseline)| text)
        })
    }

    pub fn notes(&self) -> impl Iterator<Item = &NoteMeta> {
        self.notes.values()
    }

    pub fn note(&self, relative: &Path) -> Option<&NoteMeta> {
        self.notes.get(relative)
    }

    /// 所有标签及出现次数，按次数降序、名称升序排列。
    pub fn tags(&self) -> Vec<(String, usize)> {
        let mut counts: BTreeMap<String, (String, usize)> = BTreeMap::new();
        for note in self.notes.values() {
            for tag in &note.tags {
                let key = tag.to_lowercase();
                let entry = counts.entry(key).or_insert_with(|| (tag.clone(), 0));
                entry.1 += 1;
            }
        }
        let mut tags: Vec<(String, usize)> = counts.into_values().collect();
        tags.sort_by(|left, right| {
            right
                .1
                .cmp(&left.1)
                .then_with(|| left.0.to_lowercase().cmp(&right.0.to_lowercase()))
        });
        tags
    }

    pub fn notes_with_tag(&self, tag: &str) -> Vec<&NoteMeta> {
        let key = tag.to_lowercase();
        self.notes
            .values()
            .filter(|note| note.tags.iter().any(|item| item.to_lowercase() == key))
            .collect()
    }

    /// 解析 WikiLink 目标：支持标题或相对路径（可省略 `.md`）。
    pub fn resolve_link(&self, target: &str) -> LinkResolution {
        let normalized = target.trim().trim_end_matches(".md");
        if normalized.is_empty() {
            return LinkResolution::Missing;
        }
        let lower = normalized.to_lowercase();
        let matches: Vec<PathBuf> = self
            .notes
            .values()
            .filter(|note| {
                let relative = note
                    .relative
                    .with_extension("")
                    .to_string_lossy()
                    .replace('\\', "/")
                    .to_lowercase();
                relative == lower
                    || note.title.to_lowercase() == lower
                    || relative.ends_with(&format!("/{lower}"))
            })
            .map(|note| note.relative.clone())
            .collect();
        match matches.len() {
            0 => LinkResolution::Missing,
            1 => LinkResolution::Unique(matches.into_iter().next().expect("唯一匹配")),
            _ => LinkResolution::Ambiguous(matches),
        }
    }

    /// 指向指定笔记的反向链接来源。
    pub fn backlinks(&self, target: &Path) -> Vec<&NoteMeta> {
        let mut result = Vec::new();
        for note in self.notes.values() {
            if note.relative == target {
                continue;
            }
            let links_to_target = note.links.iter().any(|link| {
                matches!(self.resolve_link(link), LinkResolution::Unique(ref path) if path == target)
            });
            if links_to_target {
                result.push(note);
            }
        }
        result
    }
}

fn title_of(relative: &Path) -> String {
    relative
        .file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .unwrap_or_else(|| relative.to_string_lossy().into_owned())
}
