use super::*;
use std::sync::atomic::{AtomicU32, Ordering};

const FIELDS: &[(&str, &str)] = &[
    ("label", "canvas-0-DISPLAY2"),
    ("monitor", r"\\.\DISPLAY2"),
    ("size", "1920x1080"),
    ("pos", "0,0"),
    ("reason", "entry not found"),
];

fn owned(fields: &[(&'static str, &'static str)]) -> Vec<(&'static str, String)> {
    fields
        .iter()
        .map(|(key, value)| (*key, (*value).to_string()))
        .collect()
}

fn scratch_dir(tag: &str) -> PathBuf {
    static SEQ: AtomicU32 = AtomicU32::new(0);
    let dir = std::env::temp_dir().join(format!(
        "canvaslet-logging-test-{}-{}-{tag}",
        std::process::id(),
        SEQ.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("创建临时目录");
    dir
}

#[test]
fn format_line_has_fixed_columns_and_escaped_fields() {
    let line = format_line(Level::Info, "canvas", "canvas.create", &owned(FIELDS), 0, 0);
    let prefix = format!(
        "1970-01-01 00:00:00.000  INFO   {:<20} canvas.create ",
        "[canvas]"
    );
    assert!(line.starts_with(&prefix), "列格式与示例一致：{line}");
    assert!(line.contains("label=canvas-0-DISPLAY2"), "{line}");
    assert!(line.contains(r#"monitor="\\\\.\\DISPLAY2""#), "{line}");
    assert!(line.contains("size=1920x1080"), "{line}");
    assert!(line.contains(r#"reason="entry not found""#), "{line}");
}

#[test]
fn timestamp_uses_local_offset_and_millis() {
    assert_eq!(
        format_timestamp(0, 0),
        "1970-01-01 00:00:00.000",
        "Unix epoch UTC"
    );
    assert_eq!(
        format_timestamp(0, 480),
        "1970-01-01 08:00:00.000",
        "东八区偏移"
    );
    assert_eq!(
        format_timestamp(1_700_000_000_123, 0),
        "2023-11-14 22:13:20.123",
        "毫秒精度"
    );
}

#[test]
fn field_escaping_folds_newlines_and_truncates() {
    let value = format_value("line1\nline2\t\"quoted\"\\tail");
    assert_eq!(value, r#""line1\nline2\t\"quoted\"\\tail""#);
    let long = "x".repeat(MAX_VALUE_CHARS + 20);
    let formatted = format_value(&long);
    assert!(formatted.ends_with("...\""), "{formatted}");
    assert_eq!(formatted.matches('x').count(), MAX_VALUE_CHARS);
}

#[test]
fn level_filter_keeps_higher_or_equal_priority() {
    assert!(should_log(Level::Error, Level::Info));
    assert!(should_log(Level::Info, Level::Info));
    assert!(!should_log(Level::Debug, Level::Info));
    assert!(should_log(Level::Debug, Level::Debug));
    assert!(!should_log(Level::Info, Level::Warn));
    assert_eq!(Level::parse("debug"), Some(Level::Debug));
    assert_eq!(Level::parse("verbose"), None);
}

#[test]
fn ring_keeps_latest_entries() {
    let mut buf = VecDeque::new();
    for i in 0..600 {
        push_ring(&mut buf, format!("line-{i}"));
    }
    assert_eq!(buf.len(), RING_CAPACITY);
    assert_eq!(buf.front().map(String::as_str), Some("line-100"));
    assert_eq!(buf.back().map(String::as_str), Some("line-599"));
}

#[test]
fn bootstrap_path_is_under_exe_dir() {
    assert_eq!(
        bootstrap_log_path(Path::new(r"C:\Apps\canvaslet")),
        PathBuf::from(r"C:\Apps\canvaslet\logs\canvaslet.log")
    );
}

#[test]
fn file_rotation_keeps_three_generations() {
    let dir = scratch_dir("rotate");
    let path = dir.join("canvaslet.log");
    let mut file = LogFile::open(&path, 40).expect("打开日志");
    for i in 0..5 {
        file.write_line(&format!("line-{i}-0123456789abcdef"))
            .expect("写入");
    }
    drop(file);
    assert!(path.is_file());
    assert!(dir.join("canvaslet.log.1").is_file());
    assert!(dir.join("canvaslet.log.2").is_file());
    assert!(!dir.join("canvaslet.log.3").exists());
}

#[test]
fn open_rotates_oversized_file_and_reports_unusable_dir() {
    let dir = scratch_dir("open");
    let path = dir.join("canvaslet.log");
    fs::write(&path, vec![b'a'; 100]).expect("写超限旧日志");
    let file = LogFile::open(&path, 40).expect("打开并轮换");
    drop(file);
    assert_eq!(fs::metadata(&path).unwrap().len(), 0, "新日志从空文件开始");
    assert_eq!(
        fs::metadata(dir.join("canvaslet.log.1")).unwrap().len(),
        100,
        "旧日志移到 .1"
    );

    let blocker = dir.join("blocker");
    fs::write(&blocker, "x").expect("写占位文件");
    let err = match LogFile::open(&blocker.join("child.log"), 40) {
        Ok(_) => panic!("目录不可用应报错"),
        Err(err) => err,
    };
    let text = io_error(&err);
    assert!(text.starts_with("io error (kind="), "{text}");
    assert!(text.is_ascii(), "错误文本不含本地化文案：{text}");
}
