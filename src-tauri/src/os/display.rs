//! 显示原语（OS 接口层）：显示器枚举 / 主屏 / 物理矩形与缩放 / EDID 三级身份 / 友好名。
//!
//! 职责：直接向 Windows 读取当前活动输出，组装成纯数据 `MonitorMeta` 交给上层；
//! 上层（绑定 / 编排）不碰任何 Win32 类型。
//! 矩形与缩放的物理像素口径依赖进程已设置 per-monitor DPI awareness（Tauri/tao 启动时设置）。
//!
//! 身份三级降级：① EDID 序列号字符串 → ② EDID 32 位序列号 → ③ 设备实例路径。
//! 任何一步失败都退化成 None，不 panic、不阻塞（身份是加分项，不是渲染的前提）。

use crate::domain::binding::MonitorMeta;
use windows::Win32::Devices::Display::{
    DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME, DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME,
    DISPLAYCONFIG_MODE_INFO, DISPLAYCONFIG_PATH_INFO, DISPLAYCONFIG_SOURCE_DEVICE_NAME,
    DISPLAYCONFIG_TARGET_DEVICE_NAME, DisplayConfigGetDeviceInfo, GetDisplayConfigBufferSizes,
    QDC_ONLY_ACTIVE_PATHS, QueryDisplayConfig,
};
use windows::Win32::Foundation::{LPARAM, RECT, WIN32_ERROR};
use windows::Win32::Graphics::Gdi::{
    EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFOEXW,
};
use windows::Win32::System::Registry::{
    HKEY, HKEY_LOCAL_MACHINE, KEY_READ, REG_VALUE_TYPE, RegCloseKey, RegOpenKeyExW,
    RegQueryValueExW,
};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::WindowsAndMessaging::MONITORINFOF_PRIMARY;
use windows::core::{BOOL, PCWSTR};

/// 枚举当前所有活动显示器（按位置排序）。
pub(crate) fn read_topology() -> Vec<MonitorMeta> {
    let mut raw: Vec<RawMonitor> = Vec::new();
    unsafe {
        let _ = EnumDisplayMonitors(
            None,
            None,
            Some(collect_monitor),
            LPARAM(&mut raw as *mut Vec<RawMonitor> as isize),
        );
    }
    let identities = identities();
    let mut monitors: Vec<MonitorMeta> = raw
        .into_iter()
        .map(|entry| {
            let identity = identities.iter().find(|i| i.gdi_name == entry.gdi_name);
            MonitorMeta {
                name: entry.gdi_name,
                number: entry.number,
                primary: entry.primary,
                position: entry.position,
                size: entry.size,
                scale: entry.scale,
                id: identity.and_then(|i| i.id.clone()),
                friendly: identity.and_then(|i| i.friendly.clone()),
            }
        })
        .collect();
    monitors.sort_by_key(|m| (m.position.0, m.position.1));
    monitors
}

/// 回调收集的原始显示器事实（身份在枚举结束后再合并）。
struct RawMonitor {
    gdi_name: String,
    number: Option<u32>,
    primary: bool,
    position: (i32, i32),
    size: (u32, u32),
    scale: f64,
}

unsafe extern "system" fn collect_monitor(
    hmonitor: HMONITOR,
    _hdc: HDC,
    _rect: *mut RECT,
    lparam: LPARAM,
) -> BOOL {
    unsafe {
        let out = &mut *(lparam.0 as *mut Vec<RawMonitor>);
        let mut info = MONITORINFOEXW::default();
        info.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
        if !GetMonitorInfoW(hmonitor, &mut info.monitorInfo).as_bool() {
            return BOOL(1);
        }
        let gdi_name = wide_to_string(&info.szDevice);
        let number = gdi_name
            .rsplit_once("DISPLAY")
            .and_then(|(_, n)| n.parse().ok());
        let rect = info.monitorInfo.rcMonitor;
        let mut dpi_x = 0u32;
        let mut dpi_y = 0u32;
        let scale = match GetDpiForMonitor(hmonitor, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y) {
            Ok(()) if dpi_x > 0 => dpi_x as f64 / 96.0,
            _ => 1.0,
        };
        out.push(RawMonitor {
            gdi_name,
            number,
            primary: info.monitorInfo.dwFlags & MONITORINFOF_PRIMARY != 0,
            position: (rect.left, rect.top),
            size: (
                (rect.right - rect.left).max(0) as u32,
                (rect.bottom - rect.top).max(0) as u32,
            ),
            scale,
        });
        BOOL(1)
    }
}

/// 一块活动显示输出的身份对照项。
struct DisplayIdentity {
    /// `\\.\DISPLAYn`（与显示器枚举的 gdi 名称对齐）
    gdi_name: String,
    /// 稳定身份（如 `DEL4098-8J0X123`）；三级降级全落空时为 None
    id: Option<String>,
    /// 显示器友好名（系统给的型号串，如 `DELL U2415`）
    friendly: Option<String>,
}

/// 读当前活动输出的身份对照表；读不到（老系统 / 远程会话 / 权限）返回空表。
fn identities() -> Vec<DisplayIdentity> {
    let Some(paths) = active_paths() else {
        return Vec::new();
    };
    let mut out = Vec::with_capacity(paths.len());
    for path in &paths {
        let Some(gdi_name) = source_name(path) else {
            continue;
        };
        let target = target_name(path);
        let device_path = target
            .as_ref()
            .map(|t| wide_to_string(&t.monitorDevicePath))
            .unwrap_or_default();
        let friendly = target
            .as_ref()
            .map(|t| wide_to_string(&t.monitorFriendlyDeviceName))
            .filter(|name| !name.trim().is_empty());
        let id = compose_id(&device_path);
        out.push(DisplayIdentity {
            gdi_name,
            id,
            friendly,
        });
    }
    out
}

/// 活动显示路径（`QDC_ONLY_ACTIVE_PATHS`）；失败返回 None。
fn active_paths() -> Option<Vec<DISPLAYCONFIG_PATH_INFO>> {
    unsafe {
        let mut path_count = 0u32;
        let mut mode_count = 0u32;
        if GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut path_count, &mut mode_count)
            != WIN32_ERROR(0)
        {
            return None;
        }
        if path_count == 0 {
            return Some(Vec::new());
        }
        let mut paths = vec![DISPLAYCONFIG_PATH_INFO::default(); path_count as usize];
        let mut modes = vec![DISPLAYCONFIG_MODE_INFO::default(); mode_count as usize];
        let rc = QueryDisplayConfig(
            QDC_ONLY_ACTIVE_PATHS,
            &mut path_count,
            paths.as_mut_ptr(),
            &mut mode_count,
            modes.as_mut_ptr(),
            None,
        );
        if rc != WIN32_ERROR(0) {
            return None;
        }
        paths.truncate(path_count as usize);
        Some(paths)
    }
}

/// 路径的源设备名（`\\.\DISPLAYn`）。
fn source_name(path: &DISPLAYCONFIG_PATH_INFO) -> Option<String> {
    unsafe {
        let mut info = DISPLAYCONFIG_SOURCE_DEVICE_NAME::default();
        info.header.r#type = DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME;
        info.header.size = std::mem::size_of::<DISPLAYCONFIG_SOURCE_DEVICE_NAME>() as u32;
        info.header.adapterId = path.sourceInfo.adapterId;
        info.header.id = path.sourceInfo.id;
        if DisplayConfigGetDeviceInfo(&mut info.header) != 0 {
            return None;
        }
        Some(wide_to_string(&info.viewGdiDeviceName))
    }
}

/// 路径的目标设备名（友好名 + 设备路径）。
fn target_name(path: &DISPLAYCONFIG_PATH_INFO) -> Option<DISPLAYCONFIG_TARGET_DEVICE_NAME> {
    unsafe {
        let mut info = DISPLAYCONFIG_TARGET_DEVICE_NAME::default();
        info.header.r#type = DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME;
        info.header.size = std::mem::size_of::<DISPLAYCONFIG_TARGET_DEVICE_NAME>() as u32;
        info.header.adapterId = path.targetInfo.adapterId;
        info.header.id = path.targetInfo.id;
        if DisplayConfigGetDeviceInfo(&mut info.header) != 0 {
            return None;
        }
        Some(info)
    }
}

/// 定宽 UTF-16 缓冲 → String（到第一个 NUL 为止）。
fn wide_to_string(buf: &[u16]) -> String {
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..end]).trim().to_string()
}

/// 设备路径 → 稳定身份串（三级降级）。
///
/// 设备路径形如 `\\?\DISPLAY#DEL4098#5&2f0e1a2b&0&UID4353#{e6f07b5f-…}`：
/// `DISPLAY` = 设备类，`DEL4098` = 厂商 + 产品码，第三段 = 实例路径（含端口 / 容器信息）。
fn compose_id(device_path: &str) -> Option<String> {
    let (hardware, instance) = enum_key_parts(device_path)?;
    let edid = read_edid(&hardware, &instance);
    Some(compose_id_from_parts(&hardware, &instance, edid.as_deref()))
}

/// 纯逻辑：由枚举键硬件段 / 实例段 + EDID 决定身份串（三级降级）。
fn compose_id_from_parts(hardware: &str, instance: &str, edid: Option<&[u8]>) -> String {
    if let Some(serial) = edid.and_then(edid_serial_string) {
        return format!("{hardware}-{}", sanitize_id_part(&serial));
    }
    if let Some(serial) = edid.and_then(edid_serial_number) {
        return format!("{hardware}-{serial:08X}");
    }
    // ③ 设备实例路径：同口同屏稳定；换口会漂移（但总比编号稳定）
    format!("{hardware}-{}", sanitize_id_part(instance))
}

/// 设备路径 → （枚举键硬件段，枚举键实例段）。
fn enum_key_parts(device_path: &str) -> Option<(String, String)> {
    let rest = device_path.strip_prefix(r"\\?\")?;
    let mut parts = rest.split('#');
    let class = parts.next()?;
    let hardware = parts.next()?;
    let instance = parts.next()?;
    if !class.eq_ignore_ascii_case("DISPLAY") || hardware.is_empty() || instance.is_empty() {
        return None;
    }
    Some((hardware.to_string(), instance.to_string()))
}

/// 身份串净化：只留可安全写进 toml / 看得清的可打印 ASCII（其余折成 `-`）。
fn sanitize_id_part(raw: &str) -> String {
    let cleaned: String = raw
        .trim()
        .chars()
        .map(|ch| match ch {
            ch if ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.' | '&') => ch,
            _ => '-',
        })
        .collect();
    cleaned.trim_matches('-').chars().take(64).collect()
}

/// EDID 序列号字符串（描述符 tag `0xFF`；EDID 1.3+）。
fn edid_serial_string(edid: &[u8]) -> Option<String> {
    if edid.len() < 128 {
        return None;
    }
    for slot in 0..4 {
        let offset = 54 + slot * 18;
        let block = edid.get(offset..offset + 18)?;
        if block[0] == 0 && block[1] == 0 && block[2] == 0 && block[3] == 0xFF && block[4] == 0 {
            let text: String = block[5..]
                .iter()
                .take_while(|&&byte| byte != 0 && byte != 0x0A)
                .map(|&byte| byte as char)
                .collect();
            let text = text.trim().to_string();
            // 全 0 / 全空白 = 厂商「没写序列号」的常见写法（本机 AOC 实测 `0000000000000`）：
            // 当它不存在，继续往下降级——拿一串 0 当身份证只会让人看不懂
            let meaningful = text
                .chars()
                .any(|ch| ch.is_ascii_alphanumeric() && ch != '0');
            return meaningful.then_some(text);
        }
    }
    None
}

/// EDID 32 位序列号（字节 12–15，小端）；0 / 全 1 视为「没写」。
fn edid_serial_number(edid: &[u8]) -> Option<u32> {
    let bytes = edid.get(12..16)?;
    let value = u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
    (value != 0 && value != u32::MAX).then_some(value)
}

/// 读显示器 EDID（枚举键下的 `Device Parameters\EDID`，REG_BINARY）。
/// 为什么走注册表而不是 SetupAPI：显示配置已经给了枚举键路径，少一层设备枚举。
fn read_edid(hardware: &str, instance: &str) -> Option<Vec<u8>> {
    let subkey =
        format!(r"SYSTEM\CurrentControlSet\Enum\DISPLAY\{hardware}\{instance}\Device Parameters");
    let subkey_wide: Vec<u16> = subkey.encode_utf16().chain(std::iter::once(0)).collect();
    let value_wide: Vec<u16> = "EDID".encode_utf16().chain(std::iter::once(0)).collect();
    unsafe {
        let mut key = HKEY(std::ptr::null_mut());
        if RegOpenKeyExW(
            HKEY_LOCAL_MACHINE,
            PCWSTR(subkey_wide.as_ptr()),
            None,
            KEY_READ,
            &mut key,
        ) != WIN32_ERROR(0)
        {
            return None;
        }
        let mut kind = REG_VALUE_TYPE::default();
        let mut len = 0u32;
        let probe = RegQueryValueExW(
            key,
            PCWSTR(value_wide.as_ptr()),
            None,
            Some(&mut kind),
            None,
            Some(&mut len),
        );
        // EDID 最长 256 字节（1.4 扩展块可到 512）；离谱长度直接放弃
        if probe != WIN32_ERROR(0) || len == 0 || len > 4096 {
            let _ = RegCloseKey(key);
            return None;
        }
        let mut buffer = vec![0u8; len as usize];
        let read = RegQueryValueExW(
            key,
            PCWSTR(value_wide.as_ptr()),
            None,
            Some(&mut kind),
            Some(buffer.as_mut_ptr()),
            Some(&mut len),
        );
        let _ = RegCloseKey(key);
        if read != WIN32_ERROR(0) {
            return None;
        }
        buffer.truncate(len as usize);
        Some(buffer)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PATH: &str =
        r"\\?\DISPLAY#DEL4098#5&2f0e1a2b&0&UID4353#{e6f07b5f-ee96-4fb9-b11d-8f21ec4da51e}";

    /// 最小 128 字节 EDID：描述符块里放一个序列号字符串。
    fn edid_with_serial_string(serial: &str) -> Vec<u8> {
        let mut edid = vec![0u8; 128];
        let offset = 54 + 18; // 第二个描述符块
        edid[offset] = 0;
        edid[offset + 1] = 0;
        edid[offset + 2] = 0;
        edid[offset + 3] = 0xFF;
        edid[offset + 4] = 0;
        for (i, byte) in serial.bytes().enumerate().take(13) {
            edid[offset + 5 + i] = byte;
        }
        edid
    }

    fn edid_with_serial_number(serial: u32) -> Vec<u8> {
        let mut edid = vec![0u8; 128];
        edid[12..16].copy_from_slice(&serial.to_le_bytes());
        edid
    }

    fn id_from_edid(path: &str, edid: Option<&[u8]>) -> Option<String> {
        let (hardware, instance) = enum_key_parts(path)?;
        Some(compose_id_from_parts(&hardware, &instance, edid))
    }

    #[test]
    fn enum_key_parts_splits_device_path() {
        let (hardware, instance) = enum_key_parts(PATH).expect("应能拆出枚举键");
        assert_eq!(hardware, "DEL4098");
        assert_eq!(instance, "5&2f0e1a2b&0&UID4353");
        assert!(
            enum_key_parts(r"\\.\DISPLAY1").is_none(),
            "不是设备路径 = None"
        );
        assert!(
            enum_key_parts(r"\\?\ROOT#RDP#0#{x}").is_none(),
            "非 DISPLAY 类 = None"
        );
    }

    #[test]
    fn edid_serial_prefers_string_then_number() {
        let edid = edid_with_serial_string("8J0X123");
        assert_eq!(edid_serial_string(&edid).as_deref(), Some("8J0X123"));

        let numeric = edid_with_serial_number(0x1A2B3C4D);
        assert_eq!(
            edid_serial_string(&numeric),
            None,
            "没有 0xFF 描述符 = 无字符串"
        );
        assert_eq!(edid_serial_number(&numeric), Some(0x1A2B3C4D));

        let zeros = vec![0u8; 128];
        assert_eq!(edid_serial_number(&zeros), None, "0 = 没写序列号");
        assert!(edid_serial_string(&zeros).is_none());
        // 全 0 的序列号字符串 = 没写（AOC 实测）——不许当身份证
        assert!(
            edid_serial_string(&edid_with_serial_string("0000000000000")).is_none(),
            "全 0 序列号应降级到下一级"
        );
        assert_eq!(
            edid_serial_string(&edid_with_serial_string("0A0B")).as_deref(),
            Some("0A0B"),
            "含非 0 字符的正常序列号照收"
        );
    }

    #[test]
    fn compose_id_uses_string_then_number_then_instance() {
        let string = edid_with_serial_string("8J0X123");
        assert_eq!(
            id_from_edid(PATH, Some(&string)).as_deref(),
            Some("DEL4098-8J0X123")
        );

        let number = edid_with_serial_number(0x00A1B2C3);
        assert_eq!(
            id_from_edid(PATH, Some(&number)).as_deref(),
            Some("DEL4098-00A1B2C3")
        );

        // 字符串全 0 → 降级到 32 位序列号
        let mut zeros_string = edid_with_serial_string("0000000000000");
        zeros_string[12..16].copy_from_slice(&0x00A1B2C3u32.to_le_bytes());
        assert_eq!(
            id_from_edid(PATH, Some(&zeros_string)).as_deref(),
            Some("DEL4098-00A1B2C3")
        );

        // 没有 EDID / 序列号全 0 / 全 1 → 设备实例路径兜底
        assert_eq!(
            id_from_edid(PATH, None).as_deref(),
            Some("DEL4098-5&2f0e1a2b&0&UID4353")
        );
        let all_ones = edid_with_serial_number(u32::MAX);
        assert_eq!(
            id_from_edid(PATH, Some(&all_ones)).as_deref(),
            Some("DEL4098-5&2f0e1a2b&0&UID4353")
        );

        // 非 DISPLAY 设备路径 → None
        assert!(id_from_edid(r"\\?\ROOT#RDP#0#{x}", Some(&string)).is_none());
    }

    #[test]
    fn sanitize_keeps_toml_safe_chars() {
        assert_eq!(sanitize_id_part(" 8J0X 123 "), "8J0X-123");
        assert_eq!(
            sanitize_id_part("5&2f0e1a2b&0&UID4353"),
            "5&2f0e1a2b&0&UID4353"
        );
        assert_eq!(sanitize_id_part(r#"a\\b"c"#), "a--b-c");
        assert!(sanitize_id_part("Ünïcode").len() <= 64);
    }
}
