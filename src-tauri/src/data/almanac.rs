//! `almanac` 话题：农历（系统历法 + 闰月位置表折算）+ 月相（纯算法）。
//!
//! 每 10min 采样；两个数据面各自降级：农历读取失败 null；月相恒可用。

use crate::os::calendar::LunarRaw;

/// 朔望月平均长度（天）。
const SYNODIC_MONTH_DAYS: f64 = 29.530_588_853;
/// 基准新月（2000-01-06 18:14 UTC）的 Unix 秒。
const NEW_MOON_EPOCH_UNIX: f64 = 947_182_440.0;

/// 闰月位置表（1901..=2100，值 = 闰月的含闰占位月序；0 = 无闰）。
const LEAP_MONTH_SEQ: [u8; 200] = [
    0, 0, 6, 0, 0, 5, 0, 0, 3, 0, 7, 0, 0, 6, 0, 0, 3, 0, 8, 0, 0, 6, 0, 0, 5, 0, 0, 3, 0, 7, 0, 0,
    6, 0, 0, 4, 0, 8, 0, 0, 7, 0, 0, 5, 0, 0, 3, 0, 8, 0, 0, 6, 0, 0, 4, 0, 9, 0, 0, 7, 0, 0, 5, 0,
    0, 4, 0, 8, 0, 0, 6, 0, 0, 5, 0, 9, 0, 0, 7, 0, 0, 5, 0, 11, 0, 0, 7, 0, 0, 6, 0, 0, 4, 0, 9,
    0, 0, 6, 0, 0, 5, 0, 0, 3, 0, 8, 0, 0, 6, 0, 0, 5, 0, 10, 0, 0, 7, 0, 0, 5, 0, 0, 3, 0, 7, 0,
    0, 6, 0, 0, 4, 0, 12, 0, 0, 7, 0, 0, 6, 0, 0, 3, 0, 8, 0, 0, 6, 0, 0, 4, 0, 9, 0, 0, 7, 0, 0,
    5, 0, 0, 4, 0, 8, 0, 0, 6, 0, 0, 5, 0, 9, 0, 0, 7, 0, 0, 5, 0, 0, 4, 0, 8, 0, 0, 6, 0, 0, 5, 0,
    9, 0, 0, 7, 0, 0, 5, 0, 0, 3, 0,
];

pub(crate) fn sample() -> serde_json::Value {
    let epoch_ms = crate::os::time::epoch_ms();
    let moon_phase = (moon_phase(epoch_ms as f64 / 1000.0) * 1000.0).round() / 1000.0;
    serde_json::json!({
        "epochMs": epoch_ms,
        "lunar": crate::os::calendar::lunar_now().and_then(lunar_from_raw),
        "moonPhase": moon_phase,
    })
}

/// 系统历法原始字段 → 传统语义农历样本；表外年份按无闰处理。
fn lunar_from_raw(raw: LunarRaw) -> Option<serde_json::Value> {
    let year = raw.year + 1983;
    let leap_seq = leap_month_seq(year);
    let (month, leap) = if leap_seq != 0 && raw.month_seq == leap_seq as i32 {
        (raw.month_seq - 1, true)
    } else if leap_seq != 0 && raw.month_seq > leap_seq as i32 {
        (raw.month_seq - 1, false)
    } else {
        (raw.month_seq, false)
    };
    Some(serde_json::json!({
        "year": year,
        "month": month,
        "day": raw.day,
        "leap": leap,
    }))
}

fn leap_month_seq(lunar_year: i32) -> u8 {
    let idx = lunar_year - 1901;
    if idx < 0 || idx as usize >= LEAP_MONTH_SEQ.len() {
        return 0;
    }
    LEAP_MONTH_SEQ[idx as usize]
}

fn moon_phase(now_unix: f64) -> f64 {
    let days = (now_unix - NEW_MOON_EPOCH_UNIX) / 86_400.0;
    (days / SYNODIC_MONTH_DAYS).rem_euclid(1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unix_secs_utc_noon(year: i64, month: i64, day: i64) -> i64 {
        let y = if month <= 2 { year - 1 } else { year };
        let era = if y >= 0 { y } else { y - 399 } / 400;
        let yoe = y - era * 400;
        let mp = if month > 2 { month - 3 } else { month + 9 };
        let doy = (153 * mp + 2) / 5 + day - 1;
        let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
        let days = era * 146_097 + doe - 719_468;
        days * 86_400 + 12 * 3_600
    }

    #[test]
    fn moon_phase_anchors() {
        assert!((moon_phase(NEW_MOON_EPOCH_UNIX) - 0.0).abs() < 0.01);
        let half = NEW_MOON_EPOCH_UNIX + SYNODIC_MONTH_DAYS / 2.0 * 86_400.0;
        assert!((moon_phase(half) - 0.5).abs() < 0.01);
        let first_quarter = NEW_MOON_EPOCH_UNIX + SYNODIC_MONTH_DAYS / 4.0 * 86_400.0;
        assert!((moon_phase(first_quarter) - 0.25).abs() < 0.01);
        let last_quarter = NEW_MOON_EPOCH_UNIX + SYNODIC_MONTH_DAYS * 0.75 * 86_400.0;
        assert!((moon_phase(last_quarter) - 0.75).abs() < 0.01);
        for k in 0..40 {
            let t = NEW_MOON_EPOCH_UNIX + k as f64 * 3.7 * 86_400.0;
            let phase = moon_phase(t);
            assert!((0.0..1.0).contains(&phase));
        }
    }

    #[test]
    fn lunar_conversion_uses_leap_table_pure() {
        // 2023 闰二月：闰月本身（月序 3）→ 二月闰
        let leap = lunar_from_raw(LunarRaw {
            year: 2023 - 1983,
            month_seq: 3,
            day: 11,
        })
        .unwrap();
        assert_eq!(
            (
                leap["year"].as_i64(),
                leap["month"].as_i64(),
                leap["leap"].as_bool()
            ),
            (Some(2023), Some(2), Some(true))
        );
        // 闰月之后月序整体 +1 修正
        let after = lunar_from_raw(LunarRaw {
            year: 2023 - 1983,
            month_seq: 4,
            day: 1,
        })
        .unwrap();
        assert_eq!(
            (after["month"].as_i64(), after["leap"].as_bool()),
            (Some(3), Some(false))
        );
    }

    #[test]
    fn lunar_calendar_known_anchors() {
        let check = |y: i64, m: i64, d: i64, want: (i64, i64, i64, bool)| {
            let raw = crate::os::calendar::lunar_at_unix_secs(unix_secs_utc_noon(y, m, d))
                .expect("system lunar calendar");
            let value = lunar_from_raw(raw).expect("lunar json");
            let got = (
                value["year"].as_i64().unwrap(),
                value["month"].as_i64().unwrap(),
                value["day"].as_i64().unwrap(),
                value["leap"].as_bool().unwrap(),
            );
            assert_eq!(got, want, "公历 {y}-{m}-{d} 的农历不符");
        };
        check(2026, 2, 17, (2026, 1, 1, false));
        check(2026, 2, 16, (2025, 12, 29, false));
        check(2023, 4, 1, (2023, 2, 11, true));
        check(2025, 8, 1, (2025, 6, 8, true));
        check(2025, 10, 6, (2025, 8, 15, false));
        assert_eq!(LEAP_MONTH_SEQ.len(), 200);
    }
}
