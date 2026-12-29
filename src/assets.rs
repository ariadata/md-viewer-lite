//! Local asset serving for preview images.
//!
//! The page never learns a real path: Markdown rendering swaps every local
//! `src` for `mvasset://localhost/<token>` and this handler resolves the token
//! back through the registry. Only images that were part of the last render
//! pass are reachable, and only from directories the allowlist covers.

use crate::state::AppState;
use std::path::Path;
use tauri::http::{header, Response, StatusCode};
use tauri::{Manager, Runtime, UriSchemeContext};

const MAX_BYTES: u64 = 64 * 1024 * 1024;

fn mime_for(path: &Path) -> &'static str {
    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "bmp" => "image/bmp",
        "ico" => "image/x-icon",
        "svg" => "image/svg+xml",
        "avif" => "image/avif",
        "tif" | "tiff" => "image/tiff",
        _ => "application/octet-stream",
    }
}

/// Extract the token from `mvasset://localhost/<token>`.
pub fn token_from_uri(uri: &str) -> Option<String> {
    let rest = uri
        .strip_prefix("mvasset://")
        .or_else(|| uri.strip_prefix("http://mvasset.localhost/"))
        .or_else(|| uri.strip_prefix("https://mvasset.localhost/"))
        .unwrap_or(uri);
    // Drop the host component when present.
    let rest = match rest.find('/') {
        Some(idx) if !rest.starts_with("localhost/") => &rest[idx + 1..],
        _ => rest.trim_start_matches("localhost/"),
    };
    let token = rest.split(['?', '#']).next().unwrap_or("").trim();
    if token.is_empty() {
        None
    } else {
        Some(
            percent_encoding::percent_decode_str(token)
                .decode_utf8_lossy()
                .to_string(),
        )
    }
}

/// Handler body shared by every platform (registered through Tauri so the
/// WebView's URL scheme mapping is done by Tauri itself).
pub fn handle<R: Runtime>(
    ctx: UriSchemeContext<'_, R>,
    request: tauri::http::Request<Vec<u8>>,
) -> Response<Vec<u8>> {
    let not_found = || {
        Response::builder()
            .status(StatusCode::NOT_FOUND)
            .header(header::CONTENT_TYPE, "text/plain")
            .body(b"not found".to_vec())
            .unwrap_or_else(|_| Response::new(Vec::new()))
    };

    let uri = request.uri().to_string();
    let Some(token) = token_from_uri(&uri) else {
        return not_found();
    };
    let state = ctx.app_handle().state::<AppState>();
    let path = {
        let assets = state.assets.lock().unwrap();
        assets.lookup(&token).map(|p| p.to_path_buf())
    };
    let Some(path) = path else {
        return not_found();
    };
    if !state.allowlist.is_allowed(&path) {
        return not_found();
    }
    let meta = match std::fs::metadata(&path) {
        Ok(m) if m.is_file() && m.len() <= MAX_BYTES => m,
        _ => return not_found(),
    };
    let _ = meta;
    let bytes = match std::fs::read(&path) {
        Ok(b) => b,
        Err(_) => return not_found(),
    };
    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, mime_for(&path))
        .header(header::CACHE_CONTROL, "no-cache")
        .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")
        .body(bytes)
        .unwrap_or_else(|_| not_found())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_tokens() {
        assert_eq!(
            token_from_uri("mvasset://localhost/2-3").as_deref(),
            Some("2-3")
        );
        assert_eq!(
            token_from_uri("http://mvasset.localhost/1-1?x=1").as_deref(),
            Some("1-1")
        );
        assert_eq!(token_from_uri("mvasset://localhost/").as_deref(), None);
    }

    #[test]
    fn mime_lookup() {
        assert_eq!(mime_for(Path::new("a.PNG")), "image/png");
        assert_eq!(mime_for(Path::new("a.svg")), "image/svg+xml");
        assert_eq!(mime_for(Path::new("a.unknown")), "application/octet-stream");
    }
}
