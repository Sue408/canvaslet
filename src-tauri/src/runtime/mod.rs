//! 运行时核心：配置快照 / 画布注册表 / 契约总线 / worker 生命周期。

mod boot;
mod bus;
mod registry;
mod reload;
mod watch;

pub(crate) use boot::Bootstrap;
pub(crate) use bus::Bus;
pub(crate) use registry::CanvasRegistry;
pub(crate) use reload::{apply_config, reject_unreadable};
pub(crate) use watch::{start_config_watch, start_entry_watch};

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock, RwLock};
use std::thread::JoinHandle;

use tauri::AppHandle;

use crate::desktop::hit::HitState;
use crate::logging;

pub(crate) struct Runtime {
    pub(crate) app: AppHandle,
    /// 当前配置快照：热重载整体替换。
    boot: RwLock<Arc<Bootstrap>>,
    /// 配置 / 入口更新的串行锁（防止两个 watcher 互相覆盖对方写回的快照）。
    pub(crate) boot_update: Mutex<()>,
    pub(crate) canvas: CanvasRegistry,
    pub(crate) bridge: Bus,
    pub(crate) hit: HitState,
    shutdown: Arc<AtomicBool>,
    workers: Mutex<Vec<JoinHandle<()>>>,
}

impl Runtime {
    pub(crate) fn new(app: AppHandle, boot: Arc<Bootstrap>) -> Arc<Self> {
        Arc::new(Self {
            app,
            boot: RwLock::new(boot),
            boot_update: Mutex::new(()),
            canvas: CanvasRegistry::new(),
            bridge: Bus::new(),
            hit: HitState::new(),
            shutdown: Arc::new(AtomicBool::new(false)),
            workers: Mutex::new(Vec::new()),
        })
    }

    pub(crate) fn boot(&self) -> Arc<Bootstrap> {
        match self.boot.read() {
            Ok(guard) => Arc::clone(&guard),
            Err(poisoned) => Arc::clone(&poisoned.into_inner()),
        }
    }

    pub(crate) fn swap_boot(&self, new_boot: Arc<Bootstrap>) {
        match self.boot.write() {
            Ok(mut guard) => *guard = new_boot,
            Err(poisoned) => *poisoned.into_inner() = new_boot,
        }
    }

    pub(crate) fn is_shutting_down(&self) -> bool {
        self.shutdown.load(Ordering::Relaxed)
    }

    pub(crate) fn shutdown_flag(&self) -> Arc<AtomicBool> {
        Arc::clone(&self.shutdown)
    }

    pub(crate) fn register_worker(&self, handle: JoinHandle<()>) {
        self.workers
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .push(handle);
    }

    fn shutdown_and_join(&self) {
        self.shutdown.store(true, Ordering::SeqCst);
        let handles = self
            .workers
            .lock()
            .map(|mut workers| std::mem::take(&mut *workers))
            .unwrap_or_default();
        if !handles.is_empty() {
            logging::info("runtime", "runtime.shutdown")
                .field("workers", handles.len())
                .emit();
        }
        for handle in handles {
            let _ = handle.join();
        }
    }
}

static RUNTIME: OnceLock<Arc<Runtime>> = OnceLock::new();

/// 组合根登记（setup 时调用一次）。
pub(crate) fn set(rt: Arc<Runtime>) {
    let _ = RUNTIME.set(rt);
}

/// 全局访问点：只给无法捕获环境的回调（窗口过程 / 窗口事件）使用。
pub(crate) fn get() -> Option<Arc<Runtime>> {
    RUNTIME.get().cloned()
}

pub(crate) fn shutdown_and_join() {
    if let Some(rt) = RUNTIME.get() {
        rt.shutdown_and_join();
    }
}
