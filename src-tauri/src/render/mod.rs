pub mod policy;
pub mod sanitize;
pub mod text;

use sanitize::SanitizeOut;

/// The HTML to store for one message, whatever is in it. `None` when it has
/// neither HTML nor text.
///
/// A message that breaks the sanitizer is shown as plain text. It must not take
/// down the task that was working through the mailbox: every message after it
/// would then stay without a body.
pub fn message_html(url_path: &str, html: Option<&str>, text: Option<&str>) -> Option<SanitizeOut> {
    let plain = |text: &str| sanitize::sanitize(url_path, &text::to_html(text).0);
    let whole = || match (html, text) {
        (Some(html), _) => Some(sanitize::sanitize(url_path, html)),
        (None, Some(text)) => Some(plain(text)),
        (None, None) => None,
    };
    guarded(url_path, whole)
        .or_else(|| guarded(url_path, || text.map(plain)))
        .unwrap_or_else(|| {
            Some(SanitizeOut {
                html: "<p>Sift could not read this message.</p>".into(),
                remote_images: 0,
                dark_safe: true,
            })
        })
}

/// `None` when the work panicked.
fn guarded<T>(url_path: &str, work: impl FnOnce() -> T) -> Option<T> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(work))
        .inspect_err(|_| log::error!("the text of {url_path} could not be prepared"))
        .ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_panic_over_one_message_stays_with_it() {
        assert_eq!(guarded("a/m", || 1), Some(1));
        assert_eq!(guarded::<()>("a/m", || panic!("unforeseen")), None);
        assert!(message_html("a/m", None, None).is_none());
        let text = message_html("a/m", None, Some("Hi <b>")).unwrap();
        assert!(text.html.contains("Hi &lt;b&gt;"));
    }
}
