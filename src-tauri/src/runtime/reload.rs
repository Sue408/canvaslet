//! 配置统一 apply：校验 → 替换快照 → 回主线程更新穿透并重排画布。

use std::sync::Arc;

use crate::canvas;
use crate::desktop::hit;
use crate::logging;
use crate::runtime::Runtime;

/// 应用一段新的配置文件文本。失败保留当前快照并记 `config.reload_rejected`。
pub(crate) fn apply_config(rt: &Arc<Runtime>, text: &str) -> Result<(), String> {
    let _update = rt
        .boot_update
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    apply_config_locked(rt, text)
}

/// 调用方已持有 `boot_update` 时的应用路径（控制台写回命令在提交链路里直接调用）。
pub(crate) fn apply_config_locked(rt: &Arc<Runtime>, text: &str) -> Result<(), String> {
    let old = rt.boot();
    let new = match old.reload_from(text) {
        Ok(new) => new,
        Err(reason) => {
            let path = old
                .config_path
                .as_deref()
                .map(|path| path.display().to_string())
                .unwrap_or_default();
            logging::error("config", "config.reload_rejected")
                .field("path", path)
                .field("reason", &reason)
                .emit();
            rt.set_config_error(Some(reason.clone()));
            rt.notify_state_changed();
            return Err(reason);
        }
    };
    let click_through_changed = old.click_through != new.click_through;
    let bindings = new.bindings.len();
    let launcher = new.launcher.len();
    let service_root = new.service_root.display().to_string();
    let click_through = new.click_through;
    rt.set_config_error(None);
    rt.swap_boot(Arc::new(new));
    logging::info("config", "config.reloaded")
        .field("bindings", bindings)
        .field("launcher", launcher)
        .field("service_root", service_root)
        .field("click_through", click_through)
        .emit();

    let app = rt.app.clone();
    let main_rt = Arc::clone(rt);
    let inner_app = app.clone();
    let scheduled = app.run_on_main_thread(move || {
        if click_through_changed {
            let labels = main_rt.canvas.labels();
            let current = main_rt.boot().click_through;
            hit::apply_click_through(&inner_app, &labels, current);
        }
        canvas::reconcile_canvases(&inner_app);
    });
    if let Err(err) = scheduled {
        let reason = format!("failed to schedule reconcile: {err}");
        logging::error("config", "config.reconcile_failed")
            .field("reason", &reason)
            .emit();
        rt.set_config_error(Some(reason.clone()));
        rt.notify_state_changed();
        return Err(reason);
    }
    Ok(())
}

/// 配置读取失败（例如运行中被删除）的拒绝日志；保留当前快照。
pub(crate) fn reject_unreadable(rt: &Runtime, reason: &str) {
    let path = rt
        .boot()
        .config_path
        .as_deref()
        .map(|path| path.display().to_string())
        .unwrap_or_default();
    logging::error("config", "config.reload_rejected")
        .field("path", path)
        .field("reason", reason)
        .emit();
    rt.set_config_error(Some(reason.to_string()));
    rt.notify_state_changed();
}
