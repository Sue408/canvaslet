//! 数据服务：话题 provider 注册表（PLAN-2 仅 `time`）。

pub(crate) mod time;

use std::time::Duration;

/// 一个话题的声明：名字 + 采样器 + 推送节奏。
#[derive(Debug, Clone, Copy)]
pub(crate) struct Topic {
    pub(crate) name: &'static str,
    pub(crate) sampler: fn() -> serde_json::Value,
    pub(crate) cadence: Duration,
}

pub(crate) const TOPICS: &[Topic] = &[Topic {
    name: "time",
    sampler: time::sample,
    cadence: Duration::from_secs(30),
}];

/// 话题解析：只认已注册话题；未知返回 None。
pub(crate) fn resolve(topic: &str) -> Option<&'static Topic> {
    TOPICS.iter().find(|entry| entry.name == topic)
}
