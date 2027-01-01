use crate::buffer::AppliedEdit;
use crate::selection::Selection;
use crate::Editor;

/// 编辑器行为配置，对齐 Obsidian「编辑器」设置中的默认值。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EditConfig {
    pub indent_with_tabs: bool,
    pub tab_size: usize,
    pub smart_lists: bool,
    pub auto_pair: bool,
}

impl Default for EditConfig {
    fn default() -> Self {
        Self {
            indent_with_tabs: false,
            tab_size: 4,
            smart_lists: true,
            auto_pair: true,
        }
    }
}

impl EditConfig {
    pub fn indent_unit(&self) -> String {
        if self.indent_with_tabs {
            "\t".to_owned()
        } else {
            " ".repeat(self.tab_size.max(1))
        }
    }
}

/// 列表前缀类型。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ListMarker {
    Bullet(char),
    Ordered { number: usize, delimiter: char },
    Task(bool),
}

impl ListMarker {
    fn to_prefix(self) -> String {
        match self {
            Self::Bullet(ch) => format!("{ch} "),
            Self::Ordered { number, delimiter } => format!("{number}{delimiter} "),
            Self::Task(checked) => {
                if checked {
                    "- [x] ".to_owned()
                } else {
                    "- [ ] ".to_owned()
                }
            }
        }
    }
}

impl Editor {
    pub fn config(&self) -> EditConfig {
        self.config
    }

    pub fn set_config(&mut self, config: EditConfig) {
        self.config = config;
    }

    /// 用标记包裹选区；已包裹时移除标记；空选区插入一对标记并把光标放在中间。
    pub fn toggle_wrap(&mut self, marker: &str) -> Option<AppliedEdit> {
        if marker.is_empty() {
            return None;
        }
        let marker_len = marker.chars().count();
        let range = self.selection.range();
        let chars: Vec<char> = self.buffer.text().chars().collect();
        if range.is_empty() {
            let cursor = range.start;
            let insertion = format!("{marker}{marker}");
            let edit = self.replace(cursor..cursor, &insertion).ok().flatten()?;
            self.selection.collapse_to(cursor + marker_len);
            self.desired_column = None;
            return Some(edit);
        }
        let selected: String = chars[range.clone()].iter().collect();
        let selected_len = selected.chars().count();
        if selected_len >= marker_len * 2
            && selected.starts_with(marker)
            && selected.ends_with(marker)
        {
            let inner: String = chars[range.start + marker_len..range.end - marker_len]
                .iter()
                .collect();
            let edit = self.replace(range.clone(), &inner).ok().flatten()?;
            self.selection = Selection::new(range.start, range.start + inner.chars().count());
            self.desired_column = None;
            return Some(edit);
        }
        let wrapped_before = range.start >= marker_len
            && marker_matches(&chars, range.start - marker_len, marker);
        let wrapped_after = marker_matches(&chars, range.end, marker);
        if wrapped_before && wrapped_after {
            let outer_start = range.start - marker_len;
            let outer_end = range.end + marker_len;
            let edit = self
                .replace(outer_start..outer_end, &selected)
                .ok()
                .flatten()?;
            self.selection = Selection::new(outer_start, outer_start + selected_len);
            self.desired_column = None;
            return Some(edit);
        }
        let replacement = format!("{marker}{selected}{marker}");
        let edit = self.replace(range.clone(), &replacement).ok().flatten()?;
        self.selection = Selection::new(range.start + marker_len, range.start + marker_len + selected_len);
        self.desired_column = None;
        Some(edit)
    }

    pub fn toggle_bold(&mut self) -> Option<AppliedEdit> {
        self.toggle_wrap("**")
    }

    pub fn toggle_italic(&mut self) -> Option<AppliedEdit> {
        self.toggle_wrap("*")
    }

    pub fn toggle_strikethrough(&mut self) -> Option<AppliedEdit> {
        self.toggle_wrap("~~")
    }

    pub fn toggle_highlight(&mut self) -> Option<AppliedEdit> {
        self.toggle_wrap("==")
    }

    pub fn toggle_inline_code(&mut self) -> Option<AppliedEdit> {
        self.toggle_wrap("`")
    }
}

impl Editor {
    /// 设置或清除标题级别；`None` 清除标题。
    pub fn set_heading(&mut self, level: Option<u8>) -> Option<AppliedEdit> {
        self.transform_lines(|line, _| transform_heading(line, level))
    }

    pub fn toggle_quote(&mut self) -> Option<AppliedEdit> {
        let (start_line, end_line) = self.selected_line_bounds();
        let all_quoted = (start_line..=end_line)
            .all(|line| is_quoted(&self.buffer.line(line)));
        self.transform_lines(|line, _| {
            if all_quoted {
                strip_quote(line)
            } else {
                quote_line(line)
            }
        })
    }

    pub fn toggle_bullet_list(&mut self) -> Option<AppliedEdit> {
        self.toggle_list(|marker, _index| match marker {
            Some(ListMarker::Bullet(_)) => None,
            _ => Some(ListMarker::Bullet('-')),
        }, |marker| matches!(marker, ListMarker::Bullet(_)))
    }

    pub fn toggle_numbered_list(&mut self) -> Option<AppliedEdit> {
        self.toggle_list(
            |_, index| Some(ListMarker::Ordered {
                number: index + 1,
                delimiter: '.',
            }),
            |marker| matches!(marker, ListMarker::Ordered { .. }),
        )
    }

    pub fn toggle_task_list(&mut self) -> Option<AppliedEdit> {
        self.toggle_list(|_, _| Some(ListMarker::Task(false)), |marker| {
            matches!(marker, ListMarker::Task(_))
        })
    }

    fn toggle_list(
        &mut self,
        target: impl Fn(Option<ListMarker>, usize) -> Option<ListMarker>,
        already: impl Fn(ListMarker) -> bool,
    ) -> Option<AppliedEdit> {
        let (start_line, end_line) = self.selected_line_bounds();
        let all_already = (start_line..=end_line).all(|line| {
            parse_list_prefix(&self.buffer.line(line)).is_some_and(|(_, marker, _)| already(marker))
        });
        let mut edit = None;
        for line in (start_line..=end_line).rev() {
            let text = self.buffer.line(line);
            let (indent, existing, content) = match parse_list_prefix(&text) {
                Some((indent, marker, content)) => (indent.to_owned(), Some(marker), content.to_owned()),
                None => {
                    let (indent, rest) = split_indent(&text);
                    (indent.to_owned(), None, rest.to_owned())
                }
            };
            let new_text = if all_already {
                format!("{indent}{content}")
            } else {
                let marker = target(existing, line - start_line).unwrap_or(ListMarker::Bullet('-'));
                format!("{indent}{}{content}", marker.to_prefix())
            };
            if new_text != text {
                let line_start = self.buffer.line_start(line);
                let line_end = self.buffer.line_end(line);
                if let Some(applied) = self.replace(line_start..line_end, &new_text).ok().flatten() {
                    edit = Some(applied);
                }
            }
        }
        edit
    }

    /// 在当前行插入 Callout 模板，原有文本成为正文。
    pub fn insert_callout(&mut self, kind: &str) -> Option<AppliedEdit> {
        let kind = if kind.trim().is_empty() { "note" } else { kind.trim() };
        let line = self.buffer.line_of(self.selection.range().start);
        let line_start = self.buffer.line_start(line);
        let insertion = format!("> [!{kind}]\n> ");
        let edit = self.replace(line_start..line_start, &insertion).ok().flatten()?;
        self.selection
            .collapse_to(line_start + insertion.chars().count());
        self.desired_column = None;
        Some(edit)
    }

    pub fn indent_lines(&mut self) -> Option<AppliedEdit> {
        let unit = self.config.indent_unit();
        let (start_line, end_line) = self.selected_line_bounds();
        let mut edit = None;
        for line in (start_line..=end_line).rev() {
            if self.buffer.line(line).is_empty() {
                continue;
            }
            let line_start = self.buffer.line_start(line);
            if let Some(applied) = self.replace(line_start..line_start, &unit).ok().flatten() {
                edit = Some(applied);
            }
        }
        self.selection.clamp(self.buffer.len_chars());
        edit
    }

    pub fn outdent_lines(&mut self) -> Option<AppliedEdit> {
        let (start_line, end_line) = self.selected_line_bounds();
        let removed = if self.config.indent_with_tabs {
            1
        } else {
            self.config.tab_size.max(1)
        };
        let mut edit = None;
        for line in (start_line..=end_line).rev() {
            let text = self.buffer.line(line);
            let leading = text.chars().take_while(|ch| *ch == ' ' || *ch == '\t').count();
            if leading == 0 {
                continue;
            }
            let remove = if self.config.indent_with_tabs && text.starts_with('\t') {
                1
            } else {
                removed.min(leading)
            };
            let line_start = self.buffer.line_start(line);
            if let Some(applied) = self
                .replace(line_start..line_start + remove, "")
                .ok()
                .flatten()
            {
                edit = Some(applied);
            }
        }
        self.selection.clamp(self.buffer.len_chars());
        edit
    }
}

impl Editor {
    /// 智能列表换行：在列表项内回车自动续写标记，空列表项回车退出列表。
    pub(crate) fn smart_list_newline(&mut self) -> Option<AppliedEdit> {
        let range = self.selection.range();
        if !range.is_empty() {
            return None;
        }
        let cursor = range.start;
        let line_idx = self.buffer.line_of(cursor);
        let line_start = self.buffer.line_start(line_idx);
        let line = self.buffer.line(line_idx);
        let local_cursor = cursor.saturating_sub(line_start);
        let local_byte = char_to_byte(&line, local_cursor);
        let (before, after) = line.split_at(local_byte);
        let (indent, marker, content_before) = parse_list_prefix(before)?;
        if content_before.trim().is_empty() && after.trim().is_empty() {
            let line_end = line_start + line.chars().count();
            let edit = self.replace(line_start..line_end, "").ok().flatten()?;
            self.selection.collapse_to(line_start);
            self.desired_column = None;
            return Some(edit);
        }
        let next = match marker {
            ListMarker::Bullet(ch) => ListMarker::Bullet(ch),
            ListMarker::Ordered { number, delimiter } => ListMarker::Ordered {
                number: number + 1,
                delimiter,
            },
            ListMarker::Task(_) => ListMarker::Task(false),
        };
        let insertion = format!("\n{indent}{}", next.to_prefix());
        let edit = self.replace(cursor..cursor, &insertion).ok().flatten()?;
        self.selection.collapse_to(cursor + insertion.chars().count());
        self.desired_column = None;
        Some(edit)
    }

    /// 输入单个字符并按配置自动配对括号与 Markdown 标记。
    pub fn insert_char_auto_paired(&mut self, ch: char) -> Option<AppliedEdit> {
        if !self.config.auto_pair {
            return self.insert_text(&ch.to_string());
        }
        let range = self.selection.range();
        let Some(close) = pair_close(ch) else {
            return self.insert_text(&ch.to_string());
        };
        if !range.is_empty() {
            let selected: String = self
                .buffer
                .text()
                .chars()
                .skip(range.start)
                .take(range.end - range.start)
                .collect();
            let replacement = format!("{ch}{selected}{close}");
            let edit = self.replace(range.clone(), &replacement).ok().flatten()?;
            let start = range.start + 1;
            self.selection = Selection::new(start, start + selected.chars().count());
            self.desired_column = None;
            return Some(edit);
        }
        let cursor = range.start;
        if self.buffer.text().chars().nth(cursor) == Some(ch) && is_closing_pair(ch) {
            self.set_cursor(cursor + 1);
            return None;
        }
        let insertion = format!("{ch}{close}");
        let edit = self.replace(cursor..cursor, &insertion).ok().flatten()?;
        self.selection.collapse_to(cursor + 1);
        self.desired_column = None;
        Some(edit)
    }
}

fn marker_matches(chars: &[char], start: usize, marker: &str) -> bool {
    let marker_chars: Vec<char> = marker.chars().collect();
    chars.get(start..start + marker_chars.len()) == Some(marker_chars.as_slice())
}

fn pair_close(ch: char) -> Option<char> {
    match ch {
        '(' => Some(')'),
        '[' => Some(']'),
        '{' => Some('}'),
        '"' | '\'' | '`' | '*' | '_' | '~' | '=' => Some(ch),
        _ => None,
    }
}

fn is_closing_pair(ch: char) -> bool {
    matches!(ch, ')' | ']' | '}' | '"' | '\'' | '`' | '*' | '_' | '~' | '=')
}

impl Editor {
    fn transform_lines(
        &mut self,
        transform: impl Fn(&str, usize) -> String,
    ) -> Option<AppliedEdit> {
        let (start_line, end_line) = self.selected_line_bounds();
        let mut edit = None;
        for line in (start_line..=end_line).rev() {
            let text = self.buffer.line(line);
            let replaced = transform(&text, line - start_line);
            if replaced == text {
                continue;
            }
            let line_start = self.buffer.line_start(line);
            let line_end = self.buffer.line_end(line);
            if let Some(applied) = self.replace(line_start..line_end, &replaced).ok().flatten() {
                edit = Some(applied);
            }
        }
        self.selection.clamp(self.buffer.len_chars());
        edit
    }

    fn selected_line_bounds(&self) -> (usize, usize) {
        let range = self.selection.range();
        let start_line = self.buffer.line_of(range.start);
        let mut end_line = self.buffer.line_of(range.end);
        if end_line > start_line && range.end == self.buffer.line_start(end_line) {
            end_line -= 1;
        }
        (start_line, end_line)
    }
}

fn split_indent(line: &str) -> (&str, &str) {
    let index = line
        .find(|ch| ch != ' ' && ch != '\t')
        .unwrap_or(line.len());
    line.split_at(index)
}

fn heading_prefix_len(rest: &str) -> Option<usize> {
    let hashes = rest.chars().take_while(|ch| *ch == '#').count();
    if hashes == 0 || hashes > 6 {
        return None;
    }
    match rest[hashes..].chars().next() {
        Some(' ' | '\t') => Some(hashes + 1),
        None => Some(hashes),
        _ => None,
    }
}

pub fn transform_heading(line: &str, level: Option<u8>) -> String {
    let (indent, rest) = split_indent(line);
    let content = match heading_prefix_len(rest) {
        Some(len) => &rest[len..],
        None => rest,
    };
    match level {
        Some(level) => format!("{indent}{} {content}", "#".repeat(level.clamp(1, 6) as usize)),
        None => format!("{indent}{content}"),
    }
}

fn is_quoted(line: &str) -> bool {
    let trimmed = line.trim_start();
    trimmed == ">" || trimmed.starts_with("> ")
}

fn quote_line(line: &str) -> String {
    format!("> {line}")
}

fn strip_quote(line: &str) -> String {
    let trimmed = line.trim_start();
    if let Some(rest) = trimmed.strip_prefix("> ") {
        rest.to_owned()
    } else if trimmed == ">" {
        String::new()
    } else {
        line.to_owned()
    }
}

fn parse_list_prefix(line: &str) -> Option<(&str, ListMarker, &str)> {
    let (indent, rest) = split_indent(line);
    if let Some((checked, content)) = parse_task_item(rest) {
        return Some((indent, ListMarker::Task(checked), content));
    }
    if let Some(first) = rest.chars().next()
        && matches!(first, '-' | '*' | '+')
    {
        let after = &rest[first.len_utf8()..];
        if let Some(content) = after.strip_prefix(' ') {
            return Some((indent, ListMarker::Bullet(first), content));
        }
    }
    if let Some((marker, content)) = parse_ordered_item(rest) {
        return Some((indent, marker, content));
    }
    None
}

fn parse_task_item(rest: &str) -> Option<(bool, &str)> {
    let first = rest.chars().next()?;
    if !matches!(first, '-' | '*' | '+') {
        return None;
    }
    let after_bullet = rest[first.len_utf8()..].strip_prefix(" [")?;
    let mut chars = after_bullet.chars();
    let state = chars.next()?;
    if !matches!(state, ' ' | 'x' | 'X') {
        return None;
    }
    let content = chars.as_str().strip_prefix("] ")?;
    Some((state != ' ', content))
}

fn parse_ordered_item(rest: &str) -> Option<(ListMarker, &str)> {
    let digits = rest.chars().take_while(|ch| ch.is_ascii_digit()).count();
    if digits == 0 {
        return None;
    }
    let after_digits = &rest[digits..];
    let delimiter = after_digits.chars().next()?;
    if !matches!(delimiter, '.' | ')') {
        return None;
    }
    let content = after_digits[delimiter.len_utf8()..].strip_prefix(' ')?;
    let number: usize = rest[..digits].parse().ok()?;
    Some((ListMarker::Ordered { number, delimiter }, content))
}

fn char_to_byte(text: &str, char_idx: usize) -> usize {
    text.char_indices()
        .nth(char_idx)
        .map(|(byte_index, _)| byte_index)
        .unwrap_or(text.len())
}
