//! 领域纯逻辑层：配置 / 绑定 / 编排。
//! 红线：不碰 Tauri / Windows / 线程；规则可脱离引擎单测。

pub(crate) mod binding;
pub(crate) mod config;
pub(crate) mod plan;
