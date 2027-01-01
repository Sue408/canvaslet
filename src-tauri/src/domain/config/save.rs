//! 配置原子写（校验 → 备份上一份有效配置 → 临时文件 fsync → rename）。

use std::fs::{self, File};
use std::io::Write;
use std::path::Path;

use super::path::{backup_path, read_config_file};
use super::{io_error, parse};

/// 原子写 + 备份（闸门：写入 = 备份 + 原子写 + 先校验后应用）。
///
/// 步骤：先校验（parse）→ 备份当前有效文件 → 临时文件落盘（fsync）→ rename 原子替换。
/// 只负责写到磁盘（「已写入」）；「已应用」由调用方另行触发。当前文件本身无效时不覆盖
/// 已有的备份——备份里永远保留「上一份**有效**配置」。
pub(crate) fn save_atomic(config_path: &Path, text: &str) -> Result<(), String> {
    parse(text).map_err(|err| format!("config validation failed, not written: {err}"))?;

    let backup = backup_path(config_path);
    if config_path.is_file() && read_config_file(config_path).is_ok() {
        fs::copy(config_path, &backup)
            .map_err(|err| format!("backup failed ({}): {}", backup.display(), io_error(&err)))?;
    }

    let tmp = config_path.with_extension("toml.tmp");
    let write_tmp = || -> std::io::Result<()> {
        let mut file = File::create(&tmp)?;
        file.write_all(text.as_bytes())?;
        file.sync_all()
    };
    if let Err(err) = write_tmp() {
        let _ = fs::remove_file(&tmp);
        return Err(format!(
            "temp file write failed ({}): {}",
            tmp.display(),
            io_error(&err)
        ));
    }
    if let Err(err) = fs::rename(&tmp, config_path) {
        let _ = fs::remove_file(&tmp);
        return Err(format!(
            "atomic replace failed ({}): {err}",
            config_path.display()
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU32, Ordering};

    static SCRATCH_SEQ: AtomicU32 = AtomicU32::new(0);

    const GOOD: &str = "schema_version = 1\n\n[canvas]\nclick_through = false\n\n\
[[canvas.screens]]\ntarget = \"primary\"\nset = \"sets/hello/index.html\"\n";
    const GOOD_2: &str = "schema_version = 1\n\n[canvas]\nclick_through = true\n\n\
[[canvas.screens]]\ntarget = \"*\"\nset = \"sets/side/index.html\"\n";
    const BROKEN: &str = "[[canvas.screens]\ntarget =";
    const CONFIG_FILE_NAME: &str = "canvaslet.toml";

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

    #[test]
    fn save_atomic_writes_and_backs_up_previous() {
        let dir = scratch_dir("save");
        let path = dir.join(CONFIG_FILE_NAME);
        fs::write(&path, GOOD).expect("写入初始配置");

        save_atomic(&path, GOOD_2).expect("保存应成功");

        assert_eq!(fs::read_to_string(&path).unwrap(), GOOD_2);
        assert_eq!(fs::read_to_string(backup_path(&path)).unwrap(), GOOD);
        assert!(
            !path.with_extension("toml.tmp").exists(),
            "临时文件应被清理"
        );
    }

    #[test]
    fn save_atomic_rejects_invalid_without_touching_files() {
        let dir = scratch_dir("reject");
        let path = dir.join(CONFIG_FILE_NAME);
        fs::write(&path, GOOD).expect("写入初始配置");

        let err = save_atomic(&path, BROKEN).expect_err("非法配置应被拒绝");
        assert!(
            err.contains("validation failed"),
            "错误应说明校验失败：{err}"
        );
        assert_eq!(fs::read_to_string(&path).unwrap(), GOOD, "主文件不应被改动");
        assert!(!backup_path(&path).exists(), "不应产生备份");
        assert!(!path.with_extension("toml.tmp").exists());
    }

    #[test]
    fn save_atomic_keeps_previous_backup_when_current_invalid() {
        let dir = scratch_dir("keep-bak");
        let path = dir.join(CONFIG_FILE_NAME);
        fs::write(&path, BROKEN).expect("写入坏配置");
        fs::write(backup_path(&path), GOOD).expect("写入旧备份");

        save_atomic(&path, GOOD_2).expect("保存应成功");

        assert_eq!(fs::read_to_string(&path).unwrap(), GOOD_2);
        assert_eq!(
            fs::read_to_string(backup_path(&path)).unwrap(),
            GOOD,
            "当前文件无效时，旧备份（上一份有效配置）必须保留"
        );
    }
}
