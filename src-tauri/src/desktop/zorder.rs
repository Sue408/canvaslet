//! Z 序守护：16ms 从栈底往上扫，发现 Progman 压过画布就把桌面压回栈底。
//!
//! 只依赖注入的窗口列表查询与退出标志，不认识 Runtime / canvas。

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;
use std::time::Duration;

use tauri::Manager;

use crate::logging;
use crate::os::win32::{self, HWND};

/// 「无声」显示一块隐藏中的画布：第一帧就在栈底，全程不动几何。
pub(crate) fn reveal_quietly(window: &tauri::WebviewWindow) {
    let _ = window.show();
    if let Ok(raw) = window.hwnd() {
        win32::place_at_bottom(HWND(raw.0));
    }
}

/// Z 序扫描周期：一帧内把压过画布的桌面压回栈底（Win+D 翻面由画布 owner 归属避免，本守护兜底）。
const ZGUARD_TICK: Duration = Duration::from_millis(16);

/// 启动 zguard worker（线程名 `zguard`，返回句柄由 Runtime 登记回收）。
pub(crate) fn start_zguard_worker(
    app: tauri::AppHandle,
    labels: impl Fn() -> Vec<String> + Send + 'static,
    is_paused: impl Fn() -> bool + Send + 'static,
    shutdown: Arc<AtomicBool>,
) -> std::io::Result<JoinHandle<()>> {
    std::thread::Builder::new()
        .name("zguard".to_string())
        .spawn(move || {
            let mut desktop_pushed = false;
            loop {
                std::thread::sleep(ZGUARD_TICK);
                if shutdown.load(Ordering::Relaxed) {
                    logging::info("desktop.zorder", "zorder.stop").emit();
                    return;
                }
                if is_paused() {
                    continue;
                }
                let labels = labels();
                if labels.is_empty() {
                    continue;
                }
                let mut targets: Vec<HWND> = Vec::new();
                for label in labels {
                    if let Some(window) = app.get_webview_window(&label)
                        && let Ok(raw) = window.hwnd()
                    {
                        targets.push(HWND(raw.0));
                    }
                }
                if targets.is_empty() {
                    continue;
                }
                let Some(progman) = win32::find_window_by_class("Progman") else {
                    continue;
                };
                let mut progman_seen = false;
                let mut covered = false;
                win32::scan_top_level_z_order_from_bottom(|hwnd| {
                    if hwnd == progman {
                        progman_seen = true;
                    } else if targets.contains(&hwnd) {
                        covered = !progman_seen;
                        return false;
                    }
                    true
                });
                if covered {
                    win32::place_at_bottom(progman);
                    if !desktop_pushed {
                        desktop_pushed = true;
                        logging::warn("desktop.zorder", "zorder.push_desktop")
                            .field("count", targets.len())
                            .emit();
                    }
                } else if desktop_pushed {
                    desktop_pushed = false;
                    logging::debug("desktop.zorder", "zorder.desktop_cleared").emit();
                }
            }
        })
}
