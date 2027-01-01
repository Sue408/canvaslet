//! 系统状态原语（OS 接口层）：电池 / CPU 时间 / 内存 / 网络接口计数器。
//!
//! 只返回原始计数与事实；差值、速率、字段降级归 data/system。

use std::ffi::c_void;
use std::mem::size_of;

use windows::Win32::Foundation::FILETIME;
use windows::Win32::NetworkManagement::IpHelper::{FreeMibTable, GetIfTable2, MIB_IF_TABLE2};
use windows::Win32::NetworkManagement::Ndis::IfOperStatusUp;
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows::Win32::System::Threading::GetSystemTimes;

#[derive(Debug, Clone, Copy)]
pub(crate) struct BatteryRaw {
    pub(crate) percent: Option<u8>,
    pub(crate) charging: bool,
    pub(crate) ac: Option<bool>,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct MemoryRaw {
    pub(crate) total_bytes: u64,
    pub(crate) avail_bytes: u64,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct NetRaw {
    pub(crate) down_bytes: u64,
    pub(crate) up_bytes: u64,
    pub(crate) up: bool,
}

/// 电池状态；无电池设备 / 读取失败 → None。
pub(crate) fn battery() -> Option<BatteryRaw> {
    let mut status = SYSTEM_POWER_STATUS::default();
    unsafe { GetSystemPowerStatus(&mut status) }.ok()?;
    const BATTERY_FLAG_NO_BATTERY: u8 = 128;
    const BATTERY_FLAG_CHARGING: u8 = 8;
    if status.BatteryFlag == BATTERY_FLAG_NO_BATTERY {
        return None;
    }
    let percent = match status.BatteryLifePercent {
        255 => None,
        value => Some(value),
    };
    let ac = match status.ACLineStatus {
        0 => Some(false),
        1 => Some(true),
        _ => None,
    };
    let charging = status.BatteryFlag != 255 && status.BatteryFlag & BATTERY_FLAG_CHARGING != 0;
    Some(BatteryRaw {
        percent,
        charging,
        ac,
    })
}

/// (idle, total) 累计 CPU 时间计数；kernel 时间含 idle，与 user 相加 = 总时间。
pub(crate) fn cpu_counters() -> Option<(u64, u64)> {
    unsafe {
        let mut idle = FILETIME::default();
        let mut kernel = FILETIME::default();
        let mut user = FILETIME::default();
        GetSystemTimes(Some(&mut idle), Some(&mut kernel), Some(&mut user)).ok()?;
        let flat =
            |time: &FILETIME| ((time.dwHighDateTime as u64) << 32) | time.dwLowDateTime as u64;
        Some((flat(&idle), flat(&kernel) + flat(&user)))
    }
}

/// 物理内存总量与可用量（字节）。
pub(crate) fn memory() -> Option<MemoryRaw> {
    let mut status = MEMORYSTATUSEX {
        dwLength: size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    unsafe { GlobalMemoryStatusEx(&mut status) }.ok()?;
    Some(MemoryRaw {
        total_bytes: status.ullTotalPhys,
        avail_bytes: status.ullAvailPhys,
    })
}

/// 物理硬件网卡累计字节与是否有活动接口（排除 loopback / 虚拟口）。
pub(crate) fn net_counters() -> Option<NetRaw> {
    unsafe {
        let mut table: *mut MIB_IF_TABLE2 = std::ptr::null_mut();
        if GetIfTable2(&mut table) != windows::Win32::Foundation::NO_ERROR || table.is_null() {
            return None;
        }
        let table_ref = &*table;
        let rows =
            std::slice::from_raw_parts(table_ref.Table.as_ptr(), table_ref.NumEntries as usize);
        let mut down_bytes = 0u64;
        let mut up_bytes = 0u64;
        let mut up = false;
        for row in rows {
            if row.OperStatus != IfOperStatusUp {
                continue;
            }
            // InterfaceAndOperStatusFlags 位域 bit0 = HardwareInterface
            if row.InterfaceAndOperStatusFlags._bitfield & 0x01 == 0 {
                continue;
            }
            up = true;
            down_bytes = down_bytes.saturating_add(row.InOctets);
            up_bytes = up_bytes.saturating_add(row.OutOctets);
        }
        FreeMibTable(table as *const c_void);
        Some(NetRaw {
            down_bytes,
            up_bytes,
            up,
        })
    }
}
