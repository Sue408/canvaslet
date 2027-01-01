//! 画布窗口人格：透明 / 无边框 / 置底 / 不进任务栏 / 不抢焦点 / 整窗穿透。

use tauri::webview::PageLoadEvent;

use crate::desktop::{hardening, zorder};
use crate::domain::binding::MonitorMeta;
use crate::logging;
use crate::os::win32;
use crate::runtime;

/// 契约 SDK：注入在每个画布页面脚本之前（sdk/canvaslet-sdk.js 单一真源，编译期内嵌）。
const SDK_JS: &str = include_str!("../../../sdk/canvaslet-sdk.js");

/// 建一块画布窗：几何按目标屏物理像素，初始态整窗穿透由 `click_through` 决定。
pub(crate) fn create_canvas_window(
    app: &tauri::AppHandle,
    label: &str,
    url: &url::Url,
    meta: &MonitorMeta,
    click_through: bool,
) -> tauri::Result<()> {
    let mut builder =
        tauri::WebviewWindowBuilder::new(app, label, tauri::WebviewUrl::External(url.clone()))
            .title("canvaslet")
            .inner_size(960.0, 640.0)
            .decorations(false)
            .transparent(true)
            .shadow(false)
            .skip_taskbar(true)
            .focusable(false)
            .always_on_bottom(true)
            .resizable(false)
            .disable_drag_drop_handler()
            .visible(false);
    builder = builder
        .initialization_script(SDK_JS)
        .on_page_load(move |window, payload| {
            let loaded = match payload.event() {
                PageLoadEvent::Started => false,
                PageLoadEvent::Finished => true,
            };
            if let Some(rt) = runtime::get() {
                rt.canvas.set_loaded(window.label(), loaded);
                rt.notify_state_changed();
            }
        });
    let window = builder.build()?;

    if let Err(err) = window.set_size(tauri::PhysicalSize::new(meta.size.0, meta.size.1)) {
        let _ = window.destroy();
        return Err(err);
    }
    if let Err(err) = window.set_position(tauri::PhysicalPosition::new(
        meta.position.0,
        meta.position.1,
    )) {
        let _ = window.destroy();
        return Err(err);
    }

    if let Err(err) = window.set_ignore_cursor_events(click_through) {
        logging::error("desktop.window", "window.click_through_failed")
            .field("label", label)
            .field("reason", err)
            .emit();
    }

    if let Ok(raw) = window.hwnd() {
        if !hardening::attach(&raw) {
            logging::error("desktop.window", "window.subclass_failed")
                .field("label", label)
                .emit();
        }
        win32::set_desktop_owner(win32::HWND(raw.0));
    } else {
        logging::error("desktop.window", "window.hwnd_unavailable")
            .field("label", label)
            .emit();
    }

    hardening::arm_strict();
    if let Err(err) = window.set_always_on_bottom(false) {
        logging::warn("desktop.window", "window.release_bottom_failed")
            .field("label", label)
            .field("reason", err)
            .emit();
    }
    zorder::reveal_quietly(&window);
    hardening::apply_canvas_hardening(&window);
    Ok(())
}
