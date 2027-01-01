//! 引擎自带页面服务（L0）：canvaslet-engine 协议 + 内嵌资源。
//!
//! 现在唯一的住户：**产品安全模式页**——组件集加载失败时顶上的极简时钟页，
//! 单文件、零构建依赖（include_str! 进二进制，不走 Vite、不看 dist）。
//! 红线：只服务内嵌资源；不认识组件集 / 配置 / 画布；未见过的路径一律 404。

pub(crate) const SCHEME: &str = "canvaslet-engine";

const SAFETY_PATH: &str = "safety.html";
const SAFETY_HTML: &str = include_str!("../assets/safety.html");

/// 安全模式页 URL（给画布直接加载）：`http://canvaslet-engine.localhost/safety.html?reason=…`
/// （Windows 上自定义协议的形态与 canvaslet-asset 同规矩，已实机验证）。
pub(crate) fn safety_url(reason: &str) -> url::Url {
    let encoded = percent_encoding::utf8_percent_encode(reason, percent_encoding::NON_ALPHANUMERIC);
    format!("http://{SCHEME}.localhost/{SAFETY_PATH}?reason={encoded}")
        .parse()
        .expect("常量拼接的 URL 必可解析")
}

/// 协议响应：只认安全模式页一个路径。
pub(crate) fn serve(uri: &tauri::http::Uri) -> tauri::http::Response<Vec<u8>> {
    let path = uri.path().trim_start_matches('/');
    if path == SAFETY_PATH {
        return http_bytes(
            200,
            "text/html; charset=utf-8",
            SAFETY_HTML.as_bytes().to_vec(),
        );
    }
    crate::logging::warn("engine", "engine.not_found")
        .field("path", path)
        .emit();
    http_bytes(
        404,
        "text/plain; charset=utf-8",
        format!("engine page not found: {path}").into_bytes(),
    )
}

fn http_bytes(status: u16, mime: &str, body: Vec<u8>) -> tauri::http::Response<Vec<u8>> {
    tauri::http::Response::builder()
        .status(status)
        .header("Content-Type", mime)
        .header("Cache-Control", "no-store")
        .body(body)
        .unwrap_or_else(|_| tauri::http::Response::new(Vec::new()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn safety_url_encodes_reason() {
        let url = safety_url("组件集入口不存在（sets/nope/index.html）");
        assert_eq!(url.scheme(), "http");
        assert_eq!(url.host_str(), Some("canvaslet-engine.localhost"));
        assert_eq!(url.path(), "/safety.html");
        let query = url.query().expect("应带 reason 参数");
        assert!(query.starts_with("reason="), "query = {query}");
        assert!(
            !query.contains('（') && !query.contains('/'),
            "原因应被转义：{query}"
        );
    }

    #[test]
    fn serves_only_safety_page() {
        let known: tauri::http::Uri = "/safety.html".parse().expect("uri");
        assert_eq!(serve(&known).status(), 200);
        let unknown: tauri::http::Uri = "/other.html".parse().expect("uri");
        assert_eq!(serve(&unknown).status(), 404);
    }
}
