//! 契约运输（七个命令）：话题 / 动作 / 区域 / 生命周期。

mod push;

use std::sync::Arc;

use tauri::State;

use crate::data::{self, Topic};
use crate::logging;
use crate::runtime::Runtime;

pub(crate) use push::{start_push_worker, start_stream_workers};

/// 引擎支持的契约版本（握手核对；不匹配 → 拒载导航安全页）。
pub(crate) const CONTRACT_API: u32 = 1;

pub(super) fn resolve_topic(topic: &str) -> Result<&'static Topic, String> {
    let known = data::TOPICS
        .iter()
        .map(|entry| entry.name)
        .collect::<Vec<_>>()
        .join(" / ");
    data::resolve(topic).ok_or_else(|| format!("unknown topic: {topic} (supported: {known})"))
}

/// 出口加工：把话题声明的 `decorate` 应用到某块画布的样本上（如 screen 注入 self）。
pub(super) fn decorate_for(
    rt: &Runtime,
    label: &str,
    topic: &data::Topic,
    sample: &mut serde_json::Value,
) {
    let Some(decorate) = topic.decorate else {
        return;
    };
    let self_monitor = self_monitor_of(rt, label);
    decorate(sample, self_monitor.as_ref());
}

fn self_monitor_of(rt: &Runtime, label: &str) -> Option<crate::domain::binding::MonitorMeta> {
    let slots = rt.canvas.snapshot();
    let slot = slots.iter().find(|slot| slot.label == label)?;
    crate::os::display::read_topology()
        .into_iter()
        .find(|monitor| monitor.name == slot.monitor_name)
}

/// 推送载荷：话题声明了 `slim` 就过一道（只走推送路径）。
pub(super) fn slim_for(topic: &data::Topic, sample: &serde_json::Value) -> serde_json::Value {
    match topic.slim {
        Some(slim) => slim(sample),
        None => sample.clone(),
    }
}

/// 握手：声明契约版本；成功 = 新会话（清旧订阅与区域表）。
#[tauri::command]
pub(crate) fn canvaslet_handshake(
    rt: State<'_, Arc<Runtime>>,
    window: tauri::WebviewWindow,
    api: u32,
) -> Result<serde_json::Value, String> {
    let label = window.label().to_string();
    if api != CONTRACT_API {
        let reason = format!("api version mismatch (canvas={api}, engine={CONTRACT_API})");
        logging::error("bridge", "handshake.reject")
            .field("canvas", &label)
            .field("api", api)
            .field("reason", &reason)
            .emit();
        rt.bridge.release(&label);
        rt.hit.clear(&label);
        if let Err(err) = window.navigate(crate::engine_pages::safety_url(&reason)) {
            logging::error("bridge", "handshake.navigate_failed")
                .field("canvas", &label)
                .field("reason", err)
                .emit();
        }
        return Err(reason);
    }
    let returning = rt.bridge.session_api(&label).is_some();
    let cleaned = rt.bridge.new_session(&label, api);
    let regions_cleared = rt.hit.clear(&label);
    logging::info("bridge", "handshake.ok")
        .field("canvas", &label)
        .field("api", api)
        .field("returning", returning)
        .field("cleaned", cleaned)
        .field("regions_cleared", regions_cleared)
        .emit();
    rt.notify_state_changed();
    Ok(serde_json::json!({ "ok": true, "api": CONTRACT_API }))
}

/// 订阅（推）：入订阅表 + 返回带出口加工的 sticky 首帧。
#[tauri::command]
pub(crate) fn canvaslet_subscribe(
    rt: State<'_, Arc<Runtime>>,
    window: tauri::WebviewWindow,
    topic: String,
) -> Result<serde_json::Value, String> {
    let topic = resolve_topic(&topic)?;
    let label = window.label().to_string();
    let mut sample = rt.bridge.subscribe(&label, topic);
    decorate_for(&rt, &label, topic, &mut sample);
    logging::info("bridge", "topic.subscribe")
        .field("canvas", &label)
        .field("topic", topic.name)
        .emit();
    Ok(serde_json::json!({ "ok": true, "topic": topic.name, "sample": sample }))
}

/// 退订（幂等）。
#[tauri::command]
pub(crate) fn canvaslet_unsubscribe(
    rt: State<'_, Arc<Runtime>>,
    window: tauri::WebviewWindow,
    topic: String,
) -> Result<(), String> {
    let topic = resolve_topic(&topic)?;
    let label = window.label().to_string();
    rt.bridge.unsubscribe(&label, topic.name);
    logging::info("bridge", "topic.unsubscribe")
        .field("canvas", &label)
        .field("topic", topic.name)
        .emit();
    Ok(())
}

/// 单取（拉）：读 sticky；没有就现采；不建订阅；带出口加工。
#[tauri::command]
pub(crate) fn canvaslet_get(
    rt: State<'_, Arc<Runtime>>,
    window: tauri::WebviewWindow,
    topic: String,
) -> Result<serde_json::Value, String> {
    let topic = resolve_topic(&topic)?;
    let label = window.label().to_string();
    let mut sample = rt.bridge.sample_once(topic);
    decorate_for(&rt, &label, topic, &mut sample);
    Ok(serde_json::json!({ "ok": true, "topic": topic.name, "sample": sample }))
}

/// 区域声明：整表替换（空表 = 清空 → 保持全穿透）；载荷是客户区物理像素 `[x,y,w,h]`。
#[tauri::command]
pub(crate) fn canvaslet_regions(
    rt: State<'_, Arc<Runtime>>,
    window: tauri::WebviewWindow,
    rects: Vec<[f64; 4]>,
) -> Result<serde_json::Value, String> {
    let label = window.label().to_string();
    match rt.hit.replace(&label, &rects) {
        Ok(count) => {
            logging::info("bridge", "regions.update")
                .field("canvas", &label)
                .field("count", count)
                .emit();
            Ok(serde_json::json!({ "ok": true, "count": count }))
        }
        Err(reason) => {
            logging::warn("bridge", "regions.rejected")
                .field("canvas", &label)
                .field("reason", &reason)
                .emit();
            Err(reason)
        }
    }
}

/// 动作（写通道）：名字 + JSON 参数；参数校验在动作内部。
#[tauri::command]
pub(crate) fn canvaslet_action(
    rt: State<'_, Arc<Runtime>>,
    window: tauri::WebviewWindow,
    name: String,
    args: Option<serde_json::Value>,
) -> Result<serde_json::Value, String> {
    let label = window.label().to_string();
    let Some(action) = crate::actions::resolve(&name) else {
        let reason = format!(
            "unknown action: {name} (registered: {})",
            crate::actions::known_names()
        );
        logging::error("bridge", "action.rejected")
            .field("canvas", &label)
            .field("action", &name)
            .field("reason", &reason)
            .emit();
        return Err(reason);
    };
    let args = args.unwrap_or(serde_json::Value::Null);
    match (action.run)(&rt, &args) {
        Ok(result) => {
            logging::info("bridge", "action.run")
                .field("canvas", &label)
                .field("action", action.name)
                .emit();
            Ok(serde_json::json!({ "ok": true, "result": result }))
        }
        Err(reason) => {
            logging::error("bridge", "action.rejected")
                .field("canvas", &label)
                .field("action", action.name)
                .field("reason", &reason)
                .emit();
            Err(reason)
        }
    }
}

/// 动作能力清单。
#[tauri::command]
pub(crate) fn canvaslet_actions() -> serde_json::Value {
    serde_json::json!({ "ok": true, "actions": crate::actions::list() })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolve_topic_accepts_all_six_topics() {
        for name in ["time", "screen", "media", "audio", "system", "almanac"] {
            assert_eq!(resolve_topic(name).expect("已注册话题").name, name);
        }
    }

    #[test]
    fn resolve_topic_rejects_unknown_with_supported_list() {
        let err = resolve_topic("weather").expect_err("未知话题应拒绝");
        assert!(err.contains("unknown topic: weather"), "{err}");
        assert!(err.contains("time") && err.contains("almanac"), "{err}");
    }

    #[test]
    fn contract_api_is_one() {
        assert_eq!(CONTRACT_API, 1);
    }
}
