//! 画布静态文件服务（L0）：把服务根下的普通文件经自定义协议 canvaslet-asset 喂给画布。
//!
//! 红线：只收 root 参数——不认识「组件集」概念，不解析内容，不 import config。
//! Windows 上的形态是 http://canvaslet-asset.localhost/<相对路径>（Tauri 约定，实机验证过）。
//!
//! 送达走**常驻工位**：协议必须是异步的（读盘不能压住主线程），常驻阻塞在收件口，
//! 避免每次请求 spawn 线程。工位数 2 条。

use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex, OnceLock};

pub(crate) const ASSET_SCHEME: &str = "canvaslet-asset";

fn mime_for(path: &Path) -> &'static str {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "html" | "htm" => "text/html; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "json" => "application/json; charset=utf-8",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "gif" => "image/gif",
        "ico" => "image/x-icon",
        "woff2" => "font/woff2",
        "woff" => "font/woff",
        "ttf" => "font/ttf",
        "otf" => "font/otf",
        "mp3" => "audio/mpeg",
        "wav" => "audio/wav",
        "ogg" => "audio/ogg",
        "mp4" => "video/mp4",
        "webm" => "video/webm",
        _ => "application/octet-stream",
    }
}

fn http_bytes(status: u16, mime: &str, body: Vec<u8>) -> tauri::http::Response<Vec<u8>> {
    tauri::http::Response::builder()
        .status(status)
        .header("Content-Type", mime)
        .header("Cache-Control", "no-store")
        .body(body)
        .unwrap_or_else(|_| tauri::http::Response::new(Vec::new()))
}

/// 常驻工位数：请求形态是「页面加载时一串资源」，2 条足够。
const WORKERS: usize = 2;

/// 一个待送达的请求（应答器是 Send + 'static；服务根用 Arc 传，排队时不复制路径）。
type Job = (Arc<PathBuf>, tauri::http::Uri, tauri::UriSchemeResponder);

/// 工位收件口（懒启）。
static POOL: OnceLock<Sender<Job>> = OnceLock::new();

/// 异步送达一个静态文件：协议回调里调，立刻返回，读盘发生在工位上。
pub(crate) fn serve(
    root: Arc<PathBuf>,
    uri: tauri::http::Uri,
    responder: tauri::UriSchemeResponder,
) {
    let sender = POOL.get_or_init(|| {
        let (sender, receiver) = mpsc::channel::<Job>();
        let receiver = Arc::new(Mutex::new(receiver));
        for index in 0..WORKERS {
            let receiver = Arc::clone(&receiver);
            // 线程命名 = 排障锚点
            if let Err(err) = std::thread::Builder::new()
                .name(format!("asset.serve.{index}"))
                .spawn(move || {
                    loop {
                        // 持锁等活：拿到锁的那条阻塞在 recv，其余排在锁上
                        let job = {
                            let guard = receiver.lock().unwrap_or_else(|p| p.into_inner());
                            guard.recv()
                        };
                        match job {
                            Ok((root, uri, responder)) => {
                                responder.respond(serve_file(&root, &uri))
                            }
                            Err(_) => return, // 收件口关闭（发送端已析构）——进程收尾
                        }
                    }
                })
            {
                crate::logging::error("asset", "asset.worker_failed")
                    .field("reason", crate::logging::io_error(&err))
                    .emit();
            }
        }
        sender
    });
    // 池没起来（发送端没有接收端）就把请求原样收回，当场同步读
    if let Err(mpsc::SendError((root, uri, responder))) = sender.send((root, uri, responder)) {
        responder.respond(serve_file(&root, &uri));
    }
}

/// 只服务 root 之内的文件；路径先解码再规范化，越界与不存在一律 404。
pub(crate) fn serve_file(root: &Path, uri: &tauri::http::Uri) -> tauri::http::Response<Vec<u8>> {
    let decoded = percent_encoding::percent_decode_str(uri.path()).decode_utf8_lossy();
    let rel = decoded.trim_start_matches('/');
    let joined = root.join(rel.replace('/', std::path::MAIN_SEPARATOR_STR));
    // 两边都按真实路径比：调用方给的 root 可能是逻辑路径（少一层 canonicalize），
    // 拿逻辑路径去比 `\\?\` 前缀的真实路径会把合法文件误判 404。
    let Ok(root_real) = root.canonicalize() else {
        let response = http_bytes(
            404,
            "text/plain; charset=utf-8",
            format!("service root unavailable: {}", root.display()).into_bytes(),
        );
        log_request(rel, &response);
        return response;
    };
    let response = match joined.canonicalize() {
        Ok(real) if real.starts_with(&root_real) && real.is_file() => match std::fs::read(&real) {
            Ok(bytes) => http_bytes(200, mime_for(&real), bytes),
            Err(err) => http_bytes(
                500,
                "text/plain; charset=utf-8",
                format!("read failed: {err}").into_bytes(),
            ),
        },
        _ => http_bytes(
            404,
            "text/plain; charset=utf-8",
            format!("file not found: {rel}").into_bytes(),
        ),
    };
    log_request(rel, &response);
    response
}

fn log_request(rel: &str, response: &tauri::http::Response<Vec<u8>>) {
    let status = response.status().as_u16();
    crate::logging::debug("asset", "asset.serve")
        .field("path", rel)
        .field("status", status)
        .field("bytes", response.body().len())
        .emit();
    if status >= 400 {
        crate::logging::warn("asset", "asset.request_failed")
            .field("path", rel)
            .field("status", status)
            .emit();
    }
}

/// 服务根相对路径 → canvaslet-asset URL（config 解析本地入口时使用）。
pub(crate) fn asset_url(rel: &Path) -> Result<url::Url, String> {
    url::Url::parse(&format!(
        "http://{ASSET_SCHEME}.localhost/{}",
        rel.to_string_lossy().replace('\\', "/")
    ))
    .map_err(|err| err.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tauri::http::Uri;

    fn scratch_dir(tag: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("canvaslet-asset-test-{}-{tag}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("root").join("sets").join("hello")).expect("建目录");
        let root = dir.join("root");
        std::fs::write(
            root.join("sets").join("hello").join("index.html"),
            "<html></html>",
        )
        .expect("写入口");
        std::fs::write(root.join("sets").join("hello").join("style.css"), "body {}")
            .expect("写样式");
        std::fs::write(
            root.join("sets").join("hello").join("hello world.html"),
            "<html></html>",
        )
        .expect("写空格路径");
        std::fs::create_dir_all(dir.join("secret")).expect("建根外目录");
        std::fs::write(dir.join("secret").join("secret.txt"), "secret").expect("写根外文件");
        root
    }

    fn uri(path: &str) -> Uri {
        format!("http://canvaslet-asset.localhost{path}")
            .parse()
            .expect("uri")
    }

    fn header(response: &tauri::http::Response<Vec<u8>>, name: &str) -> String {
        response
            .headers()
            .get(name)
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_string()
    }

    #[test]
    fn serves_inside_root_regardless_of_root_shape() {
        let root = scratch_dir("serve");
        let target = uri("/sets/hello/index.html");
        // 规范路径
        let canonical = root.canonicalize().expect("canonicalize");
        assert_eq!(serve_file(&canonical, &target).status(), 200);
        // 逻辑路径（首启自举曾经给的就是这种）——必须同样 200，不许 404
        assert_eq!(
            serve_file(&root, &target).status(),
            200,
            "root 未规范化也要能服务（前缀比较前先各自 canonicalize）"
        );
        // 带上 `..` 的逻辑路径同样有效
        let dotted = root.join("sets").join("..");
        assert_eq!(serve_file(&dotted, &target).status(), 200);
    }

    #[test]
    fn sets_mime_and_no_store_header() {
        let root = scratch_dir("mime");
        let html = serve_file(&root, &uri("/sets/hello/index.html"));
        assert_eq!(html.status(), 200);
        assert_eq!(header(&html, "content-type"), "text/html; charset=utf-8");
        assert_eq!(header(&html, "cache-control"), "no-store");

        let css = serve_file(&root, &uri("/sets/hello/style.css"));
        assert_eq!(css.status(), 200);
        assert_eq!(header(&css, "content-type"), "text/css; charset=utf-8");
        assert_eq!(header(&css, "cache-control"), "no-store");
    }

    #[test]
    fn decodes_percent_encoded_path() {
        let root = scratch_dir("decode");
        let response = serve_file(&root, &uri("/sets/hello/hello%20world.html"));
        assert_eq!(response.status(), 200);
    }

    #[test]
    fn rejects_escape_and_missing() {
        let root = scratch_dir("escape");
        let outside = uri("/../secret/secret.txt");
        assert_eq!(serve_file(&root, &outside).status(), 404);
        let missing = uri("/sets/nope/index.html");
        assert_eq!(serve_file(&root, &missing).status(), 404);
        let gone = uri("/x");
        assert_eq!(
            serve_file(&root.join("no-such-root"), &gone).status(),
            404,
            "服务根不存在 = 404"
        );
    }
}
