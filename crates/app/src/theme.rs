use std::collections::BTreeMap;

use gpui::{Hsla, WindowAppearance, rgb};

/// Callout 的语义分组，用于统一配色与图标。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CalloutTone {
    Info,
    Success,
    Warning,
    Danger,
    Question,
    Quote,
}

/// 按 Callout 类型名称归类，未知类型归入信息类。
pub fn callout_tone(kind: &str) -> CalloutTone {
    match kind {
        "tip" | "hint" | "important" | "success" | "check" | "done" => CalloutTone::Success,
        "warning" | "caution" | "attention" => CalloutTone::Warning,
        "danger" | "error" | "failure" | "fail" | "missing" | "bug" => CalloutTone::Danger,
        "question" | "help" | "faq" => CalloutTone::Question,
        "quote" | "cite" => CalloutTone::Quote,
        _ => CalloutTone::Info,
    }
}

/// 界面配色，随系统明暗外观切换。
#[derive(Debug, Clone, Copy)]
pub struct Palette {
    pub background: Hsla,
    pub sidebar: Hsla,
    pub border: Hsla,
    pub text: Hsla,
    pub muted_text: Hsla,
    pub accent: Hsla,
    pub selected: Hsla,
    pub hover: Hsla,
    pub code_background: Hsla,
    pub quote_border: Hsla,
    dark: bool,
}

impl Palette {
    pub fn for_appearance(appearance: WindowAppearance) -> Self {
        match appearance {
            WindowAppearance::Dark | WindowAppearance::VibrantDark => Self::dark(),
            _ => Self::light(),
        }
    }

    fn light() -> Self {
        Self::from_tokens(&ThemeTokens::obsidian_light(), false)
    }

    fn dark() -> Self {
        Self::from_tokens(&ThemeTokens::obsidian_dark(), true)
    }

    /// 从 Obsidian 主题变量构建配色；缺失或无法解析的变量回退到默认值。
    pub fn from_tokens(tokens: &ThemeTokens, dark: bool) -> Self {
        let fallback = if dark {
            &ThemeTokens::obsidian_dark()
        } else {
            &ThemeTokens::obsidian_light()
        };
        let read = |name: &str| {
            tokens
                .get(name)
                .and_then(parse_color)
                .unwrap_or_else(|| {
                    fallback
                        .get(name)
                        .and_then(parse_color)
                        .expect("默认主题变量可解析")
                })
        };
        Self {
            background: read("background-primary"),
            sidebar: read("background-secondary"),
            border: read("background-modifier-border"),
            text: read("text-normal"),
            muted_text: read("text-muted"),
            accent: read("interactive-accent"),
            selected: read("background-modifier-selected"),
            hover: read("background-modifier-hover"),
            code_background: read("code-background"),
            quote_border: read("quote-border-color"),
            dark,
        }
    }

    /// Callout 主题色，随明暗外观取不同亮度。
    pub fn callout_color(&self, tone: CalloutTone) -> Hsla {
        let color = match (tone, self.dark) {
            (CalloutTone::Info, true) => 0x4da3ff,
            (CalloutTone::Info, false) => 0x007aff,
            (CalloutTone::Success, true) => 0x4cc38a,
            (CalloutTone::Success, false) => 0x1f8f4e,
            (CalloutTone::Warning, true) => 0xffb454,
            (CalloutTone::Warning, false) => 0xb25e00,
            (CalloutTone::Danger, true) => 0xff6b6b,
            (CalloutTone::Danger, false) => 0xd13438,
            (CalloutTone::Question, true) => 0xa78bfa,
            (CalloutTone::Question, false) => 0x7a5af8,
            (CalloutTone::Quote, true) => 0x9a9a9e,
            (CalloutTone::Quote, false) => 0x6e6e73,
        };
        rgb(color).into()
    }
}

/// Obsidian 主题变量集合（变量名不含前导 `--`）。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ThemeTokens {
    vars: BTreeMap<String, String>,
}

impl ThemeTokens {
    /// Obsidian 1.10.6 默认亮色主题变量（取自已安装应用的 `app.css`）。
    pub fn obsidian_light() -> Self {
        Self::from_pairs(&[
            ("background-primary", "#ffffff"),
            ("background-primary-alt", "#fafafa"),
            ("background-secondary", "#f6f6f6"),
            ("background-modifier-border", "#e0e0e0"),
            ("background-modifier-hover", "rgba(34, 34, 34, 0.067)"),
            ("background-modifier-selected", "rgba(138, 92, 245, 0.2)"),
            ("text-normal", "#222222"),
            ("text-muted", "#5c5c5c"),
            ("text-accent", "#8a5cf5"),
            ("interactive-accent", "#8a5cf5"),
            ("code-background", "#fafafa"),
            ("quote-border-color", "#e0e0e0"),
        ])
    }

    /// Obsidian 1.10.6 默认暗色主题变量。
    pub fn obsidian_dark() -> Self {
        Self::from_pairs(&[
            ("background-primary", "#1e1e1e"),
            ("background-primary-alt", "#242424"),
            ("background-secondary", "#262626"),
            ("background-modifier-border", "#363636"),
            ("background-modifier-hover", "rgba(218, 218, 218, 0.067)"),
            ("background-modifier-selected", "rgba(138, 92, 245, 0.2)"),
            ("text-normal", "#dadada"),
            ("text-muted", "#b3b3b3"),
            ("text-accent", "#9f80f7"),
            ("interactive-accent", "#8a5cf5"),
            ("code-background", "#242424"),
            ("quote-border-color", "#363636"),
        ])
    }

    fn from_pairs(pairs: &[(&str, &str)]) -> Self {
        Self {
            vars: pairs
                .iter()
                .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
                .collect(),
        }
    }

    pub fn get(&self, name: &str) -> Option<&str> {
        self.vars
            .get(name.trim_start_matches("--"))
            .map(String::as_str)
    }

    pub fn set(&mut self, name: &str, value: &str) {
        self.vars.insert(
            name.trim_start_matches("--").to_owned(),
            value.trim().to_owned(),
        );
    }

    pub fn len(&self) -> usize {
        self.vars.len()
    }

    pub fn is_empty(&self) -> bool {
        self.vars.is_empty()
    }

    /// 应用 CSS 中的变量声明，返回覆盖或新增的变量数量。
    pub fn apply_css(&mut self, css: &str) -> usize {
        let declarations = parse_css_variables(css);
        let count = declarations.len();
        for (name, value) in declarations {
            self.set(&name, &value);
        }
        count
    }
}

/// 从 CSS 文本中提取 `--变量: 值` 声明，忽略注释与普通属性。
pub fn parse_css_variables(css: &str) -> Vec<(String, String)> {
    let mut stripped = String::with_capacity(css.len());
    let mut chars = css.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '/' && chars.peek() == Some(&'*') {
            chars.next();
            let mut previous = '\0';
            for inner in chars.by_ref() {
                if previous == '*' && inner == '/' {
                    break;
                }
                previous = inner;
            }
        } else {
            stripped.push(ch);
        }
    }
    let mut declarations = Vec::new();
    let mut rest = stripped.as_str();
    while let Some(start) = rest.find("--") {
        rest = &rest[start + 2..];
        let Some(colon) = rest.find(':') else {
            break;
        };
        let name = rest[..colon].trim();
        let valid_name = !name.is_empty()
            && name
                .chars()
                .all(|ch| ch.is_ascii_alphanumeric() || ch == '-' || ch == '_');
        let after = &rest[colon + 1..];
        let end = after.find([';', '}']).unwrap_or(after.len());
        let value = after[..end].trim();
        if valid_name && !value.is_empty() {
            declarations.push((name.to_owned(), value.to_owned()));
        }
        rest = &after[end..];
    }
    declarations
}

/// 解析 `#rgb`、`#rrggbb`、`#rrggbbaa`、`rgb(...)` 与 `rgba(...)` 颜色。
pub fn parse_color(value: &str) -> Option<Hsla> {
    let value = value.trim();
    if let Some(hex) = value.strip_prefix('#') {
        let (r, g, b, a) = match hex.len() {
            3 => {
                let digits: Vec<u32> = hex
                    .chars()
                    .map(|ch| ch.to_digit(16))
                    .collect::<Option<Vec<_>>>()?;
                let expand = |digit: u32| (digit * 17) as u8;
                (expand(digits[0]), expand(digits[1]), expand(digits[2]), 255)
            }
            6 | 8 => {
                let parse = |range: std::ops::Range<usize>| -> Option<u8> {
                    u8::from_str_radix(hex.get(range)?, 16).ok()
                };
                let r = parse(0..2)?;
                let g = parse(2..4)?;
                let b = parse(4..6)?;
                let a = if hex.len() == 8 { parse(6..8)? } else { 255 };
                (r, g, b, a)
            }
            _ => return None,
        };
        return Some(with_alpha(r, g, b, f32::from(a) / 255.0));
    }
    let inner = value
        .strip_prefix("rgba(")
        .or_else(|| value.strip_prefix("rgb("))?
        .strip_suffix(')')?;
    let parts: Vec<&str> = inner.split(',').map(str::trim).collect();
    if parts.len() != 3 && parts.len() != 4 {
        return None;
    }
    let channel = |raw: &str| -> Option<u8> {
        if let Some(percent) = raw.strip_suffix('%') {
            let value: f32 = percent.parse().ok()?;
            return Some((value.clamp(0.0, 100.0) * 2.55).round() as u8);
        }
        raw.parse::<u8>().ok()
    };
    let r = channel(parts[0])?;
    let g = channel(parts[1])?;
    let b = channel(parts[2])?;
    let a = if parts.len() == 4 {
        parts[3].parse::<f32>().ok()?.clamp(0.0, 1.0)
    } else {
        1.0
    };
    Some(with_alpha(r, g, b, a))
}

fn with_alpha(r: u8, g: u8, b: u8, a: f32) -> Hsla {
    let mut color: Hsla = rgb((u32::from(r) << 16) | (u32::from(g) << 8) | u32::from(b)).into();
    color.a = a;
    color
}
