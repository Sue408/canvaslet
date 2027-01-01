//! 动作服务：契约「写」通道的内容侧（注册表 + 参数校验 + 日志）。

pub(crate) mod launch;
pub(crate) mod media;

use serde_json::Value;

use crate::runtime::Runtime;

/// 一个动作：名字 + 参数说明（能力清单展示用）+ 执行函数。
pub(crate) struct Action {
    pub(crate) name: &'static str,
    pub(crate) params: &'static str,
    pub(crate) run: fn(&Runtime, &Value) -> Result<Value, String>,
}

/// 动作注册表（唯一真源）。
pub(crate) const ACTIONS: &[Action] = &[launch::ACTION, media::ACTION];

pub(crate) fn resolve(name: &str) -> Option<&'static Action> {
    ACTIONS.iter().find(|action| action.name == name)
}

pub(crate) fn known_names() -> String {
    ACTIONS
        .iter()
        .map(|action| action.name)
        .collect::<Vec<_>>()
        .join(" / ")
}

pub(crate) fn list() -> Vec<Value> {
    ACTIONS
        .iter()
        .map(|action| serde_json::json!({ "name": action.name, "params": action.params }))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_unique_and_well_described() {
        let mut names: Vec<&str> = ACTIONS.iter().map(|action| action.name).collect();
        for action in ACTIONS {
            assert!(
                !action.params.trim().is_empty(),
                "动作 {} 缺参数说明",
                action.name
            );
            assert!(
                action
                    .name
                    .chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-'),
                "动作名必须 [a-z0-9-]：{}",
                action.name
            );
        }
        let before = names.len();
        names.sort_unstable();
        names.dedup();
        assert_eq!(before, names.len(), "动作名不得重复");
    }

    #[test]
    fn resolve_known_and_unknown() {
        assert!(resolve("launch").is_some());
        assert!(resolve("media-control").is_some());
        assert!(resolve("nope").is_none());
    }
}
