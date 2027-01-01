//! `system` 话题：电量 / CPU / 内存 / 网络速率（每 2s；字段级降级）。
//!
//! CPU / 网络是差值型：记住上次读数，两次采样差算速率（首帧 null）。
//! 任一字段采集失败该字段为 null，不拖累其他字段。

use std::sync::Mutex;
use std::time::Instant;

use crate::os::system::{BatteryRaw, MemoryRaw, NetRaw};

#[derive(Default)]
struct PrevState {
    cpu: Option<(u64, u64)>,
    net: Option<(u64, u64, Instant)>,
}

struct RawSample {
    battery: Option<BatteryRaw>,
    cpu: Option<(u64, u64)>,
    mem: Option<MemoryRaw>,
    net: Option<NetRaw>,
}

static PREV: Mutex<PrevState> = Mutex::new(PrevState {
    cpu: None,
    net: None,
});

pub(crate) fn sample() -> serde_json::Value {
    let raw = RawSample {
        battery: crate::os::system::battery(),
        cpu: crate::os::system::cpu_counters(),
        mem: crate::os::system::memory(),
        net: crate::os::system::net_counters(),
    };
    let mut prev = PREV.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    assemble(raw, &mut prev, Instant::now())
}

fn assemble(raw: RawSample, prev: &mut PrevState, now: Instant) -> serde_json::Value {
    let battery = raw.battery.map(|battery| {
        serde_json::json!({
            "percent": battery.percent,
            "charging": battery.charging,
            "ac": battery.ac,
        })
    });
    let cpu = raw.cpu.map(|current| {
        let percent = prev
            .cpu
            .and_then(|previous| cpu_percent(previous, current))
            .map(|value| (value * 10.0).round() / 10.0);
        prev.cpu = Some(current);
        serde_json::json!({ "percent": percent })
    });
    let mem = raw.mem.map(|memory| {
        serde_json::json!({
            "usedMb": memory.total_bytes.saturating_sub(memory.avail_bytes) / 1_048_576,
            "totalMb": memory.total_bytes / 1_048_576,
        })
    });
    let net = raw.net.map(|current| {
        let counters = (current.down_bytes, current.up_bytes);
        let rate = prev.net.and_then(|(down, up, at)| {
            net_rate((down, up), counters, now.duration_since(at).as_secs_f64())
        });
        prev.net = Some((counters.0, counters.1, now));
        let (down_bps, up_bps) = match rate {
            Some((down, up)) => (Some(down), Some(up)),
            None => (None, None),
        };
        serde_json::json!({
            "up": current.up,
            "downBps": down_bps,
            "upBps": up_bps,
        })
    });
    serde_json::json!({
        "battery": battery,
        "cpu": cpu,
        "mem": mem,
        "net": net,
    })
}

fn cpu_percent(prev: (u64, u64), now: (u64, u64)) -> Option<f64> {
    let idle_delta = now.0.checked_sub(prev.0)?;
    let total_delta = now.1.checked_sub(prev.1)?;
    if total_delta == 0 {
        return None;
    }
    let busy = total_delta.saturating_sub(idle_delta) as f64;
    Some((busy / total_delta as f64 * 100.0).clamp(0.0, 100.0))
}

fn net_rate(prev: (u64, u64), now: (u64, u64), secs: f64) -> Option<(u64, u64)> {
    if secs <= 0.0 {
        return None;
    }
    let down_delta = now.0.saturating_sub(prev.0);
    let up_delta = now.1.saturating_sub(prev.1);
    Some((
        (down_delta as f64 / secs) as u64,
        (up_delta as f64 / secs) as u64,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cpu_percent_diffs_and_guards() {
        assert_eq!(cpu_percent((40, 100), (80, 200)), Some(60.0));
        assert_eq!(cpu_percent((40, 100), (40, 100)), None);
        assert_eq!(cpu_percent((80, 200), (40, 100)), None);
        assert_eq!(cpu_percent((0, 0), (0, 100)), Some(100.0));
        assert_eq!(cpu_percent((0, 0), (100, 100)), Some(0.0));
    }

    #[test]
    fn net_rate_diffs_and_guards() {
        assert_eq!(net_rate((0, 0), (1000, 500), 2.0), Some((500, 250)));
        assert_eq!(net_rate((1000, 500), (100, 50), 2.0), Some((0, 0)));
        assert_eq!(net_rate((0, 0), (1000, 500), 0.0), None);
    }

    #[test]
    fn assemble_degrades_per_field_and_first_rates_are_null() {
        let t0 = Instant::now();
        let mut prev = PrevState::default();
        let raw = RawSample {
            battery: None,
            cpu: Some((40, 100)),
            mem: Some(MemoryRaw {
                total_bytes: 16 * 1_073_741_824,
                avail_bytes: 6 * 1_073_741_824,
            }),
            net: Some(NetRaw {
                down_bytes: 1000,
                up_bytes: 500,
                up: true,
            }),
        };
        let first = assemble(raw, &mut prev, t0);
        assert!(first["battery"].is_null(), "无电池设备 = null");
        assert!(first["cpu"]["percent"].is_null(), "CPU 首帧 null");
        assert_eq!(first["mem"]["totalMb"], 16384);
        assert_eq!(first["mem"]["usedMb"], 10240);
        assert!(first["net"]["downBps"].is_null(), "网络首帧速率 null");
        assert_eq!(first["net"]["up"], true);

        let raw = RawSample {
            battery: Some(BatteryRaw {
                percent: Some(80),
                charging: true,
                ac: Some(true),
            }),
            cpu: None,
            mem: None,
            net: Some(NetRaw {
                down_bytes: 3000,
                up_bytes: 2500,
                up: false,
            }),
        };
        let second = assemble(raw, &mut prev, t0 + std::time::Duration::from_secs(2));
        assert_eq!(second["battery"]["percent"], 80);
        assert_eq!(second["battery"]["charging"], true);
        assert_eq!(second["battery"]["ac"], true);
        assert!(second["cpu"].is_null(), "采集失败字段为 null");
        assert!(second["mem"].is_null(), "采集失败字段为 null");
        assert_eq!(second["net"]["downBps"], 1000);
        assert_eq!(second["net"]["upBps"], 1000);
        assert_eq!(second["net"]["up"], false);
    }
}
