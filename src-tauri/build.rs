// 构建脚本：Tauri 上下文 + 应用命令的 ACL 清单（默认拒绝，fail-closed）。
// 新增应用命令时必须两处同步：这里 + lib.rs 的 generate_handler!。
fn main() {
    let app_manifest = tauri_build::AppManifest::new().commands(&[
        "canvaslet_handshake",
        "canvaslet_subscribe",
        "canvaslet_unsubscribe",
        "canvaslet_get",
        "canvaslet_regions",
        "canvaslet_action",
        "canvaslet_actions",
        "console_snapshot",
        "console_logs_tail",
        "console_set_paused",
        "console_set_screen_set",
        "console_remove_binding",
        "console_retarget_binding",
        "console_rescan_sets",
        "console_import_set",
        "console_delete_set",
        "console_open_folder",
        "console_clear_logs",
        "console_set_autostart",
    ]);
    tauri_build::try_build(tauri_build::Attributes::new().app_manifest(app_manifest))
        .expect("tauri-build 失败");
}
