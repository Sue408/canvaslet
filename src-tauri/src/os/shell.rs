//! 外壳启动原语（OS 接口层）：`ShellExecuteW` 打开目标（应用 / 文件夹 / URL）。

use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows::core::{HSTRING, PCWSTR, w};

/// 按系统默认动词打开目标；失败返回英文原因（ShellExecuteW 返回值 <= 32）。
pub(crate) fn launch(target: &str) -> Result<(), String> {
    let file = HSTRING::from(target);
    let result = unsafe {
        ShellExecuteW(
            None,
            w!("open"),
            PCWSTR(file.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        )
    };
    let code = result.0 as isize;
    if code <= 32 {
        return Err(format!(
            "shell launch failed (code={code}) for target: {target}"
        ));
    }
    Ok(())
}
