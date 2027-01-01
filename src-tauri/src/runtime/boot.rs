//! 启动引导：配置发现 / 主备份回退 / 首启模板 / 日志重配 / 绑定解析。
//!
//! 依赖方向：只向下用 domain / logging；不碰 Tauri 窗口与协议。

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use crate::domain::binding::{Binding, Entry, Selector};
use crate::domain::config::{self, LoadOutcome, LogLevel};
use crate::logging;

const DEFAULT_CONFIG_TEMPLATE: &str = include_str!("../../assets/default-config.toml");

#[derive(Debug, Clone)]
pub(crate) enum BootstrapState {
    Found,
    Created,
    Failed(String),
}

/// 配置快照：启动发现 / 备份回退 / 首启模板 / 运行中重载。
#[derive(Debug, Clone)]
pub(crate) struct Bootstrap {
    pub(crate) config_path: Option<PathBuf>,
    pub(crate) service_root: PathBuf,
    pub(crate) bootstrap_state: BootstrapState,
    pub(crate) click_through: bool,
    pub(crate) bindings: Vec<Binding>,
    pub(crate) launcher: BTreeMap<String, String>,
}

impl Bootstrap {
    /// 进程环境版：发现配置并完成 bootstrap logger → `[log]` 重配。
    pub(crate) fn discover(local_offset_min: i32) -> Self {
        let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
        let exe_dir = std::env::current_exe()
            .ok()
            .and_then(|exe| exe.parent().map(Path::to_path_buf));
        let explicit = std::env::var("CANVASLET_CONFIG").ok();
        Self::discover_with(
            &cwd,
            exe_dir.as_deref(),
            explicit.as_deref(),
            local_offset_min,
        )
    }

    /// 可测试入口：环境由调用方传入。
    pub(crate) fn discover_with(
        cwd: &Path,
        exe_dir: Option<&Path>,
        explicit: Option<&str>,
        local_offset_min: i32,
    ) -> Self {
        let discovery = config::discover_config_with(cwd, exe_dir, explicit);
        let main_path = discovery.path.clone();
        let config_dir = main_path
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| cwd.to_path_buf());
        let fallback_root = config::resolve_service_root(&config_dir, None).0;
        let mut boot = Self {
            config_path: Some(main_path.clone()),
            service_root: fallback_root,
            bootstrap_state: BootstrapState::Found,
            click_through: true,
            bindings: Vec::new(),
            launcher: BTreeMap::new(),
        };

        let mut source = "unavailable";
        let mut fallback_log: Option<(PathBuf, String)> = None;
        let mut restore_log: Option<Result<(), String>> = None;
        let mut created_log = false;
        let mut error_log: Option<(&'static str, String)> = None;

        let loaded = match config::load_with_fallback(&main_path) {
            LoadOutcome::Main(config) => {
                source = "main";
                Some(config)
            }
            LoadOutcome::Backup {
                config,
                reason,
                backup,
                main_missing,
            } => {
                source = "backup";
                if main_missing {
                    restore_log = Some(restore_from_backup(&main_path, &backup));
                }
                fallback_log = Some((backup, reason));
                Some(config)
            }
            LoadOutcome::Missing => match create_default_config(&main_path) {
                Ok(config) => {
                    source = "default";
                    created_log = true;
                    boot.bootstrap_state = BootstrapState::Created;
                    Some(config)
                }
                Err(reason) => {
                    error_log = Some(("config.bootstrap_failed", reason.clone()));
                    boot.bootstrap_state = BootstrapState::Failed(reason);
                    None
                }
            },
            LoadOutcome::Unavailable { reason } => {
                error_log = Some(("config.load_failed", reason.clone()));
                boot.bootstrap_state = BootstrapState::Failed(reason);
                None
            }
        };

        let mut root_warning = None;
        if let Some(config) = &loaded {
            apply_log_config(config.log.as_ref(), &config_dir, local_offset_min);
            let requested_root = config
                .canvas
                .as_ref()
                .and_then(|canvas| canvas.root.as_deref());
            let (root, warning) = config::resolve_service_root(&config_dir, requested_root);
            if let Some(reason) = warning {
                root_warning = Some((
                    requested_root.unwrap_or_default().to_string(),
                    root.display().to_string(),
                    reason,
                ));
            }
            boot.service_root = root;
            boot.click_through = config
                .canvas
                .as_ref()
                .map(|canvas| canvas.click_through)
                .unwrap_or(true);
        }

        // 启动头：版本 / pid / 配置路径 / 服务根，先于其余业务日志。
        let config_display = boot
            .config_path
            .as_deref()
            .map(|path| path.display().to_string())
            .unwrap_or_default();
        let mut start = logging::info("app", "app.start")
            .field("version", env!("CARGO_PKG_VERSION"))
            .field("pid", std::process::id())
            .field("config", config_display)
            .field("service_root", boot.service_root.display())
            .field("state", boot.state_label());
        if let Some(reason) = boot.state_reason() {
            start = start.field("reason", reason);
        }
        start.emit();

        logging::debug("config", "config.discovery")
            .field("path", discovery.path.display())
            .field("origin", discovery.origin)
            .field("main_exists", discovery.main_exists)
            .emit();
        if let Some(missing) = &discovery.explicit_missing {
            logging::warn("config", "config.explicit_missing")
                .field("path", missing.display())
                .emit();
        }
        if let Some((backup, reason)) = fallback_log {
            logging::warn("config", "config.fallback")
                .field("source", "backup")
                .field("path", main_path.display())
                .field("backup", backup.display())
                .field("reason", &reason)
                .emit();
        }
        if let Some(result) = restore_log {
            match result {
                Ok(()) => {
                    logging::info("config", "config.restored")
                        .field("path", main_path.display())
                        .emit();
                }
                Err(err) => {
                    logging::error("config", "config.restore_failed")
                        .field("path", main_path.display())
                        .field("reason", &err)
                        .emit();
                }
            }
        }
        if created_log {
            logging::info("config", "config.created")
                .field("path", main_path.display())
                .emit();
        }
        if let Some((event, reason)) = error_log {
            logging::error("config", event)
                .field("path", main_path.display())
                .field("reason", &reason)
                .emit();
        }
        if let Some((requested, using, reason)) = root_warning {
            logging::warn("config", "config.root_fallback")
                .field("root", requested)
                .field("using", using)
                .field("reason", reason)
                .emit();
        }

        let Some(config) = loaded else {
            return boot;
        };
        let binding_count = config
            .canvas
            .as_ref()
            .map_or(0, |canvas| canvas.screens.len());
        let launcher_count = config.launcher.as_ref().map_or(0, |launcher| {
            launcher
                .iter()
                .filter(|(alias, target)| !alias.trim().is_empty() && !target.trim().is_empty())
                .count()
        });
        logging::info("config", "config.loaded")
            .field("source", source)
            .field("schema", config.schema_version)
            .field("bindings", binding_count)
            .field("launcher", launcher_count)
            .field("path", main_path.display())
            .emit();

        if let Some(canvas) = config.canvas {
            for entry in canvas.screens {
                parse_binding(&mut boot, entry.target.trim(), entry.set.trim());
            }
        }
        insert_launcher(&mut boot, config.launcher);
        boot
    }

    /// 运行中从新配置文本构造快照（不重配日志、不写盘；失败返回原因）。
    pub(crate) fn reload_from(&self, text: &str) -> Result<Bootstrap, String> {
        let config = config::parse(text)?;
        let config_dir = self
            .config_path
            .as_deref()
            .and_then(Path::parent)
            .map(Path::to_path_buf)
            .unwrap_or_else(|| self.service_root.clone());
        let requested_root = config
            .canvas
            .as_ref()
            .and_then(|canvas| canvas.root.as_deref());
        let (service_root, warning) = config::resolve_service_root(&config_dir, requested_root);
        if let Some(reason) = warning {
            logging::warn("config", "config.root_fallback")
                .field("root", requested_root.unwrap_or_default())
                .field("using", service_root.display().to_string())
                .field("reason", reason)
                .emit();
        }
        let mut boot = Bootstrap {
            config_path: self.config_path.clone(),
            service_root,
            bootstrap_state: BootstrapState::Found,
            click_through: config
                .canvas
                .as_ref()
                .map(|canvas| canvas.click_through)
                .unwrap_or(true),
            bindings: Vec::new(),
            launcher: BTreeMap::new(),
        };
        if let Some(canvas) = config.canvas {
            for entry in canvas.screens {
                parse_binding(&mut boot, entry.target.trim(), entry.set.trim());
            }
        }
        insert_launcher(&mut boot, config.launcher);
        Ok(boot)
    }

    pub(crate) fn state_label(&self) -> &'static str {
        match &self.bootstrap_state {
            BootstrapState::Found => "found",
            BootstrapState::Created => "created",
            BootstrapState::Failed(_) => "failed",
        }
    }

    pub(crate) fn state_reason(&self) -> Option<&str> {
        match &self.bootstrap_state {
            BootstrapState::Failed(reason) => Some(reason),
            _ => None,
        }
    }
}

fn apply_log_config(log: Option<&config::LogConfig>, config_dir: &Path, offset_min: i32) {
    let default = config::LogConfig::default();
    let log = log.unwrap_or(&default);
    let path = config::normalize_path(&config_dir.join(log.file.trim()));
    logging::configure(to_logging_level(log.level), &path, offset_min);
}

fn to_logging_level(level: LogLevel) -> logging::Level {
    match level {
        LogLevel::Error => logging::Level::Error,
        LogLevel::Warn => logging::Level::Warn,
        LogLevel::Info => logging::Level::Info,
        LogLevel::Debug => logging::Level::Debug,
    }
}

fn insert_launcher(boot: &mut Bootstrap, launcher: Option<BTreeMap<String, String>>) {
    let Some(launcher) = launcher else {
        return;
    };
    for (alias, target) in launcher {
        let alias = alias.trim().to_string();
        let target = target.trim().to_string();
        if alias.is_empty() || target.is_empty() {
            logging::warn("config", "config.launcher_skipped")
                .field("alias", &alias)
                .field("reason", "empty alias or target")
                .emit();
            continue;
        }
        boot.launcher.insert(alias, target);
    }
}

fn parse_binding(boot: &mut Bootstrap, raw_target: &str, raw_set: &str) {
    let idx = boot.bindings.len();
    let Some(selector) = Selector::parse(raw_target) else {
        logging::error("canvas", "binding.failed")
            .field("idx", idx)
            .field("target", raw_target)
            .field("set", raw_set)
            .field("reason", "unknown screen selector")
            .emit();
        return;
    };
    let entry = if raw_set.is_empty() {
        Err("empty set entry".to_string())
    } else {
        config::resolve_set(raw_set, &boot.service_root)
    };
    match entry {
        Ok(url) => {
            logging::info("canvas", "binding.claim")
                .field("idx", idx)
                .field("target", raw_target)
                .field("set", raw_set)
                .field("entry", "ready")
                .emit();
            boot.bindings.push(Binding {
                raw_target: raw_target.to_string(),
                selector,
                entry: Entry::Ready(url),
                set_display: raw_set.to_string(),
            });
        }
        Err(reason) => {
            logging::error("canvas", "binding.failed")
                .field("idx", idx)
                .field("target", raw_target)
                .field("set", raw_set)
                .field("reason", &reason)
                .emit();
            boot.bindings.push(Binding {
                raw_target: raw_target.to_string(),
                selector,
                entry: Entry::Failed(reason),
                set_display: raw_set.to_string(),
            });
        }
    }
}

fn create_default_config(path: &Path) -> Result<config::EngineConfig, String> {
    config::parse(DEFAULT_CONFIG_TEMPLATE)
        .map_err(|err| format!("built-in default config is invalid: {err}"))?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|err| {
            format!(
                "failed to create config directory ({}): {}",
                parent.display(),
                config::io_error(&err)
            )
        })?;
    }
    config::save_atomic(path, DEFAULT_CONFIG_TEMPLATE)?;
    config::parse(DEFAULT_CONFIG_TEMPLATE)
}

fn restore_from_backup(main_path: &Path, backup: &Path) -> Result<(), String> {
    let text = fs::read_to_string(backup).map_err(|err| {
        format!(
            "failed to read backup ({}): {}",
            backup.display(),
            config::io_error(&err)
        )
    })?;
    config::save_atomic(main_path, &text)
}

#[cfg(test)]
#[path = "boot_tests.rs"]
mod tests;
