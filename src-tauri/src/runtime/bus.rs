//! 契约总线（唯一属主 = Runtime）：per-canvas 订阅表 / 话题 sticky 缓存 / 握手会话。

use std::collections::{HashMap, HashSet};
use std::sync::{Mutex, MutexGuard};

use crate::data::Topic;

#[derive(Default)]
struct Inner {
    /// 画布 label → 已订阅话题。
    subs: HashMap<String, HashSet<&'static str>>,
    /// 话题 → 最新样本（订阅首帧 / get / 推送共用的 sticky 缓存）。
    latest: HashMap<&'static str, serde_json::Value>,
    /// 画布 label → 握手 api 版本。
    sessions: HashMap<String, u32>,
}

#[derive(Default)]
pub(crate) struct Bus {
    inner: Mutex<Inner>,
}

fn lock(inner: &Mutex<Inner>) -> MutexGuard<'_, Inner> {
    inner
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

impl Bus {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    /// 握手 = 新会话：清掉该画布旧订阅；返回清掉的订阅数。
    pub(crate) fn new_session(&self, label: &str, api: u32) -> usize {
        let mut inner = lock(&self.inner);
        let cleaned = release_locked(&mut inner, label);
        inner.sessions.insert(label.to_string(), api);
        cleaned
    }

    pub(crate) fn session_api(&self, label: &str) -> Option<u32> {
        lock(&self.inner).sessions.get(label).copied()
    }

    /// 订阅（幂等）：返回 sticky 首帧；缓存缺失时现采并回填。
    pub(crate) fn subscribe(&self, label: &str, topic: &'static Topic) -> serde_json::Value {
        let cached = {
            let mut inner = lock(&self.inner);
            inner
                .subs
                .entry(label.to_string())
                .or_default()
                .insert(topic.name);
            inner.latest.get(topic.name).cloned()
        };
        match cached {
            Some(sample) => sample,
            None => {
                let sample = (topic.sampler)();
                self.store_latest(topic.name, &sample);
                sample
            }
        }
    }

    pub(crate) fn unsubscribe(&self, label: &str, topic: &'static str) {
        let mut inner = lock(&self.inner);
        if let Some(topics) = inner.subs.get_mut(label) {
            topics.remove(topic);
            if topics.is_empty() {
                inner.subs.remove(label);
            }
        }
    }

    /// 画布销毁 / 拒载：释放该 label 全部订阅与会话；返回清掉的订阅数。
    pub(crate) fn release(&self, label: &str) -> usize {
        release_locked(&mut lock(&self.inner), label)
    }

    /// 单取（拉）：读 sticky，没有就现采并回填；不建订阅。
    pub(crate) fn sample_once(&self, topic: &'static Topic) -> serde_json::Value {
        let cached = lock(&self.inner).latest.get(topic.name).cloned();
        match cached {
            Some(sample) => sample,
            None => {
                let sample = (topic.sampler)();
                self.store_latest(topic.name, &sample);
                sample
            }
        }
    }

    pub(crate) fn store_latest(&self, topic: &'static str, sample: &serde_json::Value) {
        lock(&self.inner).latest.insert(topic, sample.clone());
    }

    /// sticky 缓存里的最新样本（OnChange 对账用）。
    pub(crate) fn latest_of(&self, topic: &'static str) -> Option<serde_json::Value> {
        lock(&self.inner).latest.get(topic).cloned()
    }

    /// 某话题当前订阅者 labels（推送 worker 用；空 = 不采样不推送）。
    pub(crate) fn subscribers_of(&self, topic: &'static str) -> Vec<String> {
        let inner = lock(&self.inner);
        inner
            .subs
            .iter()
            .filter(|(_, topics)| topics.contains(topic))
            .map(|(label, _)| label.clone())
            .collect()
    }
}

fn release_locked(inner: &mut Inner, label: &str) -> usize {
    let cleaned = inner
        .subs
        .remove(label)
        .map(|topics| topics.len())
        .unwrap_or(0);
    inner.sessions.remove(label);
    cleaned
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::TOPICS;

    fn time_topic() -> &'static Topic {
        &TOPICS[0]
    }

    #[test]
    fn subscribe_returns_sticky_and_tracks_subscribers() {
        let bus = Bus::new();
        let first = bus.subscribe("canvas-a", time_topic());
        assert!(first.get("epochMs").is_some(), "首帧样本");
        assert_eq!(bus.subscribers_of("time"), vec!["canvas-a"]);
        let second = bus.subscribe("canvas-b", time_topic());
        assert_eq!(first, second, "共享 sticky 缓存");
        assert_eq!(bus.subscribers_of("time").len(), 2);

        bus.unsubscribe("canvas-a", "time");
        assert_eq!(bus.subscribers_of("time"), vec!["canvas-b"]);
        bus.unsubscribe("canvas-b", "time");
        assert!(bus.subscribers_of("time").is_empty());
    }

    #[test]
    fn sample_once_and_release_clear_session() {
        let bus = Bus::new();
        let sample = bus.sample_once(time_topic());
        assert!(sample.get("tzOffsetMin").is_some());
        bus.subscribe("canvas-a", time_topic());
        assert_eq!(bus.new_session("canvas-a", 1), 1, "新会话清旧订阅");
        assert_eq!(bus.session_api("canvas-a"), Some(1));
        assert!(bus.subscribers_of("time").is_empty());
        assert_eq!(bus.new_session("canvas-a", 1), 0);
        bus.release("canvas-a");
        assert_eq!(bus.session_api("canvas-a"), None);
    }
}
