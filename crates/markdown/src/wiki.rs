use std::ops::Range;

/// 解析后的 WikiLink，同时用于正文渲染、点击识别和元数据提取。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WikiLink {
    /// 目标笔记名，`[[#标题]]` 形式时为空。
    pub target: String,
    /// `#` 后的标题锚点。
    pub heading: Option<String>,
    /// 显示文本：别名、目标名或标题。
    pub label: String,
    /// `![[...]]` 嵌入形式。
    pub embed: bool,
}

/// 解析 `[[...]]` 内部文本，不是有效链接时返回 `None`。
pub fn parse_wiki_link_inner(inner: &str) -> Option<WikiLink> {
    let (left, alias) = match inner.split_once('|') {
        Some((left, alias)) => (left, Some(alias.trim())),
        None => (inner, None),
    };
    let (target, heading) = match left.split_once('#') {
        Some((target, heading)) => (target.trim().to_owned(), Some(heading.trim().to_owned())),
        None => (left.trim().to_owned(), None),
    };
    let heading = heading.filter(|heading| !heading.is_empty());
    if target.is_empty() && heading.is_none() {
        return None;
    }
    let label = match alias {
        Some(alias) if !alias.is_empty() => alias.to_owned(),
        _ if !target.is_empty() => target.clone(),
        _ => heading.clone().unwrap_or_default(),
    };
    Some(WikiLink {
        target,
        heading,
        label,
        embed: false,
    })
}

/// 查找一行中的全部 WikiLink，返回包含括号与 `!` 的字符范围。
pub fn find_wiki_links(line: &str) -> Vec<(Range<usize>, WikiLink)> {
    let chars: Vec<char> = line.chars().collect();
    let mut links = Vec::new();
    let mut index = 0;
    while index < chars.len() {
        if chars[index] == '['
            && chars.get(index + 1) == Some(&'[')
            && let Some(end) = find_end(&chars, index + 2)
        {
            let inner: String = chars[index + 2..end].iter().collect();
            if let Some(mut link) = parse_wiki_link_inner(&inner) {
                let start = if index > 0 && chars[index - 1] == '!' {
                    link.embed = true;
                    index - 1
                } else {
                    index
                };
                links.push((start..end + 2, link));
                index = end + 2;
                continue;
            }
        }
        index += 1;
    }
    links
}

/// 返回包含指定字符位置（字符索引）的 WikiLink。
pub fn wiki_link_at(line: &str, char_index: usize) -> Option<(Range<usize>, WikiLink)> {
    find_wiki_links(line)
        .into_iter()
        .find(|(range, _)| range.start <= char_index && char_index < range.end)
}

fn find_end(chars: &[char], start: usize) -> Option<usize> {
    let mut index = start;
    while index + 1 < chars.len() {
        if chars[index] == ']' && chars[index + 1] == ']' {
            return Some(index);
        }
        if chars[index] == '[' {
            return None;
        }
        index += 1;
    }
    None
}
