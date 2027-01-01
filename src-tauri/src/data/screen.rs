//! `screen` 话题：当前显示器拓扑 + per-canvas `self` 注入。

use serde_json::{Value, json};

use crate::domain::binding::MonitorMeta;

pub(crate) fn sample() -> Value {
    let monitors = crate::os::display::read_topology();
    json!({
        "monitors": monitors.iter().map(monitor_json).collect::<Vec<_>>(),
    })
}

fn monitor_json(monitor: &MonitorMeta) -> Value {
    json!({
        "name": monitor.name,
        "number": monitor.number,
        "primary": monitor.primary,
        "position": [monitor.position.0, monitor.position.1],
        "size": [monitor.size.0, monitor.size.1],
        "scale": monitor.scale,
    })
}

/// 出口加工：注入本画布所在屏（不在已知屏上 → null）。
pub(crate) fn decorate(sample: &mut Value, self_monitor: Option<&MonitorMeta>) {
    let self_json = self_monitor.map(monitor_json).unwrap_or(Value::Null);
    if let Some(object) = sample.as_object_mut() {
        object.insert("self".to_string(), self_json);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn meta(name: &str) -> MonitorMeta {
        MonitorMeta {
            name: name.to_string(),
            number: Some(2),
            primary: true,
            position: (0, 0),
            size: (1920, 1080),
            scale: 1.0,
            id: None,
            friendly: None,
        }
    }

    #[test]
    fn decorate_injects_self_or_null() {
        let mut sample = json!({ "monitors": [] });
        decorate(&mut sample, Some(&meta("\\\\.\\DISPLAY2")));
        assert_eq!(sample["self"]["number"], 2);
        assert_eq!(sample["self"]["name"], "\\\\.\\DISPLAY2");
        assert_eq!(sample["self"]["primary"], true);

        let mut sample = json!({ "monitors": [] });
        decorate(&mut sample, None);
        assert!(sample["self"].is_null(), "不在已知屏上 → self = null");
    }

    #[test]
    fn sample_reports_monitor_fields() {
        let sample = sample();
        let monitors = sample["monitors"].as_array().expect("monitors array");
        assert!(!monitors.is_empty(), "本机应有活动显示器");
        for monitor in monitors {
            assert!(monitor["name"].is_string());
            assert!(monitor["number"].is_number() || monitor["number"].is_null());
            assert!(monitor["primary"].is_boolean());
            assert_eq!(monitor["position"].as_array().map(Vec::len), Some(2));
            assert_eq!(monitor["size"].as_array().map(Vec::len), Some(2));
            assert!(monitor["scale"].as_f64().is_some());
        }
        assert!(sample.get("self").is_none(), "裸样本不带 self");
    }
}
