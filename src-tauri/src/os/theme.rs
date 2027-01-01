//! 系统外观与语言偏好原语（OS 接口层）：AppsUseLightTheme / 默认 UI 语言。

use windows::Win32::Foundation::ERROR_SUCCESS;
use windows::Win32::Globalization::GetUserDefaultLocaleName;
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_READ, REG_DWORD, REG_VALUE_TYPE, RegCloseKey, RegOpenKeyExW,
    RegQueryValueExW,
};
use windows::core::{HSTRING, PCWSTR};

const PERSONALIZE_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";
#[allow(dead_code)]
const APPS_USE_LIGHT_THEME: &str = "AppsUseLightTheme";

fn read_dword(path: &str, value_name: &str) -> Option<u32> {
    let wide_path = HSTRING::from(path);
    let mut key = HKEY::default();
    let status = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(wide_path.as_ptr()),
            None,
            KEY_READ,
            &mut key,
        )
    };
    if status != ERROR_SUCCESS {
        return None;
    }
    let guard = Key(key);
    let wide_name = HSTRING::from(value_name);
    let mut value_type = REG_VALUE_TYPE::default();
    let mut data = [0u8; 4];
    let mut size = data.len() as u32;
    let status = unsafe {
        RegQueryValueExW(
            guard.0,
            PCWSTR(wide_name.as_ptr()),
            None,
            Some(&mut value_type),
            Some(data.as_mut_ptr()),
            Some(&mut size),
        )
    };
    if status != ERROR_SUCCESS || value_type != REG_DWORD || size < 4 {
        return None;
    }
    Some(u32::from_le_bytes(data))
}

struct Key(HKEY);

impl Drop for Key {
    fn drop(&mut self) {
        unsafe {
            let _ = RegCloseKey(self.0);
        }
    }
}

/// 系统应用主题是否为浅色（读失败按深色处理）。
#[allow(dead_code)]
pub(crate) fn apps_use_light_theme() -> bool {
    read_dword(PERSONALIZE_KEY, APPS_USE_LIGHT_THEME).is_some_and(|value| value != 0)
}

fn locale_is_zh(locale: &str) -> bool {
    locale.to_ascii_lowercase().starts_with("zh")
}

/// 系统默认 UI 语言是否中文（读取失败按英文处理）。
#[allow(dead_code)]
pub(crate) fn ui_language_is_zh() -> bool {
    let mut buffer = [0u16; 85];
    let length = unsafe { GetUserDefaultLocaleName(&mut buffer) };
    if length <= 0 {
        return false;
    }
    let end = buffer
        .iter()
        .position(|unit| *unit == 0)
        .unwrap_or(length as usize - 1);
    let locale = String::from_utf16_lossy(&buffer[..end]);
    locale_is_zh(&locale)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn locale_prefix_detection() {
        assert!(locale_is_zh("zh-CN"));
        assert!(locale_is_zh("zh-Hans-CN"));
        assert!(!locale_is_zh("en-US"));
        assert!(!locale_is_zh("ja-JP"));
    }

    #[test]
    fn dword_reader_treats_missing_key_as_none() {
        assert_eq!(
            read_dword(r"Software\Canvaslet\NoSuchKey\ForTest", "Value"),
            None
        );
    }
}
