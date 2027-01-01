//! 控制台共享状态：revision、日志缓存、资源环与全局访问点。

use std::sync::atomic::AtomicU64;
use std::sync::{Arc, OnceLock};

use tauri::{AppHandle, Emitter, Manager};

use super::logs::LogStore;
use super::resources::{ResourceStore, start_resource_worker};
use crate::logging;
use crate::runtime::Runtime;

pub(crate) struct ConsoleShared {
    pub(crate) app: AppHandle,
    pub(crate) rt: Arc<Runtime>,
    pub(crate) revision: AtomicU64,
    pub(crate) logs: LogStore,
    pub(crate) resources: Arc<ResourceStore>,
}

static SHARED: OnceLock<Arc<ConsoleShared>> = OnceLock::new();

pub(crate) fn shared() -> Option<&'static Arc<ConsoleShared>> {
    SHARED.get()
}

pub(crate) fn require_shared() -> &'static Arc<ConsoleShared> {
    shared().expect("console state not initialized")
}

/// 初始化控制台共享状态：日志种子 + 日志 sink + 状态 observer + 资源采样线程。
pub(crate) fn init(app: AppHandle, rt: Arc<Runtime>) {
    let logs = LogStore::new();
    for line in logging::snapshot() {
        logs.push_line(&line);
    }
    let store = Arc::new(ConsoleShared {
        app: app.clone(),
        rt: Arc::clone(&rt),
        revision: AtomicU64::new(0),
        logs,
        resources: Arc::new(ResourceStore::new()),
    });
    let _ = SHARED.set(store);

    logging::attach_sink(Box::new(|line| {
        let Some(shared) = shared() else {
            return;
        };
        let Some(entry) = shared.logs.push_line(line) else {
            return;
        };
        if shared.app.get_webview_window("console").is_some() {
            let _ = shared.app.emit_to("console", "console:log", &entry);
        }
    }));
    rt.set_state_observer(Box::new(super::publish));
    let store = require_shared();
    start_resource_worker(Arc::clone(&rt), Arc::clone(&store.resources), app);
}
