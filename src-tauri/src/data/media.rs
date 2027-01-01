//! `media` 话题：SMTC 会话快照 + 封面热窗缓存 + 推送裁剪（`slim`）。
//!
//! 节奏 = OnChange：单次采样本身的字段变化（播放进度 / 状态 / 曲目）触发推送；
//! `atEpochMs` 是锚点元数据，不参与变化判定（bridge）。封面按曲目缓存：
//! 新曲头最多探测 10 次（成功 2s / 抓空 15s 重试），热窗结束后定格。
//! 相同曲目的后续推送省略 `cover` 键；首帧 / get 永远完整。

use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

use crate::os::media::{self, SessionSnapshot};
use crate::os::time::epoch_ms;

const WARM_INTERVAL: Duration = Duration::from_secs(2);
const FAIL_RETRY: Duration = Duration::from_secs(15);
const MAX_PROBES: u8 = 10;

#[derive(Default)]
struct CoverCache {
    key: Option<String>,
    data: Option<String>,
    at: Option<Instant>,
    probes: u8,
}

impl CoverCache {
    /// 新曲换槽并判断这一拍是否需要探测封面。
    fn probe_due(&mut self, key: &str, now: Instant) -> bool {
        if self.key.as_deref() != Some(key) {
            self.key = Some(key.to_string());
            self.data = None;
            self.at = None;
            self.probes = 0;
        }
        if self.probes >= MAX_PROBES {
            return false;
        }
        match (self.at, self.data.is_some()) {
            (None, _) => true,
            (Some(at), true) => now.duration_since(at) >= WARM_INTERVAL,
            (Some(at), false) => now.duration_since(at) >= FAIL_RETRY,
        }
    }

    fn record(&mut self, data: Option<String>, now: Instant) {
        self.at = Some(now);
        self.probes = self.probes.saturating_add(1);
        self.data = data;
    }
}

static COVER: Mutex<CoverCache> = Mutex::new(CoverCache {
    key: None,
    data: None,
    at: None,
    probes: 0,
});

fn cover_lock() -> MutexGuard<'static, CoverCache> {
    COVER
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn cover_key(snapshot: &SessionSnapshot) -> String {
    format!(
        "{}\u{1F}{}\u{1F}{}",
        snapshot.source_app_id.as_deref().unwrap_or(""),
        snapshot.title.as_deref().unwrap_or(""),
        snapshot.artist.as_deref().unwrap_or("")
    )
}

fn cover_for(snapshot: &SessionSnapshot) -> Option<String> {
    let key = cover_key(snapshot);
    let now = Instant::now();
    let mut cache = cover_lock();
    if !cache.probe_due(&key, now) {
        return cache.data.clone();
    }
    let fetched = media::thumbnail()
        .map(|cover| format!("data:{};base64,{}", cover.mime, base64_encode(&cover.bytes)));
    cache.record(fetched, Instant::now());
    cache.data.clone()
}

pub(crate) fn sample() -> serde_json::Value {
    let Some(snapshot) = media::snapshot() else {
        return serde_json::json!({ "active": false });
    };
    let cover = cover_for(&snapshot);
    serde_json::json!({
        "active": true,
        "sourceAppId": snapshot.source_app_id,
        "title": snapshot.title,
        "artist": snapshot.artist,
        "album": snapshot.album,
        "status": snapshot.status.as_str(),
        "positionMs": snapshot.position_ms,
        "durationMs": snapshot.duration_ms,
        "atEpochMs": epoch_ms(),
        "cover": cover,
    })
}

/// 上一次推送的曲目标识与封面。
static LAST_PUSH: Mutex<Option<(String, Option<String>)>> = Mutex::new(None);

fn track_key(sample: &serde_json::Value) -> String {
    let part = |key: &str| {
        sample
            .get(key)
            .and_then(|value| value.as_str())
            .unwrap_or("")
    };
    format!(
        "{}\u{1F}{}\u{1F}{}",
        part("sourceAppId"),
        part("title"),
        part("artist")
    )
}

/// 推送裁剪：同一曲目且封面未变时省略 `cover` 键（字段缺失 = 保持旧图）。
/// 只作用于推送路径；sticky 缓存、首帧与 `get` 一律完整。
pub(crate) fn slim(sample: &serde_json::Value) -> serde_json::Value {
    let Some(object) = sample.as_object() else {
        return sample.clone();
    };
    let mut last = LAST_PUSH
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if object.get("active").and_then(|value| value.as_bool()) != Some(true) {
        *last = None;
        return sample.clone();
    }
    let key = track_key(sample);
    let cover = object
        .get("cover")
        .and_then(|value| value.as_str())
        .map(str::to_string);
    let unchanged = last
        .as_ref()
        .is_some_and(|(prev_key, prev_cover)| *prev_key == key && *prev_cover == cover);
    let mut out = sample.clone();
    if unchanged {
        if let Some(out_object) = out.as_object_mut() {
            out_object.remove("cover");
        }
    } else {
        *last = Some((key, cover));
    }
    out
}

fn base64_encode(data: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let first = chunk[0] as u32;
        let second = *chunk.get(1).unwrap_or(&0) as u32;
        let third = *chunk.get(2).unwrap_or(&0) as u32;
        let combined = (first << 16) | (second << 8) | third;
        out.push(TABLE[(combined >> 18) as usize & 63] as char);
        out.push(TABLE[(combined >> 12) as usize & 63] as char);
        out.push(if chunk.len() > 1 {
            TABLE[(combined >> 6) as usize & 63] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            TABLE[combined as usize & 63] as char
        } else {
            '='
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cover_hot_window_probes_then_freezes() {
        let mut cache = CoverCache::default();
        let t0 = Instant::now();
        assert!(cache.probe_due("a", t0), "新曲首抓");
        cache.record(Some("cover-a".to_string()), t0);
        assert!(
            !cache.probe_due("a", t0 + Duration::from_secs(1)),
            "热窗未到"
        );
        assert!(
            cache.probe_due("a", t0 + Duration::from_secs(2)),
            "成功后 2s 重抓"
        );
        cache.record(Some("cover-b".to_string()), t0 + Duration::from_secs(2));
        // 同曲切换为另一首：换槽清零（旧封面不残留），立即允许探测
        assert!(
            cache.probe_due("b", t0 + Duration::from_secs(3)),
            "新曲立即探测"
        );
        assert!(cache.data.is_none(), "新曲换槽清掉旧封面");
        cache.record(None, t0 + Duration::from_secs(3));
        assert!(
            !cache.probe_due("b", t0 + Duration::from_secs(17)),
            "抓空 15s 内不重试"
        );
        assert!(
            cache.probe_due("b", t0 + Duration::from_secs(18)),
            "抓空 15s 后重试"
        );
        for i in 0..MAX_PROBES - 1 {
            cache.record(
                Some(format!("cover-{i}")),
                t0 + Duration::from_secs(20 + i as u64 * 5),
            );
        }
        assert_eq!(cache.probes, MAX_PROBES);
        assert!(
            !cache.probe_due("b", t0 + Duration::from_secs(10_000)),
            "探测次数用尽后定格"
        );
    }

    #[test]
    fn slim_omits_repeated_cover_per_track() {
        *LAST_PUSH.lock().unwrap_or_else(|p| p.into_inner()) = None;
        let cover = "data:image/png;base64,AAA";
        let first = serde_json::json!({ "active": true, "title": "A", "cover": cover });
        assert_eq!(
            slim(&first)["cover"],
            serde_json::json!(cover),
            "首推带封面"
        );
        let next = serde_json::json!({
            "active": true, "title": "A", "positionMs": 500, "cover": cover
        });
        assert!(slim(&next).get("cover").is_none(), "同曲同封面省略");
        let other = serde_json::json!({ "active": true, "title": "B", "cover": cover });
        assert_eq!(
            slim(&other)["cover"],
            serde_json::json!(cover),
            "换曲带封面"
        );
        let bare = serde_json::json!({ "active": true, "title": "C", "cover": null });
        let out = slim(&bare);
        assert!(
            out.get("cover").is_some() && out["cover"].is_null(),
            "撤封面要下发一次"
        );
        assert!(slim(&bare).get("cover").is_none(), "之后不再重复");
        let inactive = serde_json::json!({ "active": false });
        assert_eq!(slim(&inactive), inactive, "无会话原样");
        // 无会话后同曲重新出现：视为新推送，带封面
        assert_eq!(slim(&other)["cover"], serde_json::json!(cover));
        assert_eq!(slim(&next)["positionMs"], serde_json::json!(500));
    }

    #[test]
    fn base64_matches_rfc4648_vectors() {
        assert_eq!(base64_encode(b""), "");
        assert_eq!(base64_encode(b"f"), "Zg==");
        assert_eq!(base64_encode(b"fo"), "Zm8=");
        assert_eq!(base64_encode(b"foo"), "Zm9v");
        assert_eq!(base64_encode(b"foob"), "Zm9vYg==");
        assert_eq!(base64_encode(b"fooba"), "Zm9vYmE=");
        assert_eq!(base64_encode(b"foobar"), "Zm9vYmFy");
    }
}
