//! 12 条控制台命令薄壳：参数校验 → 业务 → 快照 / 事件。

use std::fs;

use super::logs::LogEntry;
use super::state::require_shared;
use super::{ConsoleError, ConsoleSnapshot, ImportResult, autostart, bindings, library, snapshot};
use crate::logging;
use crate::os::shell;

fn snapshot_result() -> ConsoleSnapshot {
    snapshot::gather(require_shared())
}

#[tauri::command(async)]
pub(crate) fn console_snapshot() -> Result<ConsoleSnapshot, ConsoleError> {
    Ok(snapshot_result())
}

#[tauri::command(async)]
pub(crate) fn console_logs_tail(limit: u32) -> Result<Vec<LogEntry>, ConsoleError> {
    Ok(require_shared().logs.tail(limit as usize))
}

#[tauri::command(async)]
pub(crate) fn console_set_paused(paused: bool) -> Result<ConsoleSnapshot, ConsoleError> {
    super::set_paused(paused)
}

#[tauri::command(async)]
pub(crate) fn console_set_screen_set(
    monitor: String,
    set: String,
) -> Result<ConsoleSnapshot, ConsoleError> {
    let shared = require_shared();
    bindings::set_screen_set(&shared.rt, &monitor, &set)?;
    Ok(snapshot_result())
}

#[tauri::command(async)]
pub(crate) fn console_remove_binding(index: i64) -> Result<ConsoleSnapshot, ConsoleError> {
    let shared = require_shared();
    bindings::remove_binding(&shared.rt, index)?;
    Ok(snapshot_result())
}

#[tauri::command(async)]
pub(crate) fn console_retarget_binding(
    index: i64,
    monitor: String,
) -> Result<ConsoleSnapshot, ConsoleError> {
    let shared = require_shared();
    bindings::retarget_binding(&shared.rt, index, &monitor)?;
    Ok(snapshot_result())
}

#[tauri::command(async)]
pub(crate) fn console_rescan_sets() -> Result<ConsoleSnapshot, ConsoleError> {
    Ok(super::publish_snapshot())
}

#[tauri::command(async)]
pub(crate) fn console_import_set(paths: Vec<String>) -> Result<ImportResult, ConsoleError> {
    let shared = require_shared();
    let service_root = shared.rt.boot().service_root.clone();
    let (imported, failed) = library::import_sets(&service_root, &paths);
    let snapshot = if imported.is_empty() {
        snapshot_result()
    } else {
        super::publish_snapshot()
    };
    Ok(ImportResult {
        imported,
        failed,
        snapshot,
    })
}

#[tauri::command(async)]
pub(crate) fn console_delete_set(name: String) -> Result<ConsoleSnapshot, ConsoleError> {
    let shared = require_shared();
    let service_root = shared.rt.boot().service_root.clone();
    library::delete_set(&service_root, &name)?;
    crate::runtime::recheck_entries(&shared.rt);
    Ok(super::publish_snapshot())
}

#[tauri::command(async)]
pub(crate) fn console_open_folder(
    target: String,
    name: Option<String>,
) -> Result<(), ConsoleError> {
    let shared = require_shared();
    let boot = shared.rt.boot();
    let dir = match target.as_str() {
        "config" => boot
            .config_path
            .as_deref()
            .and_then(std::path::Path::parent)
            .map(std::path::Path::to_path_buf)
            .ok_or_else(|| {
                ConsoleError::new("open_failed", Some("config path unavailable".to_string()))
            })?,
        "log" => {
            let (log_path, _) = logging::current_target();
            let Some(parent) = log_path.parent() else {
                return Err(ConsoleError::new(
                    "open_failed",
                    Some("log path unavailable".to_string()),
                ));
            };
            fs::create_dir_all(parent)
                .map_err(|err| ConsoleError::new("open_failed", Some(logging::io_error(&err))))?;
            parent.to_path_buf()
        }
        "set" => {
            let Some(name) = name.as_deref() else {
                return Err(ConsoleError::new(
                    "open_failed",
                    Some("set name is required".to_string()),
                ));
            };
            let exists = library::scan(&boot.service_root)
                .iter()
                .any(|item| item.name == name);
            if !exists {
                return Err(ConsoleError::new(
                    "open_failed",
                    Some(format!("set not found: {name}")),
                ));
            }
            boot.service_root.join("sets").join(name)
        }
        other => {
            return Err(ConsoleError::new(
                "open_failed",
                Some(format!("unknown folder target: {other}")),
            ));
        }
    };
    shell::launch(&dir.to_string_lossy())
        .map_err(|reason| ConsoleError::new("open_failed", Some(reason)))
}

#[tauri::command(async)]
pub(crate) fn console_clear_logs() -> Result<(), ConsoleError> {
    require_shared().logs.clear();
    logging::clear();
    Ok(())
}

#[tauri::command(async)]
pub(crate) fn console_set_autostart(enabled: bool) -> Result<ConsoleSnapshot, ConsoleError> {
    autostart::set_enabled(enabled)?;
    Ok(super::publish_snapshot())
}
