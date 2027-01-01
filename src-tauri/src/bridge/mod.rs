//! 契约运输（最小竖切）：4 个命令 + `time` 话题推送。

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use tauri::Emitter;

use crate::data::{self, Topic};
use crate::logging;
use crate::runtime::Runtime;

/// 引擎支持的契约版本（握手核对；不匹配 → 拒载导航安全页）。
pub(crate) const CONTRACT_API: u32 = 1;

const PUSH_TICK: Duration = Duration::from_millis(500);

fn resolve_topic(topic: &str) -> Result<&'static Topic, String> {
    let known = data::TOPICS
        .iter()
        .map(|entry| entry.name)
        .collect::<Vec<_>>()
        .join(" / ");
    data::resolve(topic).ok_or_else(|| format!("unknown topic: {topic} (supported: {known})"))
}

/// 握手：声明契约版本；成功 = 新会话（清掉该画布旧订阅）。
#[tauri::command]
pub(crate) fn canvaslet_handshake(
    rt: tauri::State<'_, Arc<Runtime>>,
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
    logging::info("bridge", "handshake.ok")
        .field("canvas", &label)
        .field("api", api)
        .field("returning", returning)
        .field("cleaned", cleaned)
        .emit();
    Ok(serde_json::json!({ "ok": true, "api": CONTRACT_API }))
}

/// 订阅（推）：入订阅表 + 返回 sticky 首帧；之后新样本走 `topic:<name>` 事件。
#[tauri::command]
pub(crate) fn canvaslet_subscribe(
    rt: tauri::State<'_, Arc<Runtime>>,
    window: tauri::WebviewWindow,
    topic: String,
) -> Result<serde_json::Value, String> {
    let topic = resolve_topic(&topic)?;
    let label = window.label().to_string();
    let sample = rt.bridge.subscribe(&label, topic);
    logging::info("bridge", "topic.subscribe")
        .field("canvas", &label)
        .field("topic", topic.name)
        .emit();
    Ok(serde_json::json!({ "ok": true, "topic": topic.name, "sample": sample }))
}

/// 退订（幂等）。
#[tauri::command]
pub(crate) fn canvaslet_unsubscribe(
    rt: tauri::State<'_, Arc<Runtime>>,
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

/// 单取（拉）：读 sticky 缓存，没有就现采；不建订阅。
#[tauri::command]
pub(crate) fn canvaslet_get(
    rt: tauri::State<'_, Arc<Runtime>>,
    window: tauri::WebviewWindow,
    topic: String,
) -> Result<serde_json::Value, String> {
    let topic = resolve_topic(&topic)?;
    let _label = window.label().to_string();
    let sample = rt.bridge.sample_once(topic);
    Ok(serde_json::json!({ "ok": true, "topic": topic.name, "sample": sample }))
}

/// 推送 worker：命名线程 `bridge.push`；有订阅者才采样推送；退出信号即停。
pub(crate) fn start_push_worker(rt: Arc<Runtime>) {
    let worker_rt = rt.clone();
    let spawned = std::thread::Builder::new()
        .name("bridge.push".to_string())
        .spawn(move || {
            let mut last_push: HashMap<&'static str, Instant> = HashMap::new();
            loop {
                std::thread::sleep(PUSH_TICK);
                if worker_rt.is_shutting_down() {
                    logging::info("bridge", "bridge.stop").emit();
                    return;
                }
                for topic in data::TOPICS {
                    let labels = worker_rt.bridge.subscribers_of(topic.name);
                    if labels.is_empty() {
                        continue;
                    }
                    let last = *last_push.entry(topic.name).or_insert_with(Instant::now);
                    if last.elapsed() < topic.cadence {
                        continue;
                    }
                    let sample = (topic.sampler)();
                    worker_rt.bridge.store_latest(topic.name, &sample);
                    last_push.insert(topic.name, Instant::now());
                    let event = format!("topic:{}", topic.name);
                    for label in labels {
                        if let Err(err) =
                            worker_rt
                                .app
                                .emit_to(label.as_str(), &event, sample.clone())
                        {
                            logging::error("bridge", "topic.push_failed")
                                .field("canvas", &label)
                                .field("topic", topic.name)
                                .field("reason", err)
                                .emit();
                        }
                    }
                }
            }
        });
    match spawned {
        Ok(handle) => rt.register_worker(handle),
        Err(err) => {
            logging::error("bridge", "bridge.worker_failed")
                .field("reason", logging::io_error(&err))
                .emit();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolve_topic_only_accepts_time() {
        assert_eq!(resolve_topic("time").expect("time").name, "time");
        let err = resolve_topic("screen").expect_err("未实现话题应拒绝");
        assert!(err.contains("unknown topic"), "{err}");
        assert!(err.contains("time"), "{err}");
    }

    #[test]
    fn contract_api_is_one() {
        assert_eq!(CONTRACT_API, 1);
    }
}
