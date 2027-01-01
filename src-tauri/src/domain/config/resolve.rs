//! 组件集入口解析：本地相对路径 → canvaslet-asset URL；HTTP(S) 原样。

use std::path::Path;

use crate::asset_server::asset_url;

/// 组件集入口 → 画布可加载的 URL：http(s) 原样用；本地文件须在服务根之内，走 canvaslet-asset 协议。
/// 失败返回人类可读原因（进日志 + 安全模式页）。
///
/// 边界判定分主次两层：
/// ① **逻辑层（主）**：入口必须是干净的相对路径（无盘符 / 无 `..`）——拼在服务根下逻辑上
///    不会逃逸，配置手滑 / 恶意配置的第一道门；
/// ② **物理层（加固）**：入口 canonicalize 后必须落在服务根之内，拦符号链接 / 目录联接把
///    入口指向根外的情况。
///
/// ② 的例外：路径重定向环境（实测 MSIX 沙箱：目录直通真实盘、新建文件落容器缓存）会让
/// **同一个目录出现两种规范路径**，物理前缀比较会误杀合法入口——此时退回逐级重解析点检查：
/// 入口路径上没有符号链接 / 联接就信任逻辑层判定。
pub(crate) fn resolve_set(raw_set: &str, service_root: &Path) -> Result<url::Url, String> {
    if raw_set.starts_with("http://") || raw_set.starts_with("https://") {
        return raw_set
            .parse::<url::Url>()
            .map_err(|err| format!("invalid dev server URL ({raw_set}): {err}"));
    }

    let raw_path = Path::new(raw_set);
    // ① 逻辑层：只收干净相对路径（文档口径：入口 = 相对服务根的 HTML）
    if raw_path.is_absolute()
        || raw_path
            .components()
            .any(|c| !matches!(c, std::path::Component::Normal(_)))
    {
        return Err(format!(
            "set entry must be a relative path inside the service root ({raw_set})"
        ));
    }

    let entry = service_root.join(raw_path);
    let Ok(real) = entry.canonicalize() else {
        return Err(format!("set entry not found ({raw_set})"));
    };
    if !real.is_file() {
        return Err(format!("set entry is not a file ({raw_set})"));
    }

    let root_real = service_root
        .canonicalize()
        .unwrap_or_else(|_| service_root.to_path_buf());
    let rel = match real.strip_prefix(&root_real) {
        Ok(rel) => rel.to_path_buf(),
        Err(_) => {
            // ② 例外路径：规范路径视点不一致——用重解析点检查兜底，干净就按逻辑相对路径放行
            if has_reparse_point(service_root, raw_path) {
                return Err(format!(
                    "set entry escapes the service root ({raw_set}; real={}, root={})",
                    real.display(),
                    root_real.display()
                ));
            }
            raw_path.to_path_buf()
        }
    };
    asset_url(&rel).map_err(|err| format!("failed to build set URL ({raw_set}): {err}"))
}

/// 入口路径（相对服务根逐级）上是否有符号链接 / 目录联接（重解析点）。
/// 仅用于「规范路径前缀比较不可靠」时的越界兜底。
fn has_reparse_point(root: &Path, rel: &Path) -> bool {
    let mut cur = root.to_path_buf();
    for comp in rel.components() {
        cur.push(comp);
        let Ok(meta) = std::fs::symlink_metadata(&cur) else {
            return true; // 摸不到 = 不信任
        };
        if meta.file_type().is_symlink() {
            return true;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::PathBuf;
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

    #[test]
    fn resolve_set_resolves_against_service_root() {
        let dir = scratch_dir("resolve-set");
        let smoke = dir.join("dev").join("smoke");
        fs::create_dir_all(dir.join("sets").join("hello")).expect("建 sets");
        fs::create_dir_all(&smoke).expect("建 smoke");
        fs::write(
            dir.join("sets").join("hello").join("index.html"),
            "<html></html>",
        )
        .expect("写入口");

        let root = crate::domain::config::resolve_service_root(&smoke, Some("../..")).0;
        let url = resolve_set("sets/hello/index.html", &root).expect("应解析成功");
        assert_eq!(url.host_str(), Some("canvaslet-asset.localhost"));
        assert_eq!(url.path(), "/sets/hello/index.html");
        // 缺失 / 越界 / 绝对路径 → 拒绝
        assert!(resolve_set("sets/nope/index.html", &root).is_err());
        assert!(resolve_set("../outside.html", &root).is_err());
        assert!(
            resolve_set(r"C:\outside.html", &root).is_err(),
            "绝对路径应拒绝（入口只收服务根内相对路径）"
        );
    }

    #[test]
    fn resolve_set_keeps_http_and_https_urls() {
        let root = scratch_dir("resolve-http");
        assert_eq!(
            resolve_set("http://localhost:5174", &root)
                .expect("http 原样")
                .as_str(),
            "http://localhost:5174/"
        );
        assert_eq!(
            resolve_set("https://example.com/app/index.html?mode=dev", &root)
                .expect("https 原样")
                .as_str(),
            "https://example.com/app/index.html?mode=dev"
        );
        assert!(resolve_set("http://", &root).is_err(), "坏 URL 应拒绝");
    }

    #[test]
    fn reparse_point_check_distrusts_unreadable_paths() {
        let dir = scratch_dir("reparse");
        fs::create_dir_all(dir.join("payload").join("hello")).expect("建目录");
        fs::write(
            dir.join("payload").join("hello").join("index.html"),
            "<html></html>",
        )
        .expect("写文件");
        assert!(!has_reparse_point(
            &dir,
            Path::new("payload/hello/index.html")
        ));
        assert!(
            has_reparse_point(&dir, Path::new("payload/nope/index.html")),
            "摸不到的路径 = 不信任"
        );
    }
}
