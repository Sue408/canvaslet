//! 资源采样：控制台窗口存在时 30Hz（33.3ms）进程树 CPU / 内存 / GPU，60s（1800 点）环。
//! 控制台窗口关闭时停止采样并清空环（托盘常驻期间不占采样开销）。

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};

use crate::logging;
use crate::os::resource::{self, GpuMeter};
use crate::runtime::Runtime;

const RING_LIMIT: usize = 1800;
const TICK: Duration = Duration::from_nanos(1_000_000_000 / 30);
const IDLE_POLL: Duration = Duration::from_millis(100);
const SHUTDOWN_POLL: Duration = Duration::from_millis(10);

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

    pub(crate) fn clear(&self) {
        self.samples
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clear();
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

fn wait_until(rt: &Runtime, deadline: Instant) -> bool {
    loop {
        if rt.is_shutting_down() {
            return false;
        }
        let now = Instant::now();
        if now >= deadline {
            return true;
        }
        thread::sleep((deadline - now).min(SHUTDOWN_POLL));
    }
}

fn sleep_interruptible(rt: &Runtime, duration: Duration) -> bool {
    wait_until(rt, Instant::now() + duration)
}

fn resource_loop(rt: Arc<Runtime>, store: Arc<ResourceStore>, app: AppHandle) {
    let mut gpu = GpuMeter::new();
    let mut sampler = resource::ProcessTreeSampler::new();
    let mut previous: Option<(u64, Instant)> = None;
    let mut next_tick = Instant::now();
    let mut idle_cleared = false;
    loop {
        if rt.is_shutting_down() {
            return;
        }
        if app.get_webview_window("console").is_none() {
            if !idle_cleared {
                store.clear();
                idle_cleared = true;
            }
            sampler.reset();
            previous = None;
            if !sleep_interruptible(&rt, IDLE_POLL) {
                return;
            }
            continue;
        }
        idle_cleared = false;
        if previous.is_none() {
            previous = sampler
                .sample()
                .map(|tree| (tree.cpu_100ns, Instant::now()));
            next_tick = Instant::now() + TICK;
        }
        if !wait_until(&rt, next_tick) {
            return;
        }
        let now = Instant::now();
        next_tick += TICK;
        if next_tick <= now {
            next_tick = now + TICK;
        }
        if app.get_webview_window("console").is_none() {
            continue;
        }
        let Some(tree) = sampler.sample() else {
            continue;
        };
        let now = Instant::now();
        let Some((previous_cpu, previous_at)) = previous else {
            previous = Some((tree.cpu_100ns, now));
            continue;
        };
        let wall_100ns = now.duration_since(previous_at).as_nanos() as u64 / 100;
        let cpu = resource::cpu_cores(previous_cpu, tree.cpu_100ns, wall_100ns);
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
    fn store_keeps_latest_1800_in_order() {
        let store = ResourceStore::new();
        for at in 0..1830 {
            store.push(sample(at));
        }
        let snapshot = store.snapshot();
        assert_eq!(snapshot.len(), 1800);
        assert_eq!(snapshot[0].at, 30);
        assert_eq!(snapshot[1799].at, 1829);
    }

    #[test]
    fn store_clear_drops_samples() {
        let store = ResourceStore::new();
        store.push(sample(1));
        store.push(sample(2));
        store.clear();
        assert!(store.snapshot().is_empty());
        store.push(sample(3));
        assert_eq!(store.snapshot().len(), 1);
    }

    #[test]
    fn ring_covers_sixty_seconds_at_thirty_hertz() {
        assert_eq!(RING_LIMIT, 1800);
        let span = TICK * RING_LIMIT as u32;
        assert!(span >= Duration::from_secs(59));
        assert!(span <= Duration::from_secs(61));
    }
}
