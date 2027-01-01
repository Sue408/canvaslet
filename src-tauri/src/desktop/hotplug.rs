//! 热插拔与重排触发：WM_DISPLAYCHANGE 去抖后回主线程执行注入的 reconcile。

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use tauri::AppHandle;

use crate::logging;

struct Wiring {
    app: AppHandle,
    reconcile: fn(&AppHandle),
}

static WIRING: OnceLock<Wiring> = OnceLock::new();
static RECONCILE_PENDING: AtomicBool = AtomicBool::new(false);

/// 组合根注入 AppHandle 与重排执行器。
pub(crate) fn init(app: AppHandle, reconcile: fn(&AppHandle)) {
    let _ = WIRING.set(Wiring { app, reconcile });
}

/// 屏幕拓扑变化后去抖（900ms），回主线程调用 reconcile。
pub(crate) fn trigger_reconcile() {
    if RECONCILE_PENDING.swap(true, Ordering::SeqCst) {
        return;
    }
    let Some(wiring) = WIRING.get() else {
        logging::error("desktop.hotplug", "hotplug.not_initialized").emit();
        RECONCILE_PENDING.store(false, Ordering::SeqCst);
        return;
    };
    logging::info("desktop.hotplug", "hotplug.trigger").emit();
    let app = wiring.app.clone();
    let spawned = std::thread::Builder::new()
        .name("hotplug.debounce".to_string())
        .spawn(move || {
            std::thread::sleep(Duration::from_millis(900));
            let inner = app.clone();
            let scheduled = app.run_on_main_thread(move || {
                if let Some(wiring) = WIRING.get() {
                    (wiring.reconcile)(&inner);
                }
                RECONCILE_PENDING.store(false, Ordering::SeqCst);
            });
            if let Err(err) = scheduled {
                logging::error("desktop.hotplug", "hotplug.schedule_failed")
                    .field("reason", err)
                    .emit();
                RECONCILE_PENDING.store(false, Ordering::SeqCst);
            }
        });
    if let Err(err) = spawned {
        logging::error("desktop.hotplug", "hotplug.thread_failed")
            .field("reason", logging::io_error(&err))
            .emit();
        RECONCILE_PENDING.store(false, Ordering::SeqCst);
    }
}
