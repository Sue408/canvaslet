//! 控制台后端入口：共享状态、快照发布、窗口生命周期、托盘、暂停与命令。

mod library;
mod logs;
mod resources;
mod snapshot;
mod state;

use std::sync::Arc;
use std::sync::atomic::Ordering;

use tauri::{AppHandle, Emitter, Manager};

use crate::logging;
use crate::runtime::Runtime;

#[allow(unused_imports)]
pub(crate) use snapshot::{ConsoleSnapshot, ImportResult};
#[allow(unused_imports)]
pub(crate) use state::{require_shared, shared};

/// 组合根初始化控制台共享状态（日志种子 / sink / observer / 资源线程）。
pub(crate) fn init(app: AppHandle, rt: Arc<Runtime>) {
    state::init(app, rt);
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
    if let Err(err) = shared.app.emit_to("console", "console:state", &snapshot) {
        logging::error("console", "console.publish_failed")
            .field("reason", err)
            .emit();
    }
}

#[allow(dead_code)]
pub(crate) fn current_snapshot() -> ConsoleSnapshot {
    snapshot::gather(state::require_shared())
}
