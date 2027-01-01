use gpui::{Hsla, WindowAppearance};
use rust_obsidian::theme::{
    CalloutTone, Palette, ThemeTokens, callout_tone, parse_color, parse_css_variables,
};

fn same_color(left: Hsla, right: Hsla) -> bool {
    left.h == right.h && left.s == right.s && left.l == right.l && left.a == right.a
}

#[test]
fn callout_kinds_map_to_expected_tones() {
    let cases = [
        ("note", CalloutTone::Info),
        ("info", CalloutTone::Info),
        ("abstract", CalloutTone::Info),
        ("tip", CalloutTone::Success),
        ("hint", CalloutTone::Success),
        ("important", CalloutTone::Success),
        ("success", CalloutTone::Success),
        ("warning", CalloutTone::Warning),
        ("caution", CalloutTone::Warning),
        ("attention", CalloutTone::Warning),
        ("danger", CalloutTone::Danger),
        ("error", CalloutTone::Danger),
        ("failure", CalloutTone::Danger),
        ("bug", CalloutTone::Danger),
        ("question", CalloutTone::Question),
        ("help", CalloutTone::Question),
        ("faq", CalloutTone::Question),
        ("quote", CalloutTone::Quote),
        ("cite", CalloutTone::Quote),
        ("unknown-kind", CalloutTone::Info),
    ];
    for (kind, tone) in cases {
        assert_eq!(callout_tone(kind), tone, "类型 {kind}");
    }
}

#[test]
fn each_tone_has_a_distinct_color() {
    let palette = Palette::for_appearance(WindowAppearance::Light);
    let tones = [
        CalloutTone::Info,
        CalloutTone::Success,
        CalloutTone::Warning,
        CalloutTone::Danger,
        CalloutTone::Question,
        CalloutTone::Quote,
    ];
    let colors: Vec<_> = tones
        .iter()
        .map(|tone| palette.callout_color(*tone))
        .collect();
    for (index, color) in colors.iter().enumerate() {
        for other in &colors[index + 1..] {
            assert!(!same_color(*color, *other), "第 {index} 个配色不应重复");
        }
    }
}

#[test]
fn appearance_switches_palette_between_light_and_dark() {
    let light = Palette::for_appearance(WindowAppearance::Light);
    let vibrant_light = Palette::for_appearance(WindowAppearance::VibrantLight);
    let dark = Palette::for_appearance(WindowAppearance::Dark);
    let vibrant_dark = Palette::for_appearance(WindowAppearance::VibrantDark);

    assert!(same_color(light.background, vibrant_light.background));
    assert!(same_color(dark.background, vibrant_dark.background));
    assert!(!same_color(light.background, dark.background));
    assert!(!same_color(
        light.callout_color(CalloutTone::Warning),
        dark.callout_color(CalloutTone::Warning)
    ));
    assert!(!same_color(light.text, dark.text));
}

#[test]
fn obsidian_default_tokens_match_documented_values() {
    let light = ThemeTokens::obsidian_light();
    assert_eq!(light.get("background-primary"), Some("#ffffff"));
    assert_eq!(light.get("text-normal"), Some("#222222"));
    assert_eq!(light.get("interactive-accent"), Some("#8a5cf5"));

    let dark = ThemeTokens::obsidian_dark();
    assert_eq!(dark.get("background-primary"), Some("#1e1e1e"));
    assert_eq!(dark.get("text-normal"), Some("#dadada"));
    assert_eq!(dark.get("--background-secondary"), Some("#262626"));
}

#[test]
fn parse_css_variables_reads_declarations_and_ignores_comments_and_properties() {
    let css = r#"
        /* 注释里的 --ignored: red; 不应读取 */
        .theme-dark {
            color: white;
            --background-primary: #1e1e1e;
            --text-accent: rgb(138, 92, 245);
            --legacy-height: 32px
        }
        .custom { --accent-custom: #abc; }
    "#;
    let variables = parse_css_variables(css);
    assert_eq!(
        variables,
        vec![
            ("background-primary".to_owned(), "#1e1e1e".to_owned()),
            ("text-accent".to_owned(), "rgb(138, 92, 245)".to_owned()),
            ("legacy-height".to_owned(), "32px".to_owned()),
            ("accent-custom".to_owned(), "#abc".to_owned()),
        ]
    );
}

#[test]
fn apply_css_overrides_and_adds_theme_variables() {
    let mut tokens = ThemeTokens::obsidian_dark();
    let applied = tokens.apply_css("--background-primary: #101010; --custom-var: 4px;");
    assert_eq!(applied, 2);
    assert_eq!(tokens.get("background-primary"), Some("#101010"));
    assert_eq!(tokens.get("custom-var"), Some("4px"));
    assert_eq!(tokens.len(), ThemeTokens::obsidian_dark().len() + 1);
}

#[test]
fn parse_color_supports_hex_with_alpha_and_rgb_forms() {
    let hex = parse_color("#8a5cf5").unwrap();
    assert!((hex.a - 1.0).abs() < 1e-6);
    let short = parse_color("#abc").unwrap();
    assert!((short.a - 1.0).abs() < 1e-6);
    let alpha_hex = parse_color("#8a5cf580").unwrap();
    assert!((alpha_hex.a - 128.0 / 255.0).abs() < 1e-3);
    let rgba = parse_color("rgba(34, 34, 34, 0.067)").unwrap();
    assert!((rgba.a - 0.067).abs() < 1e-6);
    let rgb = parse_color("rgb(10, 20, 30)").unwrap();
    assert!((rgb.a - 1.0).abs() < 1e-6);

    assert!(parse_color("#12").is_none());
    assert!(parse_color("not-a-color").is_none());
    assert!(parse_color("rgb(1, 2)").is_none());
}

#[test]
fn palette_from_tokens_uses_parsed_values_and_falls_back_when_missing() {
    let mut tokens = ThemeTokens::obsidian_light();
    tokens.set("background-primary", "#fafafa");
    tokens.set("interactive-accent", "#112233");
    tokens.set("text-normal", "无法解析");
    let palette = Palette::from_tokens(&tokens, false);

    assert!(same_color(palette.background, parse_color("#fafafa").unwrap()));
    assert!(same_color(palette.accent, parse_color("#112233").unwrap()));
    assert!(same_color(palette.text, parse_color("#222222").unwrap()));
}

#[test]
fn default_palette_uses_obsidian_accent_and_background() {
    let light = Palette::for_appearance(WindowAppearance::Light);
    assert!(same_color(light.accent, parse_color("#8a5cf5").unwrap()));
    assert!(same_color(light.background, parse_color("#ffffff").unwrap()));
    let dark = Palette::for_appearance(WindowAppearance::Dark);
    assert!(same_color(dark.background, parse_color("#1e1e1e").unwrap()));
    assert!(same_color(dark.text, parse_color("#dadada").unwrap()));
}
