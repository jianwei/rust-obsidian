use std::path::PathBuf;

use editor::ViewMode;
use rust_obsidian::workspace_layout::{LayoutNode, SplitDirection, WorkspaceLayout};

fn tab(path: &str) -> (PathBuf, String) {
    let path = PathBuf::from(path);
    let title = path
        .file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .unwrap_or_default();
    (path, title)
}

fn open(layout: &mut WorkspaceLayout, path: &str, view: ViewMode) -> bool {
    let (path, title) = tab(path);
    layout.open_tab(path, title, view)
}

#[test]
fn new_layout_has_one_empty_pane_and_sidebar_defaults() {
    let layout = WorkspaceLayout::new();
    assert_eq!(layout.panes().len(), 1);
    assert_eq!(layout.panes()[0].tabs.len(), 0);
    assert_eq!(layout.panes()[0].active, None);
    assert!(layout.left_sidebar_open);
    assert!(!layout.right_sidebar_open);
    assert!(layout.active_tab().is_none());
    assert!(layout.all_tabs().is_empty());
    assert!(matches!(layout.root(), LayoutNode::Pane(_)));
}

#[test]
fn open_tab_activates_and_reuses_existing_tab_for_same_path() {
    let mut layout = WorkspaceLayout::new();
    assert!(open(&mut layout, "甲.md", ViewMode::LivePreview));
    assert!(open(&mut layout, "乙.md", ViewMode::Reading));
    assert_eq!(layout.panes()[0].tabs.len(), 2);
    assert_eq!(layout.active_tab().unwrap().path, PathBuf::from("乙.md"));

    assert!(!open(&mut layout, "甲.md", ViewMode::Reading));
    assert_eq!(layout.panes()[0].tabs.len(), 2);
    assert_eq!(layout.active_tab().unwrap().path, PathBuf::from("甲.md"));
}

#[test]
fn new_tab_can_be_opened_in_a_specific_pane() {
    let mut layout = WorkspaceLayout::new();
    let first = layout.active_pane_id();
    open(&mut layout, "甲.md", ViewMode::Source);
    let second = layout.split_active(SplitDirection::Horizontal, false);
    assert!(layout.open_new_tab(second, PathBuf::from("乙.md"), "乙".to_owned(), ViewMode::Reading));
    assert!(layout.open_new_tab(first, PathBuf::from("丙.md"), "丙".to_owned(), ViewMode::Source));
    assert_eq!(layout.pane(first).unwrap().tabs.len(), 2);
    assert_eq!(layout.pane(second).unwrap().tabs.len(), 1);
    assert!(!layout.open_new_tab(rust_obsidian::workspace_layout::PaneId(999), PathBuf::from("x.md"), "x".to_owned(), ViewMode::Source));
}

#[test]
fn activate_tab_switches_active_pane_and_rejects_invalid_index() {
    let mut layout = WorkspaceLayout::new();
    let pane = layout.active_pane_id();
    open(&mut layout, "甲.md", ViewMode::Source);
    open(&mut layout, "乙.md", ViewMode::Source);
    assert!(layout.activate_tab(pane, 0));
    assert_eq!(layout.active_tab().unwrap().title, "甲");
    assert!(!layout.activate_tab(pane, 5));
    assert!(!layout.activate_tab(rust_obsidian::workspace_layout::PaneId(999), 0));
    assert!(!layout.set_active_pane(rust_obsidian::workspace_layout::PaneId(999)));
    assert!(layout.set_active_pane(pane));
}

#[test]
fn closing_active_tab_selects_neighbor_and_keeps_pane() {
    let mut layout = WorkspaceLayout::new();
    let pane_id = layout.active_pane_id();
    open(&mut layout, "甲.md", ViewMode::Source);
    open(&mut layout, "乙.md", ViewMode::Source);
    open(&mut layout, "丙.md", ViewMode::Source);

    assert!(layout.close_tab(pane_id, 2));
    assert_eq!(layout.pane(pane_id).unwrap().tabs.len(), 2);
    assert_eq!(layout.active_tab().unwrap().title, "乙");
    assert!(!layout.close_tab(pane_id, 99));
    assert!(!layout.close_tab(rust_obsidian::workspace_layout::PaneId(999), 0));
}

#[test]
fn empty_split_pane_is_removed_but_last_pane_is_kept() {
    let mut layout = WorkspaceLayout::new();
    let first = layout.active_pane_id();
    open(&mut layout, "甲.md", ViewMode::Source);
    let second = layout.split_active(SplitDirection::Horizontal, true);
    assert_eq!(layout.panes().len(), 2);
    assert_eq!(layout.active_pane_id(), second);

    assert!(layout.close_tab(second, 0));
    assert_eq!(layout.panes().len(), 1);
    assert_eq!(layout.active_pane_id(), first);

    assert!(layout.close_tab(first, 0));
    assert_eq!(layout.panes().len(), 1);
    assert!(layout.pane(first).unwrap().tabs.is_empty());
}

#[test]
fn close_others_keeps_only_requested_tab_and_close_all_empties_pane() {
    let mut layout = WorkspaceLayout::new();
    let pane = layout.active_pane_id();
    open(&mut layout, "甲.md", ViewMode::Source);
    open(&mut layout, "乙.md", ViewMode::Source);
    open(&mut layout, "丙.md", ViewMode::Source);

    assert!(layout.close_other_tabs(pane, 0));
    assert_eq!(layout.pane(pane).unwrap().tabs.len(), 1);
    assert_eq!(layout.pane(pane).unwrap().active, Some(0));
    assert_eq!(layout.active_tab().unwrap().title, "甲");
    assert!(!layout.close_other_tabs(pane, 3));

    assert!(layout.close_all_tabs(pane));
    assert!(layout.pane(pane).unwrap().tabs.is_empty());
    assert_eq!(layout.pane(pane).unwrap().active, None);
}

#[test]
fn pin_and_stacked_flags_toggle() {
    let mut layout = WorkspaceLayout::new();
    let pane = layout.active_pane_id();
    open(&mut layout, "甲.md", ViewMode::Source);
    assert!(layout.toggle_pin(pane, 0));
    assert!(layout.pane(pane).unwrap().tabs[0].pinned);
    assert!(layout.toggle_pin(pane, 0));
    assert!(!layout.pane(pane).unwrap().tabs[0].pinned);
    assert!(!layout.toggle_pin(pane, 5));
    assert!(layout.toggle_stacked(pane));
    assert!(layout.pane(pane).unwrap().stacked);
    assert!(!layout.toggle_stacked(rust_obsidian::workspace_layout::PaneId(999)));
}

#[test]
fn splitting_active_pane_creates_new_pane_and_activates_it() {
    let mut layout = WorkspaceLayout::new();
    let first = layout.active_pane_id();
    open(&mut layout, "甲.md", ViewMode::LivePreview);

    let second = layout.split_active(SplitDirection::Vertical, true);
    assert_ne!(first, second);
    assert_eq!(layout.active_pane_id(), second);
    assert_eq!(layout.panes().len(), 2);
    assert_eq!(layout.pane(second).unwrap().tabs.len(), 1);
    assert_eq!(layout.pane(second).unwrap().active_tab().unwrap().path, PathBuf::from("甲.md"));
    match layout.root() {
        LayoutNode::Split { direction, children } => {
            assert_eq!(*direction, SplitDirection::Vertical);
            assert_eq!(children.len(), 2);
            assert!(matches!(children[0], LayoutNode::Pane(_)));
            assert!(matches!(children[1], LayoutNode::Pane(_)));
        }
        other => panic!("根节点应为分屏，实际为 {other:?}"),
    }
}

#[test]
fn splitting_without_duplicate_creates_empty_active_pane() {
    let mut layout = WorkspaceLayout::new();
    open(&mut layout, "甲.md", ViewMode::Source);
    let second = layout.split_active(SplitDirection::Horizontal, false);
    assert!(layout.pane(second).unwrap().tabs.is_empty());
    assert!(layout.active_tab().is_none());
    assert_eq!(layout.all_tabs().len(), 1);
}

#[test]
fn repeated_same_direction_splits_share_one_split_node() {
    let mut layout = WorkspaceLayout::new();
    open(&mut layout, "甲.md", ViewMode::Source);
    let _second = layout.split_active(SplitDirection::Horizontal, true);
    let third = layout.split_active(SplitDirection::Horizontal, true);
    match layout.root() {
        LayoutNode::Split { direction, children } => {
            assert_eq!(*direction, SplitDirection::Horizontal);
            assert_eq!(children.len(), 3);
            assert_eq!(layout.panes().len(), 3);
        }
        other => panic!("根节点应为分屏，实际为 {other:?}"),
    }
    assert_eq!(layout.active_pane_id(), third);
}

#[test]
fn all_tabs_follow_layout_order() {
    let mut layout = WorkspaceLayout::new();
    let first = layout.active_pane_id();
    open(&mut layout, "甲.md", ViewMode::Source);
    open(&mut layout, "乙.md", ViewMode::Source);
    let second = layout.split_active(SplitDirection::Horizontal, false);
    layout.open_new_tab(second, PathBuf::from("丙.md"), "丙".to_owned(), ViewMode::Source);
    let titles: Vec<String> = layout
        .all_tabs()
        .into_iter()
        .map(|tab| tab.title.clone())
        .collect();
    assert_eq!(titles, vec!["甲", "乙", "丙"]);
    assert_eq!(layout.pane(first).unwrap().tabs.len(), 2);
}
