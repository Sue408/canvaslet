//! 画布注册表：当前在屏槽位 + 挂载 revision（控制台未来对账用）。

use std::collections::HashSet;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::domain::plan::CanvasSlot;

pub(crate) struct CanvasRegistry {
    slots: Mutex<Vec<CanvasSlot>>,
    loaded: Mutex<HashSet<String>>,
    revision: AtomicU64,
}

impl CanvasRegistry {
    pub(crate) fn new() -> Self {
        Self {
            slots: Mutex::new(Vec::new()),
            loaded: Mutex::new(HashSet::new()),
            revision: AtomicU64::new(0),
        }
    }

    pub(crate) fn snapshot(&self) -> Vec<CanvasSlot> {
        self.slots
            .lock()
            .map(|slots| slots.clone())
            .unwrap_or_else(|poisoned| poisoned.into_inner().clone())
    }

    pub(crate) fn labels(&self) -> Vec<String> {
        self.slots
            .lock()
            .map(|slots| slots.iter().map(|slot| slot.label.clone()).collect())
            .unwrap_or_else(|poisoned| {
                poisoned
                    .into_inner()
                    .iter()
                    .map(|slot| slot.label.clone())
                    .collect()
            })
    }

    pub(crate) fn push(&self, slot: CanvasSlot) {
        let label = slot.label.clone();
        self.slots
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .push(slot);
        self.loaded
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .remove(&label);
        self.bump();
    }

    pub(crate) fn remove(&self, label: &str) {
        let changed = {
            let mut guard = self
                .slots
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            let before = guard.len();
            guard.retain(|slot| slot.label != label);
            guard.len() != before
        };
        let loaded_changed = self
            .loaded
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .remove(label);
        if changed || loaded_changed {
            self.bump();
        }
    }

    pub(crate) fn set_loaded(&self, label: &str, loaded: bool) {
        let mut guard = self
            .loaded
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if loaded {
            guard.insert(label.to_string());
        } else {
            guard.remove(label);
        }
    }

    pub(crate) fn is_loaded(&self, label: &str) -> bool {
        self.loaded
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .contains(label)
    }

    pub(crate) fn set_entry_key(&self, label: &str, key: String) {
        let mut guard = self
            .slots
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some(slot) = guard.iter_mut().find(|slot| slot.label == label) {
            slot.entry_key = key;
        }
    }

    pub(crate) fn bump(&self) {
        self.revision.fetch_add(1, Ordering::Relaxed);
    }

    pub(crate) fn revision(&self) -> u64 {
        self.revision.load(Ordering::Relaxed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn slot(label: &str) -> CanvasSlot {
        CanvasSlot {
            label: label.to_string(),
            binding_idx: 0,
            monitor_name: r"\\.\DISPLAY1".to_string(),
            entry_key: "ready".to_string(),
        }
    }

    #[test]
    fn registry_tracks_slots_labels_and_revision() {
        let registry = CanvasRegistry::new();
        assert_eq!(registry.revision(), 0);
        registry.push(slot("canvas-0-DISPLAY1"));
        assert_eq!(registry.labels(), vec!["canvas-0-DISPLAY1"]);
        assert_eq!(registry.revision(), 1);
        registry.set_entry_key("canvas-0-DISPLAY1", "next".to_string());
        assert_eq!(registry.snapshot()[0].entry_key, "next");
        registry.remove("canvas-0-DISPLAY1");
        assert!(registry.labels().is_empty());
        assert_eq!(registry.revision(), 2);
        registry.remove("missing");
        assert_eq!(registry.revision(), 2, "未命中删除不 bump");
    }

    #[test]
    fn registry_tracks_loaded_flag_and_clears_on_remove_and_push() {
        let registry = CanvasRegistry::new();
        registry.push(slot("canvas-0-DISPLAY1"));
        assert!(!registry.is_loaded("canvas-0-DISPLAY1"), "新槽位默认未加载");
        registry.set_loaded("canvas-0-DISPLAY1", true);
        assert!(registry.is_loaded("canvas-0-DISPLAY1"));
        registry.set_loaded("canvas-0-DISPLAY1", false);
        assert!(!registry.is_loaded("canvas-0-DISPLAY1"));

        registry.set_loaded("canvas-0-DISPLAY1", true);
        registry.remove("canvas-0-DISPLAY1");
        assert!(
            !registry.is_loaded("canvas-0-DISPLAY1"),
            "槽位销毁应清理已加载标记"
        );

        registry.push(slot("canvas-0-DISPLAY1"));
        registry.set_loaded("canvas-0-DISPLAY1", true);
        registry.push(slot("canvas-0-DISPLAY1"));
        assert!(
            !registry.is_loaded("canvas-0-DISPLAY1"),
            "同名重新 push 应重置为未加载"
        );
    }
}
