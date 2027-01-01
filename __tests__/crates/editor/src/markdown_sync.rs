use editor::{Buffer, MarkdownSync};
use markdown::parse;

#[test]
fn new_sync_parses_initial_buffer_at_version_zero() {
    let buffer = Buffer::new("# 标题\n\n正文\n");
    let sync = MarkdownSync::new(&buffer);
    assert_eq!(sync.document(), &parse("# 标题\n\n正文\n"));
    assert_eq!(sync.version(), 0);
    assert!(!sync.needs_full_parse());
}

#[test]
fn simple_paragraph_edit_updates_document_locally() {
    let mut buffer = Buffer::new("# 标题\n\n正文段落\n");
    let mut sync = MarkdownSync::new(&buffer);
    let edit = buffer.replace(7..7, "新").unwrap().unwrap();

    assert!(sync.apply_edit(&edit, &buffer));
    assert!(!sync.needs_full_parse());
    assert_eq!(sync.version(), 1);
    assert_eq!(sync.document(), &parse(&buffer.text()));
}

#[test]
fn edit_inside_complex_block_requests_full_parse() {
    for (source, position) in [
        ("```rust\nlet a = 1;\n```\n", 11),
        ("- 项目一\n- 项目二\n", 1),
        ("---\ntitle: 旧\n---\n\n正文\n", 10),
    ] {
        let mut buffer = Buffer::new(source);
        let mut sync = MarkdownSync::new(&buffer);
        let edit = buffer.replace(position..position, "改").unwrap().unwrap();

        assert!(!sync.apply_edit(&edit, &buffer), "来源：{source}");
        assert!(sync.needs_full_parse(), "来源：{source}");
        assert_eq!(sync.version(), 0, "来源：{source}");
    }
}

#[test]
fn pending_full_parse_stays_requested_until_accepted() {
    let mut buffer = Buffer::new("- 项目\n");
    let mut sync = MarkdownSync::new(&buffer);
    let edit = buffer.replace(1..1, "改").unwrap().unwrap();
    assert!(!sync.apply_edit(&edit, &buffer));
    assert!(sync.needs_full_parse());

    let second = buffer.replace(0..0, "前").unwrap().unwrap();
    assert!(!sync.apply_edit(&second, &buffer));
    assert!(sync.needs_full_parse());
    assert_eq!(sync.version(), 0);
}

#[test]
fn accept_full_parse_rejects_stale_version() {
    let mut buffer = Buffer::new("- 列表\n");
    let mut sync = MarkdownSync::new(&buffer);
    let edit = buffer.replace(1..1, "改").unwrap().unwrap();
    assert!(!sync.apply_edit(&edit, &buffer));

    let stale_document = parse("# 过期结果\n");
    assert!(!sync.accept_full_parse(stale_document, buffer.revision().wrapping_sub(1), &buffer));
    assert!(sync.needs_full_parse());

    let current = parse(&buffer.text());
    assert!(sync.accept_full_parse(current.clone(), buffer.revision(), &buffer));
    assert!(!sync.needs_full_parse());
    assert_eq!(sync.document(), &current);
    assert_eq!(sync.version(), 1);
}

#[test]
fn accept_full_parse_reports_whether_document_changed() {
    let buffer = Buffer::new("内容\n");
    let mut sync = MarkdownSync::new(&buffer);
    let same = parse("内容\n");
    assert!(!sync.accept_full_parse(same, buffer.revision(), &buffer));
    assert_eq!(sync.version(), 1);

    let different = parse("不同内容\n");
    assert!(sync.accept_full_parse(different.clone(), buffer.revision(), &buffer));
    assert_eq!(sync.document(), &different);
    assert_eq!(sync.version(), 2);
}
