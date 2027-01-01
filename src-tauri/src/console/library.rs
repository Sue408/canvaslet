//! 组件集库：扫描 / 名称校验 / 规范化比较 / 导入与删除（纯逻辑可单测）。

use std::fs;
use std::path::{Path, PathBuf};
use std::process;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::UNIX_EPOCH;

use super::ConsoleError;
use super::snapshot::ImportFailure;
use crate::logging;
use crate::os::fs::is_reparse_point;

fn recycle_path(path: &Path) -> String {
    let text = path.to_string_lossy();
    if let Some(rest) = text.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{rest}")
    } else if let Some(rest) = text.strip_prefix(r"\\?\") {
        rest.to_string()
    } else {
        text.into_owned()
    }
}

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

const _: () = ();
static IMPORT_SEQ: AtomicU64 = AtomicU64::new(0);

fn is_reparse(meta: &fs::Metadata) -> bool {
    is_reparse_point(meta)
}

fn validate_source_tree(path: &Path) -> Result<(), String> {
    let entries = fs::read_dir(path).map_err(|err| logging::io_error(&err))?;
    for entry in entries {
        let entry = entry.map_err(|err| logging::io_error(&err))?;
        let meta = fs::symlink_metadata(entry.path()).map_err(|err| logging::io_error(&err))?;
        if is_reparse(&meta) {
            return Err("symbolic link or junction inside set is not allowed".to_string());
        }
        let file_type = meta.file_type();
        if file_type.is_dir() {
            validate_source_tree(&entry.path())?;
        } else if !file_type.is_file() {
            return Err("non-regular file inside set is not allowed".to_string());
        }
    }
    Ok(())
}

fn copy_tree(source: &Path, destination: &Path) -> Result<(), String> {
    fs::create_dir(destination).map_err(|err| logging::io_error(&err))?;
    let entries = fs::read_dir(source).map_err(|err| logging::io_error(&err))?;
    for entry in entries {
        let entry = entry.map_err(|err| logging::io_error(&err))?;
        let from = entry.path();
        let to = destination.join(entry.file_name());
        let meta = fs::symlink_metadata(&from).map_err(|err| logging::io_error(&err))?;
        if meta.file_type().is_dir() {
            copy_tree(&from, &to)?;
        } else {
            fs::copy(&from, &to).map_err(|err| logging::io_error(&err))?;
        }
    }
    Ok(())
}

fn unique_temp_dir(sets_dir: &Path) -> PathBuf {
    loop {
        let sequence = IMPORT_SEQ.fetch_add(1, Ordering::Relaxed);
        let candidate = sets_dir.join(format!(".importing-{}-{sequence}", process::id()));
        if !candidate.exists() {
            return candidate;
        }
    }
}

fn import_one(sets_dir: &Path, raw_path: &str) -> Result<String, (&'static str, Option<String>)> {
    let source = Path::new(raw_path);
    let meta = fs::symlink_metadata(source)
        .map_err(|err| ("set_not_folder", Some(logging::io_error(&err))))?;
    if is_reparse(&meta) || !meta.file_type().is_dir() {
        return Err((
            "set_not_folder",
            Some("path is not a regular directory".to_string()),
        ));
    }
    let Some(name) = source.file_name().and_then(|value| value.to_str()) else {
        return Err((
            "set_name_invalid",
            Some("folder name is not valid UTF-8".to_string()),
        ));
    };
    let name = name.to_string();
    if !is_valid_set_name(&name) {
        return Err(("set_name_invalid", Some(name)));
    }
    let index = source.join("index.html");
    let index_ok = fs::symlink_metadata(&index)
        .is_ok_and(|meta| meta.file_type().is_file() && !is_reparse(&meta));
    if !index_ok {
        return Err(("set_no_entry", Some(format!("sets/{name}/index.html"))));
    }
    let target = sets_dir.join(&name);
    if target.exists() {
        return Err(("set_exists", Some(name)));
    }
    validate_source_tree(source).map_err(|reason| ("set_copy_failed", Some(reason)))?;
    let temp = unique_temp_dir(sets_dir);
    if let Err(reason) = copy_tree(source, &temp) {
        let _ = fs::remove_dir_all(&temp);
        return Err(("set_copy_failed", Some(reason)));
    }
    if let Err(err) = fs::rename(&temp, &target) {
        let _ = fs::remove_dir_all(&temp);
        return Err((
            "set_copy_failed",
            Some(format!("rename failed: {}", logging::io_error(&err))),
        ));
    }
    Ok(name)
}

/// 逐项导入组件集目录：成功复制到 `sets/<name>`，失败项独立返回错误。
pub(crate) fn import_sets(
    service_root: &Path,
    paths: &[String],
) -> (Vec<String>, Vec<ImportFailure>) {
    if paths.is_empty() {
        return (Vec::new(), Vec::new());
    }
    let sets_dir = service_root.join("sets");
    if let Err(err) = fs::create_dir_all(&sets_dir) {
        let reason = format!(
            "failed to create sets directory ({}): {}",
            sets_dir.display(),
            logging::io_error(&err)
        );
        logging::error("console", "console.import_failed")
            .field("reason", &reason)
            .emit();
        let failed = paths
            .iter()
            .map(|path| ImportFailure {
                path: path.clone(),
                code: "set_copy_failed",
                detail: Some(reason.clone()),
            })
            .collect();
        return (Vec::new(), failed);
    }
    let mut imported = Vec::new();
    let mut failed = Vec::new();
    for path in paths {
        match import_one(&sets_dir, path) {
            Ok(name) => {
                logging::info("console", "console.import")
                    .field("name", &name)
                    .field("path", path)
                    .emit();
                imported.push(name);
            }
            Err((code, detail)) => {
                logging::error("console", "console.import_failed")
                    .field("path", path)
                    .field("code", code)
                    .field("reason", detail.as_deref().unwrap_or_default())
                    .emit();
                failed.push(ImportFailure {
                    path: path.clone(),
                    code,
                    detail,
                });
            }
        }
    }
    (imported, failed)
}

/// 把 `sets/<name>` 移入回收站。
pub(crate) fn delete_set(service_root: &Path, name: &str) -> Result<(), ConsoleError> {
    let exists = scan(service_root).iter().any(|item| item.name == name);
    if !exists {
        return Err(ConsoleError::new(
            "set_delete_failed",
            Some(format!("set not found: {name}")),
        ));
    }
    let path = service_root.join("sets").join(name);
    crate::os::shell::recycle(&recycle_path(&path))
        .map_err(|reason| ConsoleError::new("set_delete_failed", Some(reason)))?;
    logging::info("console", "console.set_deleted")
        .field("name", name)
        .emit();
    Ok(())
}

#[cfg(test)]
#[path = "library_tests.rs"]
mod tests;
