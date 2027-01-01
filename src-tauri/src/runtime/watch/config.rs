//! 配置文件监听线程 `config.watch`：目录过滤文件名 + 去抖 + 统一 apply。

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::{Duration, Instant};

use super::{DEBOUNCE, Debounce, DirWatcher, WatchEvent};
use crate::logging;
use crate::runtime::{Runtime, apply_config, reject_unreadable};

const POLL: Duration = Duration::from_millis(50);

/// 启动配置目录监听（在初始 boot 建立之后调用，不触发首次 apply）。
pub(crate) fn start_config_watch(rt: Arc<Runtime>) {
    let boot = rt.boot();
    let Some(path) = boot.config_path.clone() else {
        logging::warn("config", "config.watch_unavailable")
            .field("reason", "no config path")
            .emit();
        return;
    };
    let Some(parent) = path.parent().map(Path::to_path_buf) else {
        logging::warn("config", "config.watch_unavailable")
            .field("reason", "config path has no parent")
            .emit();
        return;
    };
    if !parent.is_dir() {
        logging::error("config", "config.watch_failed")
            .field("path", parent.display().to_string())
            .field("reason", "config directory unavailable")
            .emit();
        return;
    }
    let (tx, rx) = mpsc::channel::<WatchEvent>();
    let watcher = match DirWatcher::spawn(&parent, false, tx) {
        Ok(watcher) => watcher,
        Err(err) => {
            logging::error("config", "config.watch_failed")
                .field("path", parent.display().to_string())
                .field("reason", logging::io_error(&err))
                .emit();
            return;
        }
    };
    let worker_rt = rt.clone();
    let spawned = std::thread::Builder::new()
        .name("config.watch".to_string())
        .spawn(move || watch_loop(worker_rt, path, rx, watcher));
    match spawned {
        Ok(handle) => rt.register_worker(handle),
        Err(err) => {
            logging::error("config", "config.watch_failed")
                .field("reason", logging::io_error(&err))
                .emit();
        }
    }
}

fn watch_loop(
    rt: Arc<Runtime>,
    path: PathBuf,
    rx: mpsc::Receiver<WatchEvent>,
    watcher: DirWatcher,
) {
    logging::info("config", "config.watch_start")
        .field("path", path.display().to_string())
        .emit();
    let target_name = path
        .file_name()
        .map(|name| name.to_string_lossy().to_string())
        .unwrap_or_default();
    let mut debounce = Debounce::new(DEBOUNCE);
    // None = 上一次尝试被拒 / 尚未应用；恢复后即使内容与旧快照相同也会重新 apply。
    let mut last_applied: Option<String> = std::fs::read_to_string(&path).ok();
    loop {
        if rt.is_shutting_down() {
            break;
        }
        match rx.recv_timeout(POLL) {
            Ok(event) => {
                if event.names.is_empty()
                    || event
                        .names
                        .iter()
                        .any(|name| event_matches(name, &target_name))
                {
                    debounce.note(Instant::now());
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => {
                if !rt.is_shutting_down() {
                    logging::error("config", "config.watch_failed")
                        .field("reason", "watcher disconnected")
                        .emit();
                }
                break;
            }
        }
        if debounce.is_due(Instant::now()) {
            debounce.clear();
            match std::fs::read_to_string(&path) {
                Ok(text) => {
                    if last_applied.as_deref() == Some(text.as_str()) {
                        logging::debug("config", "config.unchanged")
                            .field("path", path.display().to_string())
                            .emit();
                    } else if apply_config(&rt, &text).is_ok() {
                        last_applied = Some(text);
                    } else {
                        last_applied = None;
                    }
                }
                Err(err) => {
                    last_applied = None;
                    let reason = format!(
                        "failed to read {}: {}",
                        path.display(),
                        logging::io_error(&err)
                    );
                    reject_unreadable(&rt, &reason);
                }
            }
        }
    }
    watcher.stop();
    logging::info("config", "config.watch_stop").emit();
}

/// 目录事件文件名 → 是否命中配置文件（忽略 `.bak` / `.tmp` 等其它文件名）。
fn event_matches(name: &str, target_name: &str) -> bool {
    let base = name.rsplit(['\\', '/']).next().unwrap_or(name);
    base.eq_ignore_ascii_case(target_name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn event_filter_accepts_target_and_ignores_backup_and_temp() {
        assert!(event_matches("canvaslet.toml", "canvaslet.toml"));
        assert!(event_matches("Canvaslet.TOML", "canvaslet.toml"));
        assert!(event_matches(r"sub\canvaslet.toml", "canvaslet.toml"));
        assert!(!event_matches("canvaslet.toml.bak", "canvaslet.toml"));
        assert!(!event_matches("canvaslet.toml.tmp", "canvaslet.toml"));
        assert!(!event_matches("~canvaslet.toml.tmp", "canvaslet.toml"));
    }
}
