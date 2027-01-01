use markdown::{Block, Document, plain_text_of_inlines};

/// 笔记中的一个标题条目，用于大纲。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HeadingEntry {
    pub level: u8,
    pub text: String,
    /// 标题所在行，从 1 开始。
    pub line: usize,
}

/// 笔记元数据：标签、指向其他笔记的 WikiLink 和大纲标题。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NoteAnalysis {
    pub tags: Vec<String>,
    pub links: Vec<String>,
    pub headings: Vec<HeadingEntry>,
}

/// 分析笔记源文本与已解析文档。
pub fn analyze(source: &str, document: &Document) -> NoteAnalysis {
    let (tags, links) = scan_source(source);
    NoteAnalysis {
        tags,
        links,
        headings: collect_headings(document),
    }
}

pub fn collect_headings(document: &Document) -> Vec<HeadingEntry> {
    document
        .blocks
        .iter()
        .filter_map(|block| match block {
            Block::Heading {
                level,
                content,
                source,
            } => Some(HeadingEntry {
                level: *level,
                text: plain_text_of_inlines(content),
                line: source.start_line,
            }),
            _ => None,
        })
        .collect()
}

/// 扫描源文本中的标签与 WikiLink，忽略 Frontmatter、围栏代码块和行内代码。
fn scan_source(source: &str) -> (Vec<String>, Vec<String>) {
    let lines: Vec<&str> = source
        .split('\n')
        .map(|line| line.trim_end_matches('\r'))
        .collect();
    let mut tags = Vec::new();
    let mut links = Vec::new();
    let mut index = 0;
    if let Some(front_matter_end) = front_matter_end(&lines) {
        collect_front_matter_tags(&lines[1..front_matter_end], &mut tags);
        index = front_matter_end + 1;
    }
    let mut fence: Option<(char, usize)> = None;
    for line in &lines[index..] {
        if let Some((marker, count)) = fence {
            if is_fence_line(line, marker, count) {
                fence = None;
            }
            continue;
        }
        if let Some(open) = fence_open(line) {
            fence = Some(open);
            continue;
        }
        scan_line(line, &mut tags, &mut links);
    }
    (dedupe_tags(tags), dedupe(links))
}

fn front_matter_end(lines: &[&str]) -> Option<usize> {
    let first = lines.first()?.trim_start_matches('\u{feff}').trim();
    if first != "---" {
        return None;
    }
    lines
        .iter()
        .enumerate()
        .skip(1)
        .find(|(_, line)| matches!(line.trim(), "---" | "..."))
        .map(|(index, _)| index)
}

fn fence_open(line: &str) -> Option<(char, usize)> {
    let trimmed = line.trim_start();
    let marker = trimmed.chars().next()?;
    if marker != '`' && marker != '~' {
        return None;
    }
    let count = trimmed.chars().take_while(|ch| *ch == marker).count();
    (count >= 3).then_some((marker, count))
}

fn is_fence_line(line: &str, marker: char, count: usize) -> bool {
    let trimmed = line.trim();
    let run = trimmed.chars().take_while(|ch| *ch == marker).count();
    run >= count
        && trimmed
            .chars()
            .skip(run)
            .all(|ch| ch == marker || ch.is_whitespace())
}

fn collect_front_matter_tags(lines: &[&str], tags: &mut Vec<String>) {
    let mut in_tags = false;
    for line in lines {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("tags:") {
            in_tags = true;
            add_inline_tags(rest, tags);
            continue;
        }
        if in_tags {
            if let Some(item) = trimmed.strip_prefix("- ") {
                add_tag(item, tags);
            } else if trimmed.is_empty() {
                continue;
            } else {
                in_tags = false;
            }
        }
    }
}

fn add_inline_tags(value: &str, tags: &mut Vec<String>) {
    let value = value.trim();
    let value = value
        .strip_prefix('[')
        .and_then(|rest| rest.strip_suffix(']'))
        .unwrap_or(value);
    for item in value.split([',', ' ']) {
        add_tag(item, tags);
    }
}

fn add_tag(raw: &str, tags: &mut Vec<String>) {
    let tag = raw
        .trim()
        .trim_matches(|ch| ch == '"' || ch == '\'')
        .trim_start_matches('#')
        .trim();
    if !tag.is_empty() {
        tags.push(tag.to_owned());
    }
}

/// 扫描一行普通 Markdown 正文，收集行内标签与 WikiLink。
fn scan_line(line: &str, tags: &mut Vec<String>, links: &mut Vec<String>) {
    let chars: Vec<char> = line.chars().collect();
    let mut index = 0;
    while index < chars.len() {
        let ch = chars[index];
        if ch == '`' {
            let run = backtick_run(&chars, index);
            index = skip_code_span(&chars, index + run, run);
            continue;
        }
        if ch == '\\' {
            index += 2;
            continue;
        }
        if ch == '['
            && chars.get(index + 1) == Some(&'[')
            && let Some(end) = find_wiki_link_end(&chars, index + 2)
        {
            let inner: String = chars[index + 2..end].iter().collect();
            if let Some(target) = wiki_link_target(&inner) {
                links.push(target);
            }
            index = end + 2;
            continue;
        }
        if ch == '#' && is_tag_start(&chars, index) {
            let mut end = index + 1;
            while end < chars.len() && is_tag_char(chars[end]) {
                end += 1;
            }
            let candidate: String = chars[index + 1..end].iter().collect();
            if !candidate.is_empty() && candidate.chars().any(|c| !c.is_ascii_digit()) {
                tags.push(candidate);
            }
            index = end;
            continue;
        }
        index += 1;
    }
}

fn backtick_run(chars: &[char], start: usize) -> usize {
    chars[start..].iter().take_while(|ch| **ch == '`').count()
}

fn skip_code_span(chars: &[char], mut index: usize, run: usize) -> usize {
    while index < chars.len() {
        if chars[index] == '`' {
            let closing = backtick_run(chars, index);
            if closing == run {
                return index + closing;
            }
            index += closing;
        } else {
            index += 1;
        }
    }
    chars.len()
}

fn find_wiki_link_end(chars: &[char], start: usize) -> Option<usize> {
    let mut index = start;
    while index + 1 < chars.len() {
        if chars[index] == ']' && chars[index + 1] == ']' {
            return Some(index);
        }
        if chars[index] == '\n' || chars[index] == '[' {
            return None;
        }
        index += 1;
    }
    None
}

fn wiki_link_target(inner: &str) -> Option<String> {
    let target = inner
        .split('|')
        .next()
        .unwrap_or("")
        .split('#')
        .next()
        .unwrap_or("")
        .trim();
    (!target.is_empty()).then(|| target.to_owned())
}

fn is_tag_start(chars: &[char], index: usize) -> bool {
    let next = match chars.get(index + 1) {
        Some(next) => *next,
        None => return false,
    };
    if !is_tag_char(next) {
        return false;
    }
    if index == 0 {
        return true;
    }
    let previous = chars[index - 1];
    previous.is_whitespace() || matches!(previous, '(' | '[' | '>' | '，' | '。' | '；' | '：')
}

fn is_tag_char(ch: char) -> bool {
    ch.is_alphanumeric() || matches!(ch, '_' | '-' | '/')
}

fn dedupe(values: Vec<String>) -> Vec<String> {
    let mut seen = Vec::new();
    let mut result = Vec::new();
    for value in values {
        let key = value.to_lowercase();
        if !seen.contains(&key) {
            seen.push(key);
            result.push(value);
        }
    }
    result
}

fn dedupe_tags(tags: Vec<String>) -> Vec<String> {
    dedupe(tags)
}
