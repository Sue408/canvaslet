//! `media-control({ op })`：SMTC 媒体控制（play-pause / next / previous / stop）。

use serde_json::Value;

use super::Action;
use crate::os::media::MediaOp;
use crate::runtime::Runtime;

pub(crate) const ACTION: Action = Action {
    name: "media-control",
    params: "op: \"play-pause\" | \"next\" | \"previous\" | \"stop\"",
    run,
};

fn parse_op(raw: &str) -> Result<MediaOp, String> {
    match raw {
        "play-pause" => Ok(MediaOp::PlayPause),
        "next" => Ok(MediaOp::Next),
        "previous" => Ok(MediaOp::Previous),
        "stop" => Ok(MediaOp::Stop),
        other => Err(format!(
            "unknown media op: {other} (supported: play-pause / next / previous / stop)"
        )),
    }
}

fn run(_rt: &Runtime, args: &Value) -> Result<Value, String> {
    execute(args, crate::os::media::control)
}

fn execute(
    args: &Value,
    control: impl FnOnce(MediaOp) -> Result<(), String>,
) -> Result<Value, String> {
    let raw = args
        .get("op")
        .and_then(Value::as_str)
        .ok_or_else(|| "media-control requires a string op".to_string())?;
    let op = parse_op(raw)?;
    control(op)?;
    Ok(serde_json::json!({ "ok": true }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn op_parse_accepts_known_and_rejects_unknown() {
        assert_eq!(parse_op("play-pause").unwrap(), MediaOp::PlayPause);
        assert_eq!(parse_op("next").unwrap(), MediaOp::Next);
        assert_eq!(parse_op("previous").unwrap(), MediaOp::Previous);
        assert_eq!(parse_op("stop").unwrap(), MediaOp::Stop);
        assert!(parse_op("seek").is_err(), "未登记的 op 必须被拒");
        assert!(parse_op("").is_err());
    }

    #[test]
    fn no_active_session_is_rejected_and_invalid_op_skips_control() {
        let err = execute(&serde_json::json!({ "op": "play-pause" }), |op| {
            assert_eq!(op, MediaOp::PlayPause);
            Err("no active media session".to_string())
        })
        .expect_err("无会话应拒绝");
        assert!(err.contains("no active media session"), "{err}");

        let err = execute(&serde_json::json!({ "op": "seek" }), |_| {
            panic!("非法 op 不应调用控制原语")
        })
        .expect_err("非法 op 应拒绝");
        assert!(err.contains("unknown media op"), "{err}");

        let err = execute(&serde_json::json!({}), |_| panic!("缺参数不应调用控制原语"))
            .expect_err("缺参数应拒绝");
        assert!(err.contains("requires a string op"), "{err}");
    }
}
