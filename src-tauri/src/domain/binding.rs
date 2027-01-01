//! 绑定语义（领域纯逻辑）：屏幕选择器 + 屏幕元数据纯数据 + 「先命中先用」。
//!
//! `MonitorMeta` 的构造在 os/display（唯一读屏处）——本模块不知道屏从哪来。

/// 屏幕选择器：绑定表里 target 怎么写，这里怎么认。
#[derive(Debug, Clone)]
pub(crate) enum Selector {
    Primary,
    Secondary,
    Number(u32),
    /// 稳定身份选择器（`id:<身份串>`）：认 MonitorMeta.id——换口 / 换坞后仍认得出同一块屏
    Id(String),
    Any,
}

impl Selector {
    pub(crate) fn parse(raw: &str) -> Option<Self> {
        match raw {
            "primary" => Some(Self::Primary),
            "secondary" => Some(Self::Secondary),
            "*" => Some(Self::Any),
            other => match other.strip_prefix("id:") {
                Some(id) if !id.trim().is_empty() => Some(Self::Id(id.trim().to_string())),
                Some(_) => None, // `id:` 后面没东西 = 写错了，别当通配
                None => other.parse::<u32>().ok().map(Self::Number),
            },
        }
    }

    pub(crate) fn matches(&self, meta: &MonitorMeta) -> bool {
        match self {
            Self::Primary => meta.primary,
            Self::Secondary => !meta.primary,
            Self::Number(n) => meta.number == Some(*n),
            Self::Id(id) => meta.id.as_deref() == Some(id.as_str()),
            Self::Any => true,
        }
    }
}

/// 这块屏认领哪条绑定（先命中先用）——编排（plan）与控制台快照共用同一判定，
/// 避免「算差额」与「给用户看」两处各写一份走偏。
pub(crate) fn claim(bindings: &[Binding], meta: &MonitorMeta) -> Option<usize> {
    bindings
        .iter()
        .position(|binding| binding.selector.matches(meta))
}

/// 一块当前挂在桌面上的屏（编号取自 \\.\DISPLAYn，仅同一会话内稳定）
#[derive(Debug, Clone)]
pub(crate) struct MonitorMeta {
    pub(crate) name: String,
    pub(crate) number: Option<u32>,
    pub(crate) primary: bool,
    pub(crate) position: (i32, i32),
    pub(crate) size: (u32, u32),
    /// 系统缩放（1.0 = 100%，如内屏 150% → 1.5）。
    pub(crate) scale: f64,
    /// 稳定身份（os/display 的三级降级结果；读不到 = None）
    pub(crate) id: Option<String>,
    /// 显示器友好名（系统给的型号串；控制台给人看）
    pub(crate) friendly: Option<String>,
}

impl MonitorMeta {
    /// 控制台给这块屏写绑定用的规范选择器（控制台不自己拼——单一真源）。
    /// 主屏写 `primary`（组件跟着系统主屏走）；其余优先 `id:`（穿换口 / 换坞漂移），
    /// 实在身份不明才退到编号 / `secondary`。
    #[allow(dead_code)]
    pub(crate) fn preferred_selector(&self) -> String {
        if self.primary {
            return "primary".to_string();
        }
        if let Some(id) = &self.id {
            return format!("id:{id}");
        }
        if let Some(number) = self.number {
            return number.to_string();
        }
        "secondary".to_string()
    }
}

/// 组件集入口的解析结果。
///
/// `Failed` 的绑定照样参与「先命中先用」——它占住那块屏、顶上安全模式页，把配置问题
/// 显式暴露出来（不静默回退到别的组件集，也不冒充实验台页）。
#[derive(Debug, Clone)]
pub(crate) enum Entry {
    /// 入口可用：画布直接加载这个 URL。
    Ready(url::Url),
    /// 入口不可用：画布加载安全模式页（原因随行，进日志与页面）。
    Failed(String),
}

/// 绑定表里解析成功的一条
#[derive(Debug, Clone)]
pub(crate) struct Binding {
    pub(crate) raw_target: String,
    pub(crate) selector: Selector,
    pub(crate) entry: Entry,
    pub(crate) set_display: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn monitor(number: u32, primary: bool, id: Option<&str>) -> MonitorMeta {
        MonitorMeta {
            name: format!(r"\\.\DISPLAY{number}"),
            number: Some(number),
            primary,
            position: (0, 0),
            size: (1920, 1080),
            scale: 1.0,
            id: id.map(str::to_string),
            friendly: Some("DELL U2415".to_string()),
        }
    }

    fn binding(target: &str) -> Binding {
        Binding {
            raw_target: target.to_string(),
            selector: Selector::parse(target).expect("选择器应可解析"),
            entry: Entry::Failed("测试".to_string()),
            set_display: "sets/x/index.html".to_string(),
        }
    }

    #[test]
    fn id_selector_parses_and_only_matches_its_identity() {
        let selector = Selector::parse("id:DEL4098-8J0X123").expect("id: 应可解析");
        assert!(selector.matches(&monitor(2, false, Some("DEL4098-8J0X123"))));
        assert!(
            !selector.matches(&monitor(2, false, Some("DEL4098-OTHER"))),
            "别把别的屏当成同一块"
        );
        assert!(
            !selector.matches(&monitor(2, false, None)),
            "读不到身份的屏不认 id: ——宁可空槽也不能挂错"
        );
        assert!(
            Selector::parse("id:").is_none(),
            "空身份 = 写错，不静默当天通配"
        );
        assert!(Selector::parse("id:   ").is_none());
    }

    #[test]
    fn claim_takes_first_match_in_written_order() {
        let bindings = [
            binding("secondary"),
            binding("id:DEL4098-8J0X123"),
            binding("*"),
        ];
        // 主屏：secondary 不中 → id: 不中 → * 命中（第 3 条）
        assert_eq!(claim(&bindings, &monitor(1, true, Some("X"))), Some(2));
        // 副屏且身份对上：第 2 条先命中（前一条 secondary 也命中 → 应是第 1 条）
        assert_eq!(
            claim(&bindings, &monitor(2, false, Some("DEL4098-8J0X123"))),
            Some(0),
            "书写顺序 = 优先级，先命中先用"
        );
    }

    #[test]
    fn preferred_selector_follows_screen_role() {
        assert_eq!(monitor(1, true, Some("X")).preferred_selector(), "primary");
        assert_eq!(
            monitor(2, false, Some("DEL4098-8J0X123")).preferred_selector(),
            "id:DEL4098-8J0X123"
        );
        assert_eq!(monitor(3, false, None).preferred_selector(), "3");
        let mut nameless = monitor(4, false, None);
        nameless.number = None;
        assert_eq!(nameless.preferred_selector(), "secondary");
    }
}
