//! 组件入口目录监听线程 `entry.watch`：去抖后按目录批量重算受影响绑定并重载画布。

use std::collections::{HashMap, HashSet};
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};

use tauri::Manager;

use super::{DEBOUNCE, Debounce, DirWatcher, WatchEvent};
use crate::domain::binding::{Binding, Entry};
use crate::domain::config;
use crate::domain::plan::entry_key;
use crate::logging;
use crate::runtime::{Bootstrap, Runtime};

const POLL: Duration = Duration::from_millis(50);

/// 启动入口目录监听（监听集合随 boot 快照变化动态增删）。
pub(crate) fn start_entry_watch(rt: Arc<Runtime>) {
    let worker_rt = Arc::clone(&rt);
    let spawned = std::thread::Builder::new()
        .name("entry.watch".to_string())
        .spawn(move || entry_loop(worker_rt));
    match spawned {
        Ok(handle) => rt.register_worker(handle),
        Err(err) => {
            logging::error("entry", "entry.watch_failed")
                .field("reason", logging::io_error(&err))
                .emit();
        }
    }
}

struct WatchSet {
    boot: Option<Arc<Bootstrap>>,
    mapping: HashMap<PathBuf, Vec<usize>>,
    watchers: HashMap<PathBuf, DirWatcher>,
}

impl WatchSet {
    fn new() -> Self {
        Self {
            boot: None,
            mapping: HashMap::new(),
            watchers: HashMap::new(),
        }
    }

    /// boot 快照变化（配置重载 / 入口状态更新）时同步监听集合。
    fn sync(&mut self, current: Arc<Bootstrap>, tx: &Sender<WatchEvent>) {
        if self
            .boot
            .as_ref()
            .is_some_and(|previous| Arc::ptr_eq(previous, &current))
        {
            return;
        }
        self.boot = Some(Arc::clone(&current));
        let mapping = compute_mapping(&current.bindings, &current.service_root);
        let mut stale = Vec::new();
        for (root, watcher) in &self.watchers {
            if !mapping.contains_key(root) || watcher.is_finished() {
                stale.push(root.clone());
            }
        }
        for root in stale {
            if let Some(watcher) = self.watchers.remove(&root) {
                watcher.stop();
                logging::debug("entry", "entry.watch_remove")
                    .field("dir", root.display().to_string())
                    .emit();
            }
        }
        for root in mapping.keys() {
            if self.watchers.contains_key(root) {
                continue;
            }
            match DirWatcher::spawn(root, true, tx.clone()) {
                Ok(watcher) => {
                    self.watchers.insert(root.clone(), watcher);
                    logging::info("entry", "entry.watch_add")
                        .field("dir", root.display().to_string())
                        .emit();
                }
                Err(err) => {
                    logging::error("entry", "entry.watch_failed")
                        .field("dir", root.display().to_string())
                        .field("reason", logging::io_error(&err))
                        .emit();
                }
            }
        }
        self.mapping = mapping;
    }

    fn stop_all(&mut self) {
        for (_, watcher) in self.watchers.drain() {
            watcher.stop();
        }
    }
}

/// 删除组件集等场景下主动重算全部绑定入口并导航受影响画布（不等文件事件）。
pub(crate) fn recheck_entries(rt: &Arc<Runtime>) {
    let boot = rt.boot();
    let mapping = compute_mapping(&boot.bindings, &boot.service_root);
    let roots: HashSet<PathBuf> = mapping.keys().cloned().collect();
    if roots.is_empty() {
        return;
    }
    process_events(rt, &mapping, &roots);
}

fn entry_loop(rt: Arc<Runtime>) {
    logging::info("entry", "entry.watch_start").emit();
    let (tx, rx) = mpsc::channel::<WatchEvent>();
    let mut set = WatchSet::new();
    set.sync(rt.boot(), &tx);
    let mut debounce = Debounce::new(DEBOUNCE);
    let mut dirty: HashSet<PathBuf> = HashSet::new();
    loop {
        if rt.is_shutting_down() {
            break;
        }
        set.sync(rt.boot(), &tx);
        match rx.recv_timeout(POLL) {
            Ok(event) => {
                if set.mapping.contains_key(&event.root) {
                    dirty.insert(event.root);
                    debounce.note(Instant::now());
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => {
                if !rt.is_shutting_down() {
                    logging::error("entry", "entry.watch_failed")
                        .field("reason", "watcher disconnected")
                        .emit();
                }
                break;
            }
        }
        if debounce.is_due(Instant::now()) {
            debounce.clear();
            let roots = std::mem::take(&mut dirty);
            if !roots.is_empty() {
                process_events(&rt, &set.mapping, &roots);
            }
        }
    }
    set.stop_all();
    logging::info("entry", "entry.watch_stop").emit();
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum EntryChange {
    Reload,
    Recovered,
    Failed,
}

/// 入口状态变化分类；失败原因未变的重复事件不触发动作。
fn classify_change(old: &Entry, new: &Entry) -> Option<EntryChange> {
    match (old, new) {
        (Entry::Ready(_), Entry::Ready(_)) => Some(EntryChange::Reload),
        (Entry::Failed(_), Entry::Ready(_)) => Some(EntryChange::Recovered),
        (_, Entry::Failed(_)) => (entry_key(old) != entry_key(new)).then_some(EntryChange::Failed),
    }
}

fn resolve_entry(binding: &Binding, service_root: &Path) -> Entry {
    let raw = binding.set_display.trim();
    if raw.is_empty() {
        return Entry::Failed("empty set entry".to_string());
    }
    match config::resolve_set(raw, service_root) {
        Ok(url) => Entry::Ready(url),
        Err(reason) => Entry::Failed(reason),
    }
}

fn entry_url(entry: &Entry) -> url::Url {
    match entry {
        Entry::Ready(url) => url.clone(),
        Entry::Failed(reason) => crate::engine_pages::safety_url(reason),
    }
}

/// 本地入口文件的监听根目录：入口所在目录；不存在时向上找最近存在祖先（至少服务根）。
/// http(s) 开发 URL 与非法路径不监听。
fn watch_root_for(binding: &Binding, service_root: &Path) -> Option<PathBuf> {
    let raw = binding.set_display.trim();
    if raw.is_empty() || raw.starts_with("http://") || raw.starts_with("https://") {
        return None;
    }
    let relative = Path::new(raw);
    if relative.is_absolute()
        || relative
            .components()
            .any(|component| !matches!(component, Component::Normal(_)))
    {
        return None;
    }
    let mut dir = service_root.join(relative).parent()?.to_path_buf();
    while !dir.is_dir() {
        if dir == service_root || !dir.pop() {
            return None;
        }
    }
    Some(dir.canonicalize().unwrap_or(dir))
}

fn compute_mapping(bindings: &[Binding], service_root: &Path) -> HashMap<PathBuf, Vec<usize>> {
    let mut mapping: HashMap<PathBuf, Vec<usize>> = HashMap::new();
    for (index, binding) in bindings.iter().enumerate() {
        if let Some(root) = watch_root_for(binding, service_root) {
            mapping.entry(root).or_default().push(index);
        }
    }
    mapping
}

/// 对受影响绑定重算入口；按状态变化导航对应画布（只刷新受影响入口的画布）。
fn process_events(rt: &Runtime, mapping: &HashMap<PathBuf, Vec<usize>>, roots: &HashSet<PathBuf>) {
    let mut affected = Vec::new();
    for root in roots {
        if let Some(indices) = mapping.get(root) {
            for &index in indices {
                if !affected.contains(&index) {
                    affected.push(index);
                }
            }
        }
    }
    if affected.is_empty() {
        return;
    }
    affected.sort_unstable();

    let _update = rt
        .boot_update
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let old_boot = rt.boot();
    let mut updated = (*old_boot).clone();
    let slots = rt.canvas.snapshot();
    let mut boot_changed = false;
    let mut navigations: Vec<(String, url::Url)> = Vec::new();

    for index in affected {
        let Some(binding) = old_boot.bindings.get(index) else {
            continue;
        };
        let new_entry = resolve_entry(binding, &old_boot.service_root);
        let Some(change) = classify_change(&binding.entry, &new_entry) else {
            continue;
        };
        let old_key = entry_key(&binding.entry);
        let new_key = entry_key(&new_entry);
        if old_key != new_key {
            updated.bindings[index].entry = new_entry.clone();
            boot_changed = true;
        }
        for slot in slots.iter().filter(|slot| slot.binding_idx == index) {
            rt.canvas.set_entry_key(&slot.label, new_key.clone());
            match change {
                EntryChange::Reload => {
                    logging::info("canvas", "entry.reload")
                        .field("canvas", &slot.label)
                        .field("set", &binding.set_display)
                        .emit();
                }
                EntryChange::Recovered => {
                    logging::info("canvas", "entry.recovered")
                        .field("canvas", &slot.label)
                        .field("set", &binding.set_display)
                        .emit();
                }
                EntryChange::Failed => {
                    if let Entry::Failed(reason) = &new_entry {
                        logging::error("canvas", "entry.failed")
                            .field("canvas", &slot.label)
                            .field("set", &binding.set_display)
                            .field("reason", reason)
                            .emit();
                    }
                }
            }
            navigations.push((slot.label.clone(), entry_url(&new_entry)));
        }
    }
    if boot_changed {
        rt.swap_boot(Arc::new(updated));
    }
    let changed = boot_changed || !navigations.is_empty();
    if navigations.is_empty() {
        if changed {
            rt.notify_state_changed();
        }
        return;
    }
    rt.canvas.bump();
    let app = rt.app.clone();
    let inner = app.clone();
    let scheduled = app.run_on_main_thread(move || {
        for (label, url) in navigations {
            let Some(window) = inner.get_webview_window(&label) else {
                logging::error("canvas", "entry.navigate_failed")
                    .field("canvas", &label)
                    .field("reason", "window not found")
                    .emit();
                continue;
            };
            if let Err(err) = window.navigate(url) {
                logging::error("canvas", "entry.navigate_failed")
                    .field("canvas", &label)
                    .field("reason", err)
                    .emit();
            }
        }
    });
    if let Err(err) = scheduled {
        logging::error("canvas", "entry.schedule_failed")
            .field("reason", err)
            .emit();
    }
    if changed {
        rt.notify_state_changed();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::binding::Selector;
    use std::fs;
    use std::sync::atomic::{AtomicU32, Ordering};

    static SEQ: AtomicU32 = AtomicU32::new(0);

    fn scratch_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "canvaslet-entry-test-{}-{}-{tag}",
            std::process::id(),
            SEQ.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("create temp dir");
        dir.canonicalize().expect("canonical temp dir")
    }

    fn binding(target: &str, set: &str) -> Binding {
        Binding {
            raw_target: target.to_string(),
            selector: Selector::parse(target).expect("selector"),
            entry: Entry::Failed("unresolved".to_string()),
            set_display: set.to_string(),
        }
    }

    #[test]
    fn watch_root_uses_entry_dir_or_nearest_existing_ancestor() {
        let root = scratch_dir("root");
        fs::create_dir_all(root.join("sets/demo")).expect("mkdir");
        fs::write(root.join("sets/demo/index.html"), "<html></html>").expect("write");
        let existing = binding("primary", "sets/demo/index.html");
        assert_eq!(
            watch_root_for(&existing, &root),
            Some(root.join("sets/demo").canonicalize().unwrap())
        );
        // 中间目录缺失 → 向上找到已存在的 sets
        let missing_dir = binding("primary", "sets/missing/deep/index.html");
        assert_eq!(
            watch_root_for(&missing_dir, &root),
            Some(root.join("sets").canonicalize().unwrap())
        );
        // sets 也不存在 → 服务根
        let missing_sets = binding("primary", "other/deep/index.html");
        assert_eq!(watch_root_for(&missing_sets, &root), Some(root.clone()));
        // http(s) 与非法路径不监听
        assert_eq!(
            watch_root_for(&binding("primary", "http://localhost:5173"), &root),
            None
        );
        assert_eq!(
            watch_root_for(&binding("primary", "https://example.com/a"), &root),
            None
        );
        assert_eq!(
            watch_root_for(&binding("primary", "../outside.html"), &root),
            None
        );
        assert_eq!(
            watch_root_for(&binding("primary", r"C:\abs.html"), &root),
            None
        );
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn mapping_groups_shared_entry_and_multiple_bindings() {
        let root = scratch_dir("mapping");
        fs::create_dir_all(root.join("sets/demo")).expect("mkdir");
        fs::create_dir_all(root.join("sets/other")).expect("mkdir");
        fs::write(root.join("sets/demo/index.html"), "<html></html>").expect("write");
        fs::write(root.join("sets/other/index.html"), "<html></html>").expect("write");
        let demo = root.join("sets/demo").canonicalize().unwrap();
        let other = root.join("sets/other").canonicalize().unwrap();
        let bindings = [
            binding("primary", "sets/demo/index.html"),
            binding("secondary", "sets/demo/index.html"),
            binding("id:X", "sets/other/index.html"),
            binding("*", "http://localhost:5173"),
        ];
        let mapping = compute_mapping(&bindings, &root);
        assert_eq!(
            mapping.get(&demo),
            Some(&vec![0, 1]),
            "共享入口 → 两绑定同批受影响"
        );
        assert_eq!(mapping.get(&other), Some(&vec![2]));
        assert_eq!(mapping.len(), 2, "http(s) 开发地址不进监听表");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn entry_resolution_tracks_delete_recreate_and_atomic_rename() {
        let root = scratch_dir("resolve");
        let dir = root.join("sets/demo");
        fs::create_dir_all(&dir).expect("mkdir");
        let entry = dir.join("index.html");
        fs::write(&entry, "<html>v1</html>").expect("write");
        let binding = binding("primary", "sets/demo/index.html");
        let ready = resolve_entry(&binding, &root);
        assert!(matches!(ready, Entry::Ready(_)), "初始应 Ready");
        let ready_key = entry_key(&ready);

        fs::remove_file(&entry).expect("delete");
        let failed = resolve_entry(&binding, &root);
        assert!(matches!(failed, Entry::Failed(_)), "删除后 Failed");
        assert_eq!(classify_change(&ready, &failed), Some(EntryChange::Failed));
        assert_eq!(
            classify_change(&failed, &failed),
            None,
            "同因失败不重复动作"
        );

        fs::write(&entry, "<html>v2</html>").expect("recreate");
        let recovered = resolve_entry(&binding, &root);
        assert!(matches!(recovered, Entry::Ready(_)), "重建后 Ready");
        assert_eq!(
            classify_change(&failed, &recovered),
            Some(EntryChange::Recovered)
        );
        assert_eq!(entry_key(&recovered), ready_key, "URL 稳定");

        let tmp = dir.join("index.html.tmp");
        fs::write(&tmp, "<html>v3</html>").expect("write tmp");
        fs::rename(&tmp, &entry).expect("atomic rename");
        let reloaded = resolve_entry(&binding, &root);
        assert_eq!(
            classify_change(&recovered, &reloaded),
            Some(EntryChange::Reload)
        );
        let _ = fs::remove_dir_all(&root);
    }
}
