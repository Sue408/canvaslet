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
    backup_path, config_candidates, find_config, find_config_with, load_with_backup,
    normalize_path, resolve_service_root,
};
#[allow(unused_imports)]
pub(crate) use resolve::resolve_set;
#[allow(unused_imports)]
pub(crate) use save::save_atomic;

use std::collections::BTreeMap;

const CONFIG_FILE_NAME: &str = "canvaslet.toml";
/// 上一份有效配置的备份后缀（与主文件同目录）：canvaslet.toml.bak
const BACKUP_SUFFIX: &str = ".bak";
const SCHEMA_VERSION: u32 = 1;

#[derive(Debug, serde::Deserialize)]
pub(crate) struct EngineConfig {
    pub(crate) schema_version: u32,
    pub(crate) canvas: Option<CanvasConfig>,
    /// 启动别名表（动作 launch 的白名单）：别名 → 目标（应用 / 文件夹 / URL）
    pub(crate) launcher: Option<BTreeMap<String, String>>,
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

/// 解析 + 版本校验（「先校验后应用」的校验；条目级解析失败在加载时按跳过处理）。
fn parse(text: &str) -> Result<EngineConfig, String> {
    let config: EngineConfig = toml::from_str(text).map_err(|err| err.to_string())?;
    if config.schema_version != SCHEMA_VERSION {
        return Err(format!(
            "不支持的 schema_version：{}（当前仅支持 {SCHEMA_VERSION}）",
            config.schema_version
        ));
    }
    Ok(config)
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
}
