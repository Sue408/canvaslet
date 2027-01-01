//! 组件集库：扫描 / 名称校验 / 规范化比较 / 导入与删除（纯逻辑可单测）。

use std::fs;
use std::path::Path;
use std::time::UNIX_EPOCH;

use crate::logging;

/// 扫描得到的库条目（状态由快照按认领结果计算）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct LibraryItem {
    pub(crate) name: String,
    pub(crate) entry: String,
    pub(crate) updated_at: u64,
}

/// 扫描 `<service_root>/sets/<name>/index.html`，按名称升序。
pub(crate) fn scan(service_root: &Path) -> Vec<LibraryItem> {
    let sets_dir = service_root.join("sets");
    let entries = match fs::read_dir(&sets_dir) {
        Ok(entries) => entries,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Vec::new(),
        Err(err) => {
            logging::warn("console", "console.library_scan_failed")
                .field("path", sets_dir.display().to_string())
                .field("reason", logging::io_error(&err))
                .emit();
            return Vec::new();
        }
    };
    let mut items = Vec::new();
    for entry in entries.flatten() {
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        if !file_type.is_dir() {
            continue;
        }
        let Some(name) = entry.file_name().to_str().map(str::to_string) else {
            continue;
        };
        let index = entry.path().join("index.html");
        let Ok(meta) = fs::metadata(&index) else {
            continue;
        };
        if !meta.is_file() {
            continue;
        }
        let updated_at = meta
            .modified()
            .ok()
            .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
            .map(|duration| duration.as_millis() as u64)
            .unwrap_or(0);
        items.push(LibraryItem {
            name: name.clone(),
            entry: format!("sets/{name}/index.html"),
            updated_at,
        });
    }
    items.sort_by(|a, b| a.name.cmp(&b.name));
    items
}

/// 绑定 set 文本规范化：`\`→`/`、去前导 `./`、ASCII 忽略大小写；http(s) 返回 None。
pub(crate) fn normalize_set_for_match(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    let lower = trimmed.to_ascii_lowercase();
    if lower.starts_with("http://") || lower.starts_with("https://") {
        return None;
    }
    let mut path = trimmed.replace('\\', "/");
    while let Some(rest) = path.strip_prefix("./") {
        path = rest.to_string();
    }
    Some(path.to_ascii_lowercase())
}

pub(crate) fn set_matches_entry(set_text: &str, entry: &str) -> bool {
    normalize_set_for_match(set_text)
        .is_some_and(|normalized| normalized == entry.to_ascii_lowercase())
}

const RESERVED_NAMES: [&str; 4] = ["CON", "PRN", "AUX", "NUL"];

/// 组件集目录名合法性：非空、无非法字符 / 控制字符、无结尾空格 / 点、非 Windows 保留名、长度 ≤128。
#[allow(dead_code)]
pub(crate) fn is_valid_set_name(name: &str) -> bool {
    let length = name.chars().count();
    if length == 0 || length > 128 || name == "." || name == ".." {
        return false;
    }
    if name.ends_with(' ') || name.ends_with('.') {
        return false;
    }
    if name.chars().any(|ch| {
        ch.is_control() || matches!(ch, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*')
    }) {
        return false;
    }
    let stem = name
        .split('.')
        .next()
        .unwrap_or(name)
        .trim_end_matches(' ')
        .to_ascii_uppercase();
    if RESERVED_NAMES.contains(&stem.as_str()) {
        return false;
    }
    if let Some(rest) = stem
        .strip_prefix("COM")
        .or_else(|| stem.strip_prefix("LPT"))
    {
        return !(rest.len() == 1 && matches!(rest.as_bytes()[0], b'1'..=b'9'));
    }
    true
}
