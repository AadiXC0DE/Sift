//! Finds the video call of an event. Only addresses of services Sift knows
//! become a button, because an event can come from anybody.

use super::ics::{readable, Component};
use url::Url;

#[derive(Debug, Clone, PartialEq)]
pub struct Meeting {
    pub url: String,
    pub service: &'static str,
}

/// The service behind a host or any of its subdomains, and how its call links
/// start when the same host also serves other pages.
const SERVICES: &[(&str, &str, &[&str])] = &[
    ("meet.google.com", "Google Meet", &[]),
    ("zoom.us", "Zoom", &["/j/", "/my/", "/s/", "/w/", "/wc/"]),
    (
        "zoomgov.com",
        "Zoom",
        &["/j/", "/my/", "/s/", "/w/", "/wc/"],
    ),
    (
        "teams.microsoft.com",
        "Microsoft Teams",
        &["/l/meetup-join/", "/meet/"],
    ),
    ("teams.live.com", "Microsoft Teams", &["/meet/"]),
    ("webex.com", "Webex", &[]),
    ("whereby.com", "Whereby", &[]),
    ("meet.jit.si", "Jitsi Meet", &[]),
    ("meet.goto.com", "GoTo Meeting", &[]),
    ("gotomeeting.com", "GoTo Meeting", &[]),
    ("facetime.apple.com", "FaceTime", &["/join"]),
];

pub fn find(event: &Component, location: &str) -> Option<Meeting> {
    let of = |name: &str| {
        event
            .all(name)
            .map(|p| readable(&p.value, 8_000))
            .collect::<Vec<_>>()
            .join(" ")
    };
    [
        "X-GOOGLE-CONFERENCE",
        "CONFERENCE",
        "X-MICROSOFT-SKYPETEAMSMEETINGURL",
    ]
    .iter()
    .map(|name| of(name))
    .chain([location.to_string(), of("URL"), of("DESCRIPTION")])
    .find_map(|text| in_text(&text))
}

fn in_text(text: &str) -> Option<Meeting> {
    text.split(|c: char| c.is_whitespace() || matches!(c, '<' | '>' | '"' | '\'' | '(' | ')'))
        .filter_map(|word| word.find("https://").map(|at| &word[at..]))
        .take(200)
        .find_map(|word| meeting(&word.replace("&amp;", "&")))
}

fn meeting(address: &str) -> Option<Meeting> {
    let url = Url::parse(address.trim_end_matches(['.', ',', ';', ']'])).ok()?;
    let host = url.host_str()?.to_lowercase();
    // Google sends links in descriptions through its own page.
    if host == "www.google.com" && url.path() == "/url" {
        let (_, target) = url.query_pairs().find(|(name, _)| name == "q")?;
        return meeting(&target).filter(|_| !target.contains("www.google.com/url"));
    }
    if url.scheme() != "https" || !url.username().is_empty() || url.port().is_some() {
        return None;
    }
    let (_, service, starts) = SERVICES.iter().find(|(known, _, _)| {
        host == *known || host.strip_suffix(known).is_some_and(|h| h.ends_with('.'))
    })?;
    let path = url.path();
    let is_call = match *starts {
        [] => path.len() > 1,
        starts => starts.iter().any(|s| path.starts_with(s)),
    };
    is_call.then(|| Meeting {
        url: url.to_string(),
        service,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_calls_are_found_wherever_they_are_written() {
        for (text, service) in [
            ("https://meet.google.com/abc-defg-hij", "Google Meet"),
            ("Join: https://us02web.zoom.us/j/123?pwd=x.", "Zoom"),
            (
                "Microsoft Teams <https://teams.microsoft.com/l/meetup-join/19%3a/0?context=%7b%7d>",
                "Microsoft Teams",
            ),
            ("<a href=\"https://acme.webex.com/meet/ann\">join</a>", "Webex"),
            (
                "https://www.google.com/url?q=https://zoom.us/j/9&amp;sa=D",
                "Zoom",
            ),
        ] {
            assert_eq!(in_text(text).unwrap().service, service, "{text}");
        }
    }

    #[test]
    fn addresses_that_only_look_like_a_call_are_not() {
        for text in [
            "http://zoom.us/j/1",
            "https://zoom.us.evil.example/j/1",
            "https://notzoom.us/j/1",
            "https://zoom.us@evil.example/j/1",
            "https://meet.google.com:8443/abc",
            "https://meet.google.com/",
            "https://zoom.us/signin",
            "https://www.google.com/url?q=https://evil.example/",
            "https://www.google.com/url?q=https://www.google.com/url?q=https://zoom.us/j/1",
            "https://",
            "Room 4",
        ] {
            assert_eq!(in_text(text), None, "{text}");
        }
    }
}
