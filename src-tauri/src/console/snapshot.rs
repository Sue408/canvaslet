//! 控制台快照：纯组装 assemble(inputs) + 运行时 gather(shared) + 事件推送。

use std::collections::{HashMap, HashSet};

use serde::Serialize;

use super::library::{LibraryItem, scan, set_matches_entry};
use super::resources::ResourceSample;
use super::state::ConsoleShared;
use crate::domain::binding::{Binding, Entry, MonitorMeta, claim};
use crate::domain::plan::CanvasSlot;
use crate::logging;
use crate::os::autostart;
use crate::os::display::read_topology;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum ConfigStatus {
    Ok,
    Invalid,
    Unavailable,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ConfigState {
    pub(crate) path: String,
    pub(crate) state: ConfigStatus,
    pub(crate) error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub(crate) struct LogTarget {
    pub(crate) path: String,
    pub(crate) level: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Pin {
    Primary,
    Device,
    Shared,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum CanvasStatus {
    Starting,
    Running,
    EntryFailed,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CanvasState {
    pub(crate) label: String,
    pub(crate) state: CanvasStatus,
    pub(crate) error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct MonitorState {
    pub(crate) name: String,
    pub(crate) id: Option<String>,
    pub(crate) number: u32,
    pub(crate) primary: bool,
    pub(crate) friendly: String,
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) scale: f64,
    pub(crate) binding_index: Option<usize>,
    pub(crate) target: Option<String>,
    pub(crate) pin: Option<Pin>,
    pub(crate) set: Option<String>,
    pub(crate) affected_screens: usize,
    pub(crate) canvas: Option<CanvasState>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum EntryStatus {
    Ready,
    Failed,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct BindingState {
    pub(crate) index: usize,
    pub(crate) target: String,
    pub(crate) set: String,
    pub(crate) entry: EntryStatus,
    pub(crate) reason: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum LibraryStatus {
    InUse,
    Pending,
    Unused,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct LibrarySet {
    pub(crate) name: String,
    pub(crate) entry: String,
    pub(crate) updated_at: u64,
    pub(crate) state: LibraryStatus,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ConsoleSnapshot {
    pub(crate) revision: u64,
    pub(crate) version: String,
    pub(crate) paused: bool,
    pub(crate) autostart: bool,
    pub(crate) config: ConfigState,
    pub(crate) service_root: String,
    pub(crate) log: LogTarget,
    pub(crate) monitors: Vec<MonitorState>,
    pub(crate) offline: Vec<BindingState>,
    pub(crate) library: Vec<LibrarySet>,
    pub(crate) resources: Vec<ResourceSample>,
}

#[allow(dead_code)]
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ImportFailure {
    pub(crate) path: String,
    pub(crate) code: &'static str,
    pub(crate) detail: Option<String>,
}

#[allow(dead_code)]
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ImportResult {
    pub(crate) imported: Vec<String>,
    pub(crate) failed: Vec<ImportFailure>,
    pub(crate) snapshot: ConsoleSnapshot,
}

pub(crate) struct SnapshotInputs {
    pub(crate) revision: u64,
    pub(crate) paused: bool,
    pub(crate) autostart: bool,
    pub(crate) config_path: String,
    pub(crate) config_unavailable: bool,
    pub(crate) config_error: Option<String>,
    pub(crate) service_root: String,
    pub(crate) log_path: String,
    pub(crate) log_level: String,
    pub(crate) monitors: Vec<MonitorMeta>,
    pub(crate) bindings: Vec<Binding>,
    pub(crate) slots: Vec<CanvasSlot>,
    pub(crate) sessions: HashSet<String>,
    pub(crate) library: Vec<LibraryItem>,
    pub(crate) resources: Vec<ResourceSample>,
}

pub(crate) fn pin_for(raw_target: &str) -> Pin {
    if raw_target == "primary" {
        Pin::Primary
    } else if raw_target.starts_with("id:") {
        Pin::Device
    } else {
        Pin::Shared
    }
}

pub(crate) fn assemble(inputs: SnapshotInputs) -> ConsoleSnapshot {
    let SnapshotInputs {
        revision,
        paused,
        autostart,
        config_path,
        config_unavailable,
        config_error,
        service_root,
        log_path,
        log_level,
        monitors: meta_list,
        bindings,
        slots,
        sessions,
        library: library_items,
        resources,
    } = inputs;

    let config_state = if config_unavailable {
        ConfigStatus::Unavailable
    } else if config_error.is_some() {
        ConfigStatus::Invalid
    } else {
        ConfigStatus::Ok
    };

    let claims: Vec<Option<usize>> = meta_list
        .iter()
        .map(|meta| claim(&bindings, meta))
        .collect();
    let mut counts: HashMap<usize, usize> = HashMap::new();
    for index in claims.iter().flatten() {
        *counts.entry(*index).or_default() += 1;
    }
    let monitors: Vec<MonitorState> = meta_list
        .iter()
        .zip(claims.iter())
        .map(|(meta, claimed)| monitor_state(meta, *claimed, &bindings, &counts, &slots, &sessions))
        .collect();

    let claimed_indexes: HashSet<usize> = claims.iter().flatten().copied().collect();
    let mut online_sets: Vec<&str> = Vec::new();
    let mut offline_sets: Vec<&str> = Vec::new();
    let mut offline: Vec<BindingState> = Vec::new();
    for (index, binding) in bindings.iter().enumerate() {
        if claimed_indexes.contains(&index) {
            online_sets.push(binding.set_display.as_str());
            continue;
        }
        let (entry, reason) = match &binding.entry {
            Entry::Ready(_) => (EntryStatus::Ready, None),
            Entry::Failed(reason) => (EntryStatus::Failed, Some(reason.clone())),
        };
        offline_sets.push(binding.set_display.as_str());
        offline.push(BindingState {
            index,
            target: binding.raw_target.clone(),
            set: binding.set_display.clone(),
            entry,
            reason,
        });
    }

    let mut library: Vec<LibrarySet> = library_items
        .into_iter()
        .map(|item| {
            let in_use = online_sets
                .iter()
                .any(|set| set_matches_entry(set, &item.entry));
            let pending = offline_sets
                .iter()
                .any(|set| set_matches_entry(set, &item.entry));
            let state = if in_use {
                LibraryStatus::InUse
            } else if pending {
                LibraryStatus::Pending
            } else {
                LibraryStatus::Unused
            };
            LibrarySet {
                name: item.name,
                entry: item.entry,
                updated_at: item.updated_at,
                state,
            }
        })
        .collect();
    library.sort_by(|a, b| a.name.cmp(&b.name));

    ConsoleSnapshot {
        revision,
        version: env!("CARGO_PKG_VERSION").to_string(),
        paused,
        autostart,
        config: ConfigState {
            path: config_path,
            state: config_state,
            error: config_error,
        },
        service_root,
        log: LogTarget {
            path: log_path,
            level: log_level,
        },
        monitors,
        offline,
        library,
        resources,
    }
}

fn monitor_state(
    meta: &MonitorMeta,
    claimed: Option<usize>,
    bindings: &[Binding],
    counts: &HashMap<usize, usize>,
    slots: &[CanvasSlot],
    sessions: &HashSet<String>,
) -> MonitorState {
    let base = MonitorState {
        name: meta.name.clone(),
        id: meta.id.clone(),
        number: meta.number.unwrap_or(0),
        primary: meta.primary,
        friendly: meta.friendly.clone().unwrap_or_default(),
        width: meta.size.0,
        height: meta.size.1,
        scale: meta.scale,
        binding_index: None,
        target: None,
        pin: None,
        set: None,
        affected_screens: 0,
        canvas: None,
    };
    let Some(index) = claimed else {
        return base;
    };
    let binding = &bindings[index];
    let canvas = slots
        .iter()
        .find(|slot| slot.binding_idx == index && slot.monitor_name == meta.name)
        .map(|slot| match &binding.entry {
            Entry::Failed(reason) => CanvasState {
                label: slot.label.clone(),
                state: CanvasStatus::EntryFailed,
                error: Some(reason.clone()),
            },
            Entry::Ready(_) if sessions.contains(&slot.label) => CanvasState {
                label: slot.label.clone(),
                state: CanvasStatus::Running,
                error: None,
            },
            Entry::Ready(_) => CanvasState {
                label: slot.label.clone(),
                state: CanvasStatus::Starting,
                error: None,
            },
        });
    MonitorState {
        binding_index: Some(index),
        target: Some(binding.raw_target.clone()),
        pin: Some(pin_for(&binding.raw_target)),
        set: Some(binding.set_display.clone()),
        affected_screens: counts.get(&index).copied().unwrap_or(0),
        canvas,
        ..base
    }
}

pub(crate) fn gather(shared: &ConsoleShared) -> ConsoleSnapshot {
    let rt = &shared.rt;
    let boot = rt.boot();
    let monitors = read_topology();
    let slots = rt.canvas.snapshot();
    let sessions: HashSet<String> = slots
        .iter()
        .filter(|slot| rt.bridge.session_api(&slot.label).is_some())
        .map(|slot| slot.label.clone())
        .collect();
    let (log_target, log_level) = logging::current_target();
    let autostart_enabled = std::env::current_exe()
        .ok()
        .and_then(|exe| autostart::is_enabled(&exe).ok())
        .unwrap_or(false);
    let library = scan(&boot.service_root);
    let config_path = boot
        .config_path
        .as_ref()
        .map(|path| path.display().to_string())
        .unwrap_or_default();
    assemble(SnapshotInputs {
        revision: shared.revision.load(std::sync::atomic::Ordering::SeqCst),
        paused: rt.is_paused(),
        autostart: autostart_enabled,
        config_path,
        config_unavailable: rt.config_unavailable(),
        config_error: rt.config_error(),
        service_root: boot.service_root.display().to_string(),
        log_path: log_target.display().to_string(),
        log_level: log_level.to_string(),
        monitors,
        bindings: boot.bindings.clone(),
        slots,
        sessions,
        library,
        resources: shared.resources.snapshot(),
    })
}

#[cfg(test)]
#[path = "snapshot_tests.rs"]
mod tests;
