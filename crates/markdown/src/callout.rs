/// Obsidian 风格的 Callout 标识。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Callout {
    /// 归一化后的小写类型，如 `note`、`warning`。
    pub kind: String,
    /// 标题；未显式给出时为类型名首字符大写的形式。
    pub title: String,
}

/// 引用块首行中解析出的 Callout 标记。
pub(crate) struct CalloutHeader {
    pub callout: Callout,
    /// 首行中需要从正文里移除的字符数，包含标记、标题、行尾空白与换行。
    pub consumed_chars: usize,
}

/// 解析引用块首行中的 `[!type]` 标记；不是 Callout 时返回 `None`。
pub(crate) fn parse_callout_header(text: &str) -> Option<CalloutHeader> {
    let first_line_end = text.find('\n').unwrap_or(text.len());
    let first_line = &text[..first_line_end];
    let inner = first_line.trim_start().strip_prefix("[!")?;
    let close = inner.find(']')?;
    let kind = normalize_kind(&inner[..close])?;
    let rest = &inner[close + 1..];
    // `[!info]-` / `[!info]+` 为折叠标记，紧跟在右括号之后。
    let rest = rest.strip_prefix(['+', '-']).unwrap_or(rest).trim();
    let title = if rest.is_empty() {
        default_title(&kind)
    } else {
        rest.to_owned()
    };
    let consumed_chars = if first_line_end < text.len() {
        text[..first_line_end + 1].chars().count()
    } else {
        first_line.chars().count()
    };
    Some(CalloutHeader {
        callout: Callout { kind, title },
        consumed_chars,
    })
}

fn normalize_kind(raw: &str) -> Option<String> {
    let kind = raw.trim_end_matches(['+', '-']).trim().to_lowercase();
    let valid = !kind.is_empty()
        && kind
            .chars()
            .all(|ch| ch.is_alphanumeric() || ch == '-' || ch == '_');
    valid.then_some(kind)
}

fn default_title(kind: &str) -> String {
    let mut chars = kind.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => kind.to_owned(),
    }
}
