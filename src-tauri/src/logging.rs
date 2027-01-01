//! 日志设施（L0 叶子）：时间戳 + 文件追加 + 内存环形缓冲 + 订阅者回调。
//!
//! 红线：零内部依赖——不认识 Tauri、不认识其他模块。
//! 界面推送（emit）由组合根通过 `attach_sink` 注册，方向保持单向。

use std::sync::{Mutex, OnceLock};
use std::time::Instant;

const RING_CAPACITY: usize = 500;

type Sink = Box<dyn Fn(&str) + Send + Sync>;

/// 进程启动时刻（日志相对时间戳的零点）。
pub(crate) static START: OnceLock<Instant> = OnceLock::new();
static LOG: Mutex<Vec<String>> = Mutex::new(Vec::new());
static SINK: OnceLock<Sink> = OnceLock::new();
/// 常驻日志文件句柄（懒开、进程退出随进程回收）。
///
/// **故意不套 `BufWriter`**：日志文件是排障取证的一等通道，缓冲意味着崩溃时丢掉
/// 最想看的那几行，省下的那一次 write 不值这个价。
#[cfg(not(test))]
static FILE: Mutex<Option<std::fs::File>> = Mutex::new(None);

/// 注册日志订阅者（组合根在 setup 时调用；用于把日志推给界面）。
pub(crate) fn attach_sink(sink: Sink) {
    let _ = SINK.set(sink);
}

/// 取一份日志快照（界面用）。
pub(crate) fn snapshot() -> Vec<String> {
    LOG.lock().map(|buf| buf.clone()).unwrap_or_default()
}

/// 清空内存缓冲（不清文件）。
pub(crate) fn clear() {
    if let Ok(mut buf) = LOG.lock() {
        buf.clear();
    }
}

/// 日志文件路径（当前先用临时目录的简单路径；固定目录 / 轮换留到产品化步骤）。
#[cfg_attr(test, allow(dead_code))]
pub(crate) fn log_path() -> std::path::PathBuf {
    std::env::temp_dir().join("canvaslet.log")
}

fn format_line(elapsed_secs: f64, msg: &str) -> String {
    format!("[{elapsed_secs:>8.3}s] {msg}")
}

fn push_ring(buf: &mut Vec<String>, line: String) {
    buf.push(line);
    if buf.len() > RING_CAPACITY {
        buf.remove(0);
    }
}

pub(crate) fn log(msg: impl AsRef<str>) {
    let start = *START.get_or_init(Instant::now);
    let line = format_line(start.elapsed().as_secs_f64(), msg.as_ref());

    if let Ok(mut buf) = LOG.lock() {
        push_ring(&mut buf, line.clone());
    }
    // 单测不出声：%TEMP% 的实机日志只属于实机运行，测试不得污染取证通道。
    #[cfg(not(test))]
    {
        write_file(&line);
        if let Some(sink) = SINK.get() {
            sink(&line);
        }
    }
}

/// 追加一行到日志文件（句柄常驻，首行时懒开）。
#[cfg(not(test))]
fn write_file(line: &str) {
    let mut guard = FILE.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    if guard.is_none() {
        *guard = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(log_path())
            .ok();
    }
    if let Some(file) = guard.as_mut() {
        use std::io::Write;
        let _ = writeln!(file, "{line}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn format_line_has_elapsed_prefix() {
        assert_eq!(
            format_line(1.23456, "[demo] hello"),
            "[   1.235s] [demo] hello"
        );
        assert_eq!(format_line(0.0, "x"), "[   0.000s] x");
    }

    #[test]
    fn ring_keeps_latest_entries() {
        let mut buf = Vec::new();
        for i in 0..600 {
            push_ring(&mut buf, format!("line-{i}"));
        }
        assert_eq!(buf.len(), RING_CAPACITY);
        assert_eq!(buf.first().map(String::as_str), Some("line-100"));
        assert_eq!(buf.last().map(String::as_str), Some("line-599"));
    }
}
