//! 文件监听：配置目录监听（`config.watch`）+ 组件入口目录监听（`entry.watch`）。
//!
//! 低层目录通知由 `os::dir_watch` 提供；本模块负责去抖、过滤与动态监听集合。

mod config;
mod entry;

pub(crate) use config::start_config_watch;
pub(crate) use entry::{recheck_entries, start_entry_watch};

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use crate::os::dir_watch;

/// 配置 / 入口事件去抖窗口。
pub(crate) const DEBOUNCE: Duration = Duration::from_millis(250);

/// 目录监听事件：发生变更的监听根 + 相对路径列表（空 = 溢出 / 未知）。
#[derive(Debug, Clone)]
pub(super) struct WatchEvent {
    pub(super) root: PathBuf,
    pub(super) names: Vec<String>,
}

/// 单个目录监听线程句柄（取消标志 + JoinHandle）。
pub(super) struct DirWatcher {
    stop: Arc<AtomicBool>,
    handle: JoinHandle<()>,
}

impl DirWatcher {
    pub(super) fn spawn(
        dir: &Path,
        recursive: bool,
        tx: std::sync::mpsc::Sender<WatchEvent>,
    ) -> std::io::Result<Self> {
        let stop = Arc::new(AtomicBool::new(false));
        let root = dir.to_path_buf();
        let handle = dir_watch::spawn(dir, recursive, Arc::clone(&stop), move |names| {
            let _ = tx.send(WatchEvent {
                root: root.clone(),
                names,
            });
        })?;
        Ok(Self { stop, handle })
    }

    pub(super) fn is_finished(&self) -> bool {
        self.handle.is_finished()
    }

    pub(super) fn stop(self) {
        self.stop.store(true, Ordering::SeqCst);
        let _ = self.handle.join();
    }
}

/// 尾沿去抖：持续事件把到期时间往后推，静默满窗口后才到期。
#[derive(Debug)]
pub(super) struct Debounce {
    window: Duration,
    due: Option<Instant>,
}

impl Debounce {
    pub(super) fn new(window: Duration) -> Self {
        Self { window, due: None }
    }

    pub(super) fn note(&mut self, now: Instant) {
        self.due = Some(now + self.window);
    }

    pub(super) fn is_due(&self, now: Instant) -> bool {
        self.due.is_some_and(|due| now >= due)
    }

    pub(super) fn clear(&mut self) {
        self.due = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::sync::atomic::AtomicU32;
    use std::sync::mpsc;
    use std::time::Duration;

    static SEQ: AtomicU32 = AtomicU32::new(0);

    fn scratch_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "canvaslet-watch-test-{}-{}-{tag}",
            std::process::id(),
            SEQ.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("create temp dir");
        dir
    }

    #[test]
    fn debounce_is_trailing_edge() {
        let t0 = Instant::now();
        let mut debounce = Debounce::new(Duration::from_millis(250));
        assert!(!debounce.is_due(t0));
        debounce.note(t0);
        assert!(!debounce.is_due(t0 + Duration::from_millis(200)));
        debounce.note(t0 + Duration::from_millis(200));
        assert!(
            !debounce.is_due(t0 + Duration::from_millis(300)),
            "连续事件应推迟到期"
        );
        assert!(debounce.is_due(t0 + Duration::from_millis(450)));
        debounce.clear();
        assert!(!debounce.is_due(t0 + Duration::from_millis(500)));
    }

    #[test]
    fn dir_watcher_receives_write_rename_delete_recreate_batches() {
        let dir = scratch_dir("events");
        let (tx, rx) = mpsc::channel::<WatchEvent>();
        let watcher = DirWatcher::spawn(&dir, false, tx).expect("spawn watcher");
        let target = dir.join("canvaslet.toml");

        let expect = |needle: &str| {
            let deadline = Instant::now() + Duration::from_secs(3);
            while Instant::now() < deadline {
                if let Ok(event) = rx.recv_timeout(Duration::from_millis(200))
                    && (event.names.is_empty()
                        || event.names.iter().any(|name| name.contains(needle)))
                {
                    return;
                }
            }
            panic!("did not observe change for {needle}");
        };

        fs::write(&target, "schema_version = 1\n").expect("create");
        expect("canvaslet.toml");

        fs::write(
            &target,
            "schema_version = 1\n[canvas]\nclick_through = true\n",
        )
        .expect("truncate+write");
        expect("canvaslet.toml");

        let tmp = dir.join("canvaslet.toml.tmp");
        fs::write(&tmp, "schema_version = 1\n").expect("write tmp");
        fs::rename(&tmp, &target).expect("atomic rename");
        expect("canvaslet.toml");

        fs::remove_file(&target).expect("delete");
        expect("canvaslet.toml");

        fs::write(&target, "schema_version = 1\n").expect("recreate");
        expect("canvaslet.toml");

        watcher.stop();
        let _ = fs::remove_dir_all(&dir);
    }
}
