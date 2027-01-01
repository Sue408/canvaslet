//! 推送 worker（Interval / OnChange）与流泵（Stream）。

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use tauri::Emitter;

use super::{decorate_for, slim_for};
use crate::data::{self, Cadence};
use crate::logging;
use crate::runtime::Runtime;

const PUSH_TICK: Duration = Duration::from_millis(500);
const STREAM_IDLE_POLL: Duration = Duration::from_millis(200);
const STREAM_SILENT_HEARTBEAT: Duration = Duration::from_secs(1);

/// 推送门控：暂停时跳过采样；恢复后首拍强制采样推送一次，同拍不重复强制。
#[derive(Debug, Default)]
struct PushGate {
    paused: bool,
    resume_pending: bool,
}

impl PushGate {
    fn observe(&mut self, paused: bool) {
        if paused {
            self.paused = true;
            self.resume_pending = false;
        } else if self.paused {
            self.paused = false;
            self.resume_pending = true;
        }
    }

    fn skipping(&self) -> bool {
        self.paused
    }

    fn force(&self) -> bool {
        !self.paused && self.resume_pending
    }

    fn finish_tick(&mut self) {
        if !self.paused {
            self.resume_pending = false;
        }
    }
}

/// OnChange 对账口径：`atEpochMs` 是锚点元数据，不参与变化判定。
pub(super) fn sample_changed(prev: &serde_json::Value, fresh: &serde_json::Value) -> bool {
    match (prev.as_object(), fresh.as_object()) {
        (Some(a), Some(b)) => {
            if a.len() != b.len() {
                return true;
            }
            for (key, va) in a {
                if key == "atEpochMs" {
                    continue;
                }
                match b.get(key) {
                    Some(vb) if vb == va => {}
                    _ => return true,
                }
            }
            false
        }
        _ => prev != fresh,
    }
}

/// 推送 worker：命名线程 `bridge.push`；只评估有订阅者的话题。
pub(crate) fn start_push_worker(rt: Arc<Runtime>) {
    let worker_rt = rt.clone();
    let spawned = std::thread::Builder::new()
        .name("bridge.push".to_string())
        .spawn(move || {
            let mut last_push: HashMap<&'static str, Instant> = HashMap::new();
            let mut gate = PushGate::default();
            loop {
                std::thread::sleep(PUSH_TICK);
                if worker_rt.is_shutting_down() {
                    logging::info("bridge", "bridge.stop").emit();
                    return;
                }
                gate.observe(worker_rt.is_paused());
                if gate.skipping() {
                    last_push.clear();
                    continue;
                }
                let force = gate.force();
                for topic in data::TOPICS {
                    let labels = worker_rt.bridge.subscribers_of(topic.name);
                    if labels.is_empty() {
                        continue;
                    }
                    let sample = match topic.cadence {
                        Cadence::Interval(every) => {
                            if !force {
                                let last = last_push.entry(topic.name).or_insert_with(Instant::now);
                                if last.elapsed() < every {
                                    continue;
                                }
                            }
                            last_push.insert(topic.name, Instant::now());
                            (topic.sampler)()
                        }
                        Cadence::OnChange => {
                            let fresh = (topic.sampler)();
                            if !force
                                && let Some(previous) = worker_rt.bridge.latest_of(topic.name)
                                && !sample_changed(&previous, &fresh)
                            {
                                continue;
                            }
                            fresh
                        }
                        Cadence::Stream { .. } => continue,
                    };
                    worker_rt.bridge.store_latest(topic.name, &sample);
                    let payload = slim_for(topic, &sample);
                    let event = format!("topic:{}", topic.name);
                    for label in labels {
                        let mut out = payload.clone();
                        decorate_for(&worker_rt, &label, topic, &mut out);
                        if let Err(err) = worker_rt.app.emit_to(label.as_str(), &event, out) {
                            logging::error("bridge", "topic.push_failed")
                                .field("canvas", &label)
                                .field("topic", topic.name)
                                .field("reason", err)
                                .emit();
                        }
                    }
                }
                gate.finish_tick();
            }
        });
    match spawned {
        Ok(handle) => rt.register_worker(handle),
        Err(err) => {
            logging::error("bridge", "bridge.worker_failed")
                .field("reason", logging::io_error(&err))
                .emit();
        }
    }
}

/// 流话题的推送 gate：有声音必推；刚转静音那一帧也推；静音期间 1Hz 心跳。
fn stream_should_emit(
    quiet: bool,
    was_silent: bool,
    last_emit: Option<Instant>,
    now: Instant,
) -> bool {
    !quiet
        || !was_silent
        || last_emit.is_none_or(|at| now.duration_since(at) >= STREAM_SILENT_HEARTBEAT)
}

/// 每个 Stream 话题一条常驻泵线程；无订阅空转不采样。
pub(crate) fn start_stream_workers(rt: Arc<Runtime>) {
    for topic in data::TOPICS {
        let Cadence::Stream { fps } = topic.cadence else {
            continue;
        };
        let pump_rt = rt.clone();
        let spawned = std::thread::Builder::new()
            .name(format!("bridge.stream.{}", topic.name))
            .spawn(move || stream_loop(pump_rt, topic, fps));
        match spawned {
            Ok(handle) => rt.register_worker(handle),
            Err(err) => {
                logging::error("bridge", "bridge.stream_worker_failed")
                    .field("topic", topic.name)
                    .field("reason", logging::io_error(&err))
                    .emit();
            }
        }
    }
}

fn stream_loop(rt: Arc<Runtime>, topic: &'static data::Topic, fps: u32) {
    let period = Duration::from_nanos(1_000_000_000 / fps.max(1) as u64);
    let mut next = Instant::now();
    let mut silent = false;
    let mut last_emit: Option<Instant> = None;
    loop {
        if rt.is_shutting_down() {
            logging::info("bridge", "bridge.stream_stop")
                .field("topic", topic.name)
                .emit();
            return;
        }
        if rt.is_paused() {
            next = Instant::now();
            silent = false;
            last_emit = None;
            std::thread::sleep(STREAM_IDLE_POLL);
            continue;
        }
        let labels = rt.bridge.subscribers_of(topic.name);
        if labels.is_empty() {
            std::thread::sleep(STREAM_IDLE_POLL);
            next = Instant::now();
            silent = false;
            last_emit = None;
            continue;
        }
        let sample = (topic.sampler)();
        let now = Instant::now();
        let quiet = topic.quiet.is_some_and(|check| check(&sample));
        let emit = stream_should_emit(quiet, silent, last_emit, now);
        silent = quiet;
        if emit {
            last_emit = Some(now);
            rt.bridge.store_latest(topic.name, &sample);
            let payload = slim_for(topic, &sample);
            let event = format!("topic:{}", topic.name);
            for label in labels {
                let mut out = payload.clone();
                decorate_for(&rt, &label, topic, &mut out);
                if let Err(err) = rt.app.emit_to(label.as_str(), &event, out) {
                    logging::error("bridge", "topic.push_failed")
                        .field("canvas", &label)
                        .field("topic", topic.name)
                        .field("reason", err)
                        .emit();
                }
            }
        }
        next += period;
        let now = Instant::now();
        if next > now {
            std::thread::sleep(next - now);
        } else {
            next = now;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn push_gate_skips_when_paused_and_forces_first_tick_after_resume() {
        let mut gate = PushGate::default();
        gate.observe(false);
        assert!(!gate.skipping() && !gate.force());
        gate.observe(true);
        assert!(gate.skipping() && !gate.force());
        gate.observe(true);
        assert!(gate.skipping() && !gate.force());
        gate.observe(false);
        assert!(!gate.skipping() && gate.force(), "恢复首拍强制");
        assert!(gate.force(), "同拍内重复读取仍为强制，不提前消费");
        gate.finish_tick();
        assert!(!gate.force(), "下一拍回到正常节奏");
        gate.observe(false);
        assert!(!gate.force());
        gate.finish_tick();
    }

    #[test]
    fn silent_stream_falls_back_to_heartbeat() {
        let t0 = Instant::now();
        let beat = Duration::from_millis(33);
        assert!(stream_should_emit(false, true, Some(t0), t0 + beat));
        assert!(stream_should_emit(true, false, Some(t0), t0 + beat));
        assert!(!stream_should_emit(true, true, Some(t0), t0 + beat));
        assert!(stream_should_emit(
            true,
            true,
            Some(t0),
            t0 + Duration::from_secs(1)
        ));
        assert!(stream_should_emit(true, true, None, t0));
    }

    #[test]
    fn epoch_refresh_alone_is_not_a_change() {
        let prev = json!({ "active": true, "positionMs": 368_000, "atEpochMs": 1 });
        let fresh = json!({ "active": true, "positionMs": 368_000, "atEpochMs": 2 });
        assert!(!sample_changed(&prev, &fresh));
    }

    #[test]
    fn content_change_counts() {
        let prev = json!({ "positionMs": 1000, "atEpochMs": 1 });
        let moved = json!({ "positionMs": 1500, "atEpochMs": 2 });
        assert!(sample_changed(&prev, &moved));
        let playing = json!({ "status": "playing", "atEpochMs": 1 });
        let paused = json!({ "status": "paused", "atEpochMs": 2 });
        assert!(sample_changed(&playing, &paused));
    }

    #[test]
    fn key_set_mismatch_counts() {
        let prev = json!({ "active": true, "atEpochMs": 1 });
        let fresh = json!({ "active": true, "cover": "data:x", "atEpochMs": 2 });
        assert!(sample_changed(&prev, &fresh));
    }

    #[test]
    fn non_object_fallback() {
        assert!(!sample_changed(&json!(1), &json!(1)));
        assert!(sample_changed(&json!("a"), &json!("b")));
        assert!(sample_changed(&json!([1]), &json!({ "a": 1 })));
    }
}
