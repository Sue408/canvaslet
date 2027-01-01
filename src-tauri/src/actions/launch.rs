//! `launch({ alias })`：只认 `[launcher]` 白名单别名，经 `ShellExecuteW` 打开目标。

use serde_json::Value;

use super::Action;
use crate::runtime::Runtime;

pub(crate) const ACTION: Action = Action {
    name: "launch",
    params: "alias: string — alias registered in canvaslet.toml [launcher] (app / folder / URL)",
    run,
};

fn run(rt: &Runtime, args: &Value) -> Result<Value, String> {
    let boot = rt.boot();
    let target = resolve_alias(&boot.launcher, args)?;
    crate::os::shell::launch(target)?;
    Ok(serde_json::json!({ "ok": true }))
}

/// 白名单校验：别名必须是非空字符串且已注册；未知时列出已注册项。
fn resolve_alias<'a>(
    launcher: &'a std::collections::BTreeMap<String, String>,
    args: &Value,
) -> Result<&'a str, String> {
    let alias = args
        .get("alias")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| "launch requires a non-empty string alias".to_string())?;
    launcher.get(alias).map(String::as_str).ok_or_else(|| {
        let known: Vec<&str> = launcher.keys().map(String::as_str).collect();
        if known.is_empty() {
            format!("unknown launch alias: {alias} (no [launcher] aliases registered)")
        } else {
            format!(
                "unknown launch alias: {alias} (registered: {})",
                known.join(" / ")
            )
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::collections::BTreeMap;

    fn launcher() -> BTreeMap<String, String> {
        BTreeMap::from([
            (
                "notepad".to_string(),
                "C:/Windows/System32/notepad.exe".to_string(),
            ),
            ("notes".to_string(), "C:/Apps/notes.exe".to_string()),
        ])
    }

    #[test]
    fn alias_whitelist_accepts_registered_and_rejects_unknown() {
        let map = launcher();
        assert_eq!(
            resolve_alias(&map, &json!({ "alias": "notepad" })).unwrap(),
            "C:/Windows/System32/notepad.exe"
        );
        let err = resolve_alias(&map, &json!({ "alias": "calc" })).expect_err("未知别名应拒绝");
        assert!(err.contains("unknown launch alias"), "{err}");
        assert!(err.contains("notepad"), "应列出已注册别名：{err}");
        assert!(err.contains("notes"), "{err}");
        let empty = BTreeMap::new();
        let err = resolve_alias(&empty, &json!({ "alias": "notepad" })).expect_err("空表应拒绝");
        assert!(err.contains("no [launcher] aliases"), "{err}");
    }

    #[test]
    fn alias_requires_non_empty_string() {
        let map = launcher();
        for args in [
            json!({}),
            json!({ "alias": "" }),
            json!({ "alias": "  " }),
            json!({ "alias": 1 }),
        ] {
            let err = resolve_alias(&map, &args).expect_err("非法参数应拒绝");
            assert!(err.contains("non-empty string alias"), "{err}");
        }
    }
}
