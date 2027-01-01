//! 配置位置发现 / 回退读取 / 服务根解析（薄 IO 壳）。

use std::path::{Path, PathBuf};

use super::{BACKUP_SUFFIX, CONFIG_FILE_NAME, EngineConfig};

/// 配置文件位置发现：显式覆盖 CANVASLET_CONFIG → exe 同目录（便携 / 安装的唯一形态）
/// → debug 的 cwd / 上级（开发便利）。
pub(crate) fn find_config(cwd: &Path, exe_dir: Option<&Path>) -> Option<(PathBuf, &'static str)> {
    let explicit = std::env::var("CANVASLET_CONFIG").ok();
    find_config_with(cwd, exe_dir, explicit.as_deref())
}

/// 同 `find_config`，显式覆盖由调用方传入（便于测试，不依赖进程环境）。
pub(crate) fn find_config_with(
    cwd: &Path,
    exe_dir: Option<&Path>,
    explicit: Option<&str>,
) -> Option<(PathBuf, &'static str)> {
    // 显式覆盖永远第一（测试 / 迁移用），而且「指了但不存在」要出声
    if let Some(raw) = explicit.map(str::trim).filter(|value| !value.is_empty()) {
        let path = PathBuf::from(raw);
        if path.is_file() {
            return Some((normalize_path(&path), "CANVASLET_CONFIG（显式覆盖）"));
        }
        crate::logging::log(format!(
            "[config] CANVASLET_CONFIG 指向的文件不存在，继续按默认位置查找：{}",
            path.display()
        ));
    }

    config_candidates(cwd, exe_dir)
        .into_iter()
        .find(|(path, _)| path.is_file())
        .map(|(path, origin)| (normalize_path(&path), origin))
}

/// 候选位置（按优先级）：exe 同目录 → debug 的 cwd / 上级。
/// 显式覆盖（`CANVASLET_CONFIG`）在 find_config 里先行处理，不进这张表。
pub(crate) fn config_candidates(
    cwd: &Path,
    exe_dir: Option<&Path>,
) -> Vec<(PathBuf, &'static str)> {
    let mut candidates: Vec<(PathBuf, &'static str)> = Vec::new();
    if let Some(dir) = exe_dir {
        candidates.push((dir.join(CONFIG_FILE_NAME), "exe 同目录（便携）"));
    }
    if cfg!(debug_assertions) {
        candidates.push((cwd.join(CONFIG_FILE_NAME), "cwd（debug 便利）"));
        candidates.push((
            cwd.join("..").join(CONFIG_FILE_NAME),
            "cwd 上级（debug 便利）",
        ));
    }
    candidates
}

/// 主文件 → 备份的回退读取；返回（配置，实际来源文件）。
pub(crate) fn load_with_backup(path: &Path) -> Option<(EngineConfig, PathBuf)> {
    match load_config_file(path) {
        Ok(config) => Some((config, path.to_path_buf())),
        Err(err) => {
            crate::logging::log(format!(
                "[config] 主配置不可用（{}）：{err}",
                path.display()
            ));
            let backup = backup_path(path);
            match load_config_file(&backup) {
                Ok(config) => {
                    crate::logging::log(format!(
                        "[config] 回退到上一份有效配置：{}",
                        backup.display()
                    ));
                    Some((config, backup))
                }
                Err(_) => None,
            }
        }
    }
}

/// 读取 + 解析一个配置文件。
pub(super) fn load_config_file(path: &Path) -> Result<EngineConfig, String> {
    let text = std::fs::read_to_string(path).map_err(|err| format!("读取失败：{err}"))?;
    super::parse(&text)
}

/// 备份文件路径：<主文件>.bak（与主文件同目录）。
pub(crate) fn backup_path(path: &Path) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(BACKUP_SUFFIX);
    path.with_file_name(name)
}

/// 逻辑路径规范化：折叠 `.` / `..`（不解析符号链接）——显示与存储统一用它，
/// 避免 debug 候选路径里的 `src-tauri\..` 原样进日志与快照。
pub(crate) fn normalize_path(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for comp in path.components() {
        match comp {
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir => {
                out.pop();
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

/// 服务根解析：`[canvas].root`（相对配置目录，缺省 "."）+ 配置目录 → 规范化路径。
/// root 无效（不存在 / 非目录）→ 记日志并回退配置目录（保守行为，不炸加载）。
pub(crate) fn resolve_service_root(config_dir: &Path, root: Option<&str>) -> PathBuf {
    let fallback = || {
        config_dir
            .canonicalize()
            .unwrap_or_else(|_| config_dir.to_path_buf())
    };
    let Some(raw) = root.map(str::trim).filter(|s| !s.is_empty()) else {
        return fallback();
    };
    let candidate = config_dir.join(raw);
    match candidate.canonicalize() {
        Ok(real) if real.is_dir() => real,
        _ => {
            crate::logging::log(format!(
                "[config] [canvas].root 无效（{}）→ 回退到配置目录",
                candidate.display()
            ));
            fallback()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::sync::atomic::{AtomicU32, Ordering};

    static SCRATCH_SEQ: AtomicU32 = AtomicU32::new(0);

    fn scratch_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "canvaslet-config-test-{}-{}-{tag}",
            std::process::id(),
            SCRATCH_SEQ.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("创建临时目录");
        dir
    }

    const GOOD: &str = "schema_version = 1\n\n[canvas]\nclick_through = false\n\n\
[[canvas.screens]]\ntarget = \"primary\"\nset = \"sets/hello/index.html\"\n";
    const BROKEN: &str = "[[canvas.screens]\ntarget =";

    #[test]
    fn resolve_service_root_defaults_and_redirects() {
        let dir = scratch_dir("service-root");
        let smoke = dir.join("dev").join("smoke");
        fs::create_dir_all(&smoke).expect("建 smoke 目录");

        // 缺省 / 无效值 → 配置目录本身
        assert_eq!(
            resolve_service_root(&smoke, None),
            smoke.canonicalize().unwrap()
        );
        assert_eq!(
            resolve_service_root(&smoke, Some("nope-missing")),
            smoke.canonicalize().unwrap()
        );
        // root 指向仓库根（dev/smoke → ../..）
        assert_eq!(
            resolve_service_root(&smoke, Some("../..")),
            dir.canonicalize().unwrap()
        );
    }

    #[test]
    fn normalize_path_folds_dots() {
        assert_eq!(
            normalize_path(Path::new(r"C:\root\sub\..\canvaslet.toml")),
            PathBuf::from(r"C:\root\canvaslet.toml")
        );
        assert_eq!(
            normalize_path(Path::new(r"C:\root\.\a\b")),
            PathBuf::from(r"C:\root\a\b")
        );
    }

    #[test]
    fn load_with_backup_prefers_main_and_falls_back() {
        let dir = scratch_dir("fallback");
        let path = dir.join(CONFIG_FILE_NAME);

        fs::write(&path, GOOD).expect("写主配置");
        let (config, source) = load_with_backup(&path).expect("主配置应可用");
        assert_eq!(source, path);
        assert!(!config.canvas.unwrap().click_through);

        fs::write(&path, BROKEN).expect("主配置损坏");
        fs::write(backup_path(&path), GOOD).expect("写入备份");
        let (config, source) = load_with_backup(&path).expect("应回退到备份");
        assert_eq!(source, backup_path(&path));
        assert!(!config.canvas.unwrap().click_through);

        fs::write(backup_path(&path), BROKEN).expect("备份也损坏");
        assert!(load_with_backup(&path).is_none(), "双双损坏 → 无可用配置");
    }

    #[test]
    fn config_candidates_prefers_exe_dir_and_keeps_debug_convenience() {
        let cwd = Path::new(r"C:\repo");
        let exe_dir = Path::new(r"C:\repo\src-tauri\target\release");
        let candidates = config_candidates(cwd, Some(exe_dir));
        let labels: Vec<&str> = candidates.iter().map(|(_, label)| *label).collect();
        assert!(
            labels.first().unwrap().contains("exe 同目录"),
            "便携形态必须最先命中：{labels:?}"
        );
        assert_eq!(candidates[0].0, exe_dir.join(CONFIG_FILE_NAME));
        assert!(
            labels.iter().all(|label| !label.contains("用户数据目录")),
            "AppData 路线已退役：{labels:?}"
        );
        // exe 目录拿不到时只剩 debug 便利候选，不产生空路径
        assert!(config_candidates(cwd, None).len() <= 2);
    }

    #[test]
    fn find_config_with_uses_explicit_then_falls_back_to_candidates() {
        let dir = scratch_dir("find");
        let cwd = dir.join("cwd");
        let exe_dir = dir.join("exe");
        fs::create_dir_all(&cwd).expect("建 cwd");
        fs::create_dir_all(&exe_dir).expect("建 exe");
        let explicit = dir.join("explicit.toml");
        let exe_config = exe_dir.join(CONFIG_FILE_NAME);
        fs::write(&explicit, GOOD).expect("写显式配置");
        fs::write(&exe_config, GOOD).expect("写 exe 配置");

        let (path, origin) =
            find_config_with(&cwd, Some(&exe_dir), Some(explicit.to_str().unwrap()))
                .expect("显式覆盖应优先");
        assert_eq!(path, explicit);
        assert!(origin.contains("CANVASLET_CONFIG"));

        let (path, origin) = find_config_with(&cwd, Some(&exe_dir), Some(r"C:\no-such.toml"))
            .expect("显式不存在时应回落到候选位置");
        assert_eq!(path, exe_config);
        assert!(origin.contains("exe 同目录"));
        assert_eq!(find_config_with(&cwd, None, None), None);
    }
}
