//! 系统历法原语（OS 接口层）：Windows.Globalization 中国农历原始字段。
//!
//! 只返回系统历法给出的原始年号 / 含闰占位的月序 / 日；闰月折算与月相归 data/almanac。

#[cfg(test)]
use windows::Foundation::DateTime;
use windows::Globalization::{Calendar, CalendarIdentifiers};
use windows::Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize};

/// 系统历法原始字段：year = 自 1984 起的年号；month_seq = 含闰占位的月序（1..=13）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct LunarRaw {
    pub(crate) year: i32,
    pub(crate) month_seq: i32,
    pub(crate) day: i32,
}

/// 当前时刻的农历原始字段；系统历法不可用 → None。
pub(crate) fn lunar_now() -> Option<LunarRaw> {
    let calendar = lunar_calendar()?;
    calendar.SetToNow().ok()?;
    read_raw(&calendar)
}

/// 指定 Unix 秒时刻的农历原始字段（按 UTC 时刻写入系统历法）。
#[cfg(test)]
pub(crate) fn lunar_at_unix_secs(unix_secs: i64) -> Option<LunarRaw> {
    let calendar = lunar_calendar()?;
    const WINDOWS_EPOCH_OFFSET_SECS: i64 = 11_644_473_600;
    calendar
        .SetDateTime(DateTime {
            UniversalTime: (unix_secs + WINDOWS_EPOCH_OFFSET_SECS) * 10_000_000,
        })
        .ok()?;
    read_raw(&calendar)
}

fn lunar_calendar() -> Option<Calendar> {
    unsafe {
        let _ = RoInitialize(RO_INIT_MULTITHREADED);
    }
    let calendar = Calendar::new().ok()?;
    let identifier = CalendarIdentifiers::ChineseLunar().ok()?;
    calendar.ChangeCalendarSystem(&identifier).ok()?;
    Some(calendar)
}

fn read_raw(calendar: &Calendar) -> Option<LunarRaw> {
    Some(LunarRaw {
        year: calendar.Year().ok()?,
        month_seq: calendar.Month().ok()?,
        day: calendar.Day().ok()?,
    })
}
