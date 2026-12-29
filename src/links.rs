//! Link resolution and path handling (parity with v1 `ResolveLink`).

use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Component, Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct LinkResolution {
    #[serde(rename = "type")]
    pub kind: String, // web | internal | external_file | folder | anchor | not_found
    #[serde(rename = "resolvedPath")]
    pub resolved_path: Option<String>,
    #[serde(rename = "name")]
    pub name: Option<String>,
    #[serde(rename = "anchor")]
    pub anchor: Option<String>,
    #[serde(rename = "exists")]
    pub exists: bool,
    #[serde(rename = "error", skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

impl LinkResolution {
    fn simple(kind: &str, resolved_path: Option<String>, exists: bool) -> Self {
        Self {
            kind: kind.to_string(),
            resolved_path,
            name: None,
            anchor: None,
            exists,
            error: None,
        }
    }
}

/// Extensions that must not be launched through the OS from a Markdown link.
pub fn is_blocked_open_extension(ext: &str) -> bool {
    matches!(
        ext.to_ascii_lowercase().as_str(),
        "exe"
            | "com"
            | "bat"
            | "cmd"
            | "ps1"
            | "psm1"
            | "vbs"
            | "vbe"
            | "js"
            | "jse"
            | "wsf"
            | "wsh"
            | "msi"
            | "msp"
            | "scr"
            | "pif"
            | "lnk"
            | "cpl"
            | "reg"
            | "hta"
            | "jar"
    )
}

/// Extensions the viewer opens in a tab instead of handing to the OS.
pub fn is_viewable_extension(ext: &str) -> bool {
    matches!(
        ext.to_ascii_lowercase().as_str(),
        "md" | "markdown" | "txt" | "text" | "log" | "mdown" | "mkd" | "mdx" | "rst"
    )
}

/// Resolve a link found in a Markdown document.
///
/// `current_file` is the document that contains the link: relative targets are
/// resolved against its parent directory.
pub fn resolve_link(link: &str, current_file: &str) -> LinkResolution {
    let link = link.trim();
    if link.is_empty() {
        return LinkResolution::simple("not_found", None, false);
    }

    // 1. In-page anchor.
    if link.starts_with('#') {
        return LinkResolution {
            kind: "anchor".into(),
            resolved_path: None,
            name: None,
            anchor: Some(link.to_string()),
            exists: true,
            error: None,
        };
    }

    // 2. Web / mail schemes.
    let lower = link.to_ascii_lowercase();
    if lower.starts_with("http://") || lower.starts_with("https://") || lower.starts_with("mailto:")
    {
        return LinkResolution::simple("web", Some(link.to_string()), true);
    }

    // 3. Local file or folder.
    let mut clean = link.to_string();
    let mut anchor: Option<String> = None;
    if let Some(hash) = clean.find('#') {
        let tail = clean[hash..].to_string();
        anchor = if tail.len() > 1 { Some(tail) } else { None };
        clean.truncate(hash);
    }
    let clean = percent_encoding::percent_decode_str(&clean)
        .decode_utf8_lossy()
        .to_string();

    let clean = strip_file_scheme(&clean);
    let clean = clean.replace('/', std::path::MAIN_SEPARATOR_STR);

    let resolved = if is_absolute_like(&clean) {
        PathBuf::from(&clean)
    } else {
        let base = base_dir(current_file).unwrap_or_else(|| {
            std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
        });
        base.join(&clean)
    };
    let resolved = normalize(&resolved);

    let file_name = resolved
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();

    match fs::metadata(&resolved) {
        Err(e) => LinkResolution {
            kind: "not_found".into(),
            resolved_path: Some(resolved.to_string_lossy().to_string()),
            name: Some(file_name),
            anchor,
            exists: false,
            error: Some(e.to_string()),
        },
        Ok(meta) => {
            let kind = if meta.is_dir() {
                "folder"
            } else {
                let ext = resolved
                    .extension()
                    .map(|e| e.to_string_lossy().to_string())
                    .unwrap_or_default();
                if is_viewable_extension(&ext) {
                    "internal"
                } else {
                    "external_file"
                }
            };
            LinkResolution {
                kind: kind.into(),
                resolved_path: Some(resolved.to_string_lossy().to_string()),
                name: Some(file_name),
                anchor,
                exists: true,
                error: None,
            }
        }
    }
}

fn strip_file_scheme(path: &str) -> String {
    let lower = path.to_ascii_lowercase();
    if lower.starts_with("file:///") {
        return path[8..].to_string();
    }
    if lower.starts_with("file://") {
        return path[7..].to_string();
    }
    path.to_string()
}

fn base_dir(current_file: &str) -> Option<PathBuf> {
    if current_file.trim().is_empty() {
        return None;
    }
    let p = PathBuf::from(current_file);
    if p.is_dir() {
        Some(p)
    } else {
        p.parent().map(|d| d.to_path_buf())
    }
}

fn is_absolute_like(path: &str) -> bool {
    let p = Path::new(path);
    if p.is_absolute() {
        return true;
    }
    // Windows drive paths and UNC paths (`\\wsl.localhost\Ubuntu\...`).
    let bytes = path.as_bytes();
    (bytes.len() >= 2 && bytes[1] == b':') || path.starts_with("\\\\") || path.starts_with("//")
}

/// Lexically normalize `.` and `..` without touching the filesystem.
pub fn normalize(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for comp in path.components() {
        match comp {
            Component::CurDir => {}
            Component::ParentDir => {
                if !out.pop() {
                    out.push("..");
                }
            }
            other => out.push(other.as_os_str()),
        }
    }
    if out.as_os_str().is_empty() {
        PathBuf::from(".")
    } else {
        out
    }
}

/// True when `candidate` stays inside `root` after lexical normalization.
#[cfg(test)]
pub fn is_inside(root: &Path, candidate: &Path) -> bool {
    let root_norm = normalize(root);
    let cand_norm = normalize(candidate);
    cand_norm.starts_with(&root_norm)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_doc() -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let doc = dir.path().join("readme.md");
        fs::write(&doc, "# hello").unwrap();
        (dir, doc)
    }

    #[test]
    fn blocks_executable_extensions() {
        assert!(is_blocked_open_extension("EXE"));
        assert!(is_blocked_open_extension("ps1"));
        assert!(is_blocked_open_extension("lnk"));
        assert!(!is_blocked_open_extension("pdf"));
        assert!(!is_blocked_open_extension("png"));
    }

    #[test]
    fn resolves_anchor() {
        let r = resolve_link("#heading", "");
        assert_eq!(r.kind, "anchor");
        assert_eq!(r.anchor.as_deref(), Some("#heading"));
    }

    #[test]
    fn resolves_web_and_mailto() {
        assert_eq!(resolve_link("https://example.com", "").kind, "web");
        assert_eq!(resolve_link("mailto:a@b.c", "").kind, "web");
    }

    #[test]
    fn resolves_relative_markdown() {
        let (dir, doc) = temp_doc();
        fs::write(dir.path().join("other.md"), "x").unwrap();
        let r = resolve_link("other.md", &doc.to_string_lossy());
        assert_eq!(r.kind, "internal");
        assert!(r.exists);
        assert_eq!(r.name.as_deref(), Some("other.md"));
    }

    #[test]
    fn resolves_relative_markdown_with_anchor() {
        let (dir, doc) = temp_doc();
        fs::write(dir.path().join("other.md"), "x").unwrap();
        let r = resolve_link("other.md#part-2", &doc.to_string_lossy());
        assert_eq!(r.kind, "internal");
        assert_eq!(r.anchor.as_deref(), Some("#part-2"));
    }

    #[test]
    fn resolves_folder() {
        let (dir, doc) = temp_doc();
        fs::create_dir(dir.path().join("sub")).unwrap();
        let r = resolve_link("./sub", &doc.to_string_lossy());
        assert_eq!(r.kind, "folder");
        assert!(r.exists);
    }

    #[test]
    fn resolves_missing_file() {
        let (_dir, doc) = temp_doc();
        let r = resolve_link("nope.md", &doc.to_string_lossy());
        assert_eq!(r.kind, "not_found");
        assert!(!r.exists);
    }

    #[test]
    fn resolves_percent_encoded_path() {
        let (dir, doc) = temp_doc();
        fs::write(dir.path().join("my doc.md"), "x").unwrap();
        let r = resolve_link("my%20doc.md", &doc.to_string_lossy());
        assert_eq!(r.kind, "internal");
        assert!(r.exists, "{:?}", r);
    }

    #[test]
    fn resolves_non_markdown_file_as_external() {
        let (dir, doc) = temp_doc();
        fs::write(dir.path().join("image.png"), b"x").unwrap();
        let r = resolve_link("image.png", &doc.to_string_lossy());
        assert_eq!(r.kind, "external_file");
    }

    #[test]
    fn wsl_unc_path_is_treated_as_absolute() {
        assert!(is_absolute_like(r"\\wsl.localhost\Ubuntu\home\me\a.md"));
        assert!(is_absolute_like(r"C:\Users\me\a.md"));
        assert!(!is_absolute_like("docs/a.md"));
    }

    #[test]
    fn traversal_stays_detectable() {
        let root = Path::new("/tmp/site/docs");
        assert!(is_inside(root, &root.join("a.md")));
        assert!(is_inside(root, &root.join("sub/../b.md")));
        assert!(!is_inside(root, &root.join("../secret.md")));
    }
}
