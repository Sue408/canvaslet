//! desktop OS 适配层：窗口人格 / 坚壁 / Z 序守护 / 热插拔。
//!
//! 红线：不 import runtime / canvas / config；所需窗口查询、退出标志、重排回调由组合根注入。

pub(crate) mod hardening;
pub(crate) mod hit;
pub(crate) mod hotplug;
pub(crate) mod window;
pub(crate) mod zorder;
