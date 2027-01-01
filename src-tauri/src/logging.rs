//! 日志设施（L0 叶子）：英文结构化单行日志 + 文件轮换 + 环形缓冲 + 订阅者回调。
//!
//! 红线：零内部依赖——不认识 Tauri / config / 其他模块；本地时间偏移由组合根传入。
//! 两段式初始化：配置读取前用 bootstrap 默认路径，读取后按 `[log]` 重配 sink。

use std::collections::VecDeque;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

const RING_CAPACITY: usize = 500;
const MAX_VALUE_CHARS: usize = 512;
/// 固定轮换策略：单文件 2 MB，保留 3 份（当前 + .1 + .2）。
#[cfg_attr(test, allow(dead_code))]
const MAX_FILE_BYTES: u64 = 2 * 1024 * 1024;
const LEVEL_WIDTH: usize = 5;
const MODULE_WIDTH: usize = 20;

/// 日志级别：Error < Warn < Info < Debug；过滤规则是 `level <= 当前上限`。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Level {
    Error,
    Warn,
    Info,
    Debug,
}

impl Level {
    pub(crate) fn parse(raw: &str) -> Option<Self> {
        match raw.trim() {
            "error" => Some(Self::Error),
            "warn" => Some(Self::Warn),
            "info" => Some(Self::Info),
            "debug" => Some(Self::Debug),
            _ => None,
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Error => "ERROR",
            Self::Warn => "WARN",
            Self::Info => "INFO",
            Self::Debug => "DEBUG",
        }
    }

    pub(crate) fn key(self) -> &'static str {
        match self {
            Self::Error => "error",
            Self::Warn => "warn",
            Self::Info => "info",
            Self::Debug => "debug",
        }
    }
}

/// `active` 是否通过 `max` 过滤。
fn should_log(active: Level, max: Level) -> bool {
    active <= max
}

/// 一条待写日志的构造器。
pub(crate) struct Event<'a> {
    level: Level,
    module: &'a str,
    event: &'a str,
    fields: Vec<(&'a str, String)>,
}

impl<'a> Event<'a> {
    pub(crate) fn field(mut self, key: &'a str, value: impl std::fmt::Display) -> Self {
        self.fields.push((key, value.to_string()));
        self
    }

    pub(crate) fn emit(self) {
        emit_event(self.level, self.module, self.event, &self.fields);
    }
}

pub(crate) fn error<'a>(module: &'a str, event: &'a str) -> Event<'a> {
    Event {
        level: Level::Error,
        module,
        event,
        fields: Vec::new(),
    }
}

pub(crate) fn warn<'a>(module: &'a str, event: &'a str) -> Event<'a> {
    Event {
        level: Level::Warn,
        module,
        event,
        fields: Vec::new(),
    }
}

pub(crate) fn info<'a>(module: &'a str, event: &'a str) -> Event<'a> {
    Event {
        level: Level::Info,
        module,
        event,
        fields: Vec::new(),
    }
}

pub(crate) fn debug<'a>(module: &'a str, event: &'a str) -> Event<'a> {
    Event {
        level: Level::Debug,
        module,
        event,
        fields: Vec::new(),
    }
}

/// 稳定英文错误文本：不把 Windows 本地化系统消息带进日志。
pub(crate) fn io_error(err: &std::io::Error) -> String {
    match err.raw_os_error() {
        Some(code) => format!("io error (kind={:?}, os={code})", err.kind()),
        None => format!("io error (kind={:?})", err.kind()),
    }
}

struct LogState {
    level: Level,
    offset_min: i32,
    ring: VecDeque<String>,
    target_path: PathBuf,
    #[cfg(not(test))]
    file: Option<LogFile>,
}

impl Default for LogState {
    fn default() -> Self {
        Self {
            level: Level::Info,
            offset_min: 0,
            ring: VecDeque::with_capacity(RING_CAPACITY),
            target_path: PathBuf::new(),
            #[cfg(not(test))]
            file: None,
        }
    }
}

static STATE: OnceLock<Mutex<LogState>> = OnceLock::new();
type Sink = Box<dyn Fn(&str) + Send + Sync>;
static SINK: OnceLock<Sink> = OnceLock::new();

fn state() -> MutexGuard<'static, LogState> {
    let lock = STATE.get_or_init(|| Mutex::new(LogState::default()));
    lock.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// bootstrap 默认日志路径：`<exe 目录>/logs/canvaslet.log`。
pub(crate) fn bootstrap_log_path(dir: &Path) -> PathBuf {
    dir.join("logs").join("canvaslet.log")
}

/// 注册日志订阅者（界面推送；控制台落地时由组合根调用）。
pub(crate) fn attach_sink(sink: Sink) {
    let _ = SINK.set(sink);
}

/// 取一份日志快照（控制台日志面板读取）。
pub(crate) fn snapshot() -> Vec<String> {
    state().ring.iter().cloned().collect()
}

/// 清空内存缓冲（不清文件；控制台清屏用）。
#[allow(dead_code)]
pub(crate) fn clear() {
    state().ring.clear();
}

/// 当前生效的日志目标路径与级别（配置失败时路径仍保留目标文件）。
pub(crate) fn current_target() -> (PathBuf, &'static str) {
    let guard = state();
    (guard.target_path.clone(), guard.level.key())
}

/// 第一阶段：配置读取前的 bootstrap 日志（level=info，路径由组合根给出）。
pub(crate) fn init_bootstrap(path: &Path, offset_min: i32) {
    configure(Level::Info, path, offset_min);
}

/// 第二阶段：按 `[log]` 重配级别与文件 sink；文件打开失败只报 ERROR，不崩。
pub(crate) fn configure(level: Level, path: &Path, offset_min: i32) {
    let effective = effective_level(level);
    #[cfg(not(test))]
    {
        let previous = {
            let mut guard = state();
            guard.level = effective;
            guard.offset_min = offset_min;
            guard.target_path = path.to_path_buf();
            guard.file.take()
        };
        drop(previous);
        match LogFile::open(path, MAX_FILE_BYTES) {
            Ok(file) => state().file = Some(file),
            Err(err) => {
                let line = format_line(
                    Level::Error,
                    "logging",
                    "log.open_failed",
                    &[
                        ("path", path.display().to_string()),
                        ("reason", io_error(&err)),
                    ],
                    now_epoch_ms(),
                    offset_min,
                );
                record_stderr_ring(&line);
            }
        }
    }
    #[cfg(test)]
    {
        let mut guard = state();
        guard.level = effective;
        guard.offset_min = offset_min;
        guard.target_path = path.to_path_buf();
    }
}

fn effective_level(configured: Level) -> Level {
    match std::env::var("CANVASLET_LOG") {
        Ok(raw) => match Level::parse(&raw) {
            Some(level) => level,
            None => {
                eprintln!("[logging] invalid CANVASLET_LOG value: {raw}");
                configured
            }
        },
        Err(_) => configured,
    }
}

fn emit_event(level: Level, module: &str, event: &str, fields: &[(&str, String)]) {
    let mut guard = state();
    if !should_log(level, guard.level) {
        return;
    }
    let line = format_line(
        level,
        module,
        event,
        fields,
        now_epoch_ms(),
        guard.offset_min,
    );
    push_ring(&mut guard.ring, line.clone());
    #[cfg(not(test))]
    if let Some(file) = guard.file.as_mut()
        && let Err(err) = file.write_line(&line)
    {
        let path = file.path.display().to_string();
        let reason = io_error(&err);
        guard.file = None;
        drop(guard);
        eprintln!("[logging] log.write_failed path={path} reason=\"{reason}\"");
        emit_sink(&line);
        return;
    }
    drop(guard);
    emit_sink(&line);
}

fn emit_sink(line: &str) {
    #[cfg(not(test))]
    if let Some(sink) = SINK.get() {
        sink(line);
    }
    #[cfg(test)]
    let _ = line;
}

#[cfg_attr(test, allow(dead_code))]
fn record_stderr_ring(line: &str) {
    eprintln!("{line}");
    let mut guard = state();
    push_ring(&mut guard.ring, line.to_string());
}

fn push_ring(buf: &mut VecDeque<String>, line: String) {
    if buf.len() >= RING_CAPACITY {
        buf.pop_front();
    }
    buf.push_back(line);
}

fn now_epoch_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("system clock before unix epoch")
        .as_millis() as i64
}

fn format_line(
    level: Level,
    module: &str,
    event: &str,
    fields: &[(&str, String)],
    epoch_ms: i64,
    offset_min: i32,
) -> String {
    let timestamp = format_timestamp(epoch_ms, offset_min);
    let module_col = format!("[{module}]");
    let mut line = format!(
        "{timestamp}  {:<LEVEL_WIDTH$}  {:<MODULE_WIDTH$} {}",
        level.label(),
        module_col,
        sanitize_plain(event)
    );
    for (key, value) in fields {
        line.push(' ');
        line.push_str(key);
        line.push('=');
        line.push_str(&format_value(value));
    }
    line
}

fn sanitize_plain(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        match ch {
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c.is_control() => out.push(' '),
            c => out.push(c),
        }
    }
    out
}

/// 字段值格式化：安全字符直接写，其余加双引号并转义；超长截断。
fn format_value(raw: &str) -> String {
    let total_chars = raw.chars().count();
    let truncated = total_chars > MAX_VALUE_CHARS;
    let limited: String = raw.chars().take(MAX_VALUE_CHARS).collect();
    let safe = !limited.is_empty()
        && limited
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | '/' | ','));
    if safe && !truncated {
        return limited;
    }
    let mut out = String::with_capacity(limited.len() + 8);
    out.push('"');
    for ch in limited.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c.is_control() => out.push_str(&format!("\\u{{{:x}}}", c as u32)),
            c => out.push(c),
        }
    }
    if truncated {
        out.push_str("...");
    }
    out.push('"');
    out
}

fn format_timestamp(epoch_ms: i64, offset_min: i32) -> String {
    let local_ms = epoch_ms + offset_min as i64 * 60_000;
    let days = local_ms.div_euclid(86_400_000);
    let ms_of_day = local_ms.rem_euclid(86_400_000);
    let (year, month, day) = civil_from_days(days);
    let hour = ms_of_day / 3_600_000;
    let minute = (ms_of_day % 3_600_000) / 60_000;
    let second = (ms_of_day % 60_000) / 1_000;
    let millis = ms_of_day % 1_000;
    format!("{year:04}-{month:02}-{day:02} {hour:02}:{minute:02}:{second:02}.{millis:03}")
}

/// 自 1970-01-01 起的天数 → 公历（Howard Hinnant 算法）。
fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (if m <= 2 { y + 1 } else { y }, m, d)
}

struct LogFile {
    path: PathBuf,
    file: Option<File>,
    size: u64,
    max_bytes: u64,
}

impl LogFile {
    fn open(path: &Path, max_bytes: u64) -> io::Result<Self> {
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            fs::create_dir_all(parent)?;
        }
        let existing = fs::metadata(path).map(|meta| meta.len()).unwrap_or(0);
        let (file, size) = if existing >= max_bytes {
            (rotate_replace(path)?, 0)
        } else {
            let file = OpenOptions::new().create(true).append(true).open(path)?;
            (file, existing)
        };
        Ok(Self {
            path: path.to_path_buf(),
            file: Some(file),
            size,
            max_bytes,
        })
    }

    fn write_line(&mut self, line: &str) -> io::Result<()> {
        if self.size >= self.max_bytes {
            self.file.take();
            self.file = Some(rotate_replace(&self.path)?);
            self.size = 0;
        }
        let file = self.file.as_mut().expect("log file is open");
        let bytes = line.len() as u64 + 1;
        file.write_all(line.as_bytes())?;
        file.write_all(
            b"
",
        )?;
        file.flush()?;
        self.size += bytes;
        Ok(())
    }
}

fn rotate_replace(path: &Path) -> io::Result<File> {
    let backup1 = with_suffix(path, ".1");
    let backup2 = with_suffix(path, ".2");
    match fs::remove_file(&backup2) {
        Ok(()) => {}
        Err(err) if err.kind() == io::ErrorKind::NotFound => {}
        Err(err) => return Err(err),
    }
    match fs::rename(&backup1, &backup2) {
        Ok(()) => {}
        Err(err) if err.kind() == io::ErrorKind::NotFound => {}
        Err(err) => return Err(err),
    }
    if path.exists() {
        fs::rename(path, &backup1)?;
    }
    OpenOptions::new().create(true).append(true).open(path)
}

fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_os_string();
    name.push(suffix);
    PathBuf::from(name)
}

#[cfg(test)]
#[path = "logging_tests.rs"]
mod tests;
