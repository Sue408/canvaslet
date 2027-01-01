//! 配置位置发现 / 回退读取 / 服务根解析（薄 IO 壳）。

use std::path::{Path, PathBuf};

use super::{BACKUP_SUFFIX, CONFIG_FILE_NAME, EngineConfig, io_error, parse};

/// 配置发现结果：目标主文件路径（即使不存在也给出落点）与来源。
#[derive(Debug)]
pub(crate) struct ConfigDiscovery {
    pub(crate) path: PathBuf,
    pub(crate) origin: &'static str,
    pub(crate) main_exists: bool,
    /// 显式覆盖指向的文件（及 .bak）不存在时记录，供组合根告警。
    pub(crate) explicit_missing: Option<PathBuf>,
}

/// 配置加载结果：主文件 / 备份回退 / 缺失（首启模板）/ 都不可用。
#[derive(Debug)]
pub(crate) enum LoadOutcome {
    Main(EngineConfig),
    Backup {
        config: EngineConfig,
        reason: String,
        backup: PathBuf,
        main_missing: bool,
    },
    Missing,
    Unavailable {
        reason: String,
    },
}

/// 同 `discover_config`，环境由调用方传入（便于测试）。
pub(crate) fn discover_config_with(
    cwd: &Path,
    exe_dir: Option<&Path>,
    explicit: Option<&str>,
) -> ConfigDiscovery {
    let mut explicit_missing = None;
    if let Some(raw) = explicit.map(str::trim).filter(|value| !value.is_empty()) {
        let path = normalize_path(Path::new(raw));
        if path.is_file() || backup_path(&path).is_file() {
            return ConfigDiscovery {
                main_exists: path.is_file(),
                path,
                origin: "explicit",
                explicit_missing: None,
            };
        }
        explicit_missing = Some(path);
    }

    for (path, origin) in config_candidates(cwd, exe_dir) {
        if path.is_file() || backup_path(&path).is_file() {
            return ConfigDiscovery {
                main_exists: path.is_file(),
                path,
                origin,
                explicit_missing,
            };
        }
    }

    let dir = exe_dir
        .map(Path::to_path_buf)
        .unwrap_or_else(|| cwd.to_path_buf());
    ConfigDiscovery {
        path: normalize_path(&dir.join(CONFIG_FILE_NAME)),
        origin: "bootstrap",
        main_exists: false,
        explicit_missing,
    }
}

/// 候选位置（按优先级）：exe 同目录 → debug 的 cwd / 上级。
fn config_candidates(cwd: &Path, exe_dir: Option<&Path>) -> Vec<(PathBuf, &'static str)> {
    let mut candidates: Vec<(PathBuf, &'static str)> = Vec::new();
    if let Some(dir) = exe_dir {
        candidates.push((normalize_path(&dir.join(CONFIG_FILE_NAME)), "exe_dir"));
    }
    if cfg!(debug_assertions) {
        candidates.push((normalize_path(&cwd.join(CONFIG_FILE_NAME)), "cwd"));
        candidates.push((
            normalize_path(&cwd.join("..").join(CONFIG_FILE_NAME)),
            "cwd_parent",
        ));
    }
    candidates
}

/// 读取 + 解析一个配置文件。
pub(crate) fn read_config_file(path: &Path) -> Result<EngineConfig, String> {
    let text = std::fs::read_to_string(path)
        .map_err(|err| format!("failed to read {}: {}", path.display(), io_error(&err)))?;
    parse(&text)
}

/// 主文件优先，坏/缺时回退 `.bak`；主文件与备份都缺时返回 `Missing`。
pub(crate) fn load_with_fallback(path: &Path) -> LoadOutcome {
    let backup = backup_path(path);
    if path.is_file() {
        match read_config_file(path) {
            Ok(config) => return LoadOutcome::Main(config),
            Err(main_error) => {
                if backup.is_file() {
                    return match read_config_file(&backup) {
                        Ok(config) => LoadOutcome::Backup {
                            config,
                            reason: main_error,
                            backup,
                            main_missing: false,
                        },
                        Err(backup_error) => LoadOutcome::Unavailable {
                            reason: format!("main: {main_error}; backup: {backup_error}"),
                        },
                    };
                }
                return LoadOutcome::Unavailable { reason: main_error };
            }
        }
    }
    if backup.is_file() {
        return match read_config_file(&backup) {
            Ok(config) => LoadOutcome::Backup {
                config,
                reason: "main config file is missing".to_string(),
                backup,
                main_missing: true,
            },
            Err(backup_error) => LoadOutcome::Unavailable {
                reason: format!("main config file is missing; backup: {backup_error}"),
            },
        };
    }
    LoadOutcome::Missing
}

/// 备份文件路径：<主文件>.bak（与主文件同目录）。
pub(crate) fn backup_path(path: &Path) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(BACKUP_SUFFIX);
    path.with_file_name(name)
}

/// 逻辑路径规范化：折叠 `.` / `..`（不解析符号链接）——显示与存储统一用它。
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
/// root 无效（不存在 / 非目录）→ 回退配置目录并返回原因（由组合根记 WARN）。
pub(crate) fn resolve_service_root(
    config_dir: &Path,
    root: Option<&str>,
) -> (PathBuf, Option<String>) {
    let fallback = || {
        config_dir
            .canonicalize()
            .unwrap_or_else(|_| config_dir.to_path_buf())
    };
    let Some(raw) = root.map(str::trim).filter(|s| !s.is_empty()) else {
        return (fallback(), None);
    };
    let candidate = config_dir.join(raw);
    match candidate.canonicalize() {
        Ok(real) if real.is_dir() => (real, None),
        _ => (
            fallback(),
            Some(format!(
                "[canvas].root is not a directory ({})",
                candidate.display()
            )),
        ),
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
    const GOOD_2: &str = "schema_version = 1\n\n[canvas]\nclick_through = true\n";
    const BROKEN: &str = "[[canvas.screens]\ntarget =";

    #[test]
    fn resolve_service_root_defaults_and_falls_back_with_reason() {
        let dir = scratch_dir("service-root");
        let smoke = dir.join("dev").join("smoke");
        fs::create_dir_all(&smoke).expect("建 smoke 目录");

        assert_eq!(
            resolve_service_root(&smoke, None).0,
            smoke.canonicalize().unwrap()
        );
        assert!(resolve_service_root(&smoke, None).1.is_none());

        let (path, warning) = resolve_service_root(&smoke, Some("nope-missing"));
        assert_eq!(path, smoke.canonicalize().unwrap());
        assert!(warning.is_some(), "无效 root 要带告警原因");

        let (path, warning) = resolve_service_root(&smoke, Some("../.."));
        assert_eq!(path, dir.canonicalize().unwrap());
        assert!(warning.is_none());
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
    fn discovery_prefers_explicit_then_exe_then_cwd() {
        let dir = scratch_dir("discover");
        let cwd = dir.join("cwd");
        let exe_dir = dir.join("exe");
        fs::create_dir_all(&cwd).expect("建 cwd");
        fs::create_dir_all(&exe_dir).expect("建 exe");
        let explicit = dir.join("explicit.toml");
        fs::write(&explicit, GOOD).expect("写显式配置");
        fs::write(exe_dir.join(CONFIG_FILE_NAME), GOOD).expect("写 exe 配置");

        let found = discover_config_with(&cwd, Some(&exe_dir), Some(explicit.to_str().unwrap()));
        assert_eq!(found.path, explicit);
        assert_eq!(found.origin, "explicit");
        assert!(found.main_exists);

        let found = discover_config_with(&cwd, Some(&exe_dir), Some(r"C:\no-such.toml"));
        assert_eq!(found.path, normalize_path(&exe_dir.join(CONFIG_FILE_NAME)));
        assert_eq!(found.origin, "exe_dir");
        assert!(found.explicit_missing.is_some(), "显式缺失要带出来告警");
    }

    #[test]
    fn discovery_sees_backup_when_main_is_missing() {
        let dir = scratch_dir("discover-bak");
        let cwd = dir.join("cwd");
        let exe_dir = dir.join("exe");
        fs::create_dir_all(&cwd).expect("建 cwd");
        fs::create_dir_all(&exe_dir).expect("建 exe");
        let main = exe_dir.join(CONFIG_FILE_NAME);
        fs::write(backup_path(&main), GOOD).expect("写备份");

        let found = discover_config_with(&cwd, Some(&exe_dir), None);
        assert_eq!(found.path, normalize_path(&main));
        assert!(!found.main_exists, "主文件缺失但命中备份位置");
        assert_eq!(found.origin, "exe_dir");
    }

    #[test]
    fn discovery_falls_back_to_bootstrap_target() {
        let dir = scratch_dir("discover-none");
        let cwd = dir.join("cwd");
        let exe_dir = dir.join("exe");
        fs::create_dir_all(&cwd).expect("建 cwd");
        fs::create_dir_all(&exe_dir).expect("建 exe");

        let found = discover_config_with(&cwd, Some(&exe_dir), None);
        assert_eq!(found.path, normalize_path(&exe_dir.join(CONFIG_FILE_NAME)));
        assert_eq!(found.origin, "bootstrap");
        assert!(!found.main_exists);
    }

    #[test]
    fn load_with_fallback_handles_main_backup_and_missing() {
        let dir = scratch_dir("fallback");
        let path = dir.join(CONFIG_FILE_NAME);

        assert!(matches!(load_with_fallback(&path), LoadOutcome::Missing));

        fs::write(&path, GOOD).expect("写主配置");
        match load_with_fallback(&path) {
            LoadOutcome::Main(config) => {
                assert!(!config.canvas.expect("canvas").click_through);
            }
            other => panic!("应加载主配置：{other:?}"),
        }

        fs::write(&path, BROKEN).expect("写坏主配置");
        fs::write(backup_path(&path), GOOD_2).expect("写备份");
        match load_with_fallback(&path) {
            LoadOutcome::Backup {
                config,
                backup,
                main_missing,
                reason,
            } => {
                assert_eq!(backup, backup_path(&path));
                assert!(!main_missing);
                assert!(!reason.is_empty());
                assert!(config.canvas.expect("canvas").click_through);
            }
            other => panic!("应回退备份：{other:?}"),
        }

        fs::remove_file(&path).expect("删主配置");
        match load_with_fallback(&path) {
            LoadOutcome::Backup {
                main_missing,
                backup,
                ..
            } => {
                assert!(main_missing);
                assert_eq!(backup, backup_path(&path));
            }
            other => panic!("主文件缺失但备份可用：{other:?}"),
        }

        fs::write(&path, BROKEN).expect("写坏主配置");
        fs::write(backup_path(&path), BROKEN).expect("写坏备份");
        assert!(matches!(
            load_with_fallback(&path),
            LoadOutcome::Unavailable { .. }
        ));
    }
}
