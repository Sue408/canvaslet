//! 控制台日志：固定列日志行解析、500 条缓存与单调递增 seq。

use std::collections::VecDeque;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

use serde::Serialize;

const CACHE_LIMIT: usize = 500;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct LogEntry {
    pub(crate) seq: u64,
    pub(crate) time: String,
    pub(crate) level: String,
    pub(crate) module: String,
    pub(crate) text: String,
}

fn valid_timestamp(bytes: &[u8]) -> bool {
    if bytes.len() < 23 {
        return false;
    }
    let separators = [
        (4, b'-'),
        (7, b'-'),
        (10, b' '),
        (13, b':'),
        (16, b':'),
        (19, b'.'),
    ];
    for (index, expected) in separators {
        if bytes[index] != expected {
            return false;
        }
    }
    for (index, byte) in bytes.iter().enumerate().take(23) {
        if matches!(index, 4 | 7 | 10 | 13 | 16 | 19) {
            continue;
        }
        if !byte.is_ascii_digit() {
            return false;
        }
    }
    true
}

/// 固定列日志行 → LogEntry；不符合格式返回 None。
pub(crate) fn parse_line(seq: u64, line: &str) -> Option<LogEntry> {
    let bytes = line.as_bytes();
    if !valid_timestamp(bytes) {
        return None;
    }
    let time = line.get(11..23)?.to_string();
    let rest = line.get(23..)?.strip_prefix("  ")?;
    let level = rest.get(..5)?.trim();
    let level = match level {
        "ERROR" | "WARN" | "INFO" | "DEBUG" => level.to_string(),
        _ => return None,
    };
    let rest = rest.get(5..)?.strip_prefix("  ")?;
    let rest = rest.strip_prefix('[')?;
    let close = rest.find(']')?;
    let module = rest.get(..close)?;
    if module.is_empty() {
        return None;
    }
    let text = rest.get(close + 1..)?.trim_start();
    if text.is_empty() {
        return None;
    }
    Some(LogEntry {
        seq,
        time,
        level,
        module: module.to_string(),
        text: text.to_string(),
    })
}

#[derive(Default)]
pub(crate) struct LogStore {
    entries: Mutex<VecDeque<LogEntry>>,
    next_seq: AtomicU64,
}

impl LogStore {
    pub(crate) fn new() -> Self {
        Self {
            entries: Mutex::new(VecDeque::new()),
            next_seq: AtomicU64::new(1),
        }
    }

    /// 只把符合固定格式的行写入缓存；返回写入的条目。
    pub(crate) fn push_line(&self, line: &str) -> Option<LogEntry> {
        let mut entry = parse_line(0, line)?;
        entry.seq = self.next_seq.fetch_add(1, Ordering::Relaxed);
        let mut guard = self
            .entries
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if guard.len() >= CACHE_LIMIT {
            guard.pop_front();
        }
        guard.push_back(entry.clone());
        Some(entry)
    }

    #[allow(dead_code)]
    pub(crate) fn tail(&self, limit: usize) -> Vec<LogEntry> {
        let count = limit.min(CACHE_LIMIT);
        if count == 0 {
            return Vec::new();
        }
        let guard = self
            .entries
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let skip = guard.len().saturating_sub(count);
        guard.iter().skip(skip).cloned().collect()
    }

    #[allow(dead_code)]
    pub(crate) fn clear(&self) {
        self.entries
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(level: &str, module: &str, text: &str) -> String {
        format!("2027-01-01 15:04:05.123  {level:<5}  {module:<20} {text}")
    }

    #[test]
    fn parses_standard_formatted_line() {
        let formatted = line(
            "INFO",
            "[app]",
            r#"app.start version=0.1.0 reason="hello world""#,
        );
        let entry = parse_line(7, &formatted).expect("应能解析");
        assert_eq!(entry.seq, 7);
        assert_eq!(entry.time, "15:04:05.123");
        assert_eq!(entry.level, "INFO");
        assert_eq!(entry.module, "app");
        assert_eq!(
            entry.text,
            r#"app.start version=0.1.0 reason="hello world""#
        );
    }

    #[test]
    fn parses_all_levels_and_long_modules() {
        for level in ["ERROR", "WARN", "INFO", "DEBUG"] {
            let long = line(level, "[desktop.hotplug.long]", "event key=value");
            let entry = parse_line(1, &long).expect("应能解析");
            assert_eq!(entry.level, level);
            assert_eq!(entry.module, "desktop.hotplug.long");
            assert_eq!(entry.text, "event key=value");
        }
    }

    #[test]
    fn skips_malformed_lines() {
        assert!(parse_line(1, "").is_none());
        assert!(parse_line(1, "not a log line").is_none());
        assert!(
            parse_line(1, "2027-01-01 15:04:05.123  TRACE  [app] event").is_none(),
            "未知级别"
        );
        assert!(
            parse_line(1, "2027/01/01 15:04:05.123  INFO  [app] event").is_none(),
            "坏时间戳"
        );
        assert!(
            parse_line(1, "2027-01-01 15:04:05.123  INFO  app event").is_none(),
            "缺模块括号"
        );
        assert!(
            parse_line(1, "2027-01-01 15:04:05.123  INFO   [] event").is_none(),
            "空模块"
        );
        assert!(
            parse_line(1, "2027-01-01 15:04:05.123  INFO   [app] ").is_none(),
            "空事件"
        );
    }

    #[test]
    fn store_caps_cache_at_500_and_keeps_seq_monotonic() {
        let store = LogStore::new();
        for index in 0..520 {
            let entry = store
                .push_line(&line("INFO", "[app]", &format!("event n={index}")))
                .expect("应写入");
            assert_eq!(entry.seq, index + 1);
            assert!(store.push_line("garbage").is_none());
        }
        let tail = store.tail(500);
        assert_eq!(tail.len(), 500);
        assert_eq!(tail[0].seq, 21);
        assert_eq!(tail[499].seq, 520);
        assert_eq!(tail[0].text, "event n=20");
        assert_eq!(store.tail(10).len(), 10);
        assert_eq!(store.tail(10)[9].seq, 520);
        assert_eq!(store.tail(0).len(), 0);
        assert_eq!(store.tail(9999).len(), 500);
    }

    #[test]
    fn clear_keeps_seq_continuing() {
        let store = LogStore::new();
        store.push_line(&line("INFO", "[app]", "one"));
        store.push_line(&line("WARN", "[config]", "two"));
        assert_eq!(store.tail(10).len(), 2);
        store.clear();
        assert!(store.tail(10).is_empty());
        let next = store
            .push_line(&line("INFO", "[app]", "three"))
            .expect("清空后继续写入");
        assert_eq!(next.seq, 3);
        let tail = store.tail(10);
        assert_eq!(tail.len(), 1);
        assert_eq!(tail[0].seq, 3);
        assert_eq!(tail[0].text, "three");
    }
}
