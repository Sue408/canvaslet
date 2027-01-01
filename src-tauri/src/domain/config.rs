//! 引擎配置（领域纯逻辑）：canvaslet.toml 的解析 / 发现 / 回退 / 原子写 / 文本编辑。
//!
//! 红线：不 import tauri / canvas / windows；改配置格式只动这里。
//! 配置对象由调用方持有，本模块没有全局单例。

mod edit;
mod path;
mod resolve;
mod save;

#[allow(unused_imports)]
pub(crate) use edit::{
    edit_binding, remove_binding, retarget_binding, screens_len, upsert_binding,
};
#[allow(unused_imports)]
pub(crate) use path::{
    LoadOutcome, discover_config_with, load_with_fallback, normalize_path, resolve_service_root,
};
#[allow(unused_imports)]
pub(crate) use resolve::resolve_set;
#[allow(unused_imports)]
pub(crate) use save::save_atomic;

use std::collections::BTreeMap;
use std::path::Path;

const CONFIG_FILE_NAME: &str = "canvaslet.toml";
/// 上一份有效配置的备份后缀（与主文件同目录）：canvaslet.toml.bak
const BACKUP_SUFFIX: &str = ".bak";
const SCHEMA_VERSION: u32 = 1;
/// `[log].file` 缺省值（相对配置文件所在目录）。
pub(crate) const DEFAULT_LOG_FILE: &str = "logs/canvaslet.log";

#[derive(Debug, serde::Deserialize)]
pub(crate) struct EngineConfig {
    pub(crate) schema_version: u32,
    pub(crate) canvas: Option<CanvasConfig>,
    /// 日志段（可选增量；缺省 level=info、file=logs/canvaslet.log）
    pub(crate) log: Option<LogConfig>,
    /// 启动别名表（动作 launch 的白名单）：别名 → 目标（应用 / 文件夹 / URL）
    pub(crate) launcher: Option<BTreeMap<String, String>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum LogLevel {
    Error,
    Warn,
    #[default]
    Info,
    Debug,
}

#[derive(Debug, Clone, serde::Deserialize)]
pub(crate) struct LogConfig {
    #[serde(default)]
    pub(crate) level: LogLevel,
    #[serde(default = "default_log_file")]
    pub(crate) file: String,
}

impl Default for LogConfig {
    fn default() -> Self {
        Self {
            level: LogLevel::Info,
            file: default_log_file(),
        }
    }
}

fn default_log_file() -> String {
    DEFAULT_LOG_FILE.to_string()
}

#[derive(Debug, serde::Deserialize)]
pub(crate) struct CanvasConfig {
    /// 画布整窗穿透：true = 鼠标永远穿过画布落到桌面；调试组件交互时置 false
    #[serde(default = "default_true")]
    pub(crate) click_through: bool,
    /// 组件集服务根（相对配置文件目录；缺省 = 配置目录本身）。
    pub(crate) root: Option<String>,
    /// 屏幕绑定表：每块屏认领第一条命中的绑定（先命中先用）
    #[serde(default)]
    pub(crate) screens: Vec<ScreenEntry>,
}

#[derive(Debug, serde::Deserialize)]
pub(crate) struct ScreenEntry {
    /// 屏幕选择器：primary / secondary / id:<身份> / 编号（\\.\DISPLAYn 的 n）/ *
    pub(crate) target: String,
    /// 组件集入口：相对服务根（[canvas].root）的 HTML，或 http(s) 开发服务器 URL
    pub(crate) set: String,
}

fn default_true() -> bool {
    true
}

/// 稳定英文的 IO 错误描述（避免系统本地化文案进入错误原因 / 日志）。
pub(crate) fn io_error(err: &std::io::Error) -> String {
    match err.raw_os_error() {
        Some(code) => format!("io error (kind={:?}, os={code})", err.kind()),
        None => format!("io error (kind={:?})", err.kind()),
    }
}

/// 解析 + 版本校验（「先校验后应用」的校验）。
pub(crate) fn parse(text: &str) -> Result<EngineConfig, String> {
    let config: EngineConfig = toml::from_str(text).map_err(|err| err.to_string())?;
    if config.schema_version != SCHEMA_VERSION {
        return Err(format!(
            "unsupported schema_version: {} (supported: {SCHEMA_VERSION})",
            config.schema_version
        ));
    }
    if let Some(log) = &config.log {
        validate_log_file(&log.file)?;
    }
    Ok(config)
}

/// `[log].file` 必须是配置目录内的相对路径（不允许绝对路径 / 盘符 / `..`）。
fn validate_log_file(raw: &str) -> Result<(), String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("log.file must not be empty".to_string());
    }
    let path = Path::new(trimmed);
    if path.is_absolute()
        || path
            .components()
            .any(|component| !matches!(component, std::path::Component::Normal(_)))
    {
        return Err(format!(
            "log.file must be a relative path inside the config directory: {raw}"
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const GOOD: &str = "\
schema_version = 1

[canvas]
click_through = false

[[canvas.screens]]
target = \"primary\"
set = \"sets/hello/index.html\"
";
    const WITH_LAUNCHER: &str = "\
schema_version = 1

[launcher]
notepad = \"notepad.exe\"
project = \"C:/tools/notes.exe\"

[canvas]
click_through = true
";

    #[test]
    fn parse_accepts_good_and_rejects_broken() {
        let config = parse(GOOD).expect("合法配置应可解析");
        assert_eq!(config.schema_version, 1);
        let canvas = config.canvas.expect("[canvas] 存在");
        assert!(!canvas.click_through);
        assert_eq!(canvas.screens.len(), 1);
        assert_eq!(canvas.screens[0].target, "primary");

        assert!(parse("[[canvas.screens]\ntarget =").is_err());
    }

    #[test]
    fn parse_requires_current_schema_version() {
        assert!(parse("").is_err(), "缺少 schema_version 应拒绝");
        assert!(
            parse("[canvas]\nclick_through = true\n").is_err(),
            "缺少 schema_version 应拒绝"
        );
        let unsupported = parse("schema_version = 2\n").expect_err("不支持的版本应拒绝");
        assert!(unsupported.contains("schema_version"), "{unsupported}");
        assert!(parse("schema_version = 1\n").is_ok(), "最小合法配置");
    }

    #[test]
    fn launcher_table_parses() {
        let config = parse(WITH_LAUNCHER).expect("应能解析 [launcher] 表");
        let map = config.launcher.expect("launcher 表存在");
        assert_eq!(map.get("notepad").map(String::as_str), Some("notepad.exe"));
        assert_eq!(
            map.get("project").map(String::as_str),
            Some("C:/tools/notes.exe")
        );
        assert_eq!(map.len(), 2);
    }

    #[test]
    fn canvas_root_field_parses() {
        let config = parse("schema_version = 1\n\n[canvas]\nroot = \"../..\"\n")
            .expect("应能解析 root 字段");
        assert_eq!(config.canvas.unwrap().root.as_deref(), Some("../.."));
    }

    #[test]
    fn log_section_defaults_and_valid_levels() {
        let config = parse("schema_version = 1\n").expect("无 [log] 也应合法");
        assert!(config.log.is_none());

        let config = parse("schema_version = 1\n[log]\n").expect("空 [log] 用默认值");
        let log = config.log.expect("[log] 存在");
        assert_eq!(log.level, LogLevel::Info);
        assert_eq!(log.file, DEFAULT_LOG_FILE);

        for (raw, expected) in [
            ("error", LogLevel::Error),
            ("warn", LogLevel::Warn),
            ("info", LogLevel::Info),
            ("debug", LogLevel::Debug),
        ] {
            let text =
                format!("schema_version = 1\n[log]\nlevel = \"{raw}\"\nfile = \"logs/app.log\"\n");
            let log = parse(&text).expect("合法级别").log.expect("[log] 存在");
            assert_eq!(log.level, expected);
            assert_eq!(log.file, "logs/app.log");
        }
    }

    #[test]
    fn log_section_rejects_bad_level_and_file() {
        assert!(
            parse("schema_version = 1\n[log]\nlevel = \"verbose\"\n").is_err(),
            "未知级别应拒绝"
        );
        for file in [
            "",
            "   ",
            "/abs/canvaslet.log",
            r"C:\logs\app.log",
            "../app.log",
        ] {
            let text = format!(
                "schema_version = 1\n[log]\nfile = \"{}\"\n",
                file.replace('\\', "\\\\")
            );
            assert!(parse(&text).is_err(), "非法 file 应拒绝：{file}");
        }
        assert!(
            parse("schema_version = 1\n[log]\nfile = \"logs/nested/app.log\"\n").is_ok(),
            "合法相对路径"
        );
    }
}
