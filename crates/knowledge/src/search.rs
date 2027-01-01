use std::ops::Range;
use std::path::{Path, PathBuf};

use markdown::parse;
use vault::VaultRoot;

use crate::metadata::analyze;
use crate::query::{
    Pattern, PropertyTerm, Query, QueryError, QueryExpr, QueryTerm, TermScope, parse_query,
    pattern_matches,
};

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

/// 在笔记中执行全文搜索；查询语法解析失败时返回空结果。
pub fn search_vault(vault: &VaultRoot, notes: &[PathBuf], query: &str) -> Vec<SearchHit> {
    search_vault_with_query(vault, notes, query).unwrap_or_default()
}

/// 在笔记中执行 Obsidian 风格查询，解析失败时返回错误。
pub fn search_vault_with_query(
    vault: &VaultRoot,
    notes: &[PathBuf],
    query: &str,
) -> Result<Vec<SearchHit>, QueryError> {
    let parsed = parse_query(query)?;
    let Some(expr) = &parsed.expr else {
        return Ok(Vec::new());
    };
    if notes.is_empty() {
        return Ok(Vec::new());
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
                let parsed = &parsed;
                scope.spawn(move || {
                    let mut local = Vec::new();
                    for relative in chunk {
                        if let Ok((text, _)) = vault.read_text(relative)
                            && let Some(hit) = match_note(relative, &text, parsed, expr)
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
    Ok(hits)
}

struct NoteContext<'a> {
    path_text: String,
    title: &'a str,
    text: &'a str,
    tags: Vec<String>,
    headings: Vec<String>,
    properties: Vec<(String, Vec<String>)>,
}

impl<'a> NoteContext<'a> {
    fn new(relative: &'a Path, title: &'a str, text: &'a str, query: &Query) -> Self {
        let (tags, headings) = if query.needs_metadata() {
            let document = parse(text);
            let analysis = analyze(text, &document);
            (
                analysis.tags,
                analysis.headings.into_iter().map(|heading| heading.text).collect(),
            )
        } else {
            (Vec::new(), Vec::new())
        };
        let properties = if query.needs_metadata() {
            parse_properties(text)
        } else {
            Vec::new()
        };
        Self {
            path_text: relative.to_string_lossy().replace('\\', "/"),
            title,
            text,
            tags,
            headings,
            properties,
        }
    }
}

fn match_note(
    relative: &Path,
    text: &str,
    query: &Query,
    expr: &QueryExpr,
) -> Option<SearchHit> {
    let title = relative
        .file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .unwrap_or_else(|| relative.to_string_lossy().into_owned());
    let context = NoteContext::new(relative, &title, text, query);
    let case_sensitive = query.case_sensitive;
    if !evaluate(expr, &context, case_sensitive) {
        return None;
    }
    let title_matched = evaluate_title(expr, context.title, case_sensitive);
    let snippet = build_query_snippet(text, expr, case_sensitive);
    Some(SearchHit {
        relative: relative.to_path_buf(),
        title,
        snippet,
        title_matched,
    })
}

fn evaluate(expr: &QueryExpr, context: &NoteContext, case_sensitive: bool) -> bool {
    match expr {
        QueryExpr::And(items) => items.iter().all(|item| evaluate(item, context, case_sensitive)),
        QueryExpr::Or(items) => items.iter().any(|item| evaluate(item, context, case_sensitive)),
        QueryExpr::Not(inner) => !evaluate(inner, context, case_sensitive),
        QueryExpr::Term(term) => term_matches(term, context, case_sensitive),
        QueryExpr::Property(property) => property_matches(property, context, case_sensitive),
    }
}

fn term_matches(term: &QueryTerm, context: &NoteContext, case_sensitive: bool) -> bool {
    let pattern = &term.pattern;
    match term.scope {
        TermScope::Any => {
            pattern_matches(context.title, pattern, case_sensitive)
                || pattern_matches(context.text, pattern, case_sensitive)
        }
        TermScope::File => pattern_matches(context.title, pattern, case_sensitive),
        TermScope::Path => pattern_matches(&context.path_text, pattern, case_sensitive),
        TermScope::Content => pattern_matches(context.text, pattern, case_sensitive),
        TermScope::Line => context
            .text
            .lines()
            .any(|line| pattern_matches(line, pattern, case_sensitive)),
        TermScope::Block => context
            .text
            .lines()
            .any(|line| block_matches(line, pattern, case_sensitive)),
        TermScope::Section => context
            .headings
            .iter()
            .any(|heading| pattern_matches(heading, pattern, case_sensitive)),
        TermScope::Tag => context
            .tags
            .iter()
            .any(|tag| tag_matches(tag, pattern, case_sensitive)),
        TermScope::Task => context
            .text
            .lines()
            .any(|line| task_state(line).is_some() && pattern_matches(line, pattern, case_sensitive)),
        TermScope::TaskTodo => context.text.lines().any(|line| {
            task_state(line) == Some(false) && pattern_matches(line, pattern, case_sensitive)
        }),
        TermScope::TaskDone => context.text.lines().any(|line| {
            task_state(line) == Some(true) && pattern_matches(line, pattern, case_sensitive)
        }),
    }
}

fn evaluate_title(expr: &QueryExpr, title: &str, case_sensitive: bool) -> bool {
    match expr {
        QueryExpr::And(items) => items
            .iter()
            .all(|item| evaluate_title(item, title, case_sensitive)),
        QueryExpr::Or(items) => items
            .iter()
            .any(|item| evaluate_title(item, title, case_sensitive)),
        QueryExpr::Not(_) | QueryExpr::Property(_) => false,
        QueryExpr::Term(term) => match term.scope {
            TermScope::Any | TermScope::File | TermScope::Path => {
                pattern_matches(title, &term.pattern, case_sensitive)
            }
            _ => false,
        },
    }
}

fn property_matches(property: &PropertyTerm, context: &NoteContext, case_sensitive: bool) -> bool {
    fn key_eq(left: &str, right: &str, case_sensitive: bool) -> bool {
        if case_sensitive {
            left == right
        } else {
            left.eq_ignore_ascii_case(right) || left.to_lowercase() == right.to_lowercase()
        }
    }
    for (key, values) in &context.properties {
        if !key_eq(key, &property.key, case_sensitive) {
            continue;
        }
        match &property.value {
            None => return true,
            Some(pattern) => {
                if values
                    .iter()
                    .any(|value| pattern_matches(value, pattern, case_sensitive))
                {
                    return true;
                }
            }
        }
    }
    false
}

fn block_matches(line: &str, pattern: &Pattern, case_sensitive: bool) -> bool {
    let Some(last) = line.split_whitespace().last() else {
        return false;
    };
    let Some(block_id) = last.strip_prefix('^') else {
        return false;
    };
    if block_id.is_empty() {
        return false;
    }
    if let Pattern::Literal(value) = pattern
        && value.is_empty()
    {
        return true;
    }
    pattern_matches(block_id, pattern, case_sensitive)
}

fn tag_matches(tag: &str, pattern: &Pattern, case_sensitive: bool) -> bool {
    match pattern {
        Pattern::Regex(_) => pattern_matches(tag, pattern, case_sensitive),
        Pattern::Literal(wanted) => {
            let wanted = wanted.trim().trim_start_matches('#');
            let (tag, wanted) = if case_sensitive {
                (tag.to_owned(), wanted.to_owned())
            } else {
                (tag.to_lowercase(), wanted.to_lowercase())
            };
            tag == wanted || tag.starts_with(&format!("{wanted}/"))
        }
    }
}

fn task_state(line: &str) -> Option<bool> {
    let trimmed = line.trim_start();
    let bullet = trimmed.chars().next()?;
    if !matches!(bullet, '-' | '*' | '+') {
        return None;
    }
    let rest = trimmed[bullet.len_utf8()..].strip_prefix(" [")?;
    let mut chars = rest.chars();
    let state = chars.next()?;
    let after = chars.as_str();
    if !after.starts_with(']') {
        return None;
    }
    match state {
        ' ' => Some(false),
        'x' | 'X' => Some(true),
        _ => None,
    }
}

fn parse_properties(source: &str) -> Vec<(String, Vec<String>)> {
    let lines: Vec<&str> = source.lines().collect();
    let Some(first) = lines.first() else {
        return Vec::new();
    };
    if first.trim_start_matches('\u{feff}').trim() != "---" {
        return Vec::new();
    }
    let Some(end) = lines
        .iter()
        .enumerate()
        .skip(1)
        .find(|(_, line)| matches!(line.trim(), "---" | "..."))
        .map(|(index, _)| index)
    else {
        return Vec::new();
    };
    let mut properties: Vec<(String, Vec<String>)> = Vec::new();
    let mut current: Option<usize> = None;
    for line in &lines[1..end] {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if line.starts_with(' ') || line.starts_with('\t') {
            if let Some(item) = trimmed.strip_prefix("- ")
                && let Some(index) = current
            {
                properties[index].1.push(clean_scalar(item));
            }
            continue;
        }
        if let Some((key, value)) = line.split_once(':') {
            let key = key.trim().to_owned();
            let value = value.trim();
            let index = properties.len();
            properties.push((key, Vec::new()));
            if value.is_empty() {
                current = Some(index);
            } else {
                current = None;
                for item in split_inline_value(value) {
                    properties[index].1.push(item);
                }
            }
        }
    }
    properties
}

fn split_inline_value(value: &str) -> Vec<String> {
    let value = value.trim();
    if let Some(inner) = value.strip_prefix('[').and_then(|rest| rest.strip_suffix(']')) {
        return inner
            .split(',')
            .map(|item| clean_scalar(item.trim()))
            .filter(|item| !item.is_empty())
            .collect();
    }
    vec![clean_scalar(value)]
}

fn clean_scalar(raw: &str) -> String {
    raw.trim()
        .trim_matches(|ch| ch == '"' || ch == '\'')
        .to_owned()
}

fn build_query_snippet(text: &str, expr: &QueryExpr, case_sensitive: bool) -> String {
    let match_range = first_body_match(text, expr, case_sensitive);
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

fn first_body_match(
    text: &str,
    expr: &QueryExpr,
    case_sensitive: bool,
) -> Option<Range<usize>> {
    match expr {
        QueryExpr::And(items) | QueryExpr::Or(items) => items
            .iter()
            .find_map(|item| first_body_match(text, item, case_sensitive)),
        QueryExpr::Not(_) | QueryExpr::Property(_) => None,
        QueryExpr::Term(term) => match term.scope {
            TermScope::Any | TermScope::Content | TermScope::Line => {
                find_pattern(text, &term.pattern, case_sensitive)
            }
            _ => None,
        },
    }
}

fn find_pattern(text: &str, pattern: &Pattern, case_sensitive: bool) -> Option<Range<usize>> {
    match pattern {
        Pattern::Literal(needle) => {
            if needle.is_empty() {
                return None;
            }
            if case_sensitive {
                text.find(needle).map(|start| start..start + needle.len())
            } else {
                find_case_insensitive(text, needle)
            }
        }
        Pattern::Regex(regex) => regex.find(text).map(|found| found.start()..found.end()),
    }
}

/// 不区分大小写地查找 `needle`，返回原文中的字节范围。
fn find_case_insensitive(haystack: &str, needle: &str) -> Option<Range<usize>> {
    let needle_lower = needle.to_lowercase();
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
    let position = lowered.find(&needle_lower)?;
    let end = position + needle_lower.len();
    Some(origin[position]..origin[end.min(origin.len() - 1)])
}
