//! `audio` 话题：WASAPI loopback 采样 + FFT → 32 段频谱帧。
//!
//! 由 bridge 流泵按 30fps 调 `sample()`：拉空 WASAPI 包 → 33ms 节流跑一次 FFT → 最新帧。
//! 无订阅时流泵不调用（不采样）；流对象懒开、跟随默认设备重建、失败 2s 重试。
//! 静音 / 蓝牙饿死 → 输出全零帧；`is_quiet` 让流泵把推送降到 1Hz 心跳（采样不降）。

use std::collections::VecDeque;
use std::sync::{Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

use crate::logging;

pub(crate) mod fft;

const FFT_PERIOD: Duration = Duration::from_millis(33);
const SILENCE_AFTER: Duration = Duration::from_millis(600);
const DEVICE_CHECK_EVERY: Duration = Duration::from_secs(2);
const RETRY_OPEN_AFTER: Duration = Duration::from_secs(2);
const RING_CAP: usize = fft::FFT_N * 2;

struct State {
    stream: Option<crate::os::audio::Loopback>,
    ring: VecDeque<f32>,
    frame: serde_json::Value,
    last_data: Instant,
    last_fft: Instant,
    last_device_check: Instant,
    last_open_attempt: Instant,
    silent_noted: bool,
}

static STATE: OnceLock<Mutex<State>> = OnceLock::new();

fn state() -> MutexGuard<'static, State> {
    STATE
        .get_or_init(|| {
            let now = Instant::now();
            Mutex::new(State {
                stream: None,
                ring: VecDeque::with_capacity(RING_CAP),
                frame: zero_frame(),
                last_data: now,
                last_fft: now,
                last_device_check: now,
                last_open_attempt: now.checked_sub(RETRY_OPEN_AFTER).unwrap_or(now),
                silent_noted: false,
            })
        })
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

pub(crate) fn sample() -> serde_json::Value {
    let mut st = state();
    let now = Instant::now();

    ensure_stream(&mut st, now);
    pump_packets(&mut st, now);

    let silent = st.stream.is_none() || now.duration_since(st.last_data) > SILENCE_AFTER;
    if silent {
        st.ring.clear();
        if !st.silent_noted {
            st.silent_noted = true;
            logging::info("audio", "audio.silent").emit();
        }
        st.frame = zero_frame();
        return st.frame.clone();
    }

    if now.duration_since(st.last_fft) >= FFT_PERIOD && st.ring.len() >= fft::FFT_N {
        st.last_fft = now;
        let skip = st.ring.len() - fft::FFT_N;
        let window: Vec<f32> = st.ring.iter().skip(skip).copied().collect();
        let mags = fft::magnitudes(&window);
        let rate = st
            .stream
            .as_ref()
            .map(|stream| stream.rate)
            .unwrap_or(48_000);
        let bars = fft::bars(&mags, rate);
        st.frame = frame_from(&bars);
    }
    st.frame.clone()
}

fn ensure_stream(st: &mut State, now: Instant) {
    let bound_id = st.stream.as_ref().map(|stream| stream.device_id.clone());
    if let Some(bound) = bound_id
        && now.duration_since(st.last_device_check) >= DEVICE_CHECK_EVERY
    {
        st.last_device_check = now;
        match crate::os::audio::default_render_device_id() {
            Ok(current) if current == bound => {}
            Ok(_) => {
                logging::info("audio", "audio.device_changed").emit();
                st.stream = None;
            }
            Err(err) => {
                logging::debug("audio", "audio.device_query_failed")
                    .field("reason", err)
                    .emit();
            }
        }
    }
    if st.stream.is_none() && now.duration_since(st.last_open_attempt) >= RETRY_OPEN_AFTER {
        st.last_open_attempt = now;
        match crate::os::audio::Loopback::open() {
            Ok(stream) => {
                logging::info("audio", "audio.stream_open")
                    .field("rate", stream.rate)
                    .field("channels", stream.channels)
                    .emit();
                st.ring.clear();
                st.last_data = now;
                st.stream = Some(stream);
            }
            Err(err) => {
                logging::warn("audio", "audio.open_failed")
                    .field("reason", err)
                    .emit();
            }
        }
    }
}

fn pump_packets(st: &mut State, now: Instant) {
    let Some(stream) = st.stream.as_ref() else {
        return;
    };
    let ring = &mut st.ring;
    let outcome = stream.drain(|mono| {
        ring.extend(mono.iter().copied());
        while ring.len() > RING_CAP {
            ring.pop_front();
        }
    });
    match outcome {
        Ok(got) => {
            if got > 0 {
                st.last_data = now;
                if st.silent_noted {
                    st.silent_noted = false;
                    logging::info("audio", "audio.resumed").emit();
                }
            }
        }
        Err(err) => {
            logging::warn("audio", "audio.capture_failed")
                .field("reason", err)
                .emit();
            st.stream = None;
            st.last_open_attempt = now;
        }
    }
}

fn zero_frame() -> serde_json::Value {
    serde_json::json!({
        "level": 0.0,
        "bars": vec![0.0f32; fft::BARS],
        "atEpochMs": crate::os::time::epoch_ms(),
    })
}

fn frame_from(bars: &[f32; fft::BARS]) -> serde_json::Value {
    let rounded: Vec<f32> = bars
        .iter()
        .map(|value| (value * 1000.0).round() / 1000.0)
        .collect();
    let level = (fft::level(bars) * 1000.0).round() / 1000.0;
    serde_json::json!({
        "level": level,
        "bars": rounded,
        "atEpochMs": crate::os::time::epoch_ms(),
    })
}

/// 「这一拍无内容」判据：零帧 = level 为 0。
pub(crate) fn is_quiet(sample: &serde_json::Value) -> bool {
    sample["level"].as_f64().unwrap_or(0.0) <= 0.0
}

#[cfg(test)]
mod tests {
    use super::is_quiet;

    #[test]
    fn quiet_only_for_zero_level() {
        assert!(is_quiet(
            &serde_json::json!({ "level": 0.0, "bars": [0.0] })
        ));
        assert!(!is_quiet(
            &serde_json::json!({ "level": 0.02, "bars": [0.1] })
        ));
        assert!(is_quiet(&serde_json::json!({})), "字段缺失按无内容处理");
    }
}
