use super::*;
use crate::domain::binding::{Entry, Selector};
use crate::domain::config::screens_len;

const CONFIG: &str = r#"# 顶部注释（必须保留）
schema_version = 1

[canvas]
click_through = true

# 主屏
[[canvas.screens]]
target = "primary"
set = "sets/epoch/index.html"

[[canvas.screens]]
target = "id:S2"
set = "sets/storm/index.html"

[[canvas.screens]]
target = "id:OLD"
set = "sets/graph/index.html"
"#;

fn monitor(number: u32, primary: bool, id: Option<&str>) -> MonitorMeta {
    MonitorMeta {
        name: format!(r"\\.\DISPLAY{number}"),
        number: Some(number),
        primary,
        position: (0, 0),
        size: (1920, 1080),
        scale: 1.0,
        id: id.map(str::to_string),
        friendly: None,
    }
}

fn ready(target: &str, set: &str) -> Binding {
    Binding {
        raw_target: target.to_string(),
        selector: Selector::parse(target).expect("selector"),
        entry: Entry::Ready(url::Url::parse("http://localhost/index.html").expect("url")),
        set_display: set.to_string(),
    }
}

fn library(names: &[&str]) -> Vec<LibraryItem> {
    let mut items: Vec<LibraryItem> = names
        .iter()
        .map(|name| LibraryItem {
            name: name.to_string(),
            entry: format!("sets/{name}/index.html"),
            updated_at: 0,
        })
        .collect();
    items.sort_by(|a, b| a.name.cmp(&b.name));
    items
}

fn entry_set(text: &str, index: usize) -> String {
    let parsed = config::parse(text).expect("parsed config");
    parsed.canvas.expect("canvas").screens[index].set.clone()
}

fn screen_targets(text: &str) -> Vec<String> {
    let parsed = config::parse(text).expect("parsed config");
    parsed
        .canvas
        .expect("canvas")
        .screens
        .iter()
        .map(|screen| screen.target.clone())
        .collect()
}

fn code(err: ConsoleError) -> &'static str {
    err.code
}

#[test]
fn set_screen_set_edits_exclusive_primary_and_id_rules() {
    let monitors = vec![monitor(1, true, Some("P1")), monitor(2, false, Some("S2"))];
    let bindings = vec![
        ready("primary", "sets/epoch/index.html"),
        ready("id:S2", "sets/storm/index.html"),
        ready("id:OLD", "sets/graph/index.html"),
    ];
    let lib = library(&["epoch", "storm", "graph", "minimal"]);

    let edited = plan_screen_set(
        CONFIG,
        &bindings,
        &monitors,
        &monitors[0].name,
        "sets/minimal/index.html",
        &lib,
    )
    .expect("主屏专属规则应编辑");
    assert_eq!(entry_set(&edited, 0), "sets/minimal/index.html");
    assert_eq!(entry_set(&edited, 1), "sets/storm/index.html");
    assert_eq!(screens_len(&edited).unwrap(), 3);
    assert!(edited.contains("# 顶部注释（必须保留）"));
    assert!(edited.contains("# 主屏"));

    let edited_id = plan_screen_set(
        CONFIG,
        &bindings,
        &monitors,
        &monitors[1].name,
        "sets/minimal/index.html",
        &lib,
    )
    .expect("id 专属规则应编辑");
    assert_eq!(entry_set(&edited_id, 1), "sets/minimal/index.html");
    assert_eq!(screens_len(&edited_id).unwrap(), 3);
    assert_eq!(
        screen_targets(&edited_id),
        vec!["primary", "id:S2", "id:OLD"]
    );
}

#[test]
fn set_screen_set_upserts_after_primary_for_shared_rules() {
    let shared = r#"# 注释
schema_version = 1

[canvas]
click_through = true

[[canvas.screens]]
target = "primary"
set = "sets/epoch/index.html"

[[canvas.screens]]
target = "secondary"
set = "sets/storm/index.html"
"#;
    let monitors = vec![monitor(1, true, Some("P1")), monitor(2, false, Some("S2"))];
    let bindings = vec![
        ready("primary", "sets/epoch/index.html"),
        ready("secondary", "sets/storm/index.html"),
    ];
    let lib = library(&["epoch", "storm", "minimal"]);
    let edited = plan_screen_set(
        shared,
        &bindings,
        &monitors,
        &monitors[1].name,
        "sets/minimal/index.html",
        &lib,
    )
    .expect("共享规则应 upsert id:");
    assert_eq!(
        screen_targets(&edited),
        vec!["primary", "id:S2", "secondary"]
    );
    assert_eq!(entry_set(&edited, 1), "sets/minimal/index.html");
    assert_eq!(entry_set(&edited, 2), "sets/storm/index.html");
    assert!(edited.contains("# 注释"));

    let wildcard = r#"schema_version = 1

[canvas]

[[canvas.screens]]
target = "*"
set = "sets/storm/index.html"
"#;
    let wild_bindings = vec![ready("*", "sets/storm/index.html")];
    let edited_primary = plan_screen_set(
        wildcard,
        &wild_bindings,
        &monitors,
        &monitors[0].name,
        "sets/minimal/index.html",
        &lib,
    )
    .expect("主屏命中共享规则应 upsert primary");
    assert_eq!(screen_targets(&edited_primary), vec!["primary", "*"]);
    assert_eq!(entry_set(&edited_primary, 0), "sets/minimal/index.html");
}

#[test]
fn set_screen_set_rejects_bad_inputs_and_identity() {
    let monitors = vec![monitor(1, true, Some("P1")), monitor(2, false, None)];
    let bindings = vec![ready("*", "sets/storm/index.html")];
    let lib = library(&["storm", "minimal"]);

    let missing_set = plan_screen_set(
        "schema_version = 1\n",
        &bindings,
        &monitors,
        &monitors[0].name,
        "sets/nope/index.html",
        &lib,
    )
    .expect_err("不在库中应拒绝");
    assert_eq!(missing_set.code, "set_no_entry");
    assert_eq!(missing_set.detail.as_deref(), Some("sets/nope/index.html"));

    let missing_screen = plan_screen_set(
        "schema_version = 1\n",
        &bindings,
        &monitors,
        r"\\.\DISPLAY9",
        "sets/minimal/index.html",
        &lib,
    )
    .expect_err("找不到屏幕");
    assert_eq!(missing_screen.code, "screen_not_found");

    let bad_toml = plan_screen_set(
        "[[canvas.screens]\ntarget =",
        &bindings,
        &monitors,
        &monitors[0].name,
        "sets/minimal/index.html",
        &lib,
    )
    .expect_err("坏 TOML");
    assert_eq!(bad_toml.code, "config_invalid");

    let mismatched = r#"schema_version = 1

[canvas]

[[canvas.screens]]
target = "*"
set = "sets/other/index.html"
"#;
    let misaligned = plan_screen_set(
        mismatched,
        &bindings,
        &monitors,
        &monitors[0].name,
        "sets/minimal/index.html",
        &lib,
    )
    .expect_err("运行时对齐不一致");
    assert_eq!(misaligned.code, "binding_out_of_range");

    let wildcard = r#"schema_version = 1

[canvas]

[[canvas.screens]]
target = "*"
set = "sets/storm/index.html"
"#;
    let no_identity = plan_screen_set(
        wildcard,
        &bindings,
        &monitors,
        &monitors[1].name,
        "sets/minimal/index.html",
        &lib,
    )
    .expect_err("非主屏无身份");
    assert_eq!(no_identity.code, "screen_identity_missing");
    assert_eq!(
        no_identity.detail.as_deref(),
        Some(monitors[1].name.as_str())
    );
}

#[test]
fn remove_binding_plan_checks_alignment_and_range() {
    let bindings = vec![
        ready("primary", "sets/epoch/index.html"),
        ready("id:S2", "sets/storm/index.html"),
        ready("id:OLD", "sets/graph/index.html"),
    ];
    let removed = plan_remove_binding(CONFIG, &bindings, 1).expect("删除成功");
    assert_eq!(screen_targets(&removed), vec!["primary", "id:OLD"]);
    assert!(removed.contains("# 顶部注释（必须保留）"));
    assert_eq!(screens_len(&removed).unwrap(), 2);

    let out_of_range = plan_remove_binding(CONFIG, &bindings, 3).expect_err("越界");
    assert_eq!(out_of_range.code, "binding_out_of_range");
    let negative = plan_remove_binding(CONFIG, &bindings, -1).expect_err("负数越界");
    assert_eq!(negative.code, "binding_out_of_range");
    let bad_toml = plan_remove_binding("broken", &bindings, 0).expect_err("坏 TOML");
    assert_eq!(bad_toml.code, "config_invalid");
    let misaligned = plan_remove_binding(CONFIG, &bindings[..2], 0).expect_err("对齐不一致");
    assert_eq!(misaligned.code, "binding_out_of_range");
}

#[test]
fn retarget_plan_rejects_duplicates_and_changes_target_in_place() {
    let monitors = vec![
        monitor(1, true, Some("P1")),
        monitor(2, false, Some("S2")),
        monitor(3, false, None),
    ];
    let bindings = vec![
        ready("primary", "sets/epoch/index.html"),
        ready("id:S2", "sets/storm/index.html"),
        ready("id:OLD", "sets/graph/index.html"),
    ];
    let duplicate = plan_retarget_binding(CONFIG, &bindings, &monitors, 2, &monitors[1].name)
        .expect_err("目标屏已有 id 规则");
    assert_eq!(duplicate.code, "binding_exists");
    assert_eq!(duplicate.detail.as_deref(), Some("id:S2"));

    let changed = plan_retarget_binding(CONFIG, &bindings, &monitors, 2, &monitors[0].name)
        .expect("改派到主屏成功");
    assert_eq!(screen_targets(&changed), vec!["primary", "id:S2", "id:P1"]);
    assert_eq!(entry_set(&changed, 2), "sets/graph/index.html");
    assert!(changed.contains("# 顶部注释（必须保留）"));

    let missing_monitor = plan_retarget_binding(CONFIG, &bindings, &monitors, 2, r"\\.\DISPLAY9")
        .expect_err("屏幕不存在");
    assert_eq!(missing_monitor.code, "screen_not_found");
    let no_identity = plan_retarget_binding(CONFIG, &bindings, &monitors, 2, &monitors[2].name)
        .expect_err("无身份");
    assert_eq!(no_identity.code, "screen_identity_missing");
    let out_of_range = plan_retarget_binding(CONFIG, &bindings, &monitors, 9, &monitors[0].name)
        .expect_err("越界");
    assert_eq!(out_of_range.code, "binding_out_of_range");
    let negative = plan_retarget_binding(CONFIG, &bindings, &monitors, -1, &monitors[0].name)
        .expect_err("负数越界");
    assert_eq!(negative.code, "binding_out_of_range");
}

#[test]
fn save_failure_maps_to_config_save_failed() {
    let dir = std::env::temp_dir().join(format!(
        "canvaslet-bindings-test-{}-save",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("mkdir");
    let unavailable_path = dir.join("canvaslet.toml");
    fs::create_dir(&unavailable_path).expect("配置路径做成目录以触发 rename 失败");
    let err = save_edited(&unavailable_path, CONFIG).expect_err("保存应失败");
    assert_eq!(err.code, "config_save_failed");
    assert!(err.detail.is_some());

    let writable = dir.join("ok.toml");
    save_edited(&writable, CONFIG).expect("正常保存成功");
    assert_eq!(fs::read_to_string(&writable).unwrap(), CONFIG);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn error_codes_are_registered() {
    for code in crate::console::ERROR_CODES {
        assert!(ConsoleError::new(code, None).detail.is_none());
    }
    assert_eq!(crate::console::ERROR_CODES.len(), 14);
    let _ = code;
}
