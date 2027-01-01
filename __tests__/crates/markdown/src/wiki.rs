use markdown::{WikiLink, find_wiki_links, parse_wiki_link_inner, wiki_link_at};

fn link(target: &str, heading: Option<&str>, label: &str) -> WikiLink {
    WikiLink {
        target: target.to_owned(),
        heading: heading.map(str::to_owned),
        label: label.to_owned(),
        embed: false,
    }
}

#[test]
fn parse_inner_reads_target_alias_and_heading() {
    assert_eq!(
        parse_wiki_link_inner("目标"),
        Some(link("目标", None, "目标"))
    );
    assert_eq!(
        parse_wiki_link_inner("目标|别名"),
        Some(link("目标", None, "别名"))
    );
    assert_eq!(
        parse_wiki_link_inner("目标#小节"),
        Some(link("目标", Some("小节"), "目标"))
    );
    assert_eq!(
        parse_wiki_link_inner("目标#小节|别名"),
        Some(link("目标", Some("小节"), "别名"))
    );
    assert_eq!(
        parse_wiki_link_inner("#小节"),
        Some(link("", Some("小节"), "小节"))
    );
    assert_eq!(
        parse_wiki_link_inner(" 目标 | 别名 "),
        Some(link("目标", None, "别名"))
    );
}

#[test]
fn parse_inner_rejects_empty_links_and_ignores_empty_alias_heading() {
    assert_eq!(parse_wiki_link_inner(""), None);
    assert_eq!(parse_wiki_link_inner("   "), None);
    assert_eq!(parse_wiki_link_inner("|"), None);
    assert_eq!(parse_wiki_link_inner("#"), None);
    assert_eq!(
        parse_wiki_link_inner("目标#|别名"),
        Some(link("目标", None, "别名"))
    );
    assert_eq!(
        parse_wiki_link_inner("目标|"),
        Some(link("目标", None, "目标"))
    );
}

#[test]
fn find_wiki_links_returns_ranges_in_source_order() {
    let links = find_wiki_links("见 [[甲]] 与 [[乙|别名]] 和 [[丙#节]]。");
    assert_eq!(links.len(), 3);
    assert_eq!(links[0].1.target, "甲");
    assert_eq!(links[1].1.label, "别名");
    assert_eq!(links[2].1.heading.as_deref(), Some("节"));
    assert!(links[0].0.start < links[1].0.start);
    assert!(links[1].0.start < links[2].0.start);
    assert!(links.iter().all(|(_, parsed)| !parsed.embed));

    let chars: Vec<char> = "见 [[甲]] 与".chars().collect();
    let first = &links[0].0;
    assert_eq!(
        chars[first.clone()].iter().collect::<String>(),
        "[[甲]]"
    );
}

#[test]
fn embed_prefix_extends_range_and_sets_embed_flag() {
    let links = find_wiki_links("前 ![[嵌入]] 后");
    assert_eq!(links.len(), 1);
    let (range, parsed) = &links[0];
    assert!(parsed.embed);
    assert_eq!(parsed.target, "嵌入");
    let chars: Vec<char> = "前 ![[嵌入]] 后".chars().collect();
    let text: String = chars[range.clone()].iter().collect();
    assert_eq!(text, "![[嵌入]]");
}

#[test]
fn unclosed_or_plain_brackets_are_not_wiki_links() {
    assert!(find_wiki_links("[[未闭合").is_empty());
    assert!(find_wiki_links("[[[]]").is_empty() || find_wiki_links("[[[]]").iter().all(|(_, l)| !l.target.is_empty()));
    assert!(find_wiki_links("普通 [链接](https://example.com)").is_empty());
    assert!(find_wiki_links("空 [[]] 引用").is_empty());
}

#[test]
fn wiki_link_at_checks_half_open_range() {
    let line = "见 [[甲]] 尾";
    let (range, _) = find_wiki_links(line).into_iter().next().unwrap();
    assert!(wiki_link_at(line, range.start).is_some());
    assert!(wiki_link_at(line, range.end - 1).is_some());
    assert!(wiki_link_at(line, range.end).is_none());
    assert!(wiki_link_at(line, 0).is_none());
}
