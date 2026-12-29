use ammonia::Builder;
use base64::Engine;

pub struct SanitizeOut {
    pub html: String,
    pub remote_images: i64,
    pub dark_safe: bool,
}

/// Sanitize one message body.
///
/// `url_path` is the account-qualified `<account_id>/<message_id>` path used to
/// build `sift-att://` references, so a body can only ever reference an
/// attachment inside the same account (P4.2). Callers that pass a bare message
/// id get `sift-att://<id>/...` (unit tests).
pub fn sanitize(url_path: &str, raw_html: &str) -> SanitizeOut {
    // Document-level presentation (bgcolor/background/inline style on <body>)
    // is otherwise discarded when ammonia parses the message as a fragment.
    let body_css = body_presentation(raw_html);
    let inner = inner_pages(raw_html);
    let content = inner.as_deref().unwrap_or(raw_html);

    // First pass: ammonia with custom config
    let mut builder = Builder::default();
    builder
        .rm_clean_content_tags(["style"])
        // `<title>` text is otherwise emitted as a bare text node at the top of
        // the message (ammonia parses fragments, so head content becomes body).
        .add_clean_content_tags(["title", "meta", "link", "base"])
        .add_tags([
            "big",
            "tt",
            "address",
            "caption",
            "ins",
            "del",
            "wbr",
            "ruby",
            "rt",
            "rp",
            "samp",
            "kbd",
            "var",
            "mark",
            "time",
            "abbr",
            "cite",
            "q",
            "dfn",
            "table",
            "thead",
            "tbody",
            "tfoot",
            "tr",
            "td",
            "th",
            "col",
            "colgroup",
            "center",
            "font",
            "span",
            "div",
            "img",
            "style",
            "p",
            "br",
            "h1",
            "h2",
            "h3",
            "h4",
            "h5",
            "h6",
            "strong",
            "em",
            "b",
            "i",
            "u",
            "s",
            "blockquote",
            "pre",
            "code",
            "hr",
            "ul",
            "ol",
            "li",
            "dl",
            "dt",
            "dd",
            "main",
            "section",
            "article",
            "header",
            "footer",
            "nav",
            "figure",
            "figcaption",
            "picture",
            "source",
            "map",
            "area",
            "video",
            "audio",
        ])
        .rm_tags([
            "form", "input", "button", "select", "textarea", "iframe", "object", "embed", "script",
            "link", "meta", "base", "svg", "math",
        ])
        .add_generic_attributes([
            "class",
            "id",
            "title",
            "alt",
            "width",
            "height",
            "align",
            "valign",
            "border",
            "cellpadding",
            "cellspacing",
            "bgcolor",
            "background",
            "color",
            "face",
            "size",
            "colspan",
            "rowspan",
            "dir",
            "lang",
            "style",
            "role",
            "aria-label",
            "aria-hidden",
            "hidden",
        ])
        .add_tag_attributes("a", &["href", "target", "name"])
        .add_tag_attributes(
            "img",
            &[
                "src", "srcset", "sizes", "width", "height", "alt", "border", "hspace", "vspace",
                "usemap", "ismap", "loading", "decoding",
            ],
        )
        .add_tag_attributes("source", &["src", "srcset", "sizes", "type", "media"])
        .add_tag_attributes("video", &["src", "poster", "width", "height", "controls"])
        .add_tag_attributes("audio", &["src", "controls"])
        .add_tag_attributes("style", &["type", "media"])
        .add_tag_attributes(
            "table",
            &[
                "summary",
                "rules",
                "frame",
                "width",
                "height",
                "bgcolor",
                "background",
            ],
        )
        .add_tag_attributes(
            "td",
            &[
                "colspan", "rowspan", "headers", "scope", "abbr", "axis", "nowrap",
            ],
        )
        .url_schemes(
            ["http", "https", "mailto", "tel", "cid", "sift-att", "data"]
                .into_iter()
                .collect(),
        )
        .link_rel(Some("noopener noreferrer"));
    // style filtering is done post-pass
    let mut html = builder.clean(content).to_string();

    // Re-apply the message's page background/colors as the first stylesheet so
    // the email's own <style> rules still win on equal specificity.
    if let Some(css) = body_css {
        html = format!("<style>{css}</style>{html}");
    }

    // Styles may be about the page itself, as in `.dark { background: #111 }`.
    // The reader gives these names to its own page.
    let names = body_names(raw_html);

    let mut remote_images = 0i64;

    // Rewrite cid: -> sift-att:// (strip <angle brackets> Gmail puts on Content-ID)
    html = rewrite_cid_srcs(html, url_path);

    // Stored bodies keep every image; tracking pixels are removed per read.
    let mut rest = html.as_str();
    while let Some(start) = rest.find("<img") {
        let after = &rest[start..];
        let end = after.find('>').map(|i| i + 1).unwrap_or(after.len());
        let tag = &after[..end];
        rest = &after[end..];
        let src = extract_attr(tag, "src").unwrap_or_default();
        if src.starts_with("http://") || src.starts_with("https://") {
            remote_images += 1;
        }
    }

    // Protocol-relative assets resolve against Tauri's custom app scheme in a
    // srcdoc iframe. Normalize them to HTTPS so CDN-hosted email assets load.
    html = normalize_protocol_relative_urls(html);

    // Keep authored layout CSS. Strip only legacy active-CSS script vectors;
    // iframe CSP and sandboxing provide the primary execution boundary.
    html = strip_bad_styles(&html);

    // Remote fonts and external stylesheets are blocked in every policy, so a
    // stored body never carries them. Image references stay in place: the
    // permission is applied per read, so a policy change needs no re-render.
    html = crate::render::policy::strip_blocked_vectors(&html);

    // dark_safe: no bgcolor/background other than white/transparent
    let lower = html.to_lowercase();
    let mut dark_safe = true;
    for marker in ["bgcolor=", "background:", "background-color:"] {
        if lower.contains(marker) {
            // allow white/transparent only
            let idx = lower.find(marker).unwrap();
            // Counted in characters: byte 60 may be inside one of them.
            let snippet: String = lower[idx..].chars().take(60).collect();
            if !(snippet.contains("#fff")
                || snippet.contains("#ffffff")
                || snippet.contains("white")
                || snippet.contains("transparent"))
            {
                dark_safe = false;
                break;
            }
        }
    }

    if let Some((classes, id)) = names {
        html = format!("<style data-body=\"{classes}\" data-body-id=\"{id}\"></style>{html}");
    }

    SanitizeOut {
        html,
        remote_images,
        dark_safe,
    }
}

/// The class and the id of `<body>`, when the message has styles that could use
/// them. Only what a name can be made of, so neither can end the attribute.
fn body_names(raw_html: &str) -> Option<(String, String)> {
    let start = find_body_tag(raw_html)?;
    let tag = &raw_html[start..];
    let tag = &tag[..tag.find('>')?];
    let safe = |name: &str| -> String {
        let value = extract_attr(tag, name).unwrap_or_default();
        let kept = value
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || matches!(c, ' ' | '-' | '_'));
        kept.take(200).collect::<String>().trim().to_string()
    };
    let (classes, id) = (safe("class"), safe("id"));
    let styled = raw_html.to_ascii_lowercase().contains("<style");
    (styled && !(classes.is_empty() && id.is_empty())).then_some((classes, id))
}

fn extract_attr(tag: &str, name: &str) -> Option<String> {
    // ASCII-lowercasing preserves byte length, so indices match `tag`.
    let lower = tag.to_ascii_lowercase();
    let mut from = 0;
    while from < lower.len() {
        let i = lower[from..].find(name)? + from;
        let before_ok =
            i == 0 || matches!(tag.as_bytes()[i - 1], b' ' | b'\t' | b'\n' | b'\r' | b'<');
        let after = i + name.len();
        if before_ok && tag.as_bytes().get(after) == Some(&b'=') {
            let val = tag[after + 1..].trim_start();
            if let Some(rest) = val.strip_prefix('"') {
                return rest.find('"').map(|e| rest[..e].to_string());
            }
            if let Some(rest) = val.strip_prefix('\'') {
                return rest.find('\'').map(|e| rest[..e].to_string());
            }
            let end = val
                .find(|c: char| c.is_whitespace() || c == '>')
                .unwrap_or(val.len());
            return Some(val[..end].to_string());
        }
        from = i + name.len();
    }
    None
}

/// Point `cid:` references at the stored parts of this message.
///
/// Only where a URL can stand: an attribute that holds one, and `url()` in a
/// style. In the text of a message "Folic acid: 400 µg" is just that. The input
/// is what ammonia wrote, so "<" always opens a tag and values are in double
/// quotes.
fn rewrite_cid_srcs(html: String, url_path: &str) -> String {
    let mut out = String::with_capacity(html.len());
    let mut rest = html.as_str();
    while let Some(start) = rest.find('<') {
        out.push_str(&rest[..start]);
        let (tag, after) = rest[start..].split_at(tag_len(&rest[start..]));
        rewrite_tag_cids(tag, url_path, &mut out);
        rest = after;
        if tag.starts_with("<style") {
            let (css, after) = rest.split_at(rest.find("</style").unwrap_or(rest.len()));
            rewrite_css_cids(css, url_path, &mut out);
            rest = after;
        }
    }
    out.push_str(rest);
    out
}

/// The length of the tag `html` starts with. A ">" inside a quoted value does
/// not end it.
fn tag_len(html: &str) -> usize {
    let mut quoted = false;
    for (i, b) in html.bytes().enumerate() {
        match b {
            b'"' => quoted = !quoted,
            b'>' if !quoted => return i + 1,
            _ => {}
        }
    }
    html.len()
}

fn rewrite_tag_cids(tag: &str, url_path: &str, out: &mut String) {
    let mut rest = tag;
    while let Some(at) = rest.find("=\"") {
        let (name, value) = (&rest[..at], &rest[at + 2..]);
        let name = name.rsplit(|c: char| c.is_whitespace()).next();
        let (value, after) = value.split_at(value.find('"').unwrap_or(value.len()));
        out.push_str(&rest[..at + 2]);
        match name.unwrap_or_default() {
            "src" | "href" | "background" | "poster" => rewrite_cid(value, url_path, out),
            "srcset" => {
                for (i, candidate) in value.split(',').enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    rewrite_cid(candidate, url_path, out);
                }
            }
            "style" => rewrite_css_cids(value, url_path, out),
            _ => out.push_str(value),
        }
        // The closing quote stays with the rest, before the next name.
        let quote = after.len().min(1);
        out.push_str(&after[..quote]);
        rest = &after[quote..];
    }
    out.push_str(rest);
}

fn rewrite_css_cids(css: &str, url_path: &str, out: &mut String) {
    // Same length as the original, so an index means the same place in both.
    let lower = css.to_ascii_lowercase();
    let mut from = 0;
    while let Some(at) = lower[from..].find("url(") {
        let open = from + at + 4;
        let end = lower[open..].find(')').map_or(css.len(), |i| open + i);
        out.push_str(&css[from..open]);
        rewrite_cid(&css[open..end], url_path, out);
        from = end;
    }
    out.push_str(&css[from..]);
}

/// Write one URL, which may have quotes or white space around it, and point it
/// at the stored part when it is a `cid:`. Gmail puts the id in "<>".
fn rewrite_cid(value: &str, url_path: &str, out: &mut String) {
    const QUOTES: [&str; 5] = ["\"", "'", "&quot;", "&#39;", "&#x27;"];
    let mut url = value.trim_start();
    for quote in QUOTES {
        url = url.strip_prefix(quote).unwrap_or(url);
    }
    let is_cid = url.get(..4).is_some_and(|s| s.eq_ignore_ascii_case("cid:"));
    if !is_cid {
        out.push_str(value);
        return;
    }
    out.push_str(&value[..value.len() - url.len()]);
    let id = &url[4..];
    let (id, after) = id.split_at(
        id.find(|c: char| c.is_whitespace() || c == '"' || c == '\'')
            .or_else(|| QUOTES[2..].iter().find_map(|q| id.find(q)))
            .unwrap_or(id.len()),
    );
    let id = id
        .trim_start_matches("&lt;")
        .trim_end_matches("&gt;")
        .trim_matches(|c| c == '<' || c == '>');
    out.push_str(&format!("sift-att://{url_path}/{id}{after}"));
}

fn normalize_protocol_relative_urls(html: String) -> String {
    html.replace("=\"//", "=\"https://")
        .replace("='//", "='https://")
        .replace("url(//", "url(https://")
        .replace("url(&quot;//", "url(&quot;https://")
        .replace("url(&#x27;//", "url(&#x27;https://")
}

/// Legacy helper kept for compatibility: sanitize now keeps remote `src` as-is
/// and gating is via iframe CSP (`remoteImagesAllowed`). Remote images load
/// by default; only an explicit Never blocks them.
pub fn restore_remote_images(html: &str) -> String {
    const PLACEHOLDER: &str =
        "data:image/gif;base64,R0lGODlhAQABAIAAAAAAAP///yH5BAEAAAAALAAAAAABAAEAAAIBRAA7";
    html.replace(&format!("src=\"{PLACEHOLDER}\""), "")
        .replace(&format!("src='{PLACEHOLDER}'"), "")
        .replace(" class=\"sift-blocked\"", "")
        .replace(" class='sift-blocked'", "")
        .replace("data-sift-src=\"", "src=\"")
        .replace("data-sift-src='", "src='")
}

/// srcdoc iframes cannot load custom `sift-att://` URLs; embed bytes as data URIs.
pub type InlinePart = (String, String, Option<String>, String, Vec<u8>);

pub fn embed_local_images(html: &str, url_path: &str, parts: &[InlinePart]) -> String {
    let mut html = html.to_string();
    let mut replacements = Vec::new();
    for (id, part_id, content_id, mime, data) in parts {
        if data.is_empty() || !mime.starts_with("image/") {
            continue;
        }
        let b64 = base64::engine::general_purpose::STANDARD.encode(data);
        let data_url = format!("data:{mime};base64,{b64}");
        let cid = content_id.as_ref().map(|c| {
            c.trim()
                .trim_matches(|ch: char| ch == '<' || ch == '>')
                .to_string()
        });
        for key in [id.as_str(), part_id.as_str(), cid.as_deref().unwrap_or("")] {
            if !key.is_empty() {
                replacements.push((key.to_string(), data_url.clone()));
            }
        }
    }
    // Longest first avoids corrupting a reference whose key has a shorter key
    // as its prefix (for example, `image` and `image-large`).
    replacements.sort_by_key(|a| std::cmp::Reverse(a.0.len()));
    for (key, data_url) in replacements {
        html = replace_exact_attachment_ref(&html, url_path, &key, &data_url);
    }
    html
}

fn replace_exact_attachment_ref(html: &str, url_path: &str, key: &str, value: &str) -> String {
    let needle = format!("sift-att://{url_path}/{key}");
    let mut out = String::with_capacity(html.len());
    let mut rest = html;
    while let Some(start) = rest.find(&needle) {
        out.push_str(&rest[..start]);
        let after = &rest[start + needle.len()..];
        let boundary = after
            .chars()
            .next()
            .map(|c| matches!(c, '\"' | '\'' | ' ' | '>' | ')' | '&'))
            .unwrap_or(true);
        if boundary {
            out.push_str(value);
        } else {
            out.push_str(&needle);
        }
        rest = after;
    }
    out.push_str(rest);
    out
}

pub fn inline_image_refs(html: &str, url_path: &str) -> Vec<String> {
    let prefix = format!("sift-att://{url_path}/");
    let mut refs = Vec::new();
    let mut rest = html;
    while let Some(start) = rest.find(&prefix) {
        let value = &rest[start + prefix.len()..];
        let end = value
            .find(['\"', '\'', ' ', '>', ')', '&'])
            .unwrap_or(value.len());
        let key = value[..end].trim_matches(|c: char| c == '<' || c == '>');
        if !key.is_empty() && !refs.iter().any(|existing| existing == key) {
            refs.push(key.to_string());
        }
        rest = &value[end..];
    }
    refs
}

/// Upgrade pre-P4 `sift-att://<message-id>/...` references in cached bodies to
/// the account-qualified `sift-att://<account-id>/<message-id>/...` form.
/// Idempotent, and the offline-readable content is never discarded: this is a
/// URL rewrite, not a body re-render (P4.1/P4.2).
pub fn qualify_attachment_urls(html: &str, account_id: &str, message_id: &str) -> String {
    if account_id.is_empty() || message_id.is_empty() {
        return html.to_string();
    }
    let legacy = format!("sift-att://{message_id}/");
    let qualified = format!("sift-att://{account_id}/{message_id}/");
    html.replace(&legacy, &qualified)
}

fn strip_bad_styles(html: &str) -> String {
    // Keep layout CSS (including url() backgrounds). Drop only active XSS vectors.
    let mut out = String::with_capacity(html.len());
    let mut rest = html;
    while let Some(i) = rest.find("style=\"") {
        out.push_str(&rest[..i]);
        let after = &rest[i + 7..];
        let Some(e) = after.find('"') else {
            out.push_str(rest);
            break;
        };
        let style = &after[..e];
        let kept: Vec<&str> = style.split(';').filter(|d| !is_active_css(d)).collect();
        out.push_str("style=\"");
        out.push_str(&kept.join(";"));
        out.push('"');
        rest = &after[e + 1..];
    }
    out.push_str(rest);
    out
}

fn is_active_css(declaration: &str) -> bool {
    let l = declaration.to_lowercase();
    l.contains("expression(")
        || l.contains("javascript:")
        || l.contains("@import")
        || l.contains("behavior:")
        || l.contains("-moz-binding")
        || l.contains("-o-link")
        || l.contains("vbscript:")
}

/// Build CSS declarations from the top-level `<body>` element so page
/// backgrounds, text colors, and inline body styling survive sanitization.
/// Values are sanitized because they are embedded in a generated `<style>`.
fn body_presentation(raw_html: &str) -> Option<String> {
    let start = find_body_tag(raw_html)?;
    let tag = &raw_html[start..];
    let tag = &tag[..tag.find('>')?];
    let (attributes, style) = page_colors(tag);
    let mut css = String::new();
    // As in a browser: any style beats an attribute, and what stands in the tag
    // beats the message's stylesheet, which comes after this one.
    if !attributes.is_empty() {
        css.push_str(&format!("body{{{attributes}}}"));
    }
    if !style.is_empty() {
        css.push_str(&format!("body:not(#_){{{style}}}"));
    }
    if let Some(link) = extract_attr(tag, "link") {
        let link = attr_color(&clean_css_value(&link));
        if !link.is_empty() && !link.contains(';') {
            css.push_str(&format!(":where(a){{color:{link}}}"));
        }
    }
    (!css.is_empty()).then_some(css)
}

/// A forwarded message can bring its own page along, inside the first one. As
/// part of a message `<body>` is dropped, and its dark page with it, but not the
/// light text on it. Such a page becomes a block.
fn inner_pages(raw_html: &str) -> Option<String> {
    let first = find_body_tag(raw_html)?;
    let mut at = first + raw_html[first..].find('>')? + 1;
    let mut out = String::new();
    let mut done = 0;
    let mut open = 0;
    while let Some(start) = find_body_tag(&raw_html[at..]).map(|i| at + i) {
        let Some(end) = raw_html[start..].find('>').map(|i| start + i + 1) else {
            break;
        };
        let (attributes, style) = page_colors(&raw_html[start..end - 1]);
        let css = format!("{attributes};{style}").replace('"', "&quot;");
        out.push_str(&raw_html[done..start]);
        out.push_str(&format!("<div style=\"{}\">", css.trim_matches(';')));
        (at, done, open) = (end, end, open + 1);
    }
    if open == 0 {
        return None;
    }
    // The first pages to end are the inner ones.
    let mut rest = &raw_html[done..];
    while open > 0 {
        let Some(i) = rest.to_ascii_lowercase().find("</body") else {
            break;
        };
        let end = rest[i..].find('>').map_or(rest.len(), |e| i + e + 1);
        out.push_str(&rest[..i]);
        out.push_str("</div>");
        rest = &rest[end..];
        open -= 1;
    }
    out.push_str(rest);
    Some(out)
}

/// What a `<body>` tag says about its look: in attributes, and in its style.
fn page_colors(tag: &str) -> (String, String) {
    let mut decls: Vec<String> = Vec::new();
    let mut style = String::new();
    let attr = |name: &str| extract_attr(tag, name);
    if let Some(v) = attr("style") {
        let cleaned = clean_css_value(&v);
        let cleaned: String = cleaned
            .split(';')
            .filter(|d| !is_active_css(d))
            .collect::<Vec<_>>()
            .join(";");
        style = cleaned;
    }
    if let Some(v) = attr("bgcolor") {
        let v = attr_color(&clean_css_value(&v));
        if !v.is_empty() {
            decls.push(format!("background-color:{v}"));
        }
    }
    if let Some(v) = attr("background") {
        let v = clean_css_value(&v);
        if !v.is_empty() && !v.starts_with("data:") {
            decls.push(format!("background-image:url({v})"));
        }
    }
    if let Some(v) = attr("text") {
        let v = attr_color(&clean_css_value(&v));
        if !v.is_empty() {
            decls.push(format!("color:{v}"));
        }
    }
    (decls.join(";"), style)
}

/// An attribute may leave out the "#" of a color, which CSS doesn't allow.
fn attr_color(value: &str) -> String {
    let v = value.trim();
    let bare = matches!(v.len(), 3 | 6) && v.bytes().all(|b| b.is_ascii_hexdigit());
    if bare {
        format!("#{v}")
    } else {
        v.to_string()
    }
}

fn find_body_tag(html: &str) -> Option<usize> {
    // Only ASCII letters change, so an index means the same place in both. "İ"
    // for one is longer in lower case.
    let lower = html.to_ascii_lowercase();
    let mut from = 0;
    while let Some(i) = lower[from..].find("<body") {
        let at = from + i;
        // One in a comment is for Outlook only.
        if let Some(open) = lower[from..at].find("<!--") {
            let inside = from + open + 4;
            // "<!-->" is a whole comment.
            let end = if lower[inside..].starts_with('>') {
                Some(0)
            } else {
                lower[inside..].find("-->")
            };
            from = inside + end?;
            continue;
        }
        let next = lower.as_bytes().get(at + 5).copied();
        if matches!(
            next,
            None | Some(b'>') | Some(b' ') | Some(b'\n') | Some(b'\t') | Some(b'\r')
        ) {
            return Some(at);
        }
        from = at + 5;
    }
    None
}

/// Drop characters that could terminate the generated CSS rule or introduce a
/// new one; active-CSS vectors are removed by `is_active_css` downstream.
fn clean_css_value(value: &str) -> String {
    // As it stands in the attribute. In a stylesheet, the ";" of an entity
    // would end the font list it is in.
    value
        .replace("&quot;", "\"")
        .replace("&#34;", "\"")
        .replace("&#39;", "'")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
        .chars()
        .filter(|c| !matches!(c, '<' | '>' | '{' | '}'))
        .collect::<String>()
        .trim()
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_page_color_without_its_sign_is_still_a_color() {
        let out = sanitize(
            "m",
            "<body bgcolor=\"1A1A1A\" text=\"ffffff\"><p>Hi</p></body>",
        );
        assert!(
            out.html.contains("background-color:#1A1A1A;color:#ffffff"),
            "{}",
            out.html
        );
        let named = sanitize("m", "<body bgcolor=\"beige\"><p>Hi</p></body>");
        assert!(
            named.html.contains("background-color:beige"),
            "{}",
            named.html
        );
    }

    #[test]
    fn the_page_keeps_the_names_its_styles_are_about() {
        let out = sanitize(
            "m",
            "<style>.night{background:#111}</style><body id='pg' class='night \"x'><p style=\"color:#fff\">Hi</p></body>",
        );
        assert!(
            out.html
                .starts_with("<style data-body=\"night x\" data-body-id=\"pg\"></style>"),
            "{}",
            out.html
        );
        assert!(!sanitize("m", "<body class='a'><p>Hi</p></body>")
            .html
            .contains("data-body"));
    }

    #[test]
    fn p3_t07_sanitizer_basics() {
        let out = sanitize("m1", "<p>hi</p><script>window.__sift_xss=1</script><a href=\"javascript:alert(1)\">x</a><form><input></form><img src=\"cid:ii_1\" width=\"10\" height=\"10\">");
        assert!(!out.html.contains("<script"));
        assert!(!out.html.contains("javascript:"));
        assert!(!out.html.contains("<form"));
        assert!(!out.html.contains("onload="));
        assert!(out.html.contains("sift-att://m1/ii_1"));
    }
    #[test]
    fn rewrite_cid_strips_brackets() {
        let out = rewrite_cid_srcs("<img src=\"cid:<ii_1>\">".into(), "m1");
        assert_eq!(out, "<img src=\"sift-att://m1/ii_1\">");
    }
    #[test]
    fn a_word_that_ends_in_cid_is_left_alone() {
        let out = sanitize(
            "m1",
            "<p title=\"acid: 1\">Folic acid: 400, cid:abc, url(cid:x)</p><style>.a{background:url( 'cid:bg@x' )}</style><img alt=\"cid:no\" src=\"cid:&lt;ii_1&gt;\" srcset=\"cid:a 1x, CID:b 2x\"><td background=\"cid:c&amp;d\">x</td><i style=\"background:URL(&quot;cid:q&quot;) no-repeat\">x</i>",
        );
        for kept in [
            "title=\"acid: 1\"",
            "Folic acid: 400, cid:abc, url(cid:x)",
            "alt=\"cid:no\"",
            "url( 'sift-att://m1/bg@x' )",
            "src=\"sift-att://m1/ii_1\"",
            "srcset=\"sift-att://m1/a 1x, sift-att://m1/b 2x\"",
            "(&quot;sift-att://m1/q&quot;) no-repeat",
        ] {
            assert!(out.html.contains(kept), "no {kept} in {}", out.html);
        }
    }
    /// Text in other scripts right where Sift looks sixty bytes ahead, and a
    /// letter that is longer in lower case before the body.
    #[test]
    fn letters_of_more_than_one_byte_do_not_break_it() {
        for pad in 0..4 {
            let html = format!(
                "<title>{}</title><body style=\"color:#111\"><div style=\"background:#f5f5f5\">{}{}</div></body>",
                "İ".repeat(40),
                "a".repeat(pad),
                "Привет, мир! ".repeat(8),
            );
            let out = sanitize("m1", &html);
            assert!(out.html.contains("Привет"));
            assert!(out.html.contains("color:#111"), "{}", out.html);
            assert!(!out.dark_safe);
        }
    }
    #[test]
    fn restore_remote_keeps_one_src() {
        let blocked = sanitize(
            "m1",
            "<img src=\"https://example.com/photo.jpg\" width=\"100\" height=\"50\">",
        );
        let restored = restore_remote_images(&blocked.html);
        assert!(restored.contains("src=\"https://example.com/photo.jpg\""));
        assert!(!restored.contains("data-sift-src"));
        assert!(!restored.contains("sift-blocked"));
        assert_eq!(restored.matches("src=\"").count(), 1);
    }
    #[test]
    fn embed_cid_as_data_uri() {
        let html = "<img src=\"sift-att://m1/ii_1\">";
        let out = embed_local_images(
            html,
            "m1",
            &[(
                "att1".into(),
                "p1".into(),
                Some("ii_1".into()),
                "image/png".into(),
                vec![1, 2, 3],
            )],
        );
        assert!(out.starts_with("<img src=\"data:image/png;base64,"));
        assert!(!out.contains("sift-att://"));
    }
    #[test]
    fn p3_t07_remote_and_tracker() {
        let out = sanitize("m1", "<img src=\"https://example.com/photo.jpg\" width=\"100\" height=\"50\"><img src=\"https://open.tracker.com/o.gif\" width=\"1\" height=\"1\">");
        assert!(out.html.contains("https://example.com/photo.jpg"));
        assert!(out.html.contains("open.tracker.com"));
        assert_eq!(out.remote_images, 2);
    }
    #[test]
    fn p3_t08_dark_safe() {
        let safe = sanitize("m", "<p style=\"color:#333\">hi</p>");
        assert!(safe.dark_safe);
        let unsafe_ = sanitize("m", "<div bgcolor=\"#123456\">hi</div>");
        assert!(!unsafe_.dark_safe);
    }
    #[test]
    fn keeps_email_css() {
        let out = sanitize(
            "m1",
            "<style>.x{color:red}</style><p style=\"color:#333;background-image:url(https://cdn.example/a.png)\">hi</p>",
        );
        assert!(out.html.contains("style=\"color:#333"));
        assert!(out.html.contains("background-image:url("));
        assert!(out.html.contains("<style"));
        assert!(out.html.contains(".x{color:red}") || out.html.contains(".x { color: red }"));
    }

    #[test]
    fn preserves_email_layout_attributes_and_media() {
        let out = sanitize(
            "m1",
            "<style media=\"screen\">@media(max-width:600px){.hero{width:100%}}</style><table width=\"600\" cellspacing=\"12\" cellpadding=\"8\" bgcolor=\"#ffffff\" role=\"presentation\"><tr><td nowrap background=\"https://cdn.example/bg.png\"><picture><source media=\"(min-width:600px)\" srcset=\"https://cdn.example/hero@2x.png 2x\"><img class=\"hero\" src=\"https://cdn.example/hero.png\" width=\"600\" height=\"240\" hspace=\"0\"></picture></td></tr></table>",
        );
        for expected in [
            "width=\"600\"",
            "cellspacing=\"12\"",
            "cellpadding=\"8\"",
            "bgcolor=\"#ffffff\"",
            "nowrap",
            "<picture>",
            "<source",
            "srcset=\"https://cdn.example/hero@2x.png 2x\"",
            "height=\"240\"",
        ] {
            assert!(
                out.html.contains(expected),
                "missing {expected}: {}",
                out.html
            );
        }
        assert!(!out.html.contains("sift-quote"));
    }

    #[test]
    fn normalizes_protocol_relative_assets() {
        let out = sanitize(
            "m1",
            "<img src=\"//cdn.example/a.png\"><div style=\"background:url(//cdn.example/b.png)\"></div>",
        );
        assert!(out.html.contains("src=\"https://cdn.example/a.png\""));
        assert!(out.html.contains("url(https://cdn.example/b.png)"));
    }

    #[test]
    fn inline_refs_and_prefix_keys_are_safe() {
        let html = "<img src=\"sift-att://m1/image-large\"><img src=\"sift-att://m1/image\">";
        assert_eq!(
            inline_image_refs(html, "m1"),
            vec!["image-large".to_string(), "image".to_string()]
        );
        let out = embed_local_images(
            html,
            "m1",
            &[
                (
                    "image".into(),
                    "image".into(),
                    None,
                    "image/png".into(),
                    vec![1],
                ),
                (
                    "image-large".into(),
                    "image-large".into(),
                    None,
                    "image/jpeg".into(),
                    vec![2],
                ),
            ],
        );
        assert!(!out.contains("sift-att://"));
        assert_eq!(out.matches("data:image/").count(), 2);

        let short_only = embed_local_images(
            html,
            "m1",
            &[(
                "image".into(),
                "image".into(),
                None,
                "image/png".into(),
                vec![1],
            )],
        );
        assert!(short_only.contains("sift-att://m1/image-large"));
        assert!(!short_only.contains("data:image/png;base64,AQ==-large"));
    }

    #[test]
    fn strips_document_title_but_keeps_email_style() {
        let out = sanitize(
            "m1",
            "<html><head><title>Weekly Digest</title><style>.a{color:red}</style></head><body><p>Body text</p></body></html>",
        );
        assert!(!out.html.contains("Weekly Digest"), "{}", out.html);
        assert!(out.html.contains(".a{color:red}"));
        assert!(out.html.contains("<p>Body text</p>"));
    }

    #[test]
    fn preserves_body_presentation() {
        let out = sanitize(
            "m1",
            "<body bgcolor=\"#f4f4f4\" background=\"https://cdn.example/bg.png\" style=\"margin:0;padding:20px\"><p>hi</p></body>",
        );
        assert!(
            out.html.contains("background-color:#f4f4f4"),
            "{}",
            out.html
        );
        assert!(out.html.contains("padding:20px"), "{}", out.html);
        assert!(out
            .html
            .contains("background-image:url(https://cdn.example/bg.png)"));
        assert!(out.html.contains("<p>hi</p>"));
    }

    #[test]
    fn cid_in_css_url_stops_cleanly() {
        let out = sanitize("m1", "<div style=\"background:url(cid:logo)\"></div>");
        assert!(out.html.contains("url(sift-att://m1/logo)"), "{}", out.html);
        assert_eq!(inline_image_refs(&out.html, "m1"), vec!["logo".to_string()]);
    }

    #[test]
    fn page_fonts_in_quotes_survive() {
        let body = r#"<body style="font-family:&quot;Open Sans&quot;,Arial;color:#123456"><p>x</p></body>"#;
        let html = sanitize("a/m", body).html;
        assert!(
            html.contains(r#"body:not(#_){font-family:"Open Sans",Arial;color:#123456}"#),
            "{html}"
        );
    }

    #[test]
    fn a_style_beats_the_attributes_of_the_page() {
        let html = sanitize(
            "m",
            "<style>body{background:#000}</style><body bgcolor=\"#111\" link=\"ffcc00\" style=\"background:#fff\">x</body>",
        )
        .html;
        assert!(
            html.starts_with("<style>body{background-color:#111}body:not(#_){background:#fff}:where(a){color:#ffcc00}</style>"),
            "{html}"
        );
    }

    #[test]
    fn the_page_for_outlook_only_is_not_the_page() {
        let html = sanitize(
            "m",
            "<!--[if mso]><body bgcolor=\"#ffffff\"><![endif]--><!--[if !mso]><!--><body bgcolor=\"#101828\"><!--<![endif]--><p>x</p></body>",
        )
        .html;
        assert!(html.contains("body{background-color:#101828}"), "{html}");
        assert!(!html.contains("#ffffff"), "{html}");
    }

    #[test]
    fn a_page_inside_a_page_keeps_its_colors() {
        let html = sanitize(
            "m",
            "<html><body><p>Look</p><blockquote><html><body bgcolor=\"#111111\" style='font-family:\"A B\";color:#fff'><p>Night</p></body></html></blockquote><p>Bye</p></body></html>",
        )
        .html;
        assert!(html.contains("<div style=\"background-color:#111111;font-family:&quot;A B&quot;;color:#fff\"><p>Night</p></div></blockquote><p>Bye</p>"), "{html}");
    }

    #[test]
    fn body_presentation_drops_active_css() {
        let out = sanitize(
            "m1",
            "<body style=\"color:#111;background:url(javascript:alert(1));width:expression(alert(1))\"><p>x</p></body>",
        );
        assert!(!out.html.contains("javascript:"));
        assert!(!out.html.contains("expression("));
    }
}
