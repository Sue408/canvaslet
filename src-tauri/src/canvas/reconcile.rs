//! 画布重排执行器：拓扑 × 绑定 × 现有槽位 → Create / Fit / Relaunch / Destroy。

use tauri::Manager;

use crate::desktop::window::create_canvas_window;
use crate::domain::binding::Entry;
use crate::domain::plan::{CanvasAction, CanvasSlot, entry_key, plan};
use crate::logging;
use crate::os::display::read_topology;
use crate::runtime;

pub(crate) fn reconcile_canvases(app: &tauri::AppHandle) {
    let Some(rt) = runtime::get() else {
        return;
    };
    reconcile_inner(app, &rt);
    rt.notify_state_changed();
}

fn reconcile_inner(app: &tauri::AppHandle, rt: &runtime::Runtime) {
    let boot = rt.boot();
    let monitors = read_topology();
    logging::debug("canvas", "canvas.reconcile")
        .field("monitors", monitors.len())
        .field("bindings", boot.bindings.len())
        .emit();

    if boot.bindings.is_empty() {
        let slots = rt.canvas.snapshot();
        if slots.is_empty() {
            logging::info("canvas", "canvas.idle")
                .field("reason", "no bindings")
                .emit();
            return;
        }
        for slot in slots {
            destroy_canvas(app, rt, &slot.label);
        }
        rt.canvas.bump();
        logging::info("canvas", "canvas.idle")
            .field("reason", "no bindings")
            .emit();
        return;
    }
    let Some(actions) = plan(&monitors, &boot.bindings, &rt.canvas.snapshot()) else {
        logging::warn("canvas", "canvas.no_match")
            .field("monitors", monitors.len())
            .emit();
        return;
    };
    let action_count = actions.len();
    for action in actions {
        match action {
            CanvasAction::Create {
                label,
                binding_idx,
                monitor_name,
                monitor,
                entry,
                raw_target,
                set_display,
            } => {
                let (url, failure) = match &entry {
                    Entry::Ready(url) => (url.clone(), None),
                    Entry::Failed(reason) => (
                        crate::engine_pages::safety_url(reason),
                        Some(reason.clone()),
                    ),
                };
                match create_canvas_window(app, &label, &url, &monitor, boot.click_through) {
                    Ok(()) => {
                        let mut created = logging::info("canvas", "canvas.create")
                            .field("label", &label)
                            .field("monitor", &monitor.name)
                            .field("size", format!("{}x{}", monitor.size.0, monitor.size.1))
                            .field(
                                "pos",
                                format!("{},{}", monitor.position.0, monitor.position.1),
                            )
                            .field("scale", monitor.scale)
                            .field("binding", binding_idx)
                            .field("target", &raw_target)
                            .field("set", &set_display)
                            .field("entry", if failure.is_some() { "failed" } else { "ready" });
                        if let Some(friendly) = &monitor.friendly {
                            created = created.field("friendly", friendly);
                        }
                        created.emit();
                        if let Some(reason) = &failure {
                            logging::error("canvas", "canvas.safety_page")
                                .field("label", &label)
                                .field("reason", reason)
                                .emit();
                        }
                        if rt.is_paused()
                            && let Some(window) = app.get_webview_window(&label)
                            && let Err(err) = window.hide()
                        {
                            logging::warn("canvas", "canvas.hide_failed")
                                .field("label", &label)
                                .field("reason", err)
                                .emit();
                        }
                        rt.canvas.push(CanvasSlot {
                            entry_key: entry_key(&entry),
                            label,
                            binding_idx,
                            monitor_name,
                        });
                    }
                    Err(err) => {
                        logging::error("canvas", "canvas.create_failed")
                            .field("label", &label)
                            .field("monitor", &monitor_name)
                            .field("reason", err)
                            .emit();
                    }
                }
            }
            CanvasAction::Fit { label, monitor } => {
                let Some(window) = app.get_webview_window(&label) else {
                    continue;
                };
                if let Err(err) =
                    window.set_size(tauri::PhysicalSize::new(monitor.size.0, monitor.size.1))
                {
                    logging::error("canvas", "canvas.fit_failed")
                        .field("label", &label)
                        .field("reason", err)
                        .emit();
                    continue;
                }
                if let Err(err) = window.set_position(tauri::PhysicalPosition::new(
                    monitor.position.0,
                    monitor.position.1,
                )) {
                    logging::error("canvas", "canvas.fit_failed")
                        .field("label", &label)
                        .field("reason", err)
                        .emit();
                    continue;
                }
                logging::info("canvas", "canvas.fit")
                    .field("label", &label)
                    .field("monitor", &monitor.name)
                    .field("size", format!("{}x{}", monitor.size.0, monitor.size.1))
                    .field(
                        "pos",
                        format!("{},{}", monitor.position.0, monitor.position.1),
                    )
                    .emit();
            }
            CanvasAction::Relaunch { label, entry } => {
                let (url, failure) = match &entry {
                    Entry::Ready(url) => (url.clone(), None),
                    Entry::Failed(reason) => (
                        crate::engine_pages::safety_url(reason),
                        Some(reason.clone()),
                    ),
                };
                match app.get_webview_window(&label) {
                    Some(window) => match window.navigate(url) {
                        Ok(()) => {
                            rt.canvas.set_entry_key(&label, entry_key(&entry));
                            logging::info("canvas", "canvas.relaunch")
                                .field("label", &label)
                                .field("entry", if failure.is_some() { "failed" } else { "ready" })
                                .emit();
                            if let Some(reason) = &failure {
                                logging::error("canvas", "canvas.safety_page")
                                    .field("label", &label)
                                    .field("reason", reason)
                                    .emit();
                            }
                        }
                        Err(err) => {
                            logging::error("canvas", "canvas.relaunch_failed")
                                .field("label", &label)
                                .field("reason", err)
                                .emit();
                        }
                    },
                    None => {
                        logging::error("canvas", "canvas.relaunch_failed")
                            .field("label", &label)
                            .field("reason", "window not found")
                            .emit();
                    }
                }
            }
            CanvasAction::Destroy { label } => destroy_canvas(app, rt, &label),
        }
    }
    if action_count > 0 {
        rt.canvas.bump();
    }
    logging::debug("canvas", "canvas.reconciled")
        .field("actions", action_count)
        .field("revision", rt.canvas.revision())
        .emit();
}

fn destroy_canvas(app: &tauri::AppHandle, rt: &runtime::Runtime, label: &str) {
    if let Some(window) = app.get_webview_window(label)
        && let Err(err) = window.destroy()
    {
        logging::warn("canvas", "canvas.destroy_failed")
            .field("label", label)
            .field("reason", err)
            .emit();
    }
    rt.canvas.remove(label);
    logging::info("canvas", "canvas.destroy")
        .field("label", label)
        .emit();
}
