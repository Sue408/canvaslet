//! 控制台后端入口：共享状态、快照发布、窗口生命周期、托盘、暂停与命令。

mod autostart;
mod bindings;
pub(crate) mod commands;
mod library;
mod logs;
mod resources;
mod snapshot;
mod state;
mod tray;
mod window;

pub(crate) use window::{is_quitting, open_console, should_auto_open};

use std::sync::Arc;
use std::sync::atomic::Ordering;

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};

use crate::logging;
use crate::runtime::Runtime;

pub(crate) use snapshot::{ConsoleSnapshot, ImportResult};

/// 契约错误 code 表（与前端 contract.ts 的 ERROR_CODES 对齐；前端另有 unknown 兜底）。
pub(crate) const ERROR_CODES: [&str; 14] = [
    "config_invalid",
    "screen_not_found",
    "screen_identity_missing",
    "binding_out_of_range",
    "binding_exists",
    "set_exists",
    "set_not_folder",
    "set_no_entry",
    "set_name_invalid",
    "set_copy_failed",
    "set_delete_failed",
    "config_save_failed",
    "open_failed",
    "autostart_failed",
];

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(crate) struct ConsoleError {
    pub(crate) code: &'static str,
    pub(crate) detail: Option<String>,
}

impl ConsoleError {
    pub(crate) fn new(code: &'static str, detail: Option<String>) -> Self {
        debug_assert!(
            ERROR_CODES.contains(&code),
            "unknown console error code: {code}"
        );
        Self { code, detail }
    }
}

/// 初始化控制台共享状态（日志种子 / sink / observer / 资源线程）。
pub(crate) fn init(app: AppHandle, rt: Arc<Runtime>) {
    state::init(app, rt);
}

pub(crate) fn init_tray(app: &AppHandle) {
    tray::init(app);
}

/// 快照变化：revision 递增；控制台窗口存在时组快照并推送 `console:state`。
pub(crate) fn publish() {
    let Some(shared) = state::shared() else {
        return;
    };
    shared.revision.fetch_add(1, Ordering::SeqCst);
    if shared.app.get_webview_window("console").is_none() {
        return;
    }
    let snapshot = snapshot::gather(shared);
    emit_state(shared, &snapshot);
}

fn emit_state(shared: &state::ConsoleShared, snapshot: &ConsoleSnapshot) {
    if shared.app.get_webview_window("console").is_none() {
        return;
    }
    if let Err(err) = shared.app.emit_to("console", "console:state", snapshot) {
        logging::error("console", "console.publish_failed")
            .field("reason", err)
            .emit();
    }
}

/// 命令路径：revision += 1，组快照、窗口存在时推送，并把同一份快照返回给命令。
pub(crate) fn publish_snapshot() -> ConsoleSnapshot {
    let shared = state::require_shared();
    shared.revision.fetch_add(1, Ordering::SeqCst);
    let snapshot = snapshot::gather(shared);
    emit_state(shared, &snapshot);
    snapshot
}

pub(crate) fn current_snapshot() -> ConsoleSnapshot {
    snapshot::gather(state::require_shared())
}

/// 暂停 / 恢复桌面组件层：隐藏或显示全部画布，停 / 恢复数据推送，快照立刻回推。
pub(crate) fn set_paused(paused: bool) -> Result<ConsoleSnapshot, ConsoleError> {
    let shared = state::require_shared();
    let changed = shared.rt.set_paused(paused);
    if !changed {
        return Ok(current_snapshot());
    }
    if paused {
        logging::info("console", "console.paused").emit();
    } else {
        logging::info("console", "console.resumed").emit();
    }
    tray::sync_pause_label(paused);
    let app = shared.app.clone();
    let labels = shared.rt.canvas.labels();
    let inner = app.clone();
    if let Err(err) = app.run_on_main_thread(move || {
        for label in labels {
            let Some(window) = inner.get_webview_window(&label) else {
                continue;
            };
            let result = if paused { window.hide() } else { window.show() };
            if let Err(err) = result {
                logging::warn(
                    "console",
                    if paused {
                        "console.pause_hide_failed"
                    } else {
                        "console.pause_show_failed"
                    },
                )
                .field("canvas", &label)
                .field("reason", err)
                .emit();
            }
        }
    }) {
        logging::warn("console", "console.pause_schedule_failed")
            .field("reason", err)
            .emit();
    }
    Ok(publish_snapshot())
}
