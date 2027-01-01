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
        Self {
            background: rgb(0xffffff).into(),
            sidebar: rgb(0xf5f5f7).into(),
            border: rgb(0xe0e0e3).into(),
            text: rgb(0x1d1d1f).into(),
            muted_text: rgb(0x6e6e73).into(),
            accent: rgb(0x007aff).into(),
            selected: rgb(0xdce9ff).into(),
            hover: rgb(0xececef).into(),
            code_background: rgb(0xf2f2f5).into(),
            quote_border: rgb(0xd0d0d5).into(),
            dark: false,
        }
    }

    fn dark() -> Self {
        Self {
            background: rgb(0x1e1e1e).into(),
            sidebar: rgb(0x252526).into(),
            border: rgb(0x3a3a3c).into(),
            text: rgb(0xe8e8ea).into(),
            muted_text: rgb(0x9a9a9e).into(),
            accent: rgb(0x4da3ff).into(),
            selected: rgb(0x2e4a73).into(),
            hover: rgb(0x343437).into(),
            code_background: rgb(0x2b2b2e).into(),
            quote_border: rgb(0x4a4a4f).into(),
            dark: true,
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
