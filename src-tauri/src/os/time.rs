//! 时间原语（OS 接口层）：系统时间 / 本地时区偏移。
//!
//! 红线：只返回事实，不做话题格式；`data/time` 负责组装 `time` 话题样本。

use windows::Win32::Foundation::SYSTEMTIME;
use windows::Win32::System::SystemInformation::{GetLocalTime, GetSystemTime};

/// Unix 毫秒时间戳（UTC）。
pub(crate) fn epoch_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("system clock before unix epoch")
        .as_millis() as i64
}

/// 本地时区相对 UTC 的偏移（分钟；东八区 = 480），包含当前夏令时。
pub(crate) fn local_offset_min() -> i32 {
    let local = unsafe { GetLocalTime() };
    let utc = unsafe { GetSystemTime() };
    let diff_secs = systemtime_to_secs(&local) - systemtime_to_secs(&utc);
    (diff_secs as f64 / 60.0).round() as i32
}

fn systemtime_to_secs(st: &SYSTEMTIME) -> i64 {
    let days = days_from_civil(st.wYear as i64, st.wMonth as i64, st.wDay as i64);
    days * 86_400 + st.wHour as i64 * 3_600 + st.wMinute as i64 * 60 + st.wSecond as i64
}

fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let y = if month <= 2 { year - 1 } else { year };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = if month > 2 { month - 3 } else { month + 9 };
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn days_from_civil_matches_known_dates() {
        assert_eq!(days_from_civil(1970, 1, 1), 0);
        assert_eq!(days_from_civil(2023, 11, 14), 19_675);
    }

    #[test]
    fn systemtime_to_secs_handles_leap_day() {
        let st = SYSTEMTIME {
            wYear: 2024,
            wMonth: 2,
            wDayOfWeek: 0,
            wDay: 29,
            wHour: 12,
            wMinute: 34,
            wSecond: 56,
            wMilliseconds: 0,
        };
        let base = SYSTEMTIME {
            wYear: 2024,
            wMonth: 2,
            wDayOfWeek: 0,
            wDay: 28,
            wHour: 12,
            wMinute: 34,
            wSecond: 56,
            wMilliseconds: 0,
        };
        assert_eq!(systemtime_to_secs(&st) - systemtime_to_secs(&base), 86_400);
    }

    #[test]
    fn local_offset_is_a_plausible_minute_value() {
        let offset = local_offset_min();
        assert!((-12 * 60..=14 * 60).contains(&offset), "offset={offset}");
        assert_eq!(offset % 15, 0, "offset={offset}");
    }
}
