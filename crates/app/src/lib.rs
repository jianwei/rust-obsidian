pub mod app_state;
pub mod commands;
pub mod editor_surface;
pub mod markdown_view;
pub mod search_box;
pub mod theme;
pub mod workspace;
pub mod workspace_layout;

use gpui::{
    App, AppContext, Bounds, PathPromptOptions, SharedString, WindowBounds, WindowOptions, actions,
    prelude::*, px, size,
};

pub use app_state::AppState;
pub use workspace::{OpenTarget, Workspace};

actions!(rust_obsidian, [OpenVault, OpenFile, Quit, Save, ViewSource, ViewReading]);

pub fn open_vault_dialog(cx: &mut App) {
    let receiver = cx.prompt_for_paths(PathPromptOptions {
        files: false,
        directories: true,
        multiple: false,
        prompt: Some(SharedString::from("打开知识库")),
    });
    cx.spawn(async move |cx| {
        if let Ok(Ok(Some(paths))) = receiver.await {
            cx.update(|cx| {
                for path in paths {
                    open_workspace_window(OpenTarget::Vault(path), cx);
                }
            });
        }
    })
    .detach();
}

pub fn open_file_dialog(cx: &mut App) {
    let receiver = cx.prompt_for_paths(PathPromptOptions {
        files: true,
        directories: false,
        multiple: false,
        prompt: Some(SharedString::from("打开 Markdown 文件")),
    });
    cx.spawn(async move |cx| {
        if let Ok(Ok(Some(paths))) = receiver.await {
            cx.update(|cx| {
                for path in paths {
                    open_workspace_window(OpenTarget::SingleFile(path), cx);
                }
            });
        }
    })
    .detach();
}

pub fn open_workspace_window(target: OpenTarget, cx: &mut App) {
    let started = cx.global::<AppState>().started;
    let bounds = Bounds::centered(None, size(px(1200.), px(800.)), cx);
    cx.open_window(
        WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            ..Default::default()
        },
        move |_window, cx| cx.new(|cx| Workspace::new(target, cx)),
    )
    .detach_and_log_err(cx);
    app_state::trace_startup("window_opened", started);
}
