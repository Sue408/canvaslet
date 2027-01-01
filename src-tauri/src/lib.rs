//! Canvaslet 引擎入口（组合根）：启动引导 + Tauri 装配 + 协议 / 命令注册。

mod asset_server;
mod bridge;
mod canvas;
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
    let bootstrap_dir = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(PathBuf::from))
        .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));
    let local_offset = os::time::local_offset_min();
    logging::init_bootstrap(&logging::bootstrap_log_path(&bootstrap_dir), local_offset);

    let boot = Arc::new(Bootstrap::discover(local_offset));

    let service_root = Arc::new(boot.service_root.clone());
    let built = tauri::Builder::default()
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::Destroyed = event
                && window.label().starts_with("canvas-")
                && let Some(rt) = runtime::get()
            {
                let cleaned = rt.bridge.release(window.label());
                if cleaned > 0 {
                    logging::info("bridge", "topic.release")
                        .field("canvas", window.label())
                        .field("cleaned", cleaned)
                        .emit();
                }
            }
        })
        .register_asynchronous_uri_scheme_protocol(
            asset_server::ASSET_SCHEME,
            move |_ctx, request, responder| {
                asset_server::serve(service_root.clone(), request.uri().clone(), responder);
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
        ])
        .setup(move |app| {
            let rt = Runtime::new(app.handle().clone(), boot.clone());
            runtime::set(rt.clone());
            app.manage(rt.clone());
            desktop::hotplug::init(app.handle().clone(), canvas::reconcile_canvases);

            let zrt = rt.clone();
            match desktop::zorder::start_zguard_worker(
                app.handle().clone(),
                move || zrt.canvas.labels(),
                rt.shutdown_flag(),
            ) {
                Ok(handle) => rt.register_worker(handle),
                Err(err) => {
                    logging::error("desktop.zorder", "zorder.worker_failed")
                        .field("reason", logging::io_error(&err))
                        .emit();
                }
            }
            bridge::start_push_worker(rt.clone());
            canvas::reconcile_canvases(app.handle());
            Ok(())
        })
        .build(tauri::generate_context!());

    match built {
        Ok(app) => app.run(|_handle, event| {
            if let RunEvent::Exit = event {
                runtime::shutdown_and_join();
                logging::info("app", "app.exit")
                    .field("pid", std::process::id())
                    .emit();
            }
        }),
        Err(err) => {
            logging::error("app", "app.start_failed")
                .field("reason", &err)
                .emit();
            panic!("failed to build tauri application: {err}");
        }
    }
}
