//! 控制台开机自启封装：os::autostart + 错误映射 + 日志。

use std::path::PathBuf;

use super::ConsoleError;
use crate::logging;
use crate::os::autostart;

fn current_exe() -> Result<PathBuf, ConsoleError> {
    std::env::current_exe()
        .map_err(|err| ConsoleError::new("autostart_failed", Some(logging::io_error(&err))))
}

pub(crate) fn is_enabled() -> bool {
    current_exe()
        .ok()
        .and_then(|exe| autostart::is_enabled(&exe).ok())
        .unwrap_or(false)
}

pub(crate) fn set_enabled(enabled: bool) -> Result<(), ConsoleError> {
    let exe = current_exe()?;
    if let Err(reason) = autostart::set_enabled(&exe, enabled) {
        logging::error("console", "console.autostart_failed")
            .field("enabled", enabled)
            .field("reason", &reason)
            .emit();
        return Err(ConsoleError::new("autostart_failed", Some(reason)));
    }
    logging::info("console", "console.autostart")
        .field("enabled", enabled)
        .emit();
    Ok(())
}
