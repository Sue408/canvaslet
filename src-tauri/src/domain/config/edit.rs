//! 保注释的配置文本编辑（绑定表增删改）与绑定条数统计。

use toml_edit::Document;

/// 统计文本里的绑定条目数（`[canvas].screens` 数组；缺失 = 0）——写回前的「运行时对齐」检查。
#[allow(dead_code)]
pub(crate) fn screens_len(text: &str) -> Result<usize, String> {
    let doc: Document = text
        .parse()
        .map_err(|err| format!("config parse failed: {err}"))?;
    Ok(doc
        .as_table()
        .get("canvas")
        .and_then(|canvas| canvas.as_table())
        .and_then(|canvas| canvas.get("screens"))
        .and_then(|screens| screens.as_array_of_tables())
        .map(|screens| screens.len())
        .unwrap_or(0))
}

/// 文本级编辑绑定表（保注释 / 保格式）：把 `[[canvas.screens]]` 第 index 条的 set 值换成 new_set。
/// 只动这一个值、其余字节原样保留（toml_edit 文档级编辑）——写回路径靠它避免序列化丢注释。
#[allow(dead_code)]
pub(crate) fn edit_binding(text: &str, index: usize, new_set: &str) -> Result<String, String> {
    let mut doc: Document = text
        .parse()
        .map_err(|err| format!("config parse failed: {err}"))?;
    let screens = screens_mut(&mut doc)?;
    let count = screens.len();
    let entry = screens
        .get_mut(index)
        .ok_or_else(|| format!("binding index {index} out of range (total {count})"))?;
    entry.insert("set", toml_edit::value(new_set));
    Ok(doc.to_string())
}

/// 文本级编辑：把第 index 条的 target（屏幕选择器）换成 new_target——「改派给当前屏」用。
/// 位置不动（书写顺序 = 优先级，改派不改优先级）。
#[allow(dead_code)]
pub(crate) fn retarget_binding(
    text: &str,
    index: usize,
    new_target: &str,
) -> Result<String, String> {
    let mut doc: Document = text
        .parse()
        .map_err(|err| format!("config parse failed: {err}"))?;
    let screens = screens_mut(&mut doc)?;
    let count = screens.len();
    let entry = screens
        .get_mut(index)
        .ok_or_else(|| format!("binding index {index} out of range (total {count})"))?;
    entry.insert("target", toml_edit::value(new_target));
    Ok(doc.to_string())
}

/// 文本级编辑：删除第 index 条绑定（「删除记录」用）。绑定没了，组件集本身留在库里。
#[allow(dead_code)]
pub(crate) fn remove_binding(text: &str, index: usize) -> Result<String, String> {
    let mut doc: Document = text
        .parse()
        .map_err(|err| format!("config parse failed: {err}"))?;
    let screens = screens_mut(&mut doc)?;
    let count = screens.len();
    if index >= count {
        return Err(format!(
            "binding index {index} out of range (total {count})"
        ));
    }
    screens.remove(index);
    Ok(doc.to_string())
}

/// 文本级编辑：给某块屏挂组件集——同 target 的条目就改它的 set，否则**新增一条**。
///
/// 新条目的落点 = 前导 `primary` 条目之后：主屏绑定永远写最前 = 权限最高（主屏组件集
/// 跟着系统主屏迁移）；同时新条目排在手写 `*` / `secondary` 之前，
/// 让「控制台里给这块屏点了组件集」这件事当场生效，不用用户再去改书写顺序。
#[allow(dead_code)]
pub(crate) fn upsert_binding(text: &str, target: &str, set: &str) -> Result<String, String> {
    let mut doc: Document = text
        .parse()
        .map_err(|err| format!("config parse failed: {err}"))?;

    // 没有 [canvas] / screens 也要能写（最小配置手写党）
    ensure_screens_table(&mut doc)?;
    let screens = screens_mut(&mut doc)?;

    // 先算「有没有同 target 的条目」再动手：if let 的临时借用会活到整个分支结束
    let existing = screens.iter().position(|entry| {
        entry
            .get("target")
            .and_then(|value| value.as_str())
            .map(|raw| raw.trim() == target)
            .unwrap_or(false)
    });
    if let Some(index) = existing {
        if let Some(entry) = screens.get_mut(index) {
            entry.insert("set", toml_edit::value(set));
        }
        return Ok(doc.to_string());
    }

    let mut table = toml_edit::Table::new();
    table.insert("target", toml_edit::value(target));
    table.insert("set", toml_edit::value(set));
    table.decor_mut().set_prefix("# 控制台添加\n");

    let position = screens
        .iter()
        .take_while(|entry| {
            entry
                .get("target")
                .and_then(|value| value.as_str())
                .map(|raw| raw.trim() == "primary")
                .unwrap_or(false)
        })
        .count();

    // toml_edit 的 ArrayOfTables 只有 push / remove（没有 insert）——整段重排保住顺序
    let mut tables: Vec<toml_edit::Table> = screens.iter().cloned().collect();
    tables.insert(position.min(tables.len()), table);
    screens.clear();
    screens.extend(tables);
    Ok(doc.to_string())
}

/// 取 `[canvas].screens`（数组表）；缺失 / 类型不对时报人话。
fn screens_mut(doc: &mut Document) -> Result<&mut toml_edit::ArrayOfTables, String> {
    doc.as_table_mut()
        .get_mut("canvas")
        .and_then(|canvas| canvas.as_table_mut())
        .and_then(|canvas| canvas.get_mut("screens"))
        .and_then(|screens| screens.as_array_of_tables_mut())
        .ok_or_else(|| "missing [canvas].screens table; cannot write back".to_string())
}

/// 确保 `[canvas].screens` 存在（缺失时补一个空数组表；写回路径的最小可用配置）。
fn ensure_screens_table(doc: &mut Document) -> Result<(), String> {
    let root = doc.as_table_mut();
    let canvas = match root.get_mut("canvas") {
        Some(item) => item
            .as_table_mut()
            .ok_or_else(|| "[canvas] is not a table; cannot write back".to_string())?,
        None => {
            let mut table = toml_edit::Table::new();
            table.set_implicit(false);
            root.insert("canvas", toml_edit::Item::Table(table));
            root.get_mut("canvas")
                .and_then(|item| item.as_table_mut())
                .ok_or_else(|| "failed to create [canvas] table".to_string())?
        }
    };
    if !canvas.contains_key("screens") {
        canvas.insert(
            "screens",
            toml_edit::Item::ArrayOfTables(toml_edit::ArrayOfTables::new()),
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::config::parse;

    #[test]
    fn edit_binding_preserves_comments_and_updates_only_target_value() {
        let text = r#"# 顶部注释（必须保留）
schema_version = 1

[canvas]
click_through = true

# 主屏绑定
[[canvas.screens]]
target = "primary"
set = "sets/hello/index.html"

[[canvas.screens]]
target = "secondary"
set = "sets/side/index.html"
"#;
        let edited = edit_binding(text, 0, "sets/clock/index.html").expect("应编辑成功");
        assert!(
            edited.contains("# 顶部注释（必须保留）"),
            "整文件注释保留：{edited}"
        );
        assert!(edited.contains("# 主屏绑定"), "条目注释保留：{edited}");
        assert!(
            edited.contains("set = \"sets/clock/index.html\""),
            "新值写入：{edited}"
        );
        assert!(
            edited.contains("set = \"sets/side/index.html\""),
            "其他条目不动：{edited}"
        );
        assert!(parse(&edited).is_ok(), "编辑结果必须是合法配置");
    }

    #[test]
    fn edit_binding_rejects_bad_index_or_missing_table() {
        let text = r#"schema_version = 1

[canvas]

[[canvas.screens]]
target = "primary"
set = "sets/hello/index.html"
"#;
        assert!(
            edit_binding(text, 1, "sets/clock/index.html").is_err(),
            "越界应拒绝"
        );
        assert!(
            edit_binding(
                "schema_version = 1\nclick_through = true\n",
                0,
                "sets/clock/index.html"
            )
            .is_err(),
            "缺少 [canvas] 绑定表应拒绝"
        );
    }

    #[test]
    fn screens_len_counts_entries() {
        assert_eq!(screens_len("").expect("空文本合法"), 0);
        let text = r#"schema_version = 1

[canvas]

[[canvas.screens]]
target = "primary"
set = "sets/hello/index.html"

[[canvas.screens]]
target = "*"
set = "sets/side/index.html"
"#;
        assert_eq!(screens_len(text).expect("应能统计"), 2);
    }

    #[test]
    fn upsert_binding_edits_same_target_and_inserts_new_after_primary() {
        let text = r#"# 顶部注释（必须保留）
schema_version = 1

[canvas]
click_through = true

# 主屏绑定
[[canvas.screens]]
target = "primary"
set = "sets/clock/index.html"

# 手写兜底
[[canvas.screens]]
target = "*"
set = "sets/hello/index.html"
"#;
        // 同 target → 只改 set，不新增
        let edited = upsert_binding(text, "primary", "sets/almanac/index.html").expect("应成功");
        assert_eq!(screens_len(&edited).unwrap(), 2, "同 target 不新增条目");
        assert!(edited.contains("set = \"sets/almanac/index.html\""));

        // 新 target → 插在前导 primary 之后、手写 * 之前（控制台点过的当场生效）
        let edited =
            upsert_binding(text, "id:DEL4098-8J0X123", "sets/side/index.html").expect("应成功");
        assert_eq!(screens_len(&edited).unwrap(), 3);
        let primary_at = edited.find("target = \"primary\"").expect("主屏条目");
        let new_at = edited.find("id:DEL4098-8J0X123").expect("新条目");
        let any_at = edited.find("target = \"*\"").expect("通配条目");
        assert!(
            primary_at < new_at && new_at < any_at,
            "落点应在两者之间：{edited}"
        );
        assert!(edited.contains("# 顶部注释（必须保留）"), "整文件注释保留");
        assert!(parse(&edited).is_ok(), "编辑结果必须是合法配置");
    }

    #[test]
    fn upsert_binding_creates_canvas_table_when_missing() {
        let edited = upsert_binding(
            "schema_version = 1\nclick_through = true\n",
            "primary",
            "sets/x/index.html",
        )
        .expect("最小配置也应能写");
        let config = parse(&edited).expect("结果合法");
        let canvas = config.canvas.expect("[canvas] 应被补出来");
        assert_eq!(canvas.screens.len(), 1);
        assert_eq!(canvas.screens[0].target, "primary");
    }

    #[test]
    fn remove_and_retarget_binding_keep_other_bytes() {
        let text = r#"# 注释
schema_version = 1

[canvas]
click_through = true

[[canvas.screens]]
target = "primary"
set = "sets/clock/index.html"

[[canvas.screens]]
target = "id:OLD"
set = "sets/side/index.html"
"#;
        let retargeted = retarget_binding(text, 1, "id:DEL4098-8J0X123").expect("应能改派");
        assert!(retargeted.contains("target = \"id:DEL4098-8J0X123\""));
        assert!(
            retargeted.contains("set = \"sets/side/index.html\""),
            "组件集不动"
        );
        assert!(retargeted.contains("# 注释"));
        assert_eq!(screens_len(&retargeted).unwrap(), 2, "改派不增删条目");

        let removed = remove_binding(&retargeted, 0).expect("应能删除");
        assert_eq!(screens_len(&removed).unwrap(), 1);
        assert!(
            !removed.contains("sets/clock/index.html"),
            "删掉的正是第 0 条"
        );
        assert!(removed.contains("sets/side/index.html"));
        assert!(parse(&removed).is_ok());

        assert!(remove_binding(text, 9).is_err(), "越界删除应拒绝");
        assert!(
            retarget_binding(text, 9, "primary").is_err(),
            "越界改派应拒绝"
        );
    }
}
