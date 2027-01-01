use std::ops::Range;
use std::path::{Path, PathBuf};

use gpui::{
    AnyElement, ClickEvent, Context, FontStyle, FontWeight, HighlightStyle, SharedString,
    StrikethroughStyle, StyledText, UnderlineStyle, div, img, prelude::*, px,
};
use knowledge::{LibraryIndex, LinkResolution};
use markdown::{
    Block, Callout, Document, Inline, InlineKind, ListItem, ListKind, SourcePos, WikiLink, parse,
    plain_text_of_inlines,
};
use vault::{VaultRoot, resolve_single_file};

use crate::theme::{CalloutTone, Palette, callout_tone};
use crate::workspace::Workspace;

const MAX_EMBED_DEPTH: usize = 3;
const IMAGE_EXTENSIONS: [&str; 7] = ["png", "jpg", "jpeg", "gif", "webp", "svg", "bmp"];

/// 当前笔记所在位置，用于解析相对路径附件。
#[derive(Debug, Clone)]
pub enum NoteLocation {
    Vault {
        vault: VaultRoot,
        note_directory: PathBuf,
    },
    SingleFile {
        directory: PathBuf,
    },
}

impl NoteLocation {
    /// 将 Markdown 中的附件地址解析为允许访问的文件路径。
    pub fn resolve_asset(&self, url: &str) -> Result<PathBuf, String> {
        if is_remote_url(url) {
            return Err("远程图片暂不加载".to_owned());
        }
        let relative = url.trim_start_matches('/');
        let resolved = match self {
            Self::Vault {
                vault,
                note_directory,
            } => vault.resolve(&note_directory.join(relative)),
            Self::SingleFile { directory } => resolve_single_file(&directory.join(relative)),
        };
        resolved.map_err(|error| error.to_string())
    }
}

fn is_remote_url(url: &str) -> bool {
    url.starts_with("http://") || url.starts_with("https://") || url.starts_with("data:")
}

/// 渲染文档所需的上下文；嵌入笔记时复制并加深层级。
struct RenderContext<'a> {
    location: &'a NoteLocation,
    palette: Palette,
    library: Option<&'a LibraryIndex>,
    depth: usize,
    ancestors: Vec<PathBuf>,
}

impl<'a> RenderContext<'a> {
    fn new(
        location: &'a NoteLocation,
        palette: Palette,
        library: Option<&'a LibraryIndex>,
        current_note: Option<&Path>,
    ) -> Self {
        Self {
            location,
            palette,
            library,
            depth: 0,
            ancestors: current_note.map(Path::to_path_buf).into_iter().collect(),
        }
    }

    fn embedded(&self, relative: PathBuf) -> Self {
        let mut ancestors = self.ancestors.clone();
        ancestors.push(relative);
        Self {
            location: self.location,
            palette: self.palette,
            library: self.library,
            depth: self.depth + 1,
            ancestors,
        }
    }
}

pub fn render_document(
    document: &Document,
    location: &NoteLocation,
    palette: Palette,
    library: Option<&LibraryIndex>,
    current_note: Option<&Path>,
    cx: &mut Context<Workspace>,
) -> AnyElement {
    let context = RenderContext::new(location, palette, library, current_note);
    let mut column = div()
        .flex()
        .flex_col()
        .gap_5()
        .w_full()
        .max_w(px(760.))
        .text_color(palette.text);
    for block in &document.blocks {
        if let Some(element) = render_block(block, &context, cx) {
            column = column.child(element);
        }
    }
    div()
        .w_full()
        .flex()
        .justify_center()
        .child(column)
        .into_any_element()
}

fn render_block(
    block: &Block,
    ctx: &RenderContext,
    cx: &mut Context<Workspace>,
) -> Option<AnyElement> {
    if let Some((link, source)) = standalone_embed(block) {
        return Some(render_embed(link, source, ctx, cx));
    }
    match block {
        Block::Heading {
            level, content, ..
        } => Some(render_heading(*level, content, ctx, cx)),
        Block::Paragraph { content, .. } => Some(render_paragraph(content, ctx, cx)),
        Block::CodeBlock {
            language, literal, ..
        } => Some(render_code_block(language.as_deref(), literal, ctx.palette)),
        Block::Quote {
            blocks, callout, ..
        } => Some(match callout {
            Some(callout) => render_callout(callout, blocks, ctx, cx),
            None => render_column(blocks, ctx, cx, |column| {
                column
                    .border_l_4()
                    .border_color(ctx.palette.quote_border)
                    .pl_4()
            }),
        }),
        Block::List { kind, items, .. } => Some(render_list(*kind, items, ctx, cx)),
        Block::Table { header, rows, .. } => Some(render_table(header, rows, ctx.palette)),
        Block::ThematicBreak { .. } => Some(
            div()
                .w_full()
                .h(px(1.))
                .bg(ctx.palette.border)
                .into_any_element(),
        ),
        Block::FrontMatter { literal, .. } => Some(
            div()
                .text_size(px(12.))
                .text_color(ctx.palette.muted_text)
                .child(literal.clone())
                .into_any_element(),
        ),
        Block::HtmlBlock { literal, .. } => Some(
            div()
                .text_size(px(14.))
                .text_color(ctx.palette.muted_text)
                .child(literal.clone())
                .into_any_element(),
        ),
    }
}

/// 段落仅由一个嵌入 WikiLink（忽略空白文本）组成时，返回该链接及其源码位置。
fn standalone_embed(block: &Block) -> Option<(&WikiLink, SourcePos)> {
    let Block::Paragraph { content, .. } = block else {
        return None;
    };
    let mut inlines = content
        .iter()
        .filter(|inline| !matches!(&inline.kind, InlineKind::Text(text) if text.trim().is_empty()));
    let first = inlines.next()?;
    if inlines.next().is_some() {
        return None;
    }
    match &first.kind {
        InlineKind::WikiLink(link) if link.embed => Some((link, first.source)),
        _ => None,
    }
}

fn is_image_target(target: &str) -> bool {
    let lower = target.trim().to_lowercase();
    lower
        .rsplit_once('.')
        .is_some_and(|(_, extension)| IMAGE_EXTENSIONS.contains(&extension))
}

fn render_embed(
    link: &WikiLink,
    source: SourcePos,
    ctx: &RenderContext,
    cx: &mut Context<Workspace>,
) -> AnyElement {
    if ctx.depth >= MAX_EMBED_DEPTH {
        return embed_fallback(link, "嵌入层级过深", ctx.palette);
    }
    if is_image_target(&link.target) {
        return match resolve_embed_asset(ctx.location, &link.target) {
            Ok(path) => img(path).max_w(px(560.)).rounded_sm().into_any_element(),
            Err(_) => embed_fallback(link, "未找到附件", ctx.palette),
        };
    }
    if link.target.trim().is_empty() {
        return embed_fallback(link, "仅按标题嵌入暂不支持", ctx.palette);
    }
    let Some(library) = ctx.library else {
        return embed_fallback(link, "单文件模式无法嵌入笔记", ctx.palette);
    };
    match library.resolve_link(&link.target) {
        LinkResolution::Unique(relative) => render_note_embed(link, source, relative, ctx, cx),
        LinkResolution::Ambiguous(_) => embed_fallback(link, "存在多个同名笔记", ctx.palette),
        LinkResolution::Missing => embed_fallback(link, "未找到笔记", ctx.palette),
    }
}

fn resolve_embed_asset(location: &NoteLocation, target: &str) -> Result<PathBuf, String> {
    let relative = target.trim().trim_start_matches('/');
    match location {
        NoteLocation::Vault {
            vault,
            note_directory,
        } => vault
            .resolve(&note_directory.join(relative))
            .or_else(|_| vault.resolve(Path::new(relative)))
            .map_err(|error| error.to_string()),
        NoteLocation::SingleFile { directory } => {
            resolve_single_file(&directory.join(relative)).map_err(|error| error.to_string())
        }
    }
}

fn render_note_embed(
    link: &WikiLink,
    source: SourcePos,
    relative: PathBuf,
    ctx: &RenderContext,
    cx: &mut Context<Workspace>,
) -> AnyElement {
    let NoteLocation::Vault { vault, .. } = ctx.location else {
        return embed_fallback(link, "单文件模式无法嵌入笔记", ctx.palette);
    };
    if ctx.ancestors.contains(&relative) {
        return embed_fallback(link, "检测到循环嵌入", ctx.palette);
    }
    let Ok((text, _)) = vault.read_text(&relative) else {
        return embed_fallback(link, "无法读取嵌入笔记", ctx.palette);
    };
    let document = parse(&text);
    let document = match &link.heading {
        Some(heading) => match document.section(heading) {
            Some(section) => section,
            None => return embed_fallback(link, "未找到嵌入标题", ctx.palette),
        },
        None => document,
    };
    let child = ctx.embedded(relative.clone());
    let mut body = div().flex().flex_col().gap_4().w_full();
    for block in &document.blocks {
        if let Some(element) = render_block(block, &child, cx) {
            body = body.child(element);
        }
    }
    let target = link.target.clone();
    let heading = link.heading.clone();
    div()
        .w_full()
        .flex()
        .flex_col()
        .gap_2()
        .border_l_2()
        .border_color(ctx.palette.border)
        .pl_3()
        .child(
            div()
                .id(SharedString::from(format!(
                    "embed-{}-{}-{}",
                    relative.display(),
                    source.start_line,
                    source.start_column
                )))
                .cursor_pointer()
                .text_size(px(12.))
                .text_color(ctx.palette.accent)
                .child(format!(
                    "↪ {}",
                    relative.with_extension("").to_string_lossy()
                ))
                .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                    this.open_wikilink(&target, heading.as_deref(), cx);
                })),
        )
        .child(body)
        .into_any_element()
}

/// 无法解析的嵌入引用保留原始 `![[...]]` 文本，并说明原因。
fn embed_fallback(link: &WikiLink, reason: &str, palette: Palette) -> AnyElement {
    div()
        .w_full()
        .flex()
        .flex_col()
        .gap_1()
        .p_2()
        .rounded_sm()
        .border_1()
        .border_color(palette.border)
        .child(
            div()
                .font_family("Menlo")
                .text_size(px(13.))
                .text_color(palette.text)
                .child(raw_wikilink(link)),
        )
        .child(
            div()
                .text_size(px(12.))
                .text_color(palette.muted_text)
                .child(reason.to_owned()),
        )
        .into_any_element()
}

fn raw_wikilink(link: &WikiLink) -> String {
    let mut raw = String::from(if link.embed { "![[" } else { "[[" });
    raw.push_str(&link.target);
    if let Some(heading) = &link.heading {
        raw.push('#');
        raw.push_str(heading);
    }
    let has_alias = !link.label.is_empty()
        && link.label != link.target
        && link.heading.as_deref() != Some(link.label.as_str());
    if has_alias {
        raw.push('|');
        raw.push_str(&link.label);
    }
    raw.push_str("]]");
    raw
}

fn render_callout(
    callout: &Callout,
    blocks: &[Block],
    ctx: &RenderContext,
    cx: &mut Context<Workspace>,
) -> AnyElement {
    let tone = callout_tone(&callout.kind);
    let accent = ctx.palette.callout_color(tone);
    let mut background = accent;
    background.a = 0.08;
    let mut container = div()
        .w_full()
        .flex()
        .flex_col()
        .gap_2()
        .border_l_4()
        .border_color(accent)
        .rounded_sm()
        .bg(background)
        .px_4()
        .py_3();
    container = container.child(
        div()
            .flex()
            .flex_row()
            .items_center()
            .gap_2()
            .text_color(accent)
            .font_weight(FontWeight::BOLD)
            .child(callout_icon(tone))
            .child(callout.title.clone()),
    );
    for block in blocks {
        if let Some(element) = render_block(block, ctx, cx) {
            container = container.child(element);
        }
    }
    container.into_any_element()
}

fn callout_icon(tone: CalloutTone) -> &'static str {
    match tone {
        CalloutTone::Info => "ℹ",
        CalloutTone::Success => "✔",
        CalloutTone::Warning => "⚠",
        CalloutTone::Danger => "✖",
        CalloutTone::Question => "?",
        CalloutTone::Quote => "❝",
    }
}

fn render_heading(
    level: u8,
    content: &[Inline],
    ctx: &RenderContext,
    cx: &mut Context<Workspace>,
) -> AnyElement {
    let size = match level {
        1 => 28.,
        2 => 22.,
        3 => 18.,
        _ => 16.,
    };
    let mut heading = div()
        .w_full()
        .text_size(px(size))
        .line_height(px(size * 1.4))
        .font_weight(FontWeight::BOLD)
        .text_color(ctx.palette.text);
    let elements = if contains_wikilink(content) {
        heading = heading.flex().flex_row().flex_wrap();
        flow_elements(content, ctx, cx)
    } else {
        rich_text_elements(content, ctx)
    };
    for element in elements {
        heading = heading.child(element);
    }
    heading.into_any_element()
}

fn render_paragraph(
    content: &[Inline],
    ctx: &RenderContext,
    cx: &mut Context<Workspace>,
) -> AnyElement {
    let mut paragraph = div()
        .w_full()
        .flex()
        .flex_col()
        .gap_2()
        .text_size(px(16.))
        .line_height(px(26.))
        .text_color(ctx.palette.text);
    let elements = if contains_wikilink(content) {
        paragraph = paragraph.flex_row().flex_wrap().gap_0();
        flow_elements(content, ctx, cx)
    } else {
        rich_text_elements(content, ctx)
    };
    for element in elements {
        paragraph = paragraph.child(element);
    }
    paragraph.into_any_element()
}

fn render_code_block(language: Option<&str>, literal: &str, palette: Palette) -> AnyElement {
    let mut block = div()
        .w_full()
        .flex()
        .flex_col()
        .gap_1()
        .p_3()
        .rounded_md()
        .bg(palette.code_background)
        .text_color(palette.text);
    if let Some(language) = language {
        block = block.child(
            div()
                .text_size(px(11.))
                .text_color(palette.muted_text)
                .child(language.to_owned()),
        );
    }
    block
        .child(
            div()
                .font_family("Menlo")
                .text_size(px(13.))
                .line_height(px(20.))
                .child(literal.to_owned()),
        )
        .into_any_element()
}

fn render_column(
    blocks: &[Block],
    ctx: &RenderContext,
    cx: &mut Context<Workspace>,
    decorate: impl FnOnce(gpui::Div) -> gpui::Div,
) -> AnyElement {
    let mut column = decorate(div().w_full().flex().flex_col().gap_3());
    for block in blocks {
        if let Some(element) = render_block(block, ctx, cx) {
            column = column.child(element);
        }
    }
    column.into_any_element()
}

fn render_list(
    kind: ListKind,
    items: &[ListItem],
    ctx: &RenderContext,
    cx: &mut Context<Workspace>,
) -> AnyElement {
    let mut list = div().w_full().flex().flex_col().gap_2();
    for (index, item) in items.iter().enumerate() {
        let marker = list_marker(kind, index, item);
        let mut content = div().flex().flex_col().gap_2().flex_1();
        for block in &item.blocks {
            if let Some(element) = render_block(block, ctx, cx) {
                content = content.child(element);
            }
        }
        list = list.child(
            div()
                .flex()
                .flex_row()
                .items_start()
                .gap_2()
                .child(
                    div()
                        .w(px(24.))
                        .flex_none()
                        .text_color(ctx.palette.muted_text)
                        .child(marker),
                )
                .child(content),
        );
    }
    list.into_any_element()
}

fn list_marker(kind: ListKind, index: usize, item: &ListItem) -> String {
    match (&item.task, kind) {
        (Some(true), _) => "☑".to_owned(),
        (Some(false), _) => "☐".to_owned(),
        (None, ListKind::Unordered) => "•".to_owned(),
        (None, ListKind::Ordered { start }) => format!("{}.", start + index),
    }
}

fn contains_wikilink(inlines: &[Inline]) -> bool {
    inlines.iter().any(|inline| match &inline.kind {
        InlineKind::WikiLink(_) => true,
        InlineKind::Emphasis(children)
        | InlineKind::Strong(children)
        | InlineKind::Strikethrough(children)
        | InlineKind::Link {
            content: children, ..
        }
        | InlineKind::Image { alt: children, .. } => contains_wikilink(children),
        _ => false,
    })
}

fn flow_elements(
    inlines: &[Inline],
    ctx: &RenderContext,
    cx: &mut Context<Workspace>,
) -> Vec<AnyElement> {
    let mut elements = Vec::new();
    let mut text = String::new();
    let mut highlights = Vec::new();
    for inline in inlines {
        match &inline.kind {
            InlineKind::WikiLink(link) => {
                if let Some(element) = take_text_element(&mut text, &mut highlights) {
                    elements.push(element);
                }
                elements.push(render_wikilink(link, &inline.source, ctx, cx));
            }
            InlineKind::Image { url, alt } => {
                if let Some(element) = take_text_element(&mut text, &mut highlights) {
                    elements.push(element);
                }
                elements.push(render_image(url, &plain_text_of_inlines(alt), ctx));
            }
            _ => collect_text(
                std::slice::from_ref(inline),
                InlineStyle::default(),
                ctx.palette,
                &mut text,
                &mut highlights,
            ),
        }
    }
    if let Some(element) = take_text_element(&mut text, &mut highlights) {
        elements.push(element);
    }
    elements
}

fn render_wikilink(
    link: &WikiLink,
    source: &SourcePos,
    ctx: &RenderContext,
    cx: &mut Context<Workspace>,
) -> AnyElement {
    let target = link.target.clone();
    let heading = link.heading.clone();
    let label = if link.label.is_empty() {
        link.target.clone()
    } else {
        link.label.clone()
    };
    div()
        .id(SharedString::from(format!(
            "wikilink-{}-{}",
            source.start_line, source.start_column
        )))
        .cursor_pointer()
        .text_color(ctx.palette.accent)
        .child(
            div()
                .border_b_1()
                .border_color(ctx.palette.accent)
                .child(label),
        )
        .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
            this.open_wikilink(&target, heading.as_deref(), cx);
        }))
        .into_any_element()
}

fn render_table(
    header: &[Vec<Inline>],
    rows: &[Vec<Vec<Inline>>],
    palette: Palette,
) -> AnyElement {
    let mut table = div()
        .w_full()
        .flex()
        .flex_col()
        .border_1()
        .border_color(palette.border)
        .rounded_sm()
        .overflow_hidden();
    if !header.is_empty() {
        table = table.child(render_table_row(header, true, palette));
    }
    for row in rows {
        table = table.child(render_table_row(row, false, palette));
    }
    table.into_any_element()
}

fn render_table_row(cells: &[Vec<Inline>], is_header: bool, palette: Palette) -> AnyElement {
    let mut row = div()
        .w_full()
        .flex()
        .flex_row()
        .border_b_1()
        .border_color(palette.border);
    if is_header {
        row = row.bg(palette.sidebar);
    }
    for cell in cells {
        let text = text_element(cell, palette);
        row = row.child(
            div()
                .flex_1()
                .px_3()
                .py_2()
                .text_size(px(14.))
                .font_weight(if is_header {
                    FontWeight::BOLD
                } else {
                    FontWeight::NORMAL
                })
                .text_color(palette.text)
                .child(text),
        );
    }
    row.into_any_element()
}

fn text_element(inlines: &[Inline], palette: Palette) -> AnyElement {
    let mut text = String::new();
    let mut highlights = Vec::new();
    collect_text(inlines, InlineStyle::default(), palette, &mut text, &mut highlights);
    styled_text_element(text, highlights)
}

fn styled_text_element(text: String, highlights: Vec<(Range<usize>, HighlightStyle)>) -> AnyElement {
    let shared = SharedString::from(text);
    if highlights.is_empty() {
        StyledText::new(shared).into_any_element()
    } else {
        StyledText::new(shared)
            .with_highlights(highlights)
            .into_any_element()
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct InlineStyle {
    bold: bool,
    italic: bool,
    strikethrough: bool,
    code: bool,
    link: bool,
}

fn rich_text_elements(inlines: &[Inline], ctx: &RenderContext) -> Vec<AnyElement> {
    let mut elements = Vec::new();
    let mut text = String::new();
    let mut highlights: Vec<(Range<usize>, HighlightStyle)> = Vec::new();

    for inline in inlines {
        if let InlineKind::Image { url, alt } = &inline.kind {
            if let Some(element) = take_text_element(&mut text, &mut highlights) {
                elements.push(element);
            }
            elements.push(render_image(url, &plain_text_of_inlines(alt), ctx));
        } else {
            collect_text(
                std::slice::from_ref(inline),
                InlineStyle::default(),
                ctx.palette,
                &mut text,
                &mut highlights,
            );
        }
    }
    if let Some(element) = take_text_element(&mut text, &mut highlights) {
        elements.push(element);
    }
    elements
}

fn take_text_element(
    text: &mut String,
    highlights: &mut Vec<(Range<usize>, HighlightStyle)>,
) -> Option<AnyElement> {
    if text.is_empty() {
        return None;
    }
    let value = std::mem::take(text);
    let runs = std::mem::take(highlights);
    Some(styled_text_element(value, runs))
}

fn render_image(url: &str, alt: &str, ctx: &RenderContext) -> AnyElement {
    let palette = ctx.palette;
    match ctx.location.resolve_asset(url) {
        Ok(path) => img(path).max_w(px(560.)).rounded_sm().into_any_element(),
        Err(message) => div()
            .flex()
            .flex_col()
            .gap_1()
            .p_2()
            .rounded_sm()
            .border_1()
            .border_color(palette.border)
            .child(
                div()
                    .text_color(palette.muted_text)
                    .child(format!("{alt}（{url}）")),
            )
            .child(
                div()
                    .text_size(px(12.))
                    .text_color(palette.muted_text)
                    .child(message),
            )
            .into_any_element(),
    }
}

fn collect_text(
    inlines: &[Inline],
    style: InlineStyle,
    palette: Palette,
    text: &mut String,
    highlights: &mut Vec<(Range<usize>, HighlightStyle)>,
) {
    for inline in inlines {
        match &inline.kind {
            InlineKind::Text(value) => push_styled(text, highlights, value, style, palette),
            InlineKind::Code(literal) => push_styled(
                text,
                highlights,
                literal,
                InlineStyle {
                    code: true,
                    ..style
                },
                palette,
            ),
            InlineKind::Emphasis(children) => collect_text(
                children,
                InlineStyle {
                    italic: true,
                    ..style
                },
                palette,
                text,
                highlights,
            ),
            InlineKind::Strong(children) => collect_text(
                children,
                InlineStyle {
                    bold: true,
                    ..style
                },
                palette,
                text,
                highlights,
            ),
            InlineKind::Strikethrough(children) => collect_text(
                children,
                InlineStyle {
                    strikethrough: true,
                    ..style
                },
                palette,
                text,
                highlights,
            ),
            InlineKind::Link { content, .. } => collect_text(
                content,
                InlineStyle {
                    link: true,
                    ..style
                },
                palette,
                text,
                highlights,
            ),
            InlineKind::Image { alt, .. } => {
                push_styled(text, highlights, &plain_text_of_inlines(alt), style, palette)
            }
            InlineKind::WikiLink(link) => push_styled(
                text,
                highlights,
                &link.label,
                InlineStyle {
                    link: true,
                    ..style
                },
                palette,
            ),
            InlineKind::Html(value) => push_styled(text, highlights, value, style, palette),
            InlineKind::SoftBreak => push_styled(text, highlights, " ", style, palette),
            InlineKind::HardBreak => push_styled(text, highlights, "\n", style, palette),
        }
    }
}

fn push_styled(
    text: &mut String,
    highlights: &mut Vec<(Range<usize>, HighlightStyle)>,
    value: &str,
    style: InlineStyle,
    palette: Palette,
) {
    if value.is_empty() {
        return;
    }
    let start = text.len();
    text.push_str(value);
    if let Some(highlight) = highlight_for(style, palette) {
        highlights.push((start..text.len(), highlight));
    }
}

fn highlight_for(style: InlineStyle, palette: Palette) -> Option<HighlightStyle> {
    if style == InlineStyle::default() {
        return None;
    }
    let mut highlight = HighlightStyle::default();
    if style.bold {
        highlight.font_weight = Some(FontWeight::BOLD);
    }
    if style.italic {
        highlight.font_style = Some(FontStyle::Italic);
    }
    if style.strikethrough {
        highlight.strikethrough = Some(StrikethroughStyle {
            thickness: px(1.),
            color: None,
        });
    }
    if style.code {
        highlight.background_color = Some(palette.code_background);
        highlight.color = Some(palette.text);
    }
    if style.link {
        highlight.color = Some(palette.accent);
        highlight.underline = Some(UnderlineStyle {
            thickness: px(1.),
            color: Some(palette.accent),
            wavy: false,
        });
    }
    Some(highlight)
}

#[cfg(test)]
mod tests {
    use super::*;
    use markdown::parse;

    fn wikilink_of(source: &str) -> (Block, WikiLink) {
        let document = parse(source);
        let block = document.blocks[0].clone();
        let link = match &block {
            Block::Paragraph { content, .. } => content
                .iter()
                .find_map(|inline| match &inline.kind {
                    InlineKind::WikiLink(link) => Some(link.clone()),
                    _ => None,
                })
                .expect("应包含 WikiLink"),
            other => panic!("应为段落，实际为 {other:?}"),
        };
        (block, link)
    }

    #[test]
    fn standalone_embed_requires_single_embed_inline() {
        let (block, _) = wikilink_of("![[笔记乙]]\n");
        assert!(standalone_embed(&block).is_some());

        let (with_text, _) = wikilink_of("前言 ![[笔记乙]]\n");
        assert!(standalone_embed(&with_text).is_none());

        let (plain_link, _) = wikilink_of("[[笔记乙]]\n");
        assert!(standalone_embed(&plain_link).is_none());
    }

    #[test]
    fn raw_wikilink_keeps_alias_heading_and_embed_prefix() {
        let (_, embed) = wikilink_of("![[目标#小节|别名]]\n");
        assert_eq!(raw_wikilink(&embed), "![[目标#小节|别名]]");

        let (_, plain) = wikilink_of("![[目标#小节]]\n");
        assert_eq!(raw_wikilink(&plain), "![[目标#小节]]");
    }

    #[test]
    fn image_target_detection_uses_extension() {
        assert!(is_image_target("附图.PNG"));
        assert!(is_image_target("附件/图 1.jpeg"));
        assert!(!is_image_target("笔记"));
        assert!(!is_image_target("包含点.的笔记名"));
    }
}
