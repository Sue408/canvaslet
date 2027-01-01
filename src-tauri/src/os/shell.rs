//! 外壳启动 / 回收站原语（OS 接口层）：`ShellExecuteW` 打开目标，`SHFileOperationW` 移入回收站。

use std::ffi::c_void;

use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};
use windows::Win32::UI::Shell::{
    FO_DELETE, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_SILENT, SHFILEOPSTRUCTW,
    SHFileOperationW, ShellExecuteW,
};
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows::core::{BOOL, HSTRING, PCWSTR, w};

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

/// 把文件 / 目录移入回收站（不永久删除）；失败返回英文原因。
pub(crate) fn recycle(path: &str) -> Result<(), String> {
    let initialized = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok() };
    let mut wide: Vec<u16> = path.encode_utf16().collect();
    wide.push(0);
    wide.push(0);
    let flags = FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_SILENT | FOF_NOERRORUI;
    let mut operation = SHFILEOPSTRUCTW {
        hwnd: HWND::default(),
        wFunc: FO_DELETE,
        pFrom: PCWSTR(wide.as_ptr()),
        pTo: PCWSTR::null(),
        fFlags: flags.0 as u16,
        fAnyOperationsAborted: BOOL::default(),
        hNameMappings: std::ptr::null_mut::<c_void>(),
        lpszProgressTitle: PCWSTR::null(),
    };
    let result = unsafe { SHFileOperationW(&mut operation) };
    let aborted = operation.fAnyOperationsAborted.as_bool();
    if initialized {
        unsafe { CoUninitialize() };
    }
    if result != 0 {
        return Err(format!("recycle failed (code={result}) for path: {path}"));
    }
    if aborted {
        return Err(format!("recycle aborted for path: {path}"));
    }
    Ok(())
}
