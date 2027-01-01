//! Canvaslet 引擎入口（组合根）：启动引导 + Tauri 装配 + 协议 / 命令注册。

mod actions;
mod asset_server;
mod bridge;
mod canvas;
mod console;
mod data;
mod desktop;
mod domain;
mod engine_pages;
mod logging;
mod os;
mod runtime;

#[cfg(test)]
mod layering_checks;

use std::path::PathBuf;
use std::sync::Arc;

use tauri::{Manager, RunEvent};

use crate::runtime::{Bootstrap, Runtime};

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let primary = match os::single_instance::acquire() {
        os::single_instance::Role::Primary(primary) => primary,
        os::single_instance::Role::Secondary => std::process::exit(0),
    };
    let bootstrap_dir = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(PathBuf::from))
        .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));
    let local_offset = os::time::local_offset_min();
    logging::init_bootstrap(&logging::bootstrap_log_path(&bootstrap_dir), local_offset);

    let boot = Arc::new(Bootstrap::discover(local_offset));

    let fallback_root = boot.service_root.clone();
    let built = tauri::Builder::default()
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::Destroyed = event {
                if window.label() == "console" {
                    logging::info("console", "console.close").emit();
                    return;
                }
                if window.label().starts_with("canvas-")
                    && let Some(rt) = runtime::get()
                {
                    let label = window.label();
                    let cleaned = rt.bridge.release(label);
                    if cleaned > 0 {
                        logging::info("bridge", "topic.release")
                            .field("canvas", label)
                            .field("cleaned", cleaned)
                            .emit();
                    }
                    if rt.hit.clear(label) {
                        logging::info("desktop.hit", "hit.release")
                            .field("canvas", label)
                            .emit();
                    }
                    rt.notify_state_changed();
                }
            }
        })
        .register_asynchronous_uri_scheme_protocol(
            asset_server::ASSET_SCHEME,
            move |_ctx, request, responder| {
                let root = runtime::get()
                    .map(|rt| rt.boot().service_root.clone())
                    .unwrap_or_else(|| fallback_root.clone());
                asset_server::serve(Arc::new(root), request.uri().clone(), responder);
            },
        )
        .register_uri_scheme_protocol(engine_pages::SCHEME, |_ctx, request| {
            engine_pages::serve(request.uri())
        })
        .invoke_handler(tauri::generate_handler![
            bridge::canvaslet_handshake,
            bridge::canvaslet_subscribe,
            bridge::canvaslet_unsubscribe,
            bridge::canvaslet_get,
            bridge::canvaslet_regions,
            bridge::canvaslet_action,
            bridge::canvaslet_actions,
            console::commands::console_snapshot,
            console::commands::console_logs_tail,
            console::commands::console_set_paused,
            console::commands::console_set_screen_set,
            console::commands::console_remove_binding,
            console::commands::console_retarget_binding,
            console::commands::console_rescan_sets,
            console::commands::console_import_set,
            console::commands::console_delete_set,
            console::commands::console_open_folder,
            console::commands::console_clear_logs,
            console::commands::console_set_autostart,
        ])
        .setup(move |app| {
            let rt = Runtime::new(app.handle().clone(), boot.clone());
            runtime::set(rt.clone());
            app.manage(rt.clone());
            console::init(app.handle().clone(), rt.clone());
            console::init_tray(app.handle());
            desktop::hotplug::init(app.handle().clone(), canvas::reconcile_canvases);

            let zrt = rt.clone();
            let zpause_rt = rt.clone();
            match desktop::zorder::start_zguard_worker(
                app.handle().clone(),
                move || zrt.canvas.labels(),
                move || zpause_rt.is_paused(),
                rt.shutdown_flag(),
            ) {
                Ok(handle) => rt.register_worker(handle),
                Err(err) => {
                    logging::error("desktop.zorder", "zorder.worker_failed")
                        .field("reason", logging::io_error(&err))
                        .emit();
                }
            }
            let hit_labels_rt = rt.clone();
            let hit_regions_rt = rt.clone();
            let hit_mode_rt = rt.clone();
            let hit_pause_rt = rt.clone();
            match desktop::hit::start_hit_arbiter_worker(
                app.handle().clone(),
                move || hit_labels_rt.canvas.labels(),
                move |label| hit_regions_rt.hit.regions_of(label),
                move || hit_mode_rt.boot().click_through,
                move || hit_pause_rt.is_paused(),
                rt.shutdown_flag(),
            ) {
                Ok(handle) => rt.register_worker(handle),
                Err(err) => {
                    logging::error("desktop.hit", "hit.worker_failed")
                        .field("reason", logging::io_error(&err))
                        .emit();
                }
            }
            bridge::start_push_worker(rt.clone());
            bridge::start_stream_workers(rt.clone());
            canvas::reconcile_canvases(app.handle());
            runtime::start_config_watch(rt.clone());
            runtime::start_entry_watch(rt.clone());
            if console::should_auto_open(&boot) {
                console::open_console(app.handle().clone());
            }
            let listener_app = app.handle().clone();
            match primary.start_listener(rt.shutdown_flag(), move || {
                console::open_console(listener_app.clone());
            }) {
                Ok(handle) => rt.register_worker(handle),
                Err(err) => {
                    logging::error("app", "single_instance_failed")
                        .field("reason", logging::io_error(&err))
                        .emit();
                }
            }
            Ok(())
        })
        .build(tauri::generate_context!());

    match built {
        Ok(app) => app.run(|_handle, event| match event {
            RunEvent::ExitRequested { api, code, .. } => {
                if code.is_none() && !console::is_quitting() {
                    api.prevent_exit();
                }
            }
            RunEvent::Exit => {
                runtime::shutdown_and_join();
                logging::info("app", "app.exit")
                    .field("pid", std::process::id())
                    .emit();
            }
            _ => {}
        }),
        Err(err) => {
            logging::error("app", "app.start_failed")
                .field("reason", &err)
                .emit();
            panic!("failed to build tauri application: {err}");
        }
    }
}
