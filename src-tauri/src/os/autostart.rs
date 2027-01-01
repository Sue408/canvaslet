//! 开机自启原语（OS 接口层）：HKCU\...\Run 值读写。

use std::path::Path;

use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS};
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_READ, KEY_WRITE, REG_SZ, REG_VALUE_TYPE, RegCloseKey,
    RegCreateKeyExW, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW,
};
use windows::core::{HSTRING, PCWSTR};

const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const VALUE_NAME: &str = "Canvaslet";

struct RegKey(HKEY);

impl Drop for RegKey {
    fn drop(&mut self) {
        unsafe {
            let _ = RegCloseKey(self.0);
        }
    }
}

fn quoted_exe(exe: &Path) -> String {
    format!("\"{}\"", exe.display())
}

fn registry_error(action: &str, code: u32) -> String {
    format!("{action} failed (code={code})")
}

fn open_run_key(write: bool, create: bool) -> Result<Option<RegKey>, String> {
    let path = HSTRING::from(RUN_KEY);
    let access = if write {
        KEY_READ | KEY_WRITE
    } else {
        KEY_READ
    };
    let mut key = HKEY::default();
    let status = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(path.as_ptr()),
            None,
            access,
            &mut key,
        )
    };
    if status == ERROR_SUCCESS {
        return Ok(Some(RegKey(key)));
    }
    if status == ERROR_FILE_NOT_FOUND {
        if !create {
            return Ok(None);
        }
        let status = unsafe {
            RegCreateKeyExW(
                HKEY_CURRENT_USER,
                PCWSTR(path.as_ptr()),
                None,
                PCWSTR::null(),
                windows::Win32::System::Registry::REG_OPTION_NON_VOLATILE,
                access,
                None,
                &mut key,
                None,
            )
        };
        if status == ERROR_SUCCESS {
            return Ok(Some(RegKey(key)));
        }
        return Err(registry_error("open Run key", status.0));
    }
    Err(registry_error("open Run key", status.0))
}

fn read_value(name: &str) -> Result<Option<String>, String> {
    let Some(key) = open_run_key(false, false)? else {
        return Ok(None);
    };
    let name = HSTRING::from(name);
    let mut value_type = REG_VALUE_TYPE::default();
    let mut size = 0u32;
    let status = unsafe {
        RegQueryValueExW(
            key.0,
            PCWSTR(name.as_ptr()),
            None,
            Some(&mut value_type),
            None,
            Some(&mut size),
        )
    };
    if status == ERROR_FILE_NOT_FOUND {
        return Ok(None);
    }
    if status != ERROR_SUCCESS {
        return Err(registry_error("query Run value", status.0));
    }
    if value_type != REG_SZ {
        return Ok(None);
    }
    let mut bytes = vec![0u8; size as usize];
    let status = unsafe {
        RegQueryValueExW(
            key.0,
            PCWSTR(name.as_ptr()),
            None,
            Some(&mut value_type),
            Some(bytes.as_mut_ptr()),
            Some(&mut size),
        )
    };
    if status != ERROR_SUCCESS {
        return Err(registry_error("read Run value", status.0));
    }
    if value_type != REG_SZ {
        return Ok(None);
    }
    bytes.truncate(size as usize);
    let units: Vec<u16> = bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| u16::from_le_bytes(*pair))
        .collect();
    let trimmed = units
        .iter()
        .position(|unit| *unit == 0)
        .map(|end| &units[..end])
        .unwrap_or(&units);
    Ok(Some(String::from_utf16_lossy(trimmed)))
}

fn is_enabled_named(exe: &Path, name: &str) -> Result<bool, String> {
    Ok(read_value(name)?.is_some_and(|value| value == quoted_exe(exe)))
}

fn set_enabled_named(exe: &Path, name: &str, enabled: bool) -> Result<(), String> {
    if enabled {
        let Some(key) = open_run_key(true, true)? else {
            return Err("Run key could not be created".to_string());
        };
        let value = quoted_exe(exe);
        let wide_name = HSTRING::from(name);
        let mut data: Vec<u16> = value.encode_utf16().chain(std::iter::once(0)).collect();
        let bytes =
            unsafe { std::slice::from_raw_parts(data.as_ptr() as *const u8, data.len() * 2) };
        let status =
            unsafe { RegSetValueExW(key.0, PCWSTR(wide_name.as_ptr()), None, REG_SZ, Some(bytes)) };
        data.clear();
        if status != ERROR_SUCCESS {
            return Err(registry_error("write Run value", status.0));
        }
        return Ok(());
    }
    let Some(key) = open_run_key(true, false)? else {
        return Ok(());
    };
    let wide_name = HSTRING::from(name);
    let status = unsafe { RegDeleteValueW(key.0, PCWSTR(wide_name.as_ptr())) };
    if status == ERROR_SUCCESS || status == ERROR_FILE_NOT_FOUND {
        return Ok(());
    }
    Err(registry_error("delete Run value", status.0))
}

/// 开机自启真值：值存在且与当前 exe 的带引号绝对路径完全相等。
pub(crate) fn is_enabled(exe: &Path) -> Result<bool, String> {
    is_enabled_named(exe, VALUE_NAME)
}

/// 开启 = 写入覆盖；关闭 = 删除值（不存在视为成功）。
#[allow(dead_code)]
pub(crate) fn set_enabled(exe: &Path, enabled: bool) -> Result<(), String> {
    set_enabled_named(exe, VALUE_NAME, enabled)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn test_value_name() -> String {
        format!("CanvasletTest-{}", std::process::id())
    }

    #[test]
    fn named_value_round_trip_does_not_touch_real_value() {
        let name = test_value_name();
        let exe = PathBuf::from(r"C:\Apps\Canvaslet\canvaslet.exe");
        let other = PathBuf::from(r"C:\Other\canvaslet.exe");
        let _ = set_enabled_named(&other, &name, false);
        set_enabled_named(&exe, &name, false).expect("初始清理应成功");
        assert!(!is_enabled_named(&exe, &name).expect("读取应成功"));

        set_enabled_named(&exe, &name, true).expect("写入应成功");
        assert!(is_enabled_named(&exe, &name).expect("读取应成功"));
        assert!(
            !is_enabled_named(&other, &name).expect("读取应成功"),
            "旧路径应视为关闭"
        );

        set_enabled_named(&exe, &name, false).expect("删除应成功");
        assert!(!is_enabled_named(&exe, &name).expect("读取应成功"));
        set_enabled_named(&exe, &name, false).expect("重复删除应成功");
    }
}
