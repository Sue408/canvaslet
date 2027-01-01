//! 原生窗口机制（OS 接口层）：样式读写 / 置底 / z 序扫描 / 子类化桥 / 摘任务栏按钮 / 消息常量。
//!
//! 红线：不知道「画布」概念——只收窗口句柄与参数，返回事实、不做决策（政策在上层适配层）。

use std::sync::Mutex;

use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
};
use windows::Win32::UI::Shell::{DefSubclassProc, ITaskbarList, SetWindowSubclass, TaskbarList};
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowW, GW_HWNDLAST, GW_HWNDPREV, GWL_EXSTYLE, GWL_STYLE, GetTopWindow, GetWindow,
    GetWindowLongPtrW, HWND_BOTTOM, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SetWindowLongPtrW,
    SetWindowPos,
};
use windows::core::PCWSTR;

pub(crate) use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};

/// 读取窗口扩展样式（ex-style）。
pub(crate) fn ex_style(hwnd: HWND) -> u32 {
    unsafe { GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32 }
}

/// 写入窗口扩展样式（ex-style）。
pub(crate) fn set_ex_style(hwnd: HWND, value: u32) {
    unsafe {
        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, value as isize);
    }
}

/// 读取窗口样式。
pub(crate) fn style(hwnd: HWND) -> u32 {
    unsafe { GetWindowLongPtrW(hwnd, GWL_STYLE) as u32 }
}

/// 写入窗口样式。
pub(crate) fn set_style(hwnd: HWND, value: u32) {
    unsafe {
        SetWindowLongPtrW(hwnd, GWL_STYLE, value as isize);
    }
}

/// 把窗口放到 z 序栈底（桌面之上、普通窗口之下；HWND_BOTTOM 语义，不动几何、不抢焦点）。
pub(crate) fn place_at_bottom(hwnd: HWND) {
    unsafe {
        let _ = SetWindowPos(
            hwnd,
            Some(HWND_BOTTOM),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        );
    }
}

/// 按类名查找顶层窗口（如桌面窗口 `Progman`）。
pub(crate) fn find_window_by_class(class: &str) -> Option<HWND> {
    let wide: Vec<u16> = class.encode_utf16().chain(std::iter::once(0)).collect();
    let hwnd = unsafe { FindWindowW(PCWSTR(wide.as_ptr()), PCWSTR::null()) }.ok()?;
    (!hwnd.0.is_null()).then_some(hwnd)
}

/// 从栈底往上逐个访问顶层窗口（`visit` 返回 false 即停止）。
///
/// 从栈底往上扫：桌面与画布都睡在栈底附近，几步就能定案；从顶往下要穿过用户全部
/// 普通窗口（实测大几十上百个），10Hz 空转白烧 CPU。
pub(crate) fn scan_top_level_z_order_from_bottom(visit: impl FnMut(HWND) -> bool) {
    let mut visit = visit;
    unsafe {
        let Ok(top) = GetTopWindow(None) else {
            return;
        };
        if top.0.is_null() {
            return;
        }
        let Ok(mut hwnd) = GetWindow(top, GW_HWNDLAST) else {
            return;
        };
        while !hwnd.0.is_null() {
            if !visit(hwnd) {
                break;
            }
            hwnd = match GetWindow(hwnd, GW_HWNDPREV) {
                Ok(next) => next,
                Err(_) => break,
            };
        }
    }
}

/// 子类化窗口过程签名。
pub(crate) type SubclassProc =
    unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM, usize, usize) -> LRESULT;

/// 给窗口挂子类化过程（同一 (窗口, ID, 过程) 组合只挂一次）。
pub(crate) fn attach_subclass(hwnd: HWND, proc: SubclassProc, id: usize, data: usize) -> bool {
    unsafe { SetWindowSubclass(hwnd, Some(proc), id, data).as_bool() }
}

/// 把消息原样交回子类链（不能吞消息）。
pub(crate) fn def_subclass_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) }
}

/// 常驻任务栏接口（懒建 + `HrInit` 一次）。
static TASKBAR: Mutex<Option<MainThreadTaskbar>> = Mutex::new(None);

/// 套间绑定的 COM 接口壳：`ITaskbarList` 在 windows-rs 里是 `!Send`（COM 接口有套间亲和性），
/// 而这个缓存只可能被**主线程**碰（建窗与窗口过程都在主线程）——所以手工放行。
/// 放行的是「只在主线程用」这条纪律，不是「它真的线程安全」。
struct MainThreadTaskbar(ITaskbarList);

unsafe impl Send for MainThreadTaskbar {}
unsafe impl Sync for MainThreadTaskbar {}

fn taskbar() -> Option<ITaskbarList> {
    let mut guard = TASKBAR
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if guard.is_none() {
        unsafe {
            // 套间初始化幂等：主线程多半已初始化（返回 RPC_E_CHANGED_MODE 也无所谓）
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            *guard = CoCreateInstance(&TaskbarList, None, CLSCTX_INPROC_SERVER)
                .ok()
                .map(MainThreadTaskbar);
            if let Some(holder) = guard.as_ref() {
                let _ = holder.0.HrInit();
            }
        }
    }
    guard.as_ref().map(|holder| holder.0.clone())
}

/// 摘掉任务栏按钮（复用常驻 ITaskbarList）。
pub(crate) fn remove_taskbar_button(hwnd: HWND) {
    if let Some(taskbar) = taskbar() {
        unsafe {
            let _ = taskbar.DeleteTab(hwnd);
        }
    }
}

/// WM_SIZE 的 wParam：SIZE_MINIMIZED
pub(crate) const SIZE_MINIMIZED_VALUE: u32 = 1;

/// WM_DISPLAYCHANGE：分辨率或屏幕拓扑变化（系统广播）
pub(crate) const WM_DISPLAYCHANGE_VALUE: u32 = 0x007E;

/// WM_STYLECHANGED：窗口样式被改动
pub(crate) const WM_STYLECHANGED_VALUE: u32 = 0x007D;
