//! 资源采样：4Hz（250ms）进程树 CPU / 内存 / GPU，60s（240 点）环 + `console:resources` 事件。
//! 采样不随控制台窗口关闭降频（始终写入环，仅在窗口存在时推送事件）。

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};

use crate::logging;
use crate::os::resource::{self, GpuMeter};
use crate::runtime::Runtime;

const RING_LIMIT: usize = 240;
const TICK: Duration = Duration::from_millis(250);

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ResourceSample {
    pub(crate) at: u64,
    pub(crate) cpu: f64,
    pub(crate) mem_mb: f64,
    pub(crate) gpu: Option<f64>,
}

pub(crate) struct ResourceStore {
    samples: Mutex<VecDeque<ResourceSample>>,
}

impl ResourceStore {
    pub(crate) fn new() -> Self {
        Self {
            samples: Mutex::new(VecDeque::new()),
        }
    }

    pub(crate) fn push(&self, sample: ResourceSample) {
        let mut guard = self
            .samples
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if guard.len() >= RING_LIMIT {
            guard.pop_front();
        }
        guard.push_back(sample);
    }

    pub(crate) fn snapshot(&self) -> Vec<ResourceSample> {
        self.samples
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .iter()
            .cloned()
            .collect()
    }
}

pub(crate) fn epoch_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as u64)
        .unwrap_or(0)
}

/// 启动 `console.resource` 采样线程并登记到 Runtime worker。
pub(crate) fn start_resource_worker(rt: Arc<Runtime>, store: Arc<ResourceStore>, app: AppHandle) {
    let worker_rt = Arc::clone(&rt);
    let spawned = thread::Builder::new()
        .name("console.resource".to_string())
        .spawn(move || resource_loop(worker_rt, store, app));
    match spawned {
        Ok(handle) => rt.register_worker(handle),
        Err(err) => {
            logging::error("console", "console.resource_failed")
                .field("reason", logging::io_error(&err))
                .emit();
        }
    }
}

fn sleep_tick(rt: &Runtime) -> bool {
    let steps = 10;
    for _ in 0..steps {
        if rt.is_shutting_down() {
            return false;
        }
        thread::sleep(TICK / steps);
    }
    !rt.is_shutting_down()
}

fn resource_loop(rt: Arc<Runtime>, store: Arc<ResourceStore>, app: AppHandle) {
    let mut gpu = GpuMeter::new();
    let mut previous = resource::sample_process_tree().map(|tree| (tree.cpu_100ns, Instant::now()));
    loop {
        if !sleep_tick(&rt) {
            return;
        }
        let Some(tree) = resource::sample_process_tree() else {
            continue;
        };
        let now = Instant::now();
        let cpu = match previous {
            Some((previous_cpu, previous_at)) => {
                let wall_100ns = now.duration_since(previous_at).as_nanos() as u64 / 100;
                resource::cpu_cores(previous_cpu, tree.cpu_100ns, wall_100ns)
            }
            None => None,
        };
        previous = Some((tree.cpu_100ns, now));
        let Some(cpu) = cpu else {
            continue;
        };
        let gpu_value = gpu.as_mut().and_then(|meter| meter.sample(&tree.pids));
        let sample = ResourceSample {
            at: epoch_ms(),
            cpu,
            mem_mb: resource::mem_mb(tree.working_set_bytes),
            gpu: gpu_value,
        };
        store.push(sample.clone());
        if app.get_webview_window("console").is_some()
            && let Err(err) = app.emit_to("console", "console:resources", &sample)
        {
            logging::error("console", "console.resource_emit_failed")
                .field("reason", err)
                .emit();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(at: u64) -> ResourceSample {
        ResourceSample {
            at,
            cpu: 0.1,
            mem_mb: 100.0,
            gpu: None,
        }
    }

    #[test]
    fn store_keeps_latest_240_in_order() {
        let store = ResourceStore::new();
        for at in 0..270 {
            store.push(sample(at));
        }
        let snapshot = store.snapshot();
        assert_eq!(snapshot.len(), 240);
        assert_eq!(snapshot[0].at, 30);
        assert_eq!(snapshot[239].at, 269);
    }
}
