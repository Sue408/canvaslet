//! 绑定写回：纯决策（解析 / 对齐 / 编辑）与提交链路（save_atomic → apply_config）。

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, MutexGuard};

use super::ConsoleError;
use super::library::{LibraryItem, scan};
use crate::domain::binding::{Binding, MonitorMeta, claim};
use crate::domain::config;
use crate::domain::config::{
    edit_binding, remove_binding as edit_remove_binding, retarget_binding as edit_retarget_binding,
    upsert_binding,
};
use crate::logging;
use crate::os::display::read_topology;
use crate::runtime::{self, Runtime};

fn lock_updates(rt: &Runtime) -> MutexGuard<'_, ()> {
    rt.boot_update
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn config_path(config_path: &Option<PathBuf>) -> Result<PathBuf, ConsoleError> {
    config_path.clone().ok_or_else(|| {
        ConsoleError::new(
            "config_invalid",
            Some("config path unavailable".to_string()),
        )
    })
}

fn load_text(path: &Path) -> Result<String, ConsoleError> {
    fs::read_to_string(path).map_err(|err| {
        ConsoleError::new(
            "config_invalid",
            Some(format!(
                "failed to read {}: {}",
                path.display(),
                logging::io_error(&err)
            )),
        )
    })
}

fn parse_and_align(text: &str, runtime_bindings: &[Binding]) -> Result<(), ConsoleError> {
    let config =
        config::parse(text).map_err(|reason| ConsoleError::new("config_invalid", Some(reason)))?;
    let screens = config
        .canvas
        .as_ref()
        .map(|canvas| canvas.screens.as_slice())
        .unwrap_or(&[]);
    let aligned = screens.len() == runtime_bindings.len()
        && screens
            .iter()
            .zip(runtime_bindings.iter())
            .all(|(screen, binding)| {
                screen.target.trim() == binding.raw_target
                    && screen.set.trim() == binding.set_display
            });
    if !aligned {
        return Err(ConsoleError::new(
            "binding_out_of_range",
            Some("configuration changed since last apply; retry after reload".to_string()),
        ));
    }
    Ok(())
}

/// 换集决策：纯文本编辑，不落盘不改运行时。
pub(crate) fn plan_screen_set(
    text: &str,
    runtime_bindings: &[Binding],
    monitors: &[MonitorMeta],
    monitor_name: &str,
    set: &str,
    library: &[LibraryItem],
) -> Result<String, ConsoleError> {
    if !library.iter().any(|item| item.entry == set) {
        return Err(ConsoleError::new("set_no_entry", Some(set.to_string())));
    }
    let Some(monitor) = monitors.iter().find(|item| item.name == monitor_name) else {
        return Err(ConsoleError::new(
            "screen_not_found",
            Some(monitor_name.to_string()),
        ));
    };
    parse_and_align(text, runtime_bindings)?;
    let claimed = claim(runtime_bindings, monitor);
    let exclusive = claimed.is_some_and(|index| {
        let target = runtime_bindings[index].raw_target.trim();
        (target == "primary" && monitor.primary)
            || monitor
                .id
                .as_deref()
                .is_some_and(|id| target == format!("id:{id}"))
    });
    if let Some(index) = claimed.filter(|_| exclusive) {
        return edit_binding(text, index, set)
            .map_err(|reason| ConsoleError::new("binding_out_of_range", Some(reason)));
    }
    if monitor.primary {
        return upsert_binding(text, "primary", set)
            .map_err(|reason| ConsoleError::new("config_invalid", Some(reason)));
    }
    let Some(id) = monitor.id.as_deref() else {
        return Err(ConsoleError::new(
            "screen_identity_missing",
            Some(monitor_name.to_string()),
        ));
    };
    upsert_binding(text, &format!("id:{id}"), set)
        .map_err(|reason| ConsoleError::new("config_invalid", Some(reason)))
}

/// 删除绑定决策。
pub(crate) fn plan_remove_binding(
    text: &str,
    runtime_bindings: &[Binding],
    index: i64,
) -> Result<String, ConsoleError> {
    parse_and_align(text, runtime_bindings)?;
    let count = runtime_bindings.len();
    let Ok(index) = usize::try_from(index) else {
        return Err(ConsoleError::new(
            "binding_out_of_range",
            Some(index.to_string()),
        ));
    };
    if index >= count {
        return Err(ConsoleError::new(
            "binding_out_of_range",
            Some(index.to_string()),
        ));
    }
    edit_remove_binding(text, index)
        .map_err(|reason| ConsoleError::new("binding_out_of_range", Some(reason)))
}

/// 改派决策：保持规则位置，只替换 target 为所选屏 `id:<身份>`。
pub(crate) fn plan_retarget_binding(
    text: &str,
    runtime_bindings: &[Binding],
    monitors: &[MonitorMeta],
    index: i64,
    monitor_name: &str,
) -> Result<String, ConsoleError> {
    parse_and_align(text, runtime_bindings)?;
    let count = runtime_bindings.len();
    let Ok(index_usize) = usize::try_from(index) else {
        return Err(ConsoleError::new(
            "binding_out_of_range",
            Some(index.to_string()),
        ));
    };
    if index_usize >= count {
        return Err(ConsoleError::new(
            "binding_out_of_range",
            Some(index.to_string()),
        ));
    }
    let Some(monitor) = monitors.iter().find(|item| item.name == monitor_name) else {
        return Err(ConsoleError::new(
            "screen_not_found",
            Some(monitor_name.to_string()),
        ));
    };
    let Some(id) = monitor.id.as_deref() else {
        return Err(ConsoleError::new(
            "screen_identity_missing",
            Some(monitor_name.to_string()),
        ));
    };
    let target = format!("id:{id}");
    if runtime_bindings
        .iter()
        .enumerate()
        .any(|(position, binding)| position != index_usize && binding.raw_target.trim() == target)
    {
        return Err(ConsoleError::new("binding_exists", Some(target)));
    }
    edit_retarget_binding(text, index_usize, &target)
        .map_err(|reason| ConsoleError::new("binding_out_of_range", Some(reason)))
}

fn save_edited(path: &Path, text: &str) -> Result<(), ConsoleError> {
    config::save_atomic(path, text)
        .map_err(|reason| ConsoleError::new("config_save_failed", Some(reason)))
}

fn commit_edited(rt: &Arc<Runtime>, path: &Path, text: &str) -> Result<(), ConsoleError> {
    save_edited(path, text)?;
    runtime::apply_config_locked(rt, text)
        .map_err(|reason| ConsoleError::new("config_invalid", Some(reason)))
}

pub(crate) fn set_screen_set(
    rt: &Arc<Runtime>,
    monitor: &str,
    set: &str,
) -> Result<(), ConsoleError> {
    let _guard = lock_updates(rt);
    let boot = rt.boot();
    let path = config_path(&boot.config_path)?;
    let text = load_text(&path)?;
    let monitors = read_topology();
    let library = scan(&boot.service_root);
    let edited = plan_screen_set(&text, &boot.bindings, &monitors, monitor, set, &library)?;
    commit_edited(rt, &path, &edited)
}

pub(crate) fn remove_binding(rt: &Arc<Runtime>, index: i64) -> Result<(), ConsoleError> {
    let _guard = lock_updates(rt);
    let boot = rt.boot();
    let path = config_path(&boot.config_path)?;
    let text = load_text(&path)?;
    let edited = plan_remove_binding(&text, &boot.bindings, index)?;
    commit_edited(rt, &path, &edited)
}

pub(crate) fn retarget_binding(
    rt: &Arc<Runtime>,
    index: i64,
    monitor: &str,
) -> Result<(), ConsoleError> {
    let _guard = lock_updates(rt);
    let boot = rt.boot();
    let path = config_path(&boot.config_path)?;
    let text = load_text(&path)?;
    let monitors = read_topology();
    let edited = plan_retarget_binding(&text, &boot.bindings, &monitors, index, monitor)?;
    commit_edited(rt, &path, &edited)
}

#[cfg(test)]
#[path = "bindings_tests.rs"]
mod tests;
