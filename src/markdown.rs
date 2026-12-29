//! Markdown -> safe HTML rendering.
//!
//! The preview HTML is produced entirely here. The frontend only post-processes
//! the resulting DOM (copy buttons, table wrappers, Mermaid, direction) and
//! never parses Markdown itself.

use percent_encoding::{utf8_percent_encode, AsciiSet, CONTROLS};
use pulldown_cmark::{Alignment, CodeBlockKind, Event, HeadingLevel, Options, Parser, Tag, TagEnd};
use std::collections::HashSet;
use std::path::{Path, PathBuf};

/// Characters escaped when building the custom `mvasset://localhost/<name>`
/// URL. Everything that is not unreserved ASCII gets escaped so the URL
/// survives the WebView's URL parser unchanged.
const ASSET_ESCAPE: &AsciiSet = &CONTROLS
    .add(b' ')
    .add(b'"')
    .add(b'#')
    .add(b'%')
    .add(b'&')
    .add(b'\'')
    .add(b'(')
    .add(b')')
    .add(b'*')
    .add(b'+')
    .add(b',')
    .add(b'/')
    .add(b':')
    .add(b';')
    .add(b'<')
    .add(b'=')
    .add(b'>')
    .add(b'?')
    .add(b'@')
    .add(b'[')
    .add(b'\\')
    .add(b']')
    .add(b'^')
    .add(b'`')
    .add(b'{')
    .add(b'|')
    .add(b'}');

/// Prefix of the custom protocol registered for local images.
pub const ASSET_SCHEME: &str = "mvasset";

/// Registry of local image paths the renderer handed out to the page.
///
/// HTML only ever carries opaque tokens, so page JavaScript cannot ask the
/// backend for an arbitrary path.
#[derive(Debug, Default)]
pub struct AssetRegistry {
    epoch: u64,
    entries: Vec<(String, PathBuf)>,
}

impl AssetRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    /// Start a new render epoch. Older tokens stop resolving, which keeps the
    /// table small when a document re-renders on every keystroke.
    pub fn begin_epoch(&mut self) {
        self.epoch += 1;
        self.entries.clear();
    }

    fn register(&mut self, path: &Path) -> String {
        let key = format!("{}-{}", self.epoch, self.entries.len() + 1);
        self.entries.push((key.clone(), path.to_path_buf()));
        key
    }

    pub fn lookup(&self, key: &str) -> Option<&Path> {
        self.entries
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, p)| p.as_path())
    }

    #[cfg(test)]
    fn values(&self) -> Vec<&Path> {
        self.entries.iter().map(|(_, p)| p.as_path()).collect()
    }
}

/// Features the opened document needs. The frontend uses this to decide
/// whether `highlight.js` / `mermaid` have to be loaded at all.
#[derive(Debug, Clone, Copy, Default, serde::Serialize, serde::Deserialize, PartialEq, Eq)]
pub struct DocFeatures {
    /// A fenced/indented code block other than Mermaid is present.
    pub has_code: bool,
    /// A ```mermaid fence is present.
    pub has_mermaid: bool,
    /// The source editor must be highlighted (set by the backend on demand).
    pub wants_editor_highlight: bool,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct RenderResult {
    pub html: String,
    #[serde(rename = "hasCode")]
    pub has_code: bool,
    #[serde(rename = "hasMermaid")]
    pub has_mermaid: bool,
}

/// Output of a render pass.
pub struct Rendered {
    pub html: String,
    pub features: DocFeatures,
}

impl Rendered {
    pub fn into_result(self) -> RenderResult {
        RenderResult {
            html: self.html,
            has_code: self.features.has_code,
            has_mermaid: self.features.has_mermaid,
        }
    }
}

fn parser_options() -> Options {
    let mut o = Options::empty();
    o.insert(Options::ENABLE_TABLES);
    o.insert(Options::ENABLE_TASKLISTS);
    o.insert(Options::ENABLE_STRIKETHROUGH);
    o.insert(Options::ENABLE_HEADING_ATTRIBUTES);
    o
}

/// Render Markdown to sanitized HTML.
///
/// `doc_path` identifies the Markdown file so relative images can be resolved.
/// When it is `None`, local images are dropped.
pub fn render(markdown: &str, doc_path: Option<&Path>, assets: &mut AssetRegistry) -> Rendered {
    assets.begin_epoch();
    let mut features = DocFeatures::default();
    let heading_ids = collect_heading_ids(markdown);
    let raw = to_html(markdown, doc_path, assets, &mut features, heading_ids);
    Rendered {
        html: sanitize(&raw),
        features,
    }
}

/// Render to HTML without asset rewriting or sanitizing (helper for tests).
#[cfg(test)]
pub fn to_html_basic(markdown: &str) -> String {
    let mut assets = AssetRegistry::new();
    let mut features = DocFeatures::default();
    let ids = collect_heading_ids(markdown);
    sanitize(&to_html(markdown, None, &mut assets, &mut features, ids))
}

/// First pass: heading text in document order, converted to unique ids.
fn collect_heading_ids(markdown: &str) -> Vec<String> {
    let mut ids: Vec<String> = Vec::new();
    let mut used: HashSet<String> = HashSet::new();
    let mut current: Option<String> = None;
    let mut explicit: Option<String> = None;

    for event in Parser::new_ext(markdown, parser_options()) {
        match event {
            Event::Start(Tag::Heading { id, .. }) => {
                current = Some(String::new());
                explicit = id.map(|s| s.to_string());
            }
            Event::End(TagEnd::Heading(_)) => {
                let text = current.take().unwrap_or_default();
                let base = match explicit.take() {
                    Some(id) if !id.trim().is_empty() => slugify(&id),
                    _ => slugify(&text),
                };
                let mut candidate = base.clone();
                let mut n = 1;
                while used.contains(&candidate) {
                    candidate = format!("{base}-{n}");
                    n += 1;
                }
                used.insert(candidate.clone());
                ids.push(candidate);
            }
            Event::Text(t) | Event::Code(t) => {
                if let Some(buf) = current.as_mut() {
                    buf.push_str(&t);
                }
            }
            Event::SoftBreak | Event::HardBreak => {
                if let Some(buf) = current.as_mut() {
                    buf.push(' ');
                }
            }
            _ => {}
        }
    }
    ids
}

struct TableState {
    aligns: Vec<Alignment>,
    cell: usize,
    in_head: bool,
}

fn to_html(
    markdown: &str,
    doc_path: Option<&Path>,
    assets: &mut AssetRegistry,
    features: &mut DocFeatures,
    heading_ids: Vec<String>,
) -> String {
    let mut out = String::with_capacity(markdown.len() * 3 / 2);
    let mut heading_ids = heading_ids.into_iter();
    let mut table: Option<TableState> = None;
    let mut image: Option<(String, String)> = None; // (alt, src)
    let mut list_depth = 0usize;

    for event in Parser::new_ext(markdown, parser_options()) {
        match event {
            Event::Start(tag) => match tag {
                Tag::Paragraph => out.push_str("<p>"),
                Tag::Heading { level, .. } => {
                    let id = heading_ids.next().unwrap_or_else(|| "section".to_string());
                    out.push('<');
                    out.push_str(heading_tag(level));
                    out.push_str(" id=\"");
                    out.push_str(&escape_attr(&id));
                    out.push_str("\">");
                }
                Tag::BlockQuote(_) => out.push_str("<blockquote>"),
                Tag::CodeBlock(kind) => {
                    let lang = match &kind {
                        CodeBlockKind::Fenced(info) => info
                            .split_whitespace()
                            .next()
                            .unwrap_or("")
                            .to_ascii_lowercase(),
                        CodeBlockKind::Indented => String::new(),
                    };
                    if lang == "mermaid" {
                        features.has_mermaid = true;
                    } else {
                        features.has_code = true;
                    }
                    out.push_str("<pre><code");
                    if !lang.is_empty() {
                        out.push_str(" class=\"language-");
                        out.push_str(&escape_attr(&lang));
                        out.push('"');
                    }
                    out.push('>');
                }
                Tag::HtmlBlock => {}
                Tag::List(start) => {
                    list_depth += 1;
                    match start {
                        Some(n) if n != 1 => {
                            out.push_str("<ol start=\"");
                            out.push_str(&n.to_string());
                            out.push_str("\">");
                        }
                        Some(_) => out.push_str("<ol>"),
                        None => out.push_str("<ul>"),
                    }
                }
                Tag::Item => out.push_str("<li>"),
                Tag::FootnoteDefinition(name) => {
                    out.push_str("<div class=\"footnote\" id=\"fn-");
                    out.push_str(&escape_attr(&name));
                    out.push_str("\">");
                }
                Tag::DefinitionList => out.push_str("<dl>"),
                Tag::DefinitionListTitle => out.push_str("<dt>"),
                Tag::DefinitionListDefinition => out.push_str("<dd>"),
                Tag::Table(aligns) => {
                    table = Some(TableState {
                        aligns,
                        cell: 0,
                        in_head: true,
                    });
                    out.push_str("<table>");
                }
                Tag::TableHead => {
                    if let Some(t) = table.as_mut() {
                        t.in_head = true;
                        t.cell = 0;
                    }
                    out.push_str("<thead><tr>");
                }
                Tag::TableRow => {
                    if let Some(t) = table.as_mut() {
                        t.cell = 0;
                    }
                    out.push_str("<tr>");
                }
                Tag::TableCell => {
                    let (name, align) = match table.as_mut() {
                        Some(t) => {
                            let a = t.aligns.get(t.cell).copied();
                            t.cell += 1;
                            (if t.in_head { "th" } else { "td" }, a)
                        }
                        None => ("td", None),
                    };
                    out.push('<');
                    out.push_str(name);
                    match align {
                        Some(Alignment::Left) => out.push_str(" align=\"left\""),
                        Some(Alignment::Center) => out.push_str(" align=\"center\""),
                        Some(Alignment::Right) => out.push_str(" align=\"right\""),
                        _ => {}
                    }
                    out.push('>');
                }
                Tag::Emphasis => out.push_str("<em>"),
                Tag::Strong => out.push_str("<strong>"),
                Tag::Strikethrough => out.push_str("<del>"),
                Tag::Superscript => out.push_str("<sup>"),
                Tag::Subscript => out.push_str("<sub>"),
                Tag::Link {
                    dest_url, title, ..
                } => {
                    out.push_str("<a href=\"");
                    out.push_str(&escape_attr(&rewrite_link(&dest_url)));
                    out.push('"');
                    if !title.is_empty() {
                        out.push_str(" title=\"");
                        out.push_str(&escape_attr(&title));
                        out.push('"');
                    }
                    out.push('>');
                }
                Tag::Image { dest_url, .. } => {
                    let src = resolve_image_src(&dest_url, doc_path, assets);
                    image = Some((String::new(), src));
                }
                Tag::MetadataBlock(_) => {}
            },
            Event::End(tag) => match tag {
                TagEnd::Paragraph => out.push_str("</p>\n"),
                TagEnd::Heading(level) => {
                    out.push_str("</");
                    out.push_str(heading_tag(level));
                    out.push_str(">\n");
                }
                TagEnd::BlockQuote(_) => out.push_str("</blockquote>\n"),
                TagEnd::CodeBlock => out.push_str("</code></pre>\n"),
                TagEnd::HtmlBlock => {}
                TagEnd::List(ordered) => {
                    list_depth = list_depth.saturating_sub(1);
                    out.push_str(if ordered { "</ol>\n" } else { "</ul>\n" });
                }
                TagEnd::Item => out.push_str("</li>\n"),
                TagEnd::FootnoteDefinition => out.push_str("</div>\n"),
                TagEnd::DefinitionList => out.push_str("</dl>\n"),
                TagEnd::DefinitionListTitle => out.push_str("</dt>"),
                TagEnd::DefinitionListDefinition => out.push_str("</dd>"),
                TagEnd::Table => {
                    if table.as_ref().map(|t| t.in_head).unwrap_or(false) {
                        out.push_str("</tr></thead>");
                    }
                    table = None;
                    out.push_str("</table>\n");
                }
                TagEnd::TableHead => {
                    if let Some(t) = table.as_mut() {
                        t.in_head = false;
                    }
                    out.push_str("</tr></thead><tbody>");
                }
                TagEnd::TableRow => {
                    if let Some(t) = table.as_mut() {
                        t.in_head = false;
                    }
                    out.push_str("</tr>");
                }
                TagEnd::TableCell => {
                    let name = if table.as_ref().map(|t| t.in_head).unwrap_or(false) {
                        "th"
                    } else {
                        "td"
                    };
                    out.push_str("</");
                    out.push_str(name);
                    out.push('>');
                }
                TagEnd::Emphasis => out.push_str("</em>"),
                TagEnd::Strong => out.push_str("</strong>"),
                TagEnd::Strikethrough => out.push_str("</del>"),
                TagEnd::Superscript => out.push_str("</sup>"),
                TagEnd::Subscript => out.push_str("</sub>"),
                TagEnd::Link => out.push_str("</a>"),
                TagEnd::Image => {
                    let (alt, src) = image.take().unwrap_or_default();
                    if src.is_empty() {
                        out.push_str("<span class=\"img-missing\" title=\"");
                        out.push_str(&escape_attr(&alt));
                        out.push_str("\">");
                        out.push_str(&escape_html(&alt));
                        out.push_str("</span>");
                    } else {
                        out.push_str("<img src=\"");
                        out.push_str(&escape_attr(&src));
                        out.push_str("\" alt=\"");
                        out.push_str(&escape_attr(&alt));
                        out.push_str("\">");
                    }
                }
                TagEnd::MetadataBlock(_) => {}
            },
            Event::Text(text) => {
                if let Some((alt, _)) = image.as_mut() {
                    alt.push_str(&text);
                } else {
                    out.push_str(&escape_html(&text));
                }
            }
            Event::Code(code) => {
                out.push_str("<code>");
                out.push_str(&escape_html(&code));
                out.push_str("</code>");
            }
            Event::Html(html) | Event::InlineHtml(html) => out.push_str(&html),
            Event::FootnoteReference(name) => {
                out.push_str("<sup class=\"footnote-ref\"><a href=\"#fn-");
                out.push_str(&escape_attr(&name));
                out.push_str("\">");
                out.push_str(&escape_html(&name));
                out.push_str("</a></sup>");
            }
            Event::SoftBreak => out.push('\n'),
            Event::HardBreak => out.push_str("<br>\n"),
            Event::Rule => out.push_str("<hr>\n"),
            Event::TaskListMarker(checked) => {
                if checked {
                    out.push_str("<input type=\"checkbox\" checked disabled> ");
                } else {
                    out.push_str("<input type=\"checkbox\" disabled> ");
                }
            }
            Event::InlineMath(m) | Event::DisplayMath(m) => {
                out.push_str("<code>");
                out.push_str(&escape_html(&m));
                out.push_str("</code>");
            }
        }
    }
    let _ = list_depth;
    out
}

fn heading_tag(level: HeadingLevel) -> &'static str {
    match level {
        HeadingLevel::H1 => "h1",
        HeadingLevel::H2 => "h2",
        HeadingLevel::H3 => "h3",
        HeadingLevel::H4 => "h4",
        HeadingLevel::H5 => "h5",
        HeadingLevel::H6 => "h6",
    }
}

fn escape_html(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            _ => out.push(ch),
        }
    }
    out
}

fn escape_attr(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(ch),
        }
    }
    out
}

/// Link destinations that reach the browser are limited to safe schemes.
/// Local relative links stay relative; everything executable becomes `#`.
fn rewrite_link(dest: &str) -> String {
    let trimmed = dest.trim();
    let lower = trimmed.to_ascii_lowercase();
    for bad in ["javascript:", "vbscript:", "file:", "data:"] {
        if lower.starts_with(bad) {
            return "#".to_string();
        }
    }
    trimmed.to_string()
}

/// Rewrite an image `src`:
/// - remote `http(s)` images are dropped (the app is offline);
/// - `data:image/*` passes through;
/// - local paths become `mvasset://localhost/<token>`.
fn resolve_image_src(dest: &str, doc_path: Option<&Path>, assets: &mut AssetRegistry) -> String {
    let dest = dest.trim();
    if dest.is_empty() {
        return String::new();
    }
    let lower = dest.to_ascii_lowercase();
    if lower.starts_with("data:") {
        return if lower.starts_with("data:image/") {
            dest.to_string()
        } else {
            String::new()
        };
    }
    if lower.starts_with("http://")
        || lower.starts_with("https://")
        || lower.starts_with("javascript:")
        || lower.starts_with("vbscript:")
    {
        return String::new();
    }
    let Some(base) = doc_path else {
        return String::new();
    };
    let decoded = percent_encoding::percent_decode_str(dest)
        .decode_utf8_lossy()
        .to_string();
    let candidate = if Path::new(&decoded).is_absolute() {
        Path::new(&decoded).to_path_buf()
    } else {
        base.parent()
            .map(|p| p.join(&decoded))
            .unwrap_or_else(|| Path::new(&decoded).to_path_buf())
    };
    let Ok(canonical) = candidate.canonicalize() else {
        return String::new();
    };
    if !canonical.is_file() {
        return String::new();
    }
    let token = assets.register(&canonical);
    let encoded = utf8_percent_encode(&token, ASSET_ESCAPE);
    // WebView2 maps custom schemes to http://<scheme>.localhost/.
    #[cfg(windows)]
    {
        format!("http://{ASSET_SCHEME}.localhost/{encoded}")
    }
    #[cfg(not(windows))]
    {
        format!("{ASSET_SCHEME}://localhost/{encoded}")
    }
}

/// GitHub-style anchor slug. Persian/Arabic letters and ZWNJ-adjacent letters
/// are preserved so author-written anchors keep working.
pub fn slugify(text: &str) -> String {
    let mut out = String::new();
    let mut pending_dash = false;
    for ch in text.chars() {
        if ch.is_alphanumeric() || is_rtl_letter(ch) {
            if pending_dash && !out.is_empty() {
                out.push('-');
            }
            pending_dash = false;
            for c in ch.to_lowercase() {
                out.push(c);
            }
        } else if ch == '-' || ch == '_' || ch == '\u{200C}' || ch.is_whitespace() {
            pending_dash = !out.is_empty();
        } else if !out.is_empty() {
            pending_dash = true;
        }
    }
    if out.is_empty() {
        "section".to_string()
    } else {
        out
    }
}

fn is_rtl_letter(ch: char) -> bool {
    matches!(ch as u32,
        0x0590..=0x05FF   // Hebrew
        | 0x0600..=0x06FF // Arabic
        | 0x0750..=0x077F
        | 0x08A0..=0x08FF
        | 0xFB1D..=0xFDFF
        | 0xFE70..=0xFEFF)
}

/// Sanitize rendered HTML: keeps structural HTML (including author `dir`
/// attributes) and strips every executable construct.
pub fn sanitize(html: &str) -> String {
    // Start from ammonia's safe defaults, then add the structural HTML this
    // viewer already rendered in v2 (author `dir`, task-list checkboxes, …).
    ammonia::Builder::default()
        .add_tags([
            "div",
            "span",
            "section",
            "details",
            "summary",
            "dl",
            "dt",
            "dd",
            "kbd",
            "mark",
            "figure",
            "figcaption",
            "abbr",
            "colgroup",
            "col",
            "tbody",
            "tfoot",
            "caption",
            "input",
        ])
        .add_generic_attributes([
            "dir", "class", "id", "role", "start", "align", "lang", "title", "name", "reversed",
        ])
        .add_tag_attributes("img", ["src", "alt", "width", "height", "title"])
        .add_tag_attributes("input", ["type", "checked", "disabled"])
        .add_tag_attributes("a", ["href", "title", "name"])
        .add_tag_attributes("td", ["colspan", "rowspan", "align"])
        .add_tag_attributes("th", ["colspan", "rowspan", "scope", "align"])
        .add_tag_attributes("ol", ["start", "reversed", "type"])
        .add_url_schemes([ASSET_SCHEME, "http", "https", "mailto", "data"])
        .link_rel(Some("noopener noreferrer"))
        .attribute_filter(|element, attribute, value| {
            let lower = value.trim().to_ascii_lowercase();
            if attribute == "style" {
                // Inline styles are not part of the v2 look and are the easiest
                // way to smuggle executable CSS.
                return None;
            }
            if (element == "img" && attribute == "src") || (element == "a" && attribute == "href")
            {
                if lower.starts_with("javascript:") || lower.starts_with("vbscript:") {
                    return None;
                }
            }
            if element == "a" && attribute == "href" && lower.starts_with("data:") {
                return None;
            }
            if element == "img" && attribute == "src" && lower.starts_with("data:")
                && !lower.starts_with("data:image/")
            {
                return None;
            }
            if element == "input" && attribute == "type" && lower != "checkbox" {
                return None;
            }
            Some(std::borrow::Cow::Borrowed(value))
        })
        .clean(html)
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_gfm_table() {
        let html = to_html_basic("| a | b |\n|:--|--:|\n| 1 | 2 |\n");
        assert!(html.contains("<table>"), "{html}");
        assert!(html.contains("<th align=\"left\">"), "{html}");
        assert!(html.contains("<td align=\"left\">"), "{html}");
        assert!(html.contains("<td align=\"right\">"), "{html}");
        assert!(!html.contains("style="), "{html}");
    }

    #[test]
    fn renders_fenced_code() {
        let html = to_html_basic("```rust\nfn main() {}\n```\n");
        assert!(html.contains("<pre><code class=\"language-rust\">"), "{html}");
    }

    #[test]
    fn keeps_author_dir_attribute() {
        let html = to_html_basic("<div dir=\"rtl\">\n\nسلام\n\n</div>\n");
        assert!(html.contains("dir=\"rtl\""), "{html}");
    }

    #[test]
    fn strips_script_tags_and_handlers() {
        let html = to_html_basic(
            "hi\n\n<script>alert(1)</script>\n\n<img src=\"x.png\" onerror=\"alert(1)\">\n",
        );
        let lower = html.to_ascii_lowercase();
        assert!(!lower.contains("<script"), "{html}");
        assert!(!lower.contains("onerror"), "{html}");
    }

    #[test]
    fn heading_ids_are_stable_and_persian_safe() {
        let html = to_html_basic("# Hello World\n\n## سلام دنیا\n\n## Hello World\n");
        assert!(html.contains("id=\"hello-world\""), "{html}");
        assert!(html.contains("id=\"hello-world-1\""), "{html}");
        assert!(html.contains("id=\"سلام-دنیا\""), "{html}");
    }

    #[test]
    fn unordered_lists_use_ul() {
        let html = to_html_basic("- one\n- two\n");
        assert!(html.contains("<ul>"), "{html}");
        assert!(html.contains("<li>"), "{html}");
        assert!(!html.contains("<ol>"), "{html}");
    }

    #[test]
    fn task_lists_and_strikethrough() {
        let html = to_html_basic("- [x] done\n- [ ] todo\n\n~~gone~~\n");
        assert!(html.contains("type=\"checkbox\""), "{html}");
        assert!(html.contains("<del>gone</del>"), "{html}");
    }

    #[test]
    fn javascript_links_are_neutralized() {
        let html = to_html_basic("[x](javascript:alert(1))\n");
        let lower = html.to_ascii_lowercase();
        assert!(!lower.contains("javascript:alert"), "{html}");
    }

    #[test]
    fn data_links_are_removed_and_data_images_stay() {
        let html = to_html_basic(
            "<a href=\"data:text/html,hello\">x</a>\n\n<img src=\"data:image/png;base64,aaa\" alt=\"pic\">\n",
        );
        let lower = html.to_ascii_lowercase();
        assert!(!lower.contains("data:text/html"), "{html}");
        assert!(lower.contains("data:image/png"), "{html}");
    }

    #[test]
    fn relative_image_gets_asset_token() {
        let dir = tempfile::tempdir().unwrap();
        let img = dir.path().join("pic.png");
        std::fs::write(&img, b"png").unwrap();
        let doc = dir.path().join("doc.md");
        std::fs::write(&doc, b"# x").unwrap();

        let mut assets = AssetRegistry::new();
        let out = render("![alt](pic.png)\n", Some(&doc), &mut assets);
        assert!(
            out.html.contains("mvasset://localhost/")
                || out.html.contains("http://mvasset.localhost/"),
            "{}",
            out.html
        );
        assert!(out.html.contains("alt=\"alt\""), "{}", out.html);
        assert_eq!(assets.values().len(), 1);
        assert!(assets.values()[0].ends_with("pic.png"));
    }

    #[test]
    fn remote_images_are_dropped() {
        let mut assets = AssetRegistry::new();
        let out = render("![x](https://example.com/a.png)\n", None, &mut assets);
        assert!(!out.html.contains("<img"), "{}", out.html);
    }

    #[test]
    fn features_flag_mermaid_and_code() {
        let mut assets = AssetRegistry::new();
        let plain = render("# hello\n", None, &mut assets);
        assert!(!plain.features.has_code);
        assert!(!plain.features.has_mermaid);

        let code = render("```js\nlet a = 1;\n```\n", None, &mut assets);
        assert!(code.features.has_code);
        assert!(!code.features.has_mermaid);

        let mmd = render("```mermaid\ngraph TD;A-->B\n```\n", None, &mut assets);
        assert!(mmd.features.has_mermaid);
    }
}
