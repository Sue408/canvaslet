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

#[test]
fn capability_grants_all_contract_commands() {
    let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let build_rs = fs::read_to_string(manifest_dir.join("build.rs")).expect("读取 build.rs");
    let declared = parse_item_list(&build_rs, "commands(&[", true);
    let capability = fs::read_to_string(manifest_dir.join("capabilities/canvas.json"))
        .expect("读取 capabilities/canvas.json");
    let json: serde_json::Value = serde_json::from_str(&capability).expect("合法 JSON");
    let permissions: Vec<String> = json["permissions"]
        .as_array()
        .expect("permissions 数组")
        .iter()
        .map(|value| value.as_str().expect("字符串权限").to_string())
        .collect();
    for command in &declared {
        let permission = format!("allow-{}", command.replace('_', "-"));
        assert!(
            permissions.contains(&permission),
            "capabilities/canvas.json 缺少 {permission}（对应命令 {command}）"
        );
    }
    assert_eq!(declared.len(), 7, "契约命令应为 7 个");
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
