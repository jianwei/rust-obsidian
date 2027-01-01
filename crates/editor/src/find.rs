use std::fmt;
use std::ops::Range;

use regex::RegexBuilder;

/// 编辑器查找选项，对应 Obsidian 查找栏开关。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct FindOptions {
    pub case_sensitive: bool,
    pub whole_word: bool,
    pub use_regex: bool,
}

/// 查找表达式无法解析（目前只有正则语法错误）。
#[derive(Debug)]
pub struct FindError {
    message: String,
}

impl fmt::Display for FindError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for FindError {}

/// 在文本中查找全部匹配，返回字符范围；空匹配会被跳过。
pub fn find_matches(
    text: &str,
    query: &str,
    options: FindOptions,
) -> Result<Vec<Range<usize>>, FindError> {
    if query.is_empty() {
        return Ok(Vec::new());
    }
    let mut matches = if options.use_regex {
        regex_matches(text, query, options)?
    } else {
        literal_matches(text, query, options.case_sensitive)
    };
    if options.whole_word {
        matches.retain(|range| is_whole_word(text, range));
    }
    Ok(matches)
}

fn literal_matches(text: &str, query: &str, case_sensitive: bool) -> Vec<Range<usize>> {
    if case_sensitive {
        return byte_matches(text, text, query);
    }
    let (lowered, origin) = lower_with_origin(text);
    let needle: String = query.to_lowercase();
    let mut matches = Vec::new();
    let mut byte_cursor = 0;
    while byte_cursor < lowered.len() {
        let Some(found) = lowered[byte_cursor..].find(&needle) else {
            break;
        };
        let start_byte = byte_cursor + found;
        let end_byte = start_byte + needle.len();
        let start_lower_char = lowered[..start_byte].chars().count();
        let end_lower_char = lowered[..end_byte].chars().count();
        if start_lower_char < end_lower_char {
            let start = origin[start_lower_char];
            let end = origin[end_lower_char - 1] + 1;
            matches.push(start..end);
        }
        byte_cursor = end_byte;
    }
    matches
}

fn byte_matches(source: &str, haystack: &str, needle: &str) -> Vec<Range<usize>> {
    let mut matches = Vec::new();
    let mut byte_cursor = 0;
    while byte_cursor <= haystack.len() {
        let Some(found) = haystack[byte_cursor..].find(needle) else {
            break;
        };
        let start_byte = byte_cursor + found;
        let end_byte = start_byte + needle.len();
        let start = source[..start_byte.min(source.len())].chars().count();
        let end = source[..end_byte.min(source.len())].chars().count();
        matches.push(start..end);
        byte_cursor = end_byte;
    }
    matches
}

fn lower_with_origin(source: &str) -> (String, Vec<usize>) {
    let mut lowered = String::with_capacity(source.len());
    let mut origin = Vec::with_capacity(source.len());
    for (index, ch) in source.chars().enumerate() {
        for lower in ch.to_lowercase() {
            lowered.push(lower);
            origin.push(index);
        }
    }
    (lowered, origin)
}

fn regex_matches(
    text: &str,
    query: &str,
    options: FindOptions,
) -> Result<Vec<Range<usize>>, FindError> {
    let regex = RegexBuilder::new(query)
        .case_insensitive(!options.case_sensitive)
        .build()
        .map_err(|error| FindError {
            message: format!("正则语法错误：{error}"),
        })?;
    let mut matches = Vec::new();
    for found in regex.find_iter(text) {
        if found.start() == found.end() {
            continue;
        }
        let start = text[..found.start()].chars().count();
        let end = text[..found.end()].chars().count();
        matches.push(start..end);
    }
    Ok(matches)
}

fn is_whole_word(text: &str, range: &Range<usize>) -> bool {
    let chars: Vec<char> = text.chars().collect();
    let before = range.start.checked_sub(1).and_then(|i| chars.get(i));
    let after = chars.get(range.end);
    let starts_at_boundary = before.is_none_or(|ch| !is_word_char(*ch));
    let ends_at_boundary = after.is_none_or(|ch| !is_word_char(*ch));
    starts_at_boundary && ends_at_boundary
}

fn is_word_char(ch: char) -> bool {
    ch.is_alphanumeric() || ch == '_'
}

use crate::Editor;

impl Editor {
    /// 在当前文本中查找全部匹配（字符范围）。
    pub fn find_matches(
        &self,
        query: &str,
        options: FindOptions,
    ) -> Result<Vec<Range<usize>>, FindError> {
        find_matches(&self.text(), query, options)
    }

    /// 选中下一个或上一个匹配，自动回绕；没有匹配时返回 `None`。
    pub fn select_next_match(
        &mut self,
        query: &str,
        options: FindOptions,
        forward: bool,
    ) -> Result<Option<Range<usize>>, FindError> {
        let matches = self.find_matches(query, options)?;
        if matches.is_empty() {
            return Ok(None);
        }
        let selection = self.selection.range();
        let chosen = if forward {
            matches
                .iter()
                .find(|range| range.start >= selection.end)
                .or_else(|| matches.first())
        } else {
            matches
                .iter()
                .rev()
                .find(|range| range.end <= selection.start)
                .or_else(|| matches.last())
        }
        .cloned()
        .expect("匹配列表非空");
        self.select_range(chosen.clone());
        Ok(Some(chosen))
    }

    /// 替换全部匹配并作为一次编辑提交，返回替换数量。
    pub fn replace_all(
        &mut self,
        query: &str,
        replacement: &str,
        options: FindOptions,
    ) -> Result<usize, FindError> {
        let source = self.text();
        let matches = find_matches(&source, query, options)?;
        if matches.is_empty() {
            return Ok(0);
        }
        let chars: Vec<char> = source.chars().collect();
        let mut output = String::with_capacity(source.len());
        let mut cursor = 0;
        for range in &matches {
            output.extend(chars[cursor..range.start].iter());
            output.push_str(replacement);
            cursor = range.end;
        }
        output.extend(chars[cursor..].iter());
        if output == source {
            return Ok(0);
        }
        self.replace(0..chars.len(), &output).ok().flatten();
        let head = self.selection.range().start.min(output.chars().count());
        self.selection.collapse_to(head);
        self.desired_column = None;
        Ok(matches.len())
    }
}
