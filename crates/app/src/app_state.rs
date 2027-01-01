use std::time::Instant;

use gpui::Global;
use settings::{AppDirs, GlobalSettings};

/// 应用级共享状态：本机配置目录与全局设置。
pub struct AppState {
    pub dirs: AppDirs,
    pub global_settings: GlobalSettings,
    /// 进程启动时间，用于启动阶段计时。
    pub started: Instant,
}

impl Global for AppState {}

/// 设置 `RUST_OBSIDIAN_STARTUP_TRACE` 时把启动阶段耗时输出到标准错误。
pub fn trace_startup(label: &str, started: Instant) {
    if std::env::var_os("RUST_OBSIDIAN_STARTUP_TRACE").is_some() {
        eprintln!("[startup] {label}: {} ms", started.elapsed().as_millis());
    }
}
