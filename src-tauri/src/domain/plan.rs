//! 画布编排算法（领域纯逻辑）：拓扑 × 绑定 × 现状 → 动作清单。
//!
//! 纯函数：读屏、建窗、挪窗全部不在这里——这里只「算差额」，因此可以脱离窗口单测。
//! 「先建后关」由输出顺序保证（Create 全部在前、Destroy 全部在后）。

use crate::domain::binding::{Binding, Entry, MonitorMeta, claim};

/// 已存在的画布槽位：label ↔（绑定序号 + 屏幕名 + 在屏内容标识）。
#[derive(Debug, Clone)]
pub(crate) struct CanvasSlot {
    pub(crate) label: String,
    pub(crate) binding_idx: usize,
    pub(crate) monitor_name: String,
    /// 入口的内容标识（`entry_key`）——换组件集时据此识别「同屏换内容」。
    pub(crate) entry_key: String,
}

/// 入口的内容标识：URL 字面量 / 失败原因（变 = 需要 Relaunch）。
pub(crate) fn entry_key(entry: &Entry) -> String {
    match entry {
        Entry::Ready(url) => url.as_str().to_string(),
        Entry::Failed(reason) => format!("failed:{reason}"),
    }
}

/// 一次重排要执行的动作。
///
/// 与历史行为对齐的两条约定：① 对「本轮刚新建的窗」也会再执行一次几何复位
/// （幂等，历史代码如此）；② 执行顺序 = Create → Fit → Destroy。
#[derive(Debug)]
pub(crate) enum CanvasAction {
    Create {
        label: String,
        binding_idx: usize,
        monitor_name: String,
        monitor: MonitorMeta,
        entry: Entry,
        raw_target: String,
        set_display: String,
    },
    /// 几何复位（set_size + set_position，二者一直成对出现）。
    Fit {
        label: String,
        monitor: MonitorMeta,
    },
    /// 同屏换内容：导航到新入口（画布窗不重建——避免瞬时窗口归零；导航走 canvaslet-asset 协议服务）。
    Relaunch {
        label: String,
        entry: Entry,
    },
    Destroy {
        label: String,
    },
}

/// 屏幕名 → 窗口 label 的安全化：只留 ASCII 字母数字（历史行为）。
fn label_for(binding_idx: usize, monitor_name: &str) -> String {
    format!(
        "canvas-{}-{}",
        binding_idx,
        monitor_name
            .chars()
            .filter(|c| c.is_ascii_alphanumeric())
            .collect::<String>()
    )
}

/// 计算本轮重排动作。
///
/// - 每块屏认领第一条命中的绑定（先命中先用）；没有命中的屏不建画布。
/// - 返回 `None` = 没有任何屏命中任何绑定（瞬态保护：调用方保持现状，不杀画布）。
/// - 输出顺序：Create（按屏序）→ Fit（按屏序）→ Destroy（按槽位序）。
pub(crate) fn plan(
    monitors: &[MonitorMeta],
    bindings: &[Binding],
    slots: &[CanvasSlot],
) -> Option<Vec<CanvasAction>> {
    if bindings.is_empty() {
        return None;
    }

    // 每块屏认领第一条命中的绑定（判定与 console_snapshot 共用 binding::claim）
    let mut desired: Vec<(usize, &MonitorMeta)> = Vec::new();
    for monitor in monitors {
        if let Some(idx) = claim(bindings, monitor) {
            desired.push((idx, monitor));
        }
    }
    if desired.is_empty() {
        return None;
    }

    let mut actions = Vec::new();

    // 1) 缺的先建
    for (idx, meta) in &desired {
        let exists = slots
            .iter()
            .any(|s| s.binding_idx == *idx && s.monitor_name == meta.name);
        if exists {
            continue;
        }
        let binding = &bindings[*idx];
        actions.push(CanvasAction::Create {
            label: label_for(*idx, &meta.name),
            binding_idx: *idx,
            monitor_name: meta.name.clone(),
            monitor: (*meta).clone(),
            entry: binding.entry.clone(),
            raw_target: binding.raw_target.clone(),
            set_display: binding.set_display.clone(),
        });
    }

    // 2) 几何复位：已存在的槽位取注册表里的 label；本轮新建的按同一公式推导
    //    （若创建失败，执行器找不到窗口会自然跳过）。已存在槽位若入口换过 → 追加 Relaunch。
    for (idx, meta) in &desired {
        let slot = slots
            .iter()
            .find(|s| s.binding_idx == *idx && s.monitor_name == meta.name);
        let label = match slot {
            Some(slot) => slot.label.clone(),
            None => label_for(*idx, &meta.name),
        };
        actions.push(CanvasAction::Fit {
            label: label.clone(),
            monitor: (*meta).clone(),
        });
        if let Some(slot) = slot {
            let key = entry_key(&bindings[*idx].entry);
            if slot.entry_key != key {
                actions.push(CanvasAction::Relaunch {
                    label,
                    entry: bindings[*idx].entry.clone(),
                });
            }
        }
    }

    // 3) 不再需要的关掉
    for slot in slots {
        let wanted = desired
            .iter()
            .any(|(idx, meta)| *idx == slot.binding_idx && meta.name == slot.monitor_name);
        if !wanted {
            actions.push(CanvasAction::Destroy {
                label: slot.label.clone(),
            });
        }
    }

    Some(actions)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::binding::Selector;

    fn mon(name: &str, number: u32, primary: bool, x: i32) -> MonitorMeta {
        MonitorMeta {
            name: name.to_string(),
            number: Some(number),
            primary,
            position: (x, 0),
            size: (1920, 1080),
            scale: 1.0,
            id: None,
            friendly: None,
        }
    }

    fn bind(target: &str, set: &str) -> Binding {
        Binding {
            raw_target: target.to_string(),
            selector: Selector::parse(target).expect("selector 应能解析"),
            entry: Entry::Ready(
                url::Url::parse(&format!("http://canvaslet-asset.localhost/{set}")).expect("url"),
            ),
            set_display: set.to_string(),
        }
    }

    fn bind_failed(target: &str, reason: &str) -> Binding {
        Binding {
            raw_target: target.to_string(),
            selector: Selector::parse(target).expect("selector 应能解析"),
            entry: Entry::Failed(reason.to_string()),
            set_display: "sets/nope/index.html".to_string(),
        }
    }

    fn slot(label: &str, binding_idx: usize, monitor_name: &str, set: &str) -> CanvasSlot {
        CanvasSlot {
            label: label.to_string(),
            binding_idx,
            monitor_name: monitor_name.to_string(),
            entry_key: format!("http://canvaslet-asset.localhost/{set}"),
        }
    }

    #[test]
    fn empty_bindings_returns_none() {
        assert!(plan(&[mon(r"\\.\DISPLAY1", 1, true, 0)], &[], &[]).is_none());
    }

    #[test]
    fn zero_match_returns_none_transient_protection() {
        // 只有副屏绑定，但当前拓扑只有主屏 → 零命中，保持现状
        let monitors = [mon(r"\\.\DISPLAY1", 1, true, 0)];
        let bindings = [bind("secondary", "sets/side/index.html")];
        assert!(plan(&monitors, &bindings, &[]).is_none());
    }

    #[test]
    fn first_build_creates_then_fits_same_label() {
        let monitors = [mon(r"\\.\DISPLAY1", 1, true, 0)];
        let bindings = [bind("primary", "sets/hello/index.html")];
        let actions = plan(&monitors, &bindings, &[]).expect("应有动作");
        assert_eq!(
            actions.len(),
            2,
            "＝Create + Fit（历史行为：新建后也会复位几何）"
        );
        assert!(matches!(
            &actions[0],
            CanvasAction::Create { label, binding_idx, .. }
                if label == "canvas-0-DISPLAY1" && *binding_idx == 0
        ));
        assert!(matches!(
            &actions[1],
            CanvasAction::Fit { label, .. } if label == "canvas-0-DISPLAY1"
        ));
    }

    #[test]
    fn existing_slot_only_fits() {
        let monitors = [mon(r"\\.\DISPLAY1", 1, true, 0)];
        let bindings = [bind("primary", "sets/hello/index.html")];
        let slots = [slot(
            "canvas-0-DISPLAY1",
            0,
            r"\\.\DISPLAY1",
            "sets/hello/index.html",
        )];
        let actions = plan(&monitors, &bindings, &slots).expect("应有动作");
        assert_eq!(actions.len(), 1);
        assert!(matches!(&actions[0], CanvasAction::Fit { .. }));
    }

    #[test]
    fn entry_change_relaunches_existing_slot() {
        // 同屏同绑定、仅入口换过（控制台换组件集后的热重载）→ Fit + Relaunch（不重建窗）
        let monitors = [mon(r"\\.\DISPLAY1", 1, true, 0)];
        let bindings = [bind("primary", "sets/clock/index.html")];
        let slots = [slot(
            "canvas-0-DISPLAY1",
            0,
            r"\\.\DISPLAY1",
            "sets/hello/index.html",
        )];
        let actions = plan(&monitors, &bindings, &slots).expect("应有动作");
        assert_eq!(actions.len(), 2, "＝Fit + Relaunch");
        assert!(
            matches!(&actions[0], CanvasAction::Fit { label, .. } if label == "canvas-0-DISPLAY1")
        );
        assert!(matches!(
            &actions[1],
            CanvasAction::Relaunch { label, entry: Entry::Ready(url) }
                if label == "canvas-0-DISPLAY1" && url.as_str().contains("clock")
        ));
    }

    #[test]
    fn first_match_wins_with_wildcard_fallback() {
        // secondary 绑定排前面、* 兜底排后面：主屏吃 *（idx=1），副屏吃 secondary（idx=0）
        let monitors = [
            mon(r"\\.\DISPLAY1", 1, true, 0),
            mon(r"\\.\DISPLAY2", 2, false, 1920),
        ];
        let bindings = [
            bind("secondary", "sets/side/index.html"),
            bind("*", "sets/hello/index.html"),
        ];
        let actions = plan(&monitors, &bindings, &[]).expect("应有动作");
        let creates: Vec<&CanvasAction> = actions
            .iter()
            .filter(|a| matches!(a, CanvasAction::Create { .. }))
            .collect();
        assert_eq!(creates.len(), 2);
        assert!(matches!(
            creates[0],
            CanvasAction::Create { label, binding_idx, .. }
                if label == "canvas-1-DISPLAY1" && *binding_idx == 1
        ));
        assert!(matches!(
            creates[1],
            CanvasAction::Create { label, binding_idx, .. }
                if label == "canvas-0-DISPLAY2" && *binding_idx == 0
        ));
    }

    #[test]
    fn creates_before_destroys_and_closes_unwanted() {
        // 拓扑收缩：副屏没了、绑定表也换了序 → 旧槽位应被关，且 Destroy 必须排在 Create 之后
        let monitors = [mon(r"\\.\DISPLAY1", 1, true, 0)];
        let bindings = [bind("primary", "sets/hello/index.html")];
        let slots = [
            slot(
                "canvas-1-DISPLAY1",
                1,
                r"\\.\DISPLAY1",
                "sets/hello/index.html",
            ),
            slot(
                "canvas-0-DISPLAY2",
                0,
                r"\\.\DISPLAY2",
                "sets/hello/index.html",
            ),
        ];
        let actions = plan(&monitors, &bindings, &slots).expect("应有动作");
        let create_pos = actions
            .iter()
            .position(|a| matches!(a, CanvasAction::Create { .. }))
            .expect("应有 Create");
        let destroy_pos = actions
            .iter()
            .position(|a| matches!(a, CanvasAction::Destroy { .. }))
            .expect("应有 Destroy");
        assert!(create_pos < destroy_pos, "先建后关");
        assert!(matches!(
            &actions[create_pos],
            CanvasAction::Create { label, .. } if label == "canvas-0-DISPLAY1"
        ));
        let destroyed: Vec<&str> = actions
            .iter()
            .filter_map(|a| match a {
                CanvasAction::Destroy { label } => Some(label.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(destroyed, vec!["canvas-1-DISPLAY1", "canvas-0-DISPLAY2"]);
    }

    #[test]
    fn label_sanitizes_monitor_name() {
        let monitors = [mon(r"\\.\DISPLAY12", 12, true, 0)];
        let bindings = [bind("12", "sets/hello/index.html")];
        let actions = plan(&monitors, &bindings, &[]).expect("应有动作");
        assert!(matches!(
            &actions[0],
            CanvasAction::Create { label, .. } if label == "canvas-0-DISPLAY12"
        ));
    }

    #[test]
    fn failed_entry_still_claims_its_screen_with_reason() {
        // 组件集不可用的绑定照样占屏（该屏顶安全模式页），原因随动作传给执行器
        let monitors = [mon(r"\\.\DISPLAY1", 1, true, 0)];
        let bindings = [bind_failed(
            "primary",
            "组件集入口不存在（sets/nope/index.html）",
        )];
        let actions = plan(&monitors, &bindings, &[]).expect("应有动作");
        assert!(matches!(
            &actions[0],
            CanvasAction::Create { entry: Entry::Failed(reason), .. }
                if reason.contains("不存在")
        ));
    }

    #[test]
    fn failed_binding_first_match_wins_over_ready_fallback() {
        // 先命中先用：坏绑定排在前面就占住那块屏——显式暴露问题，不静默回退到别的组件集
        let monitors = [mon(r"\\.\DISPLAY1", 1, true, 0)];
        let bindings = [
            bind_failed("primary", "坏"),
            bind("*", "sets/hello/index.html"),
        ];
        let actions = plan(&monitors, &bindings, &[]).expect("应有动作");
        let create = actions
            .iter()
            .find(|a| matches!(a, CanvasAction::Create { .. }))
            .expect("应有 Create");
        assert!(matches!(
            create,
            CanvasAction::Create { binding_idx: 0, .. }
        ));
    }

    #[test]
    fn id_selector_pins_a_physical_screen_through_number_drift() {
        // 换口 / 换坞：编号漂了，但身份没变 → 绑定仍命中同一块屏
        let mut display2 = mon(r"\\.\DISPLAY2", 2, false, 1920);
        display2.id = Some("DEL4098-8J0X123".to_string());
        let monitors = [mon(r"\\.\DISPLAY1", 1, true, 0), display2];
        let bindings = [bind("id:DEL4098-8J0X123", "sets/side/index.html")];
        let actions = plan(&monitors, &bindings, &[]).expect("应有动作");
        let creates: Vec<&CanvasAction> = actions
            .iter()
            .filter(|a| matches!(a, CanvasAction::Create { .. }))
            .collect();
        assert_eq!(creates.len(), 1);
        assert!(matches!(
            creates[0],
            CanvasAction::Create { label, monitor_name, .. }
                if label == "canvas-0-DISPLAY2" && monitor_name == r"\\.\DISPLAY2"
        ));
    }

    #[test]
    fn primary_migrates_when_a_unplugged_and_restores_when_plugged_back() {
        let a = mon(r"\\.\DISPLAY1", 1, true, 0);
        let b = mon(r"\\.\DISPLAY2", 2, false, 1920);
        let bindings = [
            bind("primary", "sets/hello/index.html"),
            bind("secondary", "sets/side/index.html"),
        ];
        let slots = [
            slot(
                "canvas-0-DISPLAY1",
                0,
                r"\\.\DISPLAY1",
                "sets/hello/index.html",
            ),
            slot(
                "canvas-1-DISPLAY2",
                1,
                r"\\.\DISPLAY2",
                "sets/side/index.html",
            ),
        ];

        // 拔 A：Windows 把 B 升为主屏 → 唯一 desired = binding0 + B
        let mut b_primary = b.clone();
        b_primary.primary = true;
        let actions = plan(&[b_primary], &bindings, &slots).expect("应有动作");
        let creates: Vec<&CanvasAction> = actions
            .iter()
            .filter(|action| matches!(action, CanvasAction::Create { .. }))
            .collect();
        assert_eq!(creates.len(), 1);
        assert!(matches!(
            creates[0],
            CanvasAction::Create { label, binding_idx, monitor_name, .. }
                if label == "canvas-0-DISPLAY2"
                    && *binding_idx == 0
                    && monitor_name == r"\\.\DISPLAY2"
        ));
        let destroyed: Vec<&str> = actions
            .iter()
            .filter_map(|action| match action {
                CanvasAction::Destroy { label } => Some(label.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(destroyed, vec!["canvas-0-DISPLAY1", "canvas-1-DISPLAY2"]);

        // A 接回（重新成为主屏）→ desired 恢复为 binding0+A、binding1+B
        let migrated = [slot(
            "canvas-0-DISPLAY2",
            0,
            r"\\.\DISPLAY2",
            "sets/hello/index.html",
        )];
        let actions = plan(&[a, b], &bindings, &migrated).expect("应有动作");
        let created: Vec<&str> = actions
            .iter()
            .filter_map(|action| match action {
                CanvasAction::Create { label, .. } => Some(label.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(created, vec!["canvas-0-DISPLAY1", "canvas-1-DISPLAY2"]);
        let destroyed: Vec<&str> = actions
            .iter()
            .filter_map(|action| match action {
                CanvasAction::Destroy { label } => Some(label.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(destroyed, vec!["canvas-0-DISPLAY2"]);
    }
}
