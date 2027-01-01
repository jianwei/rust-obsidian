use std::fs;
use std::path::PathBuf;

use knowledge::{QueryError, parse_query, search_vault, search_vault_with_query};
use tempfile::tempdir;
use vault::{VaultRoot, scan_vault};

fn vault_with(notes: &[(&str, &str)]) -> (tempfile::TempDir, VaultRoot) {
    let dir = tempdir().unwrap();
    for (relative, content) in notes {
        let path = dir.path().join(relative);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(path, content).unwrap();
    }
    let vault = VaultRoot::open(dir.path()).unwrap();
    (dir, vault)
}

fn notes(vault: &VaultRoot) -> Vec<PathBuf> {
    scan_vault(vault)
        .unwrap()
        .notes()
        .map(|entry| entry.relative.clone())
        .collect()
}

fn titles(vault: &VaultRoot, query: &str) -> Vec<String> {
    search_vault_with_query(vault, &notes(vault), query)
        .unwrap()
        .into_iter()
        .map(|hit| hit.title)
        .collect()
}

#[test]
fn parse_query_accepts_blank_and_simple_terms() {
    let blank = parse_query("   ").unwrap();
    assert!(blank.expr.is_none());

    let parsed = parse_query("alpha beta").unwrap();
    assert!(parsed.expr.is_some());
    assert!(!parsed.case_sensitive);
}

#[test]
fn parse_query_reads_case_flags() {
    assert!(parse_query("match-case: term").unwrap().case_sensitive);
    assert!(
        !parse_query("match-case: ignore-case: term")
            .unwrap()
            .case_sensitive
    );
}

#[test]
fn parse_query_reports_syntax_errors() {
    assert!(matches!(
        parse_query("\"未闭合"),
        Err(QueryError::UnterminatedQuote)
    ));
    assert!(matches!(
        parse_query("/未闭合"),
        Err(QueryError::UnterminatedRegex)
    ));
    assert!(matches!(
        parse_query("[未闭合"),
        Err(QueryError::UnterminatedProperty)
    ));
    assert!(matches!(
        parse_query("(a b"),
        Err(QueryError::UnbalancedParenthesis)
    ));
    assert!(matches!(
        parse_query("/[/").unwrap_err(),
        QueryError::InvalidRegex(_)
    ));
}

#[test]
fn search_with_invalid_query_returns_error_and_wrapper_returns_empty() {
    let (_dir, vault) = vault_with(&[("a.md", "内容")]);
    let note_list = notes(&vault);
    assert!(search_vault_with_query(&vault, &note_list, "\"未闭合").is_err());
    assert!(search_vault(&vault, &note_list, "\"未闭合").is_empty());
}

#[test]
fn scoped_operators_file_path_content_and_line() {
    let (_dir, vault) = vault_with(&[
        ("标题包含词.md", "正文"),
        ("other.md", "这里出现 标题包含词"),
        ("sub/deep.md", "普通正文"),
    ]);
    assert_eq!(titles(&vault, "file:标题"), vec!["标题包含词"]);
    assert_eq!(
        titles(&vault, "path:sub/deep"),
        vec!["deep"]
    );
    assert_eq!(titles(&vault, "content:普通正文"), vec!["deep"]);
    assert_eq!(titles(&vault, "line:这里出现"), vec!["other"]);
}

#[test]
fn search_respects_match_case_flag() {
    let (_dir, vault) = vault_with(&[("a.md", "Hello 世界"), ("b.md", "hello world")]);
    assert_eq!(titles(&vault, "hello").len(), 2);
    assert_eq!(titles(&vault, "match-case: hello"), vec!["b"]);
    assert_eq!(titles(&vault, "match-case: Hello"), vec!["a"]);
}

#[test]
fn quoted_phrases_and_regex_are_supported() {
    let (_dir, vault) = vault_with(&[
        ("a.md", "一段 关键 词 连续出现"),
        ("b.md", "关键 与 词 不相邻"),
        ("c.md", "编号 abc-123 内容"),
    ]);
    assert_eq!(titles(&vault, "\"关键 词\""), vec!["a"]);
    assert_eq!(titles(&vault, "/[a-z]+-\\d+/"), vec!["c"]);
}

#[test]
fn extra_inline_text_after_flags_is_treated_as_literal_or_scope() {
    let (_dir, vault) = vault_with(&[("a.md", "unknown:value 文本")]);
    assert_eq!(titles(&vault, "unknown:value"), vec!["a"]);
}

#[test]
fn or_and_negation_and_parentheses_combine() {
    let (_dir, vault) = vault_with(&[
        ("甲.md", "苹果 香蕉"),
        ("乙.md", "苹果 梨"),
        ("丙.md", "香蕉"),
        ("丁.md", "柠檬"),
    ]);
    let mut or_result = titles(&vault, "苹果 OR 柠檬");
    or_result.sort();
    assert_eq!(or_result, vec!["丁", "乙", "甲"]);

    let mut negated = titles(&vault, "苹果 -香蕉");
    negated.sort();
    assert_eq!(negated, vec!["乙"]);

    let mut grouped = titles(&vault, "(苹果 OR 香蕉) -梨");
    grouped.sort();
    assert_eq!(grouped, vec!["丙", "甲"]);

    let pipe_or = titles(&vault, "柠檬 | 梨");
    assert_eq!(pipe_or.len(), 2);
}

#[test]
fn tag_operator_matches_exact_and_nested_tags() {
    let (_dir, vault) = vault_with(&[
        ("a.md", "#项目/子项 内容"),
        ("b.md", "#项目 内容"),
        ("c.md", "#其他 内容"),
    ]);
    let mut tagged = titles(&vault, "tag:项目");
    tagged.sort();
    assert_eq!(tagged, vec!["a", "b"]);

    assert_eq!(titles(&vault, "tag:#项目/子项"), vec!["a"]);
    assert_eq!(titles(&vault, "#项目/子项"), vec!["a"]);
}

#[test]
fn section_operator_searches_headings() {
    let (_dir, vault) = vault_with(&[
        ("a.md", "# 第一章\n\n正文"),
        ("b.md", "## 第二章\n\n正文"),
    ]);
    assert_eq!(titles(&vault, "section:第二章"), vec!["b"]);
    assert_eq!(titles(&vault, "\"第二章\""), vec!["b"]);
}

#[test]
fn task_operators_filter_by_checkbox_state() {
    let (_dir, vault) = vault_with(&[
        ("a.md", "- [ ] 待办事项\n- [x] 已完成事项"),
        ("b.md", "- [x] 其他完成"),
        ("c.md", "没有任务"),
    ]);
    let mut all_tasks = titles(&vault, "task:");
    all_tasks.sort();
    assert_eq!(all_tasks, vec!["a", "b"]);

    assert_eq!(titles(&vault, "task-todo:待办"), vec!["a"]);
    let mut done = titles(&vault, "task-done:");
    done.sort();
    assert_eq!(done, vec!["a", "b"]);
}

#[test]
fn block_operator_matches_block_ids() {
    let (_dir, vault) = vault_with(&[
        ("a.md", "段落内容 ^abc123"),
        ("b.md", "另一段落 ^xyz"),
    ]);
    assert_eq!(titles(&vault, "block:abc123"), vec!["a"]);
    assert_eq!(titles(&vault, "block:").len(), 2);
}

#[test]
fn property_queries_match_frontmatter_keys_and_values() {
    let (_dir, vault) = vault_with(&[
        ("a.md", "---\naliases:\n  - 别名一\n  - 别名二\nstatus: 完成\n---\n\n正文"),
        ("b.md", "---\nstatus: 草稿\n---\n\n正文"),
        ("c.md", "没有 frontmatter"),
    ]);
    let mut with_status = titles(&vault, "[status]");
    with_status.sort();
    assert_eq!(with_status, vec!["a", "b"]);

    assert_eq!(titles(&vault, "[status:完成]"), vec!["a"]);
    assert_eq!(titles(&vault, "[aliases:别名二]"), vec!["a"]);
}

#[test]
fn search_hits_keep_title_match_priority_and_snippet() {
    let (_dir, vault) = vault_with(&[
        ("term.md", "无关内容"),
        ("a.md", "这里是 term 的正文"),
    ]);
    let hits = search_vault(&vault, &notes(&vault), "term");
    assert_eq!(hits.len(), 2);
    assert_eq!(hits[0].title, "term");
    assert!(hits[0].title_matched);
    assert!(!hits[1].title_matched);
    assert!(hits[1].snippet.contains("term"));
}
