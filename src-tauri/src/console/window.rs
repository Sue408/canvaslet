//! 控制台窗口生命周期：按需创建 / 聚焦 / 关闭日志 / 退出标志。

use std::sync::atomic::{AtomicBool, Ordering};

use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindowBuilder};

use crate::logging;
use crate::runtime::{Bootstrap, BootstrapState};

static QUITTING: AtomicBool = AtomicBool::new(false);

/// 首启（主配置缺失自举）或引导失败时自动打开控制台。
pub(crate) fn should_auto_open(boot: &Bootstrap) -> bool {
    matches!(
        boot.bootstrap_state,
        BootstrapState::Created | BootstrapState::Failed(_)
    )
}

/// 打开 / 聚焦唯一控制台窗口（统一回主线程调度）。
pub(crate) fn open_console(app: AppHandle) {
    let inner = app.clone();
    if let Err(err) = app.run_on_main_thread(move || open_console_main(&inner)) {
        logging::error("console", "console.open_failed")
            .field("reason", err)
            .emit();
    }
}

fn open_console_main(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("console") {
        if let Err(err) = window.unminimize() {
            logging::warn("console", "console.focus_failed")
                .field("reason", err)
                .emit();
        }
        if let Err(err) = window.show() {
            logging::warn("console", "console.focus_failed")
                .field("reason", err)
                .emit();
        }
        if let Err(err) = window.set_focus() {
            logging::warn("console", "console.focus_failed")
                .field("reason", err)
                .emit();
        }
        return;
    }
    let built = WebviewWindowBuilder::new(app, "console", WebviewUrl::App("index.html".into()))
        .title("Canvaslet")
        .inner_size(1180.0, 760.0)
        .min_inner_size(680.0, 520.0)
        .decorations(false)
        .resizable(true)
        .center()
        .build();
    match built {
        Ok(_) => logging::info("console", "console.open").emit(),
        Err(err) => logging::error("console", "console.open_failed")
            .field("reason", err)
            .emit(),
    }
}

/// 托盘「退出」：置退出标志后请求进程退出（绕过常驻拦截）。
pub(crate) fn quit_app(app: AppHandle) {
    QUITTING.store(true, Ordering::SeqCst);
    app.exit(0);
}

pub(crate) fn is_quitting() -> bool {
    QUITTING.load(Ordering::SeqCst)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    fn boot(state: BootstrapState) -> Bootstrap {
        Bootstrap {
            config_path: None,
            service_root: std::path::PathBuf::from("."),
            bootstrap_state: state,
            click_through: true,
            bindings: Vec::new(),
            launcher: BTreeMap::new(),
        }
    }

    #[test]
    fn auto_open_only_on_created_or_failed_bootstrap() {
        assert!(should_auto_open(&boot(BootstrapState::Created)));
        assert!(should_auto_open(&boot(BootstrapState::Failed(
            "bad".to_string()
        ))));
        assert!(!should_auto_open(&boot(BootstrapState::Found)));
    }
}
