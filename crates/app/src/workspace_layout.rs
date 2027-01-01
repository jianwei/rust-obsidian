use std::path::PathBuf;

use editor::ViewMode;

/// 标签组（窗格）标识。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct PaneId(pub u64);

/// 一个标签页。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tab {
    pub path: PathBuf,
    pub title: String,
    pub view: ViewMode,
    pub pinned: bool,
}

impl Tab {
    pub fn new(path: PathBuf, title: String, view: ViewMode) -> Self {
        Self {
            path,
            title,
            view,
            pinned: false,
        }
    }
}

/// 标签组：一个可切换标签的窗格。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pane {
    pub id: PaneId,
    pub tabs: Vec<Tab>,
    pub active: Option<usize>,
    pub stacked: bool,
}

impl Pane {
    fn new(id: PaneId) -> Self {
        Self {
            id,
            tabs: Vec::new(),
            active: None,
            stacked: false,
        }
    }

    pub fn active_tab(&self) -> Option<&Tab> {
        self.active.and_then(|index| self.tabs.get(index))
    }

    pub fn active_tab_mut(&mut self) -> Option<&mut Tab> {
        self.active.and_then(|index| self.tabs.get_mut(index))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SplitDirection {
    /// 左右分屏。
    Horizontal,
    /// 上下分屏。
    Vertical,
}

/// 窗格布局树。
#[derive(Debug, Clone, PartialEq)]
pub enum LayoutNode {
    Pane(Pane),
    Split {
        direction: SplitDirection,
        children: Vec<LayoutNode>,
    },
}

/// 可序列化的工作区布局模型：标签组、分屏与侧栏状态。
#[derive(Debug, Clone, PartialEq)]
pub struct WorkspaceLayout {
    root: LayoutNode,
    active_pane: PaneId,
    pub left_sidebar_open: bool,
    pub right_sidebar_open: bool,
    next_id: u64,
}

impl Default for WorkspaceLayout {
    fn default() -> Self {
        Self::new()
    }
}

impl WorkspaceLayout {
    pub fn new() -> Self {
        let id = PaneId(1);
        Self {
            root: LayoutNode::Pane(Pane::new(id)),
            active_pane: id,
            left_sidebar_open: true,
            right_sidebar_open: false,
            next_id: 2,
        }
    }

    pub fn root(&self) -> &LayoutNode {
        &self.root
    }

    pub fn active_pane_id(&self) -> PaneId {
        self.active_pane
    }

    pub fn set_active_pane(&mut self, id: PaneId) -> bool {
        if self.pane(id).is_some() {
            self.active_pane = id;
            true
        } else {
            false
        }
    }

    pub fn panes(&self) -> Vec<&Pane> {
        let mut panes = Vec::new();
        collect_panes(&self.root, &mut panes);
        panes
    }

    pub fn pane(&self, id: PaneId) -> Option<&Pane> {
        self.panes().into_iter().find(|pane| pane.id == id)
    }

    fn pane_mut(&mut self, id: PaneId) -> Option<&mut Pane> {
        fn find(node: &mut LayoutNode, id: PaneId) -> Option<&mut Pane> {
            match node {
                LayoutNode::Pane(pane) if pane.id == id => Some(pane),
                LayoutNode::Pane(_) => None,
                LayoutNode::Split { children, .. } => {
                    children.iter_mut().find_map(|child| find(child, id))
                }
            }
        }
        find(&mut self.root, id)
    }

    pub fn active_tab(&self) -> Option<&Tab> {
        self.pane(self.active_pane).and_then(Pane::active_tab)
    }

    /// 在当前标签组打开文件；已有同一文件的标签时直接激活。
    pub fn open_tab(&mut self, path: PathBuf, title: String, view: ViewMode) -> bool {
        let active_id = self.active_pane;
        let pane = self.pane_mut(active_id).expect("活动窗格存在");
        if let Some(index) = pane.tabs.iter().position(|tab| tab.path == path) {
            pane.active = Some(index);
            return false;
        }
        pane.tabs.push(Tab::new(path, title, view));
        pane.active = Some(pane.tabs.len() - 1);
        true
    }

    /// 在指定标签组末尾打开新标签页。
    pub fn open_new_tab(
        &mut self,
        pane_id: PaneId,
        path: PathBuf,
        title: String,
        view: ViewMode,
    ) -> bool {
        let Some(pane) = self.pane_mut(pane_id) else {
            return false;
        };
        pane.tabs.push(Tab::new(path, title, view));
        pane.active = Some(pane.tabs.len() - 1);
        self.active_pane = pane_id;
        true
    }

    /// 激活指定标签组中的标签。
    pub fn activate_tab(&mut self, pane_id: PaneId, index: usize) -> bool {
        let Some(pane) = self.pane_mut(pane_id) else {
            return false;
        };
        if index < pane.tabs.len() {
            pane.active = Some(index);
            self.active_pane = pane_id;
            true
        } else {
            false
        }
    }

    /// 关闭标签；空标签组在存在其他窗格时被移除。
    pub fn close_tab(&mut self, pane_id: PaneId, index: usize) -> bool {
        let Some(pane) = self.pane_mut(pane_id) else {
            return false;
        };
        if index >= pane.tabs.len() {
            return false;
        }
        pane.tabs.remove(index);
        pane.active = if pane.tabs.is_empty() {
            None
        } else {
            Some(index.min(pane.tabs.len() - 1))
        };
        if pane.tabs.is_empty() && self.panes().len() > 1 {
            remove_pane(&mut self.root, pane_id);
            if self.active_pane == pane_id
                && let Some(first) = self.panes().first()
            {
                self.active_pane = first.id;
            }
        }
        true
    }

    /// 关闭同一标签组内其他标签。
    pub fn close_other_tabs(&mut self, pane_id: PaneId, index: usize) -> bool {
        let Some(pane) = self.pane_mut(pane_id) else {
            return false;
        };
        if index >= pane.tabs.len() {
            return false;
        }
        let keep = pane.tabs[index].clone();
        pane.tabs = vec![keep];
        pane.active = Some(0);
        true
    }

    pub fn close_all_tabs(&mut self, pane_id: PaneId) -> bool {
        let Some(pane) = self.pane_mut(pane_id) else {
            return false;
        };
        pane.tabs.clear();
        pane.active = None;
        true
    }

    pub fn toggle_pin(&mut self, pane_id: PaneId, index: usize) -> bool {
        let Some(pane) = self.pane_mut(pane_id) else {
            return false;
        };
        let Some(tab) = pane.tabs.get_mut(index) else {
            return false;
        };
        tab.pinned = !tab.pinned;
        true
    }

    pub fn toggle_stacked(&mut self, pane_id: PaneId) -> bool {
        let Some(pane) = self.pane_mut(pane_id) else {
            return false;
        };
        pane.stacked = !pane.stacked;
        true
    }

    /// 分屏当前标签组；`duplicate` 为真时新窗格复制当前标签。
    pub fn split_active(&mut self, direction: SplitDirection, duplicate: bool) -> PaneId {
        let active_id = self.active_pane;
        let new_id = PaneId(self.next_id);
        self.next_id += 1;
        let mut new_pane = Pane::new(new_id);
        if duplicate
            && let Some(tab) = self.pane(active_id).and_then(Pane::active_tab).cloned()
        {
            new_pane.tabs.push(tab);
            new_pane.active = Some(0);
        }
        insert_split(&mut self.root, active_id, direction, LayoutNode::Pane(new_pane));
        self.active_pane = new_id;
        new_id
    }

    /// 按渲染顺序返回全部标签页。
    pub fn all_tabs(&self) -> Vec<&Tab> {
        self.panes()
            .into_iter()
            .flat_map(|pane| pane.tabs.iter())
            .collect()
    }
}

fn collect_panes<'a>(node: &'a LayoutNode, out: &mut Vec<&'a Pane>) {
    match node {
        LayoutNode::Pane(pane) => out.push(pane),
        LayoutNode::Split { children, .. } => {
            for child in children {
                collect_panes(child, out);
            }
        }
    }
}

fn remove_pane(node: &mut LayoutNode, id: PaneId) -> bool {
    match node {
        LayoutNode::Pane(pane) => pane.id == id,
        LayoutNode::Split { children, .. } => {
            if let Some(index) = children
                .iter()
                .position(|child| matches!(child, LayoutNode::Pane(pane) if pane.id == id))
            {
                children.remove(index);
                return false;
            }
            let mut removed = false;
            for child in children.iter_mut() {
                if !matches!(child, LayoutNode::Pane(_)) && remove_pane(child, id) {
                    removed = true;
                }
            }
            if children.len() == 1 {
                let only = children.remove(0);
                *node = only;
            }
            removed
        }
    }
}

fn insert_split(
    node: &mut LayoutNode,
    target: PaneId,
    direction: SplitDirection,
    new_node: LayoutNode,
) {
    match node {
        LayoutNode::Pane(pane) if pane.id == target => {
            let existing = std::mem::replace(node, LayoutNode::Split { direction, children: Vec::new() });
            if let LayoutNode::Split { children, .. } = node {
                children.push(existing);
                children.push(new_node);
            }
        }
        LayoutNode::Pane(_) => {}
        LayoutNode::Split {
            direction: current,
            children,
        } => {
            if *current == direction
                && let Some(index) = children
                    .iter()
                    .position(|child| matches!(child, LayoutNode::Pane(pane) if pane.id == target))
            {
                children.insert(index + 1, new_node);
                return;
            }
            for child in children.iter_mut() {
                if matches!(child, LayoutNode::Pane(pane) if pane.id == target)
                    || matches!(child, LayoutNode::Split { .. })
                {
                    insert_split(child, target, direction, new_node.clone());
                }
            }
        }
    }
}
