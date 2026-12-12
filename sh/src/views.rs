use crate::storage::{Entry, is_text_mime};

fn page(title: &str, body: &str, scripts: &str) -> String {
    format!(
        include_str!("templates/layout.html"),
        title = title,
        body = body,
        scripts = scripts
    )
}

pub(crate) fn render_unlock_page(id: &str, err: &str) -> String {
    let id_esc = html_escape(id);
    let err_html = if err.is_empty() {
        String::new()
    } else {
        format!(r#"<p class="sh-status">{}</p>"#, html_escape(err))
    };
    let body = format!(
        include_str!("templates/unlock.html"),
        err_html = err_html,
        id_esc = id_esc
    );
    page("locked", &body, "")
}

fn html_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            _ => out.push(c),
        }
    }
    out
}

fn format_bytes(n: u64) -> String {
    if n < 1024 {
        format!("{n} B")
    } else if n < 1048576 {
        format!("{:.1} KB", n as f64 / 1024.0)
    } else if n < 1073741824 {
        format!("{:.1} MB", n as f64 / 1048576.0)
    } else {
        format!("{:.2} GB", n as f64 / 1073741824.0)
    }
}

pub(crate) fn url_encode_component(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

pub(crate) fn render_markdown_view(
    id: &str,
    orig_name: &str,
    oneshot: bool,
    raw_path: &str,
    text: &str,
) -> String {
    let display_name = if orig_name.starts_with("paste.") {
        id
    } else {
        orig_name
    };
    let title = html_escape(display_name);
    let escaped = html_escape(text);
    let raw_link = if oneshot {
        String::new()
    } else {
        format!(r#"<a href="{raw_path}?raw=1">[raw]</a>"#)
    };
    let body = format!(
        include_str!("templates/markdown.html"),
        title = title,
        escaped = escaped,
        raw_link = raw_link
    );
    page(
        &title,
        &body,
        include_str!("templates/markdown-scripts.html"),
    )
}

pub(crate) fn render_code_view(
    id: &str,
    orig_name: &str,
    oneshot: bool,
    raw_path: &str,
    text: &str,
) -> String {
    let display_name = if orig_name.starts_with("paste.") {
        id
    } else {
        orig_name
    };
    let title = html_escape(display_name);
    let escaped = html_escape(text);
    let lang = std::path::Path::new(orig_name)
        .extension()
        .and_then(|s| s.to_str())
        .map(|s| s.to_ascii_lowercase())
        .filter(|s| s.chars().all(|c| c.is_ascii_alphanumeric()) && s.len() <= 12)
        .unwrap_or_default();
    let raw_link = if oneshot {
        String::new()
    } else {
        format!(r#"<a href="{raw_path}?raw=1">[raw]</a>"#)
    };
    let mut lines_html = String::new();
    for (i, line) in text.split('\n').enumerate() {
        lines_html.push_str(&format!(
            r#"<div class="sh-line"><span class="sh-ln">{}</span><span class="sh-lc">{}</span></div>"#,
            i + 1,
            html_escape(line)
        ));
    }
    let body = format!(
        include_str!("templates/code.html"),
        title = title,
        escaped = escaped,
        lang = lang,
        lines_html = lines_html,
        raw_link = raw_link
    );
    page(&title, &body, include_str!("templates/code-scripts.html"))
}

pub(crate) fn render_bundle_view(entry: &Entry) -> String {
    let title = html_escape(&entry.orig_name);
    let mut list_html = String::new();
    for item in &entry.files {
        let encoded_name = url_encode_component(&item.orig_name);
        let href = format!("/{}/{}", entry.id, encoded_name);
        let name = html_escape(&item.orig_name);
        let size = format_bytes(item.size);
        let raw_html = if !entry.oneshot && is_text_mime(&item.mime) && item.size <= 2 * 1024 * 1024
        {
            format!(r#" <a href="{href}?raw=1">[raw]</a>"#)
        } else {
            String::new()
        };
        list_html.push_str(&format!(
            r#"<li><a href="{href}">{name}</a> <span class="sh-meta">({size})</span>{raw_html}</li>"#
        ));
    }
    let meta = if entry.oneshot {
        format!(
            "{} files, {} (burn after reading)",
            entry.files.len(),
            format_bytes(entry.size)
        )
    } else {
        format!("{} files, {}", entry.files.len(), format_bytes(entry.size))
    };
    let body = format!(
        include_str!("templates/bundle.html"),
        title = title,
        list_html = list_html,
        meta = meta
    );
    page(&title, &body, "")
}
