//! OS 接口层：唯一直接使用 windows / COM / WASAPI 的系统能力封装。
//!
//! 红线：只回答「怎么调」——返回事实、不做窗口/画布政策决策；政策留在上层适配层。

pub(crate) mod audio;
pub(crate) mod autostart;
pub(crate) mod calendar;
pub(crate) mod dir_watch;
pub(crate) mod display;
pub(crate) mod fs;
pub(crate) mod input;
pub(crate) mod media;
pub(crate) mod resource;
pub(crate) mod shell;
pub(crate) mod single_instance;
pub(crate) mod system;
pub(crate) mod theme;
pub(crate) mod time;
pub(crate) mod win32;
