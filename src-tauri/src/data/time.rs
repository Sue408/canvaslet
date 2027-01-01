//! `time` 话题：Unix 毫秒锚点 + 本地时区偏移（分钟，东八区 = 480）。

pub(crate) fn sample() -> serde_json::Value {
    serde_json::json!({
        "epochMs": crate::os::time::epoch_ms(),
        "tzOffsetMin": crate::os::time::local_offset_min(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sample_has_epoch_and_offset_fields() {
        let sample = sample();
        let epoch = sample
            .get("epochMs")
            .and_then(|v| v.as_i64())
            .expect("epochMs");
        assert!(epoch > 1_600_000_000_000, "epoch={epoch}");
        let offset = sample
            .get("tzOffsetMin")
            .and_then(|v| v.as_i64())
            .expect("tzOffsetMin");
        assert!((-12 * 60..=14 * 60).contains(&offset), "offset={offset}");
    }
}
