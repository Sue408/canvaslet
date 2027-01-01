//! 命中门卫（desktop 适配层）：per-canvas 区域表 + 30ms 光标仲裁（整窗穿透开合）。
//!
//! 引擎只当门卫，不转发 / 合成点击：光标在区域并集内 → 关闭整窗穿透（吃鼠标），
//! 区域外 → 整窗穿透；任意鼠标键按下期间冻结状态保护拖拽。
//! 红线：不 import runtime / canvas / config；窗口查询、区域读取、穿透开关由组合根注入。

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use tauri::Manager;

use crate::logging;
use crate::os::input;
use crate::os::win32::{self, HWND};

/// 仲裁 tick。
pub(crate) const ARBITER_TICK: Duration = Duration::from_millis(30);
/// 区域表容量上限（超出整表拒收）。
pub(crate) const MAX_REGIONS: usize = 256;

/// 校验 + 归一化：`[x, y, w, h]`（客户区物理像素）→ 内部 `[left, top, right, bottom]`。
/// 全为有限数、宽高为正、数量封顶；整表校验通过才返回。
pub(crate) fn normalize_rects(raw: &[[f64; 4]]) -> Result<Vec<[f64; 4]>, String> {
    if raw.len() > MAX_REGIONS {
        return Err(format!("too many regions: {} > {MAX_REGIONS}", raw.len()));
    }
    let mut out = Vec::with_capacity(raw.len());
    for (index, rect) in raw.iter().enumerate() {
        let [x, y, w, h] = *rect;
        if !(x.is_finite() && y.is_finite() && w.is_finite() && h.is_finite()) {
            return Err(format!("region {index} contains non-finite values"));
        }
        if w <= 0.0 || h <= 0.0 {
            return Err(format!("region {index} has non-positive size"));
        }
        out.push([x, y, x + w, y + h]);
    }
    Ok(out)
}

/// 命中判定（左闭右开）。
pub(crate) fn point_in(rects: &[[f64; 4]], x: f64, y: f64) -> bool {
    rects
        .iter()
        .any(|rect| x >= rect[0] && y >= rect[1] && x < rect[2] && y < rect[3])
}

/// 目标穿透状态：`click_through=false` 整窗可点；否则只在区域外穿透。
pub(crate) fn desired_transparent(
    click_through: bool,
    regions: &[[f64; 4]],
    client: (i32, i32),
) -> bool {
    if !click_through {
        return false;
    }
    !point_in(regions, client.0 as f64, client.1 as f64)
}

/// per-canvas 区域表（唯一属主 = Runtime；bridge 写、仲裁 worker 读）。
#[derive(Default)]
pub(crate) struct HitState {
    inner: Mutex<HashMap<String, Vec<[f64; 4]>>>,
}

impl HitState {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    /// 整表替换（空表 = 清空 → 保持全穿透）；返回生效区域数。
    pub(crate) fn replace(&self, label: &str, raw: &[[f64; 4]]) -> Result<usize, String> {
        let rects = normalize_rects(raw)?;
        let count = rects.len();
        let mut map = self
            .inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if count == 0 {
            map.remove(label);
        } else {
            map.insert(label.to_string(), rects);
        }
        Ok(count)
    }

    /// 清空某画布区域表（握手 / 画布销毁；幂等）。
    pub(crate) fn clear(&self, label: &str) -> bool {
        self.inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .remove(label)
            .is_some()
    }

    /// 读某画布区域表（无记录 = 空 = 全穿透）。
    pub(crate) fn regions_of(&self, label: &str) -> Vec<[f64; 4]> {
        self.inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .get(label)
            .cloned()
            .unwrap_or_default()
    }

    #[cfg(test)]
    pub(crate) fn prune(&self, alive: &[String]) -> Vec<String> {
        let mut map = self
            .inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let stale: Vec<String> = map
            .keys()
            .filter(|label| !alive.iter().any(|keep| keep == *label))
            .cloned()
            .collect();
        for label in &stale {
            map.remove(label);
        }
        stale
    }
}

/// 启动命中仲裁 worker（线程名 `hit.arbiter`）。
pub(crate) fn start_hit_arbiter_worker(
    app: tauri::AppHandle,
    labels: impl Fn() -> Vec<String> + Send + 'static,
    regions_of: impl Fn(&str) -> Vec<[f64; 4]> + Send + 'static,
    click_through: impl Fn() -> bool + Send + 'static,
    is_paused: impl Fn() -> bool + Send + 'static,
    shutdown: Arc<AtomicBool>,
) -> std::io::Result<JoinHandle<()>> {
    std::thread::Builder::new()
        .name("hit.arbiter".to_string())
        .spawn(move || {
            loop {
                std::thread::sleep(ARBITER_TICK);
                if shutdown.load(Ordering::Relaxed) {
                    logging::info("desktop.hit", "hit.stop").emit();
                    return;
                }
                if is_paused() {
                    continue;
                }
                if input::any_mouse_button_down() {
                    continue;
                }
                let Some(cursor) = input::cursor_position() else {
                    continue;
                };
                let click_through = click_through();
                for label in labels() {
                    let Some(window) = app.get_webview_window(&label) else {
                        continue;
                    };
                    let Ok(raw) = window.hwnd() else {
                        continue;
                    };
                    let hwnd = HWND(raw.0);
                    let Some(client) = input::screen_to_client(hwnd, cursor) else {
                        continue;
                    };
                    let regions = regions_of(&label);
                    let want = desired_transparent(click_through, &regions, client);
                    let actual = win32::ex_style(hwnd) & win32::WS_EX_TRANSPARENT_VALUE != 0;
                    if actual == want {
                        continue;
                    }
                    match window.set_ignore_cursor_events(want) {
                        Ok(()) => {
                            logging::info(
                                "desktop.hit",
                                if want { "hit.pass" } else { "hit.capture" },
                            )
                            .field("canvas", &label)
                            .emit();
                        }
                        Err(err) => {
                            logging::error("desktop.hit", "hit.set_ignore_failed")
                                .field("canvas", &label)
                                .field("transparent", want)
                                .field("reason", err)
                                .emit();
                        }
                    }
                }
            }
        })
}

/// 配置切换 `click_through` 后立即把现有画布切到整窗可点 / 整窗穿透初态；
/// 区域仲裁在下一 tick 接续修正。
pub(crate) fn apply_click_through(app: &tauri::AppHandle, labels: &[String], click_through: bool) {
    for label in labels {
        let Some(window) = app.get_webview_window(label) else {
            continue;
        };
        if let Err(err) = window.set_ignore_cursor_events(click_through) {
            logging::error("desktop.hit", "hit.set_ignore_failed")
                .field("canvas", label)
                .field("transparent", click_through)
                .field("reason", err)
                .emit();
        }
    }
    logging::info("desktop.hit", "hit.click_through")
        .field("click_through", click_through)
        .emit();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(x: f64, y: f64, w: f64, h: f64) -> [f64; 4] {
        [x, y, w, h]
    }

    #[test]
    fn normalize_converts_xywh_to_ltrb() {
        let out = normalize_rects(&[rect(10.0, 20.0, 30.0, 40.0)]).unwrap();
        assert_eq!(out, vec![[10.0, 20.0, 40.0, 60.0]]);
    }

    #[test]
    fn normalize_rejects_bad_rects() {
        assert!(normalize_rects(&[rect(f64::NAN, 0.0, 10.0, 10.0)]).is_err());
        assert!(normalize_rects(&[rect(f64::INFINITY, 0.0, 10.0, 10.0)]).is_err());
        assert!(normalize_rects(&[rect(0.0, 0.0, 0.0, 10.0)]).is_err());
        assert!(normalize_rects(&[rect(0.0, 0.0, 10.0, -1.0)]).is_err());
        assert!(normalize_rects(&[rect(0.0, 0.0, 0.0, 10.0), rect(1.0, 1.0, 2.0, 2.0)]).is_err());
    }

    #[test]
    fn normalize_caps_region_count() {
        assert!(normalize_rects(&vec![rect(0.0, 0.0, 1.0, 1.0); MAX_REGIONS + 1]).is_err());
        assert!(normalize_rects(&vec![rect(0.0, 0.0, 1.0, 1.0); MAX_REGIONS]).is_ok());
    }

    #[test]
    fn point_in_boundaries_are_left_top_inclusive() {
        let rects = normalize_rects(&[rect(100.0, 100.0, 50.0, 50.0)]).unwrap();
        assert!(point_in(&rects, 100.0, 100.0));
        assert!(point_in(&rects, 149.9, 149.9));
        assert!(!point_in(&rects, 150.0, 120.0));
        assert!(!point_in(&rects, 99.9, 120.0));
        assert!(!point_in(&[], 100.0, 100.0));
    }

    #[test]
    fn desired_transparent_combines_click_through_and_regions() {
        let rects = normalize_rects(&[rect(100.0, 100.0, 50.0, 50.0)]).unwrap();
        assert!(
            !desired_transparent(true, &rects, (120, 120)),
            "区域内吃鼠标"
        );
        assert!(desired_transparent(true, &rects, (10, 10)), "区域外穿透");
        assert!(
            desired_transparent(true, &[], (120, 120)),
            "空区域表保持穿透"
        );
        assert!(
            !desired_transparent(false, &[], (10, 10)),
            "click_through=false 整窗可点"
        );
        assert!(
            !desired_transparent(false, &rects, (10, 10)),
            "click_through=false 不看区域表"
        );
    }

    #[test]
    fn hit_state_replace_clear_prune() {
        let state = HitState::new();
        assert_eq!(
            state
                .replace("canvas-0", &[rect(0.0, 0.0, 10.0, 10.0)])
                .unwrap(),
            1
        );
        assert_eq!(state.regions_of("canvas-0").len(), 1);
        assert_eq!(state.replace("canvas-0", &[]).unwrap(), 0);
        assert!(state.regions_of("canvas-0").is_empty());
        state
            .replace("canvas-1", &[rect(1.0, 1.0, 1.0, 1.0)])
            .unwrap();
        state
            .replace("canvas-2", &[rect(2.0, 2.0, 1.0, 1.0)])
            .unwrap();
        assert_eq!(
            state.prune(&["canvas-1".to_string()]),
            vec!["canvas-2".to_string()]
        );
        assert_eq!(state.regions_of("canvas-1").len(), 1);
        assert!(state.regions_of("canvas-2").is_empty());
        assert!(state.clear("canvas-1"));
        assert!(!state.clear("canvas-1"));
    }
}
