//! 系统托盘：图标、菜单、暂停项文案同步与事件分发。

use std::sync::OnceLock;

use tauri::image::Image;
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Wry};

use super::window;
use crate::logging;
use crate::os::theme;
use crate::runtime;

const TRAY_DARK: &[u8] = include_bytes!("../../icons/tray-dark.png");
const TRAY_LIGHT: &[u8] = include_bytes!("../../icons/tray-light.png");

struct TrayState {
    toggle_pause: MenuItem<Wry>,
    zh: bool,
}

static TRAY: OnceLock<TrayState> = OnceLock::new();

fn menu_labels(zh: bool) -> (&'static str, &'static str, &'static str) {
    if zh {
        ("打开控制台", "退出", "Canvaslet")
    } else {
        ("Open Console", "Quit", "Canvaslet")
    }
}

fn pause_label(zh: bool, paused: bool) -> &'static str {
    match (zh, paused) {
        (true, false) => "暂停组件层",
        (true, true) => "恢复组件层",
        (false, false) => "Pause Desktop Layer",
        (false, true) => "Resume Desktop Layer",
    }
}

fn build(app: &AppHandle) -> tauri::Result<()> {
    let zh = theme::ui_language_is_zh();
    let paused = runtime::get().is_some_and(|rt| rt.is_paused());
    let (open_label, quit_label, tooltip) = menu_labels(zh);
    let open_item = MenuItem::with_id(app, "open-console", open_label, true, None::<&str>)?;
    let toggle_item = MenuItem::with_id(
        app,
        "toggle-pause",
        pause_label(zh, paused),
        true,
        None::<&str>,
    )?;
    let quit_item = MenuItem::with_id(app, "quit", quit_label, true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&open_item, &toggle_item, &quit_item])?;
    let icon_bytes = if theme::apps_use_light_theme() {
        TRAY_LIGHT
    } else {
        TRAY_DARK
    };
    let icon = Image::from_bytes(icon_bytes)?;
    TrayIconBuilder::with_id("main")
        .icon(icon)
        .menu(&menu)
        .tooltip(tooltip)
        .show_menu_on_left_click(false)
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                window::open_console(tray.app_handle().clone());
            }
        })
        .on_menu_event(|app, event| match event.id().as_ref() {
            "open-console" => window::open_console(app.clone()),
            "toggle-pause" => {
                let paused = runtime::get().is_some_and(|rt| rt.is_paused());
                if let Err(err) = super::set_paused(!paused) {
                    logging::error("tray", "tray.pause_failed")
                        .field("code", err.code)
                        .field("reason", err.detail.unwrap_or_default())
                        .emit();
                }
            }
            "quit" => window::quit_app(app.clone()),
            _ => {}
        })
        .build(app)?;
    let _ = TRAY.set(TrayState {
        toggle_pause: toggle_item,
        zh,
    });
    Ok(())
}

pub(crate) fn init(app: &AppHandle) {
    if let Err(err) = build(app) {
        logging::error("tray", "tray.init_failed")
            .field("reason", err)
            .emit();
    }
}

/// 控制台或托盘切换暂停后同步菜单文案。
pub(crate) fn sync_pause_label(paused: bool) {
    let Some(state) = TRAY.get() else {
        return;
    };
    if let Err(err) = state.toggle_pause.set_text(pause_label(state.zh, paused)) {
        logging::warn("tray", "tray.pause_label_failed")
            .field("reason", err)
            .emit();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tray_labels_follow_language_and_pause_state() {
        assert_eq!(menu_labels(true).0, "打开控制台");
        assert_eq!(menu_labels(true).1, "退出");
        assert_eq!(menu_labels(false).0, "Open Console");
        assert_eq!(menu_labels(false).1, "Quit");
        assert_eq!(pause_label(true, false), "暂停组件层");
        assert_eq!(pause_label(true, true), "恢复组件层");
        assert_eq!(pause_label(false, false), "Pause Desktop Layer");
        assert_eq!(pause_label(false, true), "Resume Desktop Layer");
    }

    #[test]
    fn tray_icons_are_png_assets() {
        for bytes in [TRAY_DARK, TRAY_LIGHT] {
            assert!(bytes.starts_with(b"\x89PNG\r\n\x1a\n"), "应为 PNG 图标");
        }
    }
}
