use std::fs;
use std::path::{Path, PathBuf};

use knowledge::{SearchHit, search_vault};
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

fn all_notes(vault: &VaultRoot) -> Vec<PathBuf> {
    scan_vault(vault)
        .unwrap()
        .notes()
        .map(|entry| entry.relative.clone())
        .collect()
}

fn titles(hits: &[SearchHit]) -> Vec<&str> {
    hits.iter().map(|hit| hit.title.as_str()).collect()
}

#[test]
fn blank_query_or_empty_note_list_returns_no_hits() {
    let (_dir, vault) = vault_with(&[("a.md", "内容")]);
    let notes = all_notes(&vault);
    assert!(search_vault(&vault, &notes, "").is_empty());
    assert!(search_vault(&vault, &notes, "  \t ").is_empty());
    assert!(search_vault(&vault, &[], "内容").is_empty());
}

#[test]
fn every_query_term_must_match_title_or_body() {
    let (_dir, vault) = vault_with(&[
        ("a.md", "alpha beta"),
        ("b.md", "alpha only"),
        ("c.md", "gamma only"),
    ]);
    let notes = all_notes(&vault);
    let hits = search_vault(&vault, &notes, "alpha beta");
    assert_eq!(titles(&hits), vec!["a"]);

    let single = search_vault(&vault, &notes, "gamma");
    assert_eq!(titles(&single), vec!["c"]);
}

#[test]
fn title_matched_requires_all_terms_in_file_name() {
    let (_dir, vault) = vault_with(&[
        ("项目 计划.md", "无关"),
        ("计划.md", "项目"),
        ("其他.md", "项目 计划"),
    ]);
    let notes = all_notes(&vault);
    let hits = search_vault(&vault, &notes, "项目 计划");
    let matched: Vec<(&str, bool)> = hits
        .iter()
        .map(|hit| (hit.title.as_str(), hit.title_matched))
        .collect();
    assert!(matched.contains(&("项目 计划", true)));
    assert!(matched.contains(&("计划", false)));
    assert!(matched.contains(&("其他", false)));
}

#[test]
fn results_put_title_matches_first_then_sort_by_relative_path() {
    let (_dir, vault) = vault_with(&[
        ("z.md", "term"),
        ("term.md", "无关"),
        ("a.md", "term"),
    ]);
    let notes = all_notes(&vault);
    let hits = search_vault(&vault, &notes, "term");
    assert_eq!(titles(&hits), vec!["term", "a", "z"]);
    assert!(hits[0].title_matched);
    assert!(!hits[1].title_matched);
}

#[test]
fn snippet_centres_match_with_ellipsis_and_collapses_whitespace() {
    let long_prefix = "前".repeat(60);
    let long_suffix = "后".repeat(60);
    let (_dir, vault) = vault_with(&[(
        "note.md",
        &format!("{long_prefix}\n\n关键 词\n{long_suffix}"),
    )]);
    let notes = all_notes(&vault);
    let hits = search_vault(&vault, &notes, "关键");
    assert_eq!(hits.len(), 1);
    let snippet = &hits[0].snippet;
    assert!(snippet.starts_with('…'), "摘要应以省略号开头：{snippet}");
    assert!(snippet.ends_with('…'), "摘要应以省略号结尾：{snippet}");
    assert!(!snippet.contains('\n'));
    assert!(snippet.contains("关键"));
}

#[test]
fn short_text_snippet_has_no_ellipsis() {
    let (_dir, vault) = vault_with(&[("note.md", "短文本 match 结束")]);
    let notes = all_notes(&vault);
    let hits = search_vault(&vault, &notes, "match");
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].snippet, "短文本 match 结束");
}

#[test]
fn query_matching_is_case_insensitive_for_unicode() {
    let (_dir, vault) = vault_with(&[("Äpfel.md", "Über 内容"), ("other.md", "öpfel")]);
    let notes = all_notes(&vault);
    let by_title = search_vault(&vault, &notes, "äPFEL");
    assert_eq!(titles(&by_title), vec!["Äpfel"]);
    assert!(by_title[0].title_matched);

    let by_body = search_vault(&vault, &notes, "über");
    assert_eq!(titles(&by_body), vec!["Äpfel"]);
    assert!(!by_body[0].title_matched);
}

#[test]
fn duplicate_query_terms_collapse_to_one_condition() {
    let (_dir, vault) = vault_with(&[("foo.md", "无关内容")]);
    let notes = all_notes(&vault);
    let hits = search_vault(&vault, &notes, "foo FOO  FOO");
    assert_eq!(hits.len(), 1);
    assert!(hits[0].title_matched);
}

#[test]
fn missing_files_in_note_list_are_skipped() {
    let (_dir, vault) = vault_with(&[("a.md", "find me")]);
    let notes = vec![PathBuf::from("a.md"), PathBuf::from("ghost.md")];
    let hits = search_vault(&vault, &notes, "find");
    assert_eq!(titles(&hits), vec!["a"]);
}

#[test]
fn hit_records_relative_path_and_title() {
    let (_dir, vault) = vault_with(&[("sub/笔记.md", "检索词")]);
    let notes = all_notes(&vault);
    let hits = search_vault(&vault, &notes, "检索词");
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].relative, Path::new("sub/笔记.md"));
    assert_eq!(hits[0].title, "笔记");
}

#[test]
fn title_only_match_uses_beginning_of_body_as_snippet() {
    let (_dir, vault) = vault_with(&[("关键词.md", "正文开头 内容")]);
    let notes = all_notes(&vault);
    let hits = search_vault(&vault, &notes, "关键词");
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].snippet, "正文开头 内容");
}
