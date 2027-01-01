//! 防呆测试（仅测试构建）：命令清单 / 能力集同步 + 话题名传输安全。

use std::fs;
use std::path::Path;

/// 从 `marker`（如 `commands(&[`）到下一个 `]` 之间提取列表项。
fn parse_item_list(text: &str, marker: &str, strip_quotes: bool) -> Vec<String> {
    let start = text
        .find(marker)
        .unwrap_or_else(|| panic!("源码里找不到标记：{marker}"))
        + marker.len();
    let rest = &text[start..];
    let end = rest
        .find(']')
        .unwrap_or_else(|| panic!("标记 {marker} 之后找不到列表结尾 ]"));
    let mut items = Vec::new();
    for line in rest[..end].lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with("//") {
            continue;
        }
        let item = line.trim_end_matches(',').trim();
        let item = if strip_quotes {
            item.trim_matches('"')
        } else {
            item.rsplit("::").next().unwrap_or(item)
        };
        items.push(item.to_string());
    }
    items
}

#[test]
fn command_manifest_matches_handler() {
    let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let build_rs = fs::read_to_string(manifest_dir.join("build.rs")).expect("读取 build.rs");
    let lib_rs = fs::read_to_string(manifest_dir.join("src/lib.rs")).expect("读取 lib.rs");

    let mut declared = parse_item_list(&build_rs, "commands(&[", true);
    let mut handled = parse_item_list(&lib_rs, "generate_handler![", false);
    declared.sort();
    handled.sort();
    assert_eq!(
        declared, handled,
        "build.rs 命令清单与 generate_handler! 不一致（两处必须同步）"
    );
}

fn declared_commands() -> Vec<String> {
    let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let build_rs = fs::read_to_string(manifest_dir.join("build.rs")).expect("读取 build.rs");
    parse_item_list(&build_rs, "commands(&[", true)
}

fn capability(name: &str) -> serde_json::Value {
    let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let text = fs::read_to_string(manifest_dir.join("capabilities").join(name))
        .unwrap_or_else(|err| panic!("读取 capabilities/{name}: {err}"));
    serde_json::from_str(&text).expect("合法 JSON")
}

fn permission_names(json: &serde_json::Value) -> Vec<String> {
    json["permissions"]
        .as_array()
        .expect("permissions 数组")
        .iter()
        .map(|value| value.as_str().expect("字符串权限").to_string())
        .collect()
}

#[test]
fn capability_grants_each_windows_own_commands() {
    let declared = declared_commands();
    let mut canvas_commands: Vec<String> = declared
        .iter()
        .filter(|name| name.starts_with("canvaslet_"))
        .cloned()
        .collect();
    let mut console_commands: Vec<String> = declared
        .iter()
        .filter(|name| name.starts_with("console_"))
        .cloned()
        .collect();
    canvas_commands.sort();
    console_commands.sort();
    assert_eq!(canvas_commands.len(), 7, "canvas 契约命令应为 7 个");
    assert_eq!(console_commands.len(), 12, "控制台命令应为 12 个");
    assert_eq!(declared.len(), 19, "应用命令总数应为 19 个");

    let canvas = capability("canvas.json");
    let canvas_permissions = permission_names(&canvas);
    for command in &canvas_commands {
        let permission = format!("allow-{}", command.replace('_', "-"));
        assert!(
            canvas_permissions.contains(&permission),
            "capabilities/canvas.json 缺少 {permission}（对应命令 {command}）"
        );
    }
    assert!(
        canvas_permissions
            .iter()
            .all(|permission| !permission.starts_with("allow-console-")),
        "canvas.json 不得包含 console 命令权限"
    );

    let console = capability("console.json");
    let windows: Vec<&str> = console["windows"]
        .as_array()
        .expect("windows 数组")
        .iter()
        .map(|value| value.as_str().expect("window label"))
        .collect();
    assert_eq!(windows, vec!["console"], "console.json 只授予 console 窗口");
    let console_permissions = permission_names(&console);
    for command in &console_commands {
        let permission = format!("allow-{}", command.replace('_', "-"));
        assert!(
            console_permissions.contains(&permission),
            "capabilities/console.json 缺少 {permission}（对应命令 {command}）"
        );
    }
    assert!(
        console_permissions
            .iter()
            .all(|permission| !permission.starts_with("allow-canvaslet-")),
        "console.json 不得包含 canvaslet 契约命令权限"
    );
}

#[test]
fn console_error_codes_match_frontend_contract() {
    let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let contract = fs::read_to_string(manifest_dir.join("../src/console/api/contract.ts"))
        .expect("读取前端 contract.ts");
    let start = contract
        .find("export const ERROR_CODES = [")
        .expect("找到 ERROR_CODES")
        + "export const ERROR_CODES = [".len();
    let rest = &contract[start..];
    let end = rest.find("] as const").expect("找到 ERROR_CODES 结尾");
    let mut frontend: Vec<String> = rest[..end]
        .split(',')
        .map(|item| item.trim().trim_matches('"').to_string())
        .filter(|item| !item.is_empty() && item != "unknown")
        .collect();
    let mut backend: Vec<String> = crate::console::ERROR_CODES
        .iter()
        .map(|code| code.to_string())
        .collect();
    frontend.sort();
    backend.sort();
    assert_eq!(
        frontend, backend,
        "前端契约错误 code（除 unknown 兜底）必须与后端 ERROR_CODES 一致"
    );
}

#[test]
fn canvas_capability_grants_all_contract_commands() {
    let declared = declared_commands();
    let capability = capability("canvas.json");
    let permissions = permission_names(&capability);
    for command in &declared {
        if !command.starts_with("canvaslet_") {
            continue;
        }
        let permission = format!("allow-{}", command.replace('_', "-"));
        assert!(
            permissions.contains(&permission),
            "capabilities/canvas.json 缺少 {permission}（对应命令 {command}）"
        );
    }
}

#[test]
fn topic_names_are_transport_safe() {
    for topic in crate::data::TOPICS {
        let name = topic.name;
        assert!(!name.is_empty(), "话题名不得为空");
        assert!(
            !name.starts_with('-') && !name.ends_with('-'),
            "话题名不得以 - 开头 / 结尾：{name}"
        );
        assert!(
            name.chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-'),
            "话题名必须是 [a-z0-9-] 字符集：{name}"
        );
    }
    let names: Vec<&str> = crate::data::TOPICS.iter().map(|topic| topic.name).collect();
    assert_eq!(
        names,
        vec!["time", "screen", "media", "audio", "system", "almanac"],
        "六话题注册表"
    );
}
