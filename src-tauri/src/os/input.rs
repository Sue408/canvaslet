//! 输入原语（OS 接口层）：光标位置 / 鼠标按键状态 / 屏幕 → 客户区坐标换算。
//!
//! 红线：只返回原始事实，不做命中仲裁（那是上层适配层的事）。

use windows::Win32::Foundation::POINT;
use windows::Win32::Graphics::Gdi::ScreenToClient;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, VK_LBUTTON, VK_MBUTTON, VK_RBUTTON, VK_XBUTTON1, VK_XBUTTON2,
};
use windows::Win32::UI::WindowsAndMessaging::GetCursorPos;

use super::win32::HWND;

/// 光标当前位置（屏幕坐标）。
#[allow(dead_code)]
pub(crate) fn cursor_position() -> Option<(i32, i32)> {
    let mut point = POINT::default();
    if unsafe { GetCursorPos(&mut point) }.is_err() {
        return None;
    }
    Some((point.x, point.y))
}

/// 任意鼠标键当前是否按下（拖拽保护用；GetAsyncKeyState 高位 = 当前按下）。
#[allow(dead_code)]
pub(crate) fn any_mouse_button_down() -> bool {
    [VK_LBUTTON, VK_RBUTTON, VK_MBUTTON, VK_XBUTTON1, VK_XBUTTON2]
        .iter()
        .any(|vk| (unsafe { GetAsyncKeyState(vk.0 as i32) } as u16 & 0x8000) != 0)
}

/// 屏幕坐标 → 指定窗口客户区坐标。
#[allow(dead_code)]
pub(crate) fn screen_to_client(hwnd: HWND, point: (i32, i32)) -> Option<(i32, i32)> {
    let mut client = POINT {
        x: point.0,
        y: point.1,
    };
    if !unsafe { ScreenToClient(hwnd, &mut client) }.as_bool() {
        return None;
    }
    Some((client.x, client.y))
}
