use serde_json::Value;

/// 一条可调度命令的静态描述，对应 Obsidian 命令面板条目。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CommandSpec {
    pub id: &'static str,
    pub title: &'static str,
    pub category: &'static str,
}

/// 内置命令注册表；菜单、快捷键、功能区与命令面板共用同一命令 id。
pub const BUILTIN_COMMANDS: &[CommandSpec] = &[
    CommandSpec { id: "app:open-vault", title: "打开知识库", category: "应用" },
    CommandSpec { id: "app:open-file", title: "打开文件", category: "应用" },
    CommandSpec { id: "app:save", title: "保存当前文件", category: "应用" },
    CommandSpec { id: "app:new-note", title: "新建笔记", category: "文件" },
    CommandSpec { id: "app:rename-note", title: "重命名笔记", category: "文件" },
    CommandSpec { id: "app:delete-note", title: "删除当前笔记", category: "文件" },
    CommandSpec { id: "app:open-outline", title: "打开大纲", category: "视图" },
    CommandSpec { id: "app:open-backlinks", title: "打开反向链接", category: "视图" },
    CommandSpec { id: "app:view-source", title: "源码模式", category: "视图" },
    CommandSpec { id: "app:view-reading", title: "阅读模式", category: "视图" },
    CommandSpec { id: "editor:find", title: "在当前文件中查找", category: "编辑器" },
    CommandSpec { id: "editor:replace", title: "在当前文件中查找并替换", category: "编辑器" },
    CommandSpec { id: "editor:toggle-bold", title: "切换粗体", category: "编辑器" },
    CommandSpec { id: "editor:toggle-italic", title: "切换斜体", category: "编辑器" },
    CommandSpec { id: "editor:toggle-strikethrough", title: "切换删除线", category: "编辑器" },
    CommandSpec { id: "editor:toggle-highlight", title: "切换高亮", category: "编辑器" },
    CommandSpec { id: "editor:toggle-inline-code", title: "切换行内代码", category: "编辑器" },
    CommandSpec { id: "editor:toggle-blockquote", title: "切换引用", category: "编辑器" },
    CommandSpec { id: "editor:toggle-bullet-list", title: "切换无序列表", category: "编辑器" },
    CommandSpec { id: "editor:toggle-numbered-list", title: "切换有序列表", category: "编辑器" },
    CommandSpec { id: "editor:toggle-checklist", title: "切换任务列表", category: "编辑器" },
    CommandSpec { id: "editor:indent", title: "增加缩进", category: "编辑器" },
    CommandSpec { id: "editor:outdent", title: "减少缩进", category: "编辑器" },
    CommandSpec { id: "editor:insert-callout", title: "插入 Callout", category: "编辑器" },
];

/// 按 id 查找内置命令。
pub fn command(id: &str) -> Option<&'static CommandSpec> {
    BUILTIN_COMMANDS.iter().find(|command| command.id == id)
}

/// 修饰键；`primary` 在 macOS 表示 Cmd，其他平台表示 Ctrl。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Modifiers {
    pub primary: bool,
    pub shift: bool,
    pub alt: bool,
}

impl Modifiers {
    pub const PRIMARY: Self = Self {
        primary: true,
        shift: false,
        alt: false,
    };

    pub fn with_shift(mut self) -> Self {
        self.shift = true;
        self
    }

    pub fn with_alt(mut self) -> Self {
        self.alt = true;
        self
    }
}

/// 一次按键组合：`key` 统一为小写。
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Hotkey {
    pub modifiers: Modifiers,
    pub key: String,
}

impl Hotkey {
    pub fn new(modifiers: Modifiers, key: &str) -> Self {
        Self {
            modifiers,
            key: key.to_lowercase(),
        }
    }

    pub fn plain(key: &str) -> Self {
        Self::new(Modifiers::default(), key)
    }
}

/// 内置默认快捷键（与现有应用键位保持兼容）。
pub fn default_hotkeys() -> Vec<(&'static str, Hotkey)> {
    vec![
        ("app:open-file", Hotkey::new(Modifiers::PRIMARY, "o")),
        (
            "app:open-vault",
            Hotkey::new(Modifiers::PRIMARY.with_shift(), "o"),
        ),
        ("app:save", Hotkey::new(Modifiers::PRIMARY, "s")),
        ("app:view-source", Hotkey::new(Modifiers::PRIMARY, "1")),
        ("app:view-reading", Hotkey::new(Modifiers::PRIMARY, "2")),
        ("editor:find", Hotkey::new(Modifiers::PRIMARY, "f")),
        (
            "editor:replace",
            Hotkey::new(Modifiers::PRIMARY.with_alt(), "f"),
        ),
        ("editor:toggle-bold", Hotkey::new(Modifiers::PRIMARY, "b")),
        ("editor:toggle-italic", Hotkey::new(Modifiers::PRIMARY, "i")),
    ]
}

/// 解析 `.obsidian/hotkeys.json`：`{ "command-id": [{ "modifiers": ["Mod"], "key": "S" }] }`。
pub fn parse_obsidian_hotkeys(json: &Value) -> Result<Vec<(String, Vec<Hotkey>)>, String> {
    let Some(object) = json.as_object() else {
        return Err("hotkeys.json 顶层必须是对象".to_owned());
    };
    let mut result = Vec::new();
    for (command_id, entries) in object {
        let Some(array) = entries.as_array() else {
            return Err(format!("{command_id} 的快捷键必须是数组"));
        };
        let mut hotkeys = Vec::new();
        for entry in array {
            if let Some(hotkey) = parse_obsidian_hotkey(entry) {
                hotkeys.push(hotkey);
            }
        }
        result.push((command_id.clone(), hotkeys));
    }
    Ok(result)
}

fn parse_obsidian_hotkey(entry: &Value) -> Option<Hotkey> {
    let key = entry.get("key")?.as_str()?;
    if key.is_empty() {
        return None;
    }
    let mut modifiers = Modifiers::default();
    if let Some(values) = entry.get("modifiers").and_then(Value::as_array) {
        for value in values.iter().filter_map(Value::as_str) {
            match value.to_ascii_lowercase().as_str() {
                "mod" | "cmd" | "ctrl" | "meta" => modifiers.primary = true,
                "shift" => modifiers.shift = true,
                "alt" | "option" => modifiers.alt = true,
                _ => {}
            }
        }
    }
    Some(Hotkey::new(modifiers, key))
}

/// 命令到快捷键的映射；用户覆盖会替换该命令的默认快捷键。
#[derive(Debug, Clone, Default)]
pub struct Keymap {
    bindings: Vec<(String, Hotkey)>,
}

impl Keymap {
    pub fn new(
        defaults: Vec<(&'static str, Hotkey)>,
        overrides: Vec<(String, Vec<Hotkey>)>,
    ) -> Self {
        let overridden: Vec<&str> = overrides.iter().map(|(id, _)| id.as_str()).collect();
        let mut bindings: Vec<(String, Hotkey)> = defaults
            .into_iter()
            .filter(|(id, _)| !overridden.contains(id))
            .map(|(id, hotkey)| (id.to_owned(), hotkey))
            .collect();
        for (id, hotkeys) in overrides {
            for hotkey in hotkeys {
                bindings.push((id.clone(), hotkey));
            }
        }
        Self { bindings }
    }

    pub fn bind(&mut self, command_id: &str, hotkey: Hotkey) {
        self.bindings.push((command_id.to_owned(), hotkey));
    }

    /// 查找按键对应的命令；存在冲突时返回第一个并可通过 `conflicts` 诊断。
    pub fn resolve(&self, hotkey: &Hotkey) -> Option<&str> {
        self.bindings
            .iter()
            .find(|(_, bound)| bound == hotkey)
            .map(|(id, _)| id.as_str())
    }

    /// 找出被多个命令占用的快捷键。
    pub fn conflicts(&self) -> Vec<(Hotkey, Vec<String>)> {
        let mut conflicts = Vec::new();
        let mut seen: Vec<&Hotkey> = Vec::new();
        for (_, hotkey) in &self.bindings {
            if seen.contains(&hotkey) {
                continue;
            }
            seen.push(hotkey);
            let mut ids: Vec<String> = self
                .bindings
                .iter()
                .filter(|(_, bound)| bound == hotkey)
                .map(|(id, _)| id.clone())
                .collect();
            if ids.len() > 1 {
                ids.sort();
                ids.dedup();
                conflicts.push((hotkey.clone(), ids));
            }
        }
        conflicts
    }
}

/// 命令面板检索：按标题、分类与 id 做大小写不敏感匹配，标题命中优先。
pub fn search_commands<'a>(commands: &'a [CommandSpec], query: &str) -> Vec<&'a CommandSpec> {
    let trimmed = query.trim().to_lowercase();
    if trimmed.is_empty() {
        return commands.iter().collect();
    }
    let terms: Vec<&str> = trimmed.split_whitespace().collect();
    let mut matched: Vec<(u8, &CommandSpec)> = commands
        .iter()
        .filter_map(|command| {
            let title = command.title.to_lowercase();
            let category = command.category.to_lowercase();
            let id = command.id.to_lowercase();
            let haystack = format!("{title} {category} {id}");
            if !terms.iter().all(|term| haystack.contains(term)) {
                return None;
            }
            let score = if title == trimmed {
                0
            } else if title.starts_with(&trimmed) {
                1
            } else if title.contains(&trimmed) {
                2
            } else if category.contains(&trimmed) || id.contains(&trimmed) {
                3
            } else {
                4
            };
            Some((score, command))
        })
        .collect();
    matched.sort_by(|left, right| {
        left.0
            .cmp(&right.0)
            .then_with(|| left.1.title.cmp(right.1.title))
    });
    matched.into_iter().map(|(_, command)| command).collect()
}
