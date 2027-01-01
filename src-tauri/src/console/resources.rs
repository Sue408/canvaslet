//! 资源采样：控制台窗口存在时 8Hz（125ms）进程树 CPU / 内存 / GPU，60s（480 点）环。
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

const RING_LIMIT: usize = 480;
const TICK: Duration = Duration::from_nanos(1_000_000_000 / 8);
const IDLE_POLL: Duration = Duration::from_millis(100);
const SHUTDOWN_POLL: Duration = Duration::from_millis(10);
const CPU_WINDOW: Duration = Duration::from_secs(2);
const CPU_WARMUP: Duration = Duration::from_secs(1);
const GPU_EMA_ALPHA: f64 = 0.11;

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

fn cpu_average(
    history: &mut VecDeque<(Instant, u64)>,
    now: Instant,
    cpu_100ns: u64,
) -> Option<f64> {
    history.push_back((now, cpu_100ns));
    while history.len() > 1 && now.duration_since(history[1].0) >= CPU_WINDOW {
        history.pop_front();
    }
    let (base_at, base_cpu) = *history.front()?;
    let span = now.duration_since(base_at);
    if span < CPU_WARMUP {
        return None;
    }
    resource::cpu_cores(base_cpu, cpu_100ns, span.as_nanos() as u64 / 100)
}

fn smooth_gpu(previous: &mut Option<f64>, raw: Option<f64>) -> Option<f64> {
    match raw {
        Some(value) => {
            let smoothed = match *previous {
                Some(prev) => prev + GPU_EMA_ALPHA * (value - prev),
                None => value,
            };
            *previous = Some(smoothed);
            Some(smoothed)
        }
        None => {
            *previous = None;
            None
        }
    }
}

fn resource_loop(rt: Arc<Runtime>, store: Arc<ResourceStore>, app: AppHandle) {
    let mut gpu = GpuMeter::new();
    let mut sampler = resource::ProcessTreeSampler::new();
    let mut cpu_history: VecDeque<(Instant, u64)> = VecDeque::new();
    let mut gpu_ema: Option<f64> = None;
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
            cpu_history.clear();
            gpu_ema = None;
            if !sleep_interruptible(&rt, IDLE_POLL) {
                return;
            }
            continue;
        }
        idle_cleared = false;
        if cpu_history.is_empty() {
            let now = Instant::now();
            if let Some(tree) = sampler.sample() {
                cpu_history.push_back((now, tree.cpu_100ns));
            }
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
        let Some(cpu) = cpu_average(&mut cpu_history, Instant::now(), tree.cpu_100ns) else {
            continue;
        };
        let raw_gpu = gpu.as_mut().and_then(|meter| meter.sample(&tree.pids));
        let gpu_value = smooth_gpu(&mut gpu_ema, raw_gpu);
        let sample = ResourceSample {
            at: epoch_ms(),
            cpu,
            mem_mb: resource::mem_mb(tree.private_working_set_bytes),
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
    fn store_keeps_latest_480_in_order() {
        let store = ResourceStore::new();
        for at in 0..510 {
            store.push(sample(at));
        }
        let snapshot = store.snapshot();
        assert_eq!(snapshot.len(), 480);
        assert_eq!(snapshot[0].at, 30);
        assert_eq!(snapshot[479].at, 509);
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
    fn ring_covers_sixty_seconds_at_eight_hertz() {
        assert_eq!(RING_LIMIT, 480);
        assert_eq!(TICK * RING_LIMIT as u32, Duration::from_secs(60));
    }

    #[test]
    fn cpu_average_warms_up_and_smooths_quantized_ticks() {
        let start = Instant::now();
        let mut history = VecDeque::new();
        let mut values = Vec::new();
        let mut first_index = None;
        let mut cpu_100ns = 0u64;
        let increments = [4u64, 4, 4, 3];
        for index in 0..48u64 {
            if index > 0 {
                cpu_100ns += increments[((index - 1) % 4) as usize] * 156_250;
            }
            let now = start + TICK * index as u32;
            let value = cpu_average(&mut history, now, cpu_100ns);
            if let Some(value) = value {
                if first_index.is_none() {
                    first_index = Some(index);
                }
                values.push(value);
            }
        }
        assert!(first_index.expect("warmup should finish") >= 8);
        assert!(!values.is_empty());
        let expected = 0.46875;
        for value in &values {
            assert!((value - expected).abs() < 0.02, "unexpected cpu {value}");
        }
        let min = values.iter().copied().fold(f64::INFINITY, f64::min);
        let max = values.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        assert!(max - min < 0.02, "smoothed cpu still jumps: {min}..{max}");
    }

    #[test]
    fn gpu_ema_smooths_spikes_and_resets_on_null() {
        let mut ema = None;
        assert_eq!(smooth_gpu(&mut ema, None), None);
        assert_eq!(smooth_gpu(&mut ema, Some(4.0)), Some(4.0));
        let next = smooth_gpu(&mut ema, Some(0.0)).expect("smoothed");
        assert!(next > 3.5 && next < 3.62, "unexpected ema {next}");
        assert_eq!(smooth_gpu(&mut ema, None), None);
        assert_eq!(smooth_gpu(&mut ema, Some(2.0)), Some(2.0));
    }
}
