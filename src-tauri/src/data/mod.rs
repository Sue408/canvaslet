//! 数据服务：六话题 provider 注册表（节奏 / 出口加工 / 静音判据 / 推送裁剪）。

pub(crate) mod almanac;
pub(crate) mod audio;
pub(crate) mod media;
pub(crate) mod screen;
pub(crate) mod system;
pub(crate) mod time;

use std::time::Duration;

use crate::domain::binding::MonitorMeta;

/// 采样器：产生一份 JSON 样本。
pub(crate) type Sampler = fn() -> serde_json::Value;

/// 出口加工：对「某块画布」的输出样本做 per-canvas 增强（如 screen 注入 self）。
pub(crate) type Decorator = fn(&mut serde_json::Value, Option<&MonitorMeta>);

/// 「这一拍无内容」判据（流话题静音降频用）。
pub(crate) type QuietFn = fn(&serde_json::Value) -> bool;

/// 推送裁剪：把完整样本转成推送载荷（只作用于推送路径）。
pub(crate) type SlimFn = fn(&serde_json::Value) -> serde_json::Value;

/// 推送节奏：决定采样时机与是否变化才推。
#[derive(Debug, Clone, Copy)]
pub(crate) enum Cadence {
    /// 固定间隔到点就采就推。
    Interval(Duration),
    /// 每次 tick 对账采样，变了才推。
    OnChange,
    /// 流式：独立泵线程按 fps 驱动。
    Stream { fps: u32 },
}

/// 一个话题的完整声明。
#[derive(Debug)]
pub(crate) struct Topic {
    pub(crate) name: &'static str,
    pub(crate) sampler: Sampler,
    pub(crate) cadence: Cadence,
    pub(crate) decorate: Option<Decorator>,
    pub(crate) quiet: Option<QuietFn>,
    pub(crate) slim: Option<SlimFn>,
}

/// 话题注册表（v1；顺序 = 控制台展示顺序）。
pub(crate) const TOPICS: &[Topic] = &[
    Topic {
        name: "time",
        sampler: time::sample,
        cadence: Cadence::Interval(Duration::from_secs(30)),
        decorate: None,
        quiet: None,
        slim: None,
    },
    Topic {
        name: "screen",
        sampler: screen::sample,
        cadence: Cadence::OnChange,
        decorate: Some(screen::decorate),
        quiet: None,
        slim: None,
    },
    Topic {
        name: "media",
        sampler: media::sample,
        cadence: Cadence::OnChange,
        decorate: None,
        quiet: None,
        slim: Some(media::slim),
    },
    Topic {
        name: "audio",
        sampler: audio::sample,
        cadence: Cadence::Stream { fps: 30 },
        decorate: None,
        quiet: Some(audio::is_quiet),
        slim: None,
    },
    Topic {
        name: "system",
        sampler: system::sample,
        cadence: Cadence::Interval(Duration::from_secs(2)),
        decorate: None,
        quiet: None,
        slim: None,
    },
    Topic {
        name: "almanac",
        sampler: almanac::sample,
        cadence: Cadence::Interval(Duration::from_secs(600)),
        decorate: None,
        quiet: None,
        slim: None,
    },
];

/// 话题解析：只认已注册话题；未知返回 None。
pub(crate) fn resolve(topic: &str) -> Option<&'static Topic> {
    TOPICS.iter().find(|entry| entry.name == topic)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registry_names_are_unique() {
        let mut names: Vec<&str> = TOPICS.iter().map(|topic| topic.name).collect();
        let before = names.len();
        names.sort_unstable();
        names.dedup();
        assert_eq!(before, names.len());
        assert_eq!(before, 6);
    }
}
