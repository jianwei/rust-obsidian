use std::ops::Range;
use std::path::{Path, PathBuf};

use vault::VaultRoot;

/// 一次全文搜索命中的结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchHit {
    pub relative: PathBuf,
    pub title: String,
    /// 命中位置附近的摘要，已折叠换行。
    pub snippet: String,
    /// 所有查询词都在标题中出现。
    pub title_matched: bool,
}

/// 在笔记中执行全文搜索：所有查询词必须出现在标题或正文中。
/// 正文按文件分块并行读取，结果按标题命中优先、路径顺序排列。
pub fn search_vault(vault: &VaultRoot, notes: &[PathBuf], query: &str) -> Vec<SearchHit> {
    let terms = query_terms(query);
    if terms.is_empty() || notes.is_empty() {
        return Vec::new();
    }
    let workers = std::thread::available_parallelism()
        .map(|count| count.get())
        .unwrap_or(1)
        .clamp(1, 8)
        .min(notes.len());
    let chunk_size = notes.len().div_ceil(workers);
    let mut hits = Vec::new();
    std::thread::scope(|scope| {
        let handles: Vec<_> = notes
            .chunks(chunk_size)
            .map(|chunk| {
                let terms = &terms;
                scope.spawn(move || {
                    let mut local = Vec::new();
                    for relative in chunk {
                        if let Ok((text, _)) = vault.read_text(relative)
                            && let Some(hit) = match_note(relative, &text, terms)
                        {
                            local.push(hit);
                        }
                    }
                    local
                })
            })
            .collect();
        for handle in handles {
            if let Ok(mut local) = handle.join() {
                hits.append(&mut local);
            }
        }
    });
    hits.sort_by(|left, right| {
        right
            .title_matched
            .cmp(&left.title_matched)
            .then_with(|| left.relative.cmp(&right.relative))
    });
    hits
}

fn query_terms(query: &str) -> Vec<String> {
    let mut terms: Vec<String> = Vec::new();
    for term in query.split_whitespace() {
        let lowered = term.to_lowercase();
        if !terms.contains(&lowered) {
            terms.push(lowered);
        }
    }
    terms
}

fn match_note(relative: &Path, text: &str, terms: &[String]) -> Option<SearchHit> {
    let title = relative
        .file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .unwrap_or_else(|| relative.to_string_lossy().into_owned());
    let title_lower = title.to_lowercase();
    let text_lower = text.to_lowercase();
    let mut title_matched = true;
    for term in terms {
        let in_title = title_lower.contains(term);
        let in_text = text_lower.contains(term);
        if !in_title && !in_text {
            return None;
        }
        title_matched &= in_title;
    }
    let snippet = build_snippet(text, terms);
    Some(SearchHit {
        relative: relative.to_path_buf(),
        title,
        snippet,
        title_matched,
    })
}

fn build_snippet(text: &str, terms: &[String]) -> String {
    let match_range = terms
        .iter()
        .find_map(|term| find_case_insensitive(text, term));
    let (start_char, end_char) = match match_range {
        Some(range) => {
            let match_start = text[..range.start].chars().count();
            let match_end = text[..range.end].chars().count();
            (match_start.saturating_sub(20), match_end + 40)
        }
        None => (0, 60),
    };
    let total = text.chars().count();
    let start_char = start_char.min(total);
    let end_char = end_char.min(total).max(start_char);
    let excerpt: String = text
        .chars()
        .skip(start_char)
        .take(end_char - start_char)
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let prefix = if start_char > 0 { "…" } else { "" };
    let suffix = if end_char < total { "…" } else { "" };
    format!("{prefix}{excerpt}{suffix}")
}

/// 不区分大小写地查找 `needle`（已转为小写），返回原文中的字节范围。
fn find_case_insensitive(haystack: &str, needle_lower: &str) -> Option<Range<usize>> {
    if needle_lower.is_empty() {
        return None;
    }
    let mut lowered = String::with_capacity(haystack.len());
    let mut origin = Vec::with_capacity(haystack.len() + 1);
    for (byte_index, ch) in haystack.char_indices() {
        for lower in ch.to_lowercase() {
            lowered.push(lower);
            for _ in 0..lower.len_utf8() {
                origin.push(byte_index);
            }
        }
    }
    origin.push(haystack.len());
    let position = lowered.find(needle_lower)?;
    let end = position + needle_lower.len();
    Some(origin[position]..origin[end.min(origin.len() - 1)])
}
