//! 画布坚壁：工具窗样式 + 摘任务栏按钮 + 样式自愈 + 最小化拦截 + Win+D 离屏驱逐拦截
//! + z 序压回栈底 + WM_DISPLAYCHANGE → 热插拔去抖。

use std::sync::atomic::{AtomicBool, Ordering};

use crate::desktop::hotplug;
use crate::logging;
use crate::os::win32::{self, HWND, LPARAM, LRESULT, WPARAM};

static CANVAS_STRICT: AtomicBool = AtomicBool::new(false);
static RESTORING: AtomicBool = AtomicBool::new(false);

/// 组件集画布武装坚壁（建窗后调用）。
pub(crate) fn arm_strict() {
    CANVAS_STRICT.store(true, Ordering::Relaxed);
}

/// 给窗口挂子类化过程（由窗口创建路径调用，确保在 show 之前生效）。
pub(crate) fn attach(raw: &HWND) -> bool {
    win32::attach_subclass(*raw, subclass_proc, 0, 0)
}

/// 应用样式层坚壁（TOOLWINDOW + 摘任务栏按钮）；返回这次是否改了样式。
pub(crate) fn apply_canvas_hardening(window: &tauri::WebviewWindow) {
    let Ok(raw) = window.hwnd() else {
        logging::error("desktop.hardening", "hardening.hwnd_unavailable").emit();
        return;
    };
    let changed = harden_styles(HWND(raw.0));
    logging::debug("desktop.hardening", "hardening.apply")
        .field("changed", changed)
        .emit();
}

fn harden_styles(hwnd: HWND) -> bool {
    let ex = win32::ex_style(hwnd);
    let hardened = (ex | win32::WS_EX_TOOLWINDOW_VALUE) & !win32::WS_EX_APPWINDOW_VALUE;
    if hardened == ex {
        return false;
    }
    win32::set_ex_style(hwnd, hardened);
    win32::remove_taskbar_button(hwnd);
    true
}

/// 挂在画布窗口上的子类化窗口过程：坚壁政策 + 热插拔消息入口。
pub(crate) unsafe extern "system" fn subclass_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _id: usize,
    _data: usize,
) -> LRESULT {
    match msg {
        win32::WM_SYSCOMMAND_VALUE => {
            let cmd = (wparam.0 as u32) & 0xFFF0;
            if cmd == win32::SC_MINIMIZE_VALUE && CANVAS_STRICT.load(Ordering::Relaxed) {
                logging::debug("desktop.hardening", "hardening.minimize_blocked").emit();
                return LRESULT(0);
            }
        }
        win32::WM_SIZE_VALUE => {
            if wparam.0 as u32 == win32::SIZE_MINIMIZED_VALUE
                && CANVAS_STRICT.load(Ordering::Relaxed)
                && !RESTORING.swap(true, Ordering::SeqCst)
            {
                win32::restore_window(hwnd);
                RESTORING.store(false, Ordering::SeqCst);
                logging::debug("desktop.hardening", "hardening.minimize_restored").emit();
            }
        }
        win32::WM_WINDOWPOSCHANGING_VALUE => {
            let strict = CANVAS_STRICT.load(Ordering::Relaxed);
            let fix = win32::fix_window_pos_changing(lparam, strict, strict);
            if fix.blocked_offscreen {
                logging::debug("desktop.hardening", "hardening.offscreen_blocked").emit();
            }
            if fix.forced_bottom {
                logging::debug("desktop.hardening", "hardening.zorder_clamped").emit();
            }
        }
        win32::WM_DISPLAYCHANGE_VALUE => {
            logging::info("desktop.hardening", "display.change").emit();
            hotplug::trigger_reconcile();
        }
        win32::WM_STYLECHANGED_VALUE
            if CANVAS_STRICT.load(Ordering::Relaxed) && harden_styles(hwnd) =>
        {
            logging::info("desktop.hardening", "hardening.reapply").emit();
        }
        _ => {}
    }
    win32::def_subclass_proc(hwnd, msg, wparam, lparam)
}
