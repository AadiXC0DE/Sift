//! Asks an organization's own site for its icon.
//!
//! The site learns that somebody at this address looked at its front page, and
//! nothing else: no cookie, no referrer, no account, no address of a sender.
//! No service in between is asked, ever.

use super::domain::{is_public, organization};
use super::picture::{self, Picture};
use crate::unsubscribe::resolve_public;
use async_trait::async_trait;
use futures::StreamExt;
use reqwest::header;
use std::collections::HashSet;
use std::time::Duration;
use url::Url;

/// Enough for the head of any page; the rest is not read.
const PAGE_BYTES: usize = 512 * 1024;
const ICON_BYTES: usize = 512 * 1024;
const ONE_REQUEST: Duration = Duration::from_secs(10);
const ONE_SITE: Duration = Duration::from_secs(30);
const REDIRECTS: usize = 5;
/// Icons of one site that are tried.
const TRIES: usize = 8;
/// A picture of this size is good enough to stop looking.
const GOOD: usize = 64;

/// A browser's word, so that sites answer, and an honest one. Nothing about
/// the user or their computer.
const AGENT: &str = "Mozilla/5.0 (compatible; Sift)";

pub struct Answer {
    pub status: u16,
    pub location: Option<String>,
    pub bytes: Vec<u8>,
}

/// One request, without following anything.
#[async_trait]
pub trait Web: Send + Sync {
    /// `None` when nobody answered, or when it isn't safe to ask. What is over
    /// `most` bytes is cut off.
    async fn get(&self, url: &Url, most: usize) -> Option<Answer>;
}

/// The real one.
pub struct Internet;

#[async_trait]
impl Web for Internet {
    async fn get(&self, url: &Url, most: usize) -> Option<Answer> {
        tokio::time::timeout(ONE_REQUEST, get(url, most))
            .await
            .ok()?
    }
}

async fn get(url: &Url, most: usize) -> Option<Answer> {
    // The address is looked up once, checked, and then used: a second answer
    // of the name server can't lead into the user's own network.
    let address = resolve_public(url).await.ok()?;
    let client = crate::http_client()
        .user_agent(AGENT)
        .https_only(true)
        .redirect(reqwest::redirect::Policy::none())
        .referer(false)
        .resolve(url.host_str()?, address)
        .build()
        .ok()?;
    let response = client
        .get(url.clone())
        .header(
            header::ACCEPT,
            "text/html,image/png,image/x-icon;q=0.9,*/*;q=0.1",
        )
        .send()
        .await
        .ok()?;
    let status = response.status().as_u16();
    let location = (response.headers().get(header::LOCATION))
        .and_then(|v| v.to_str().ok())
        .map(str::to_string);
    let mut bytes = Vec::new();
    let mut stream = response.bytes_stream();
    while let Some(chunk) = stream.next().await {
        bytes.extend_from_slice(&chunk.ok()?);
        if bytes.len() >= most {
            bytes.truncate(most);
            break;
        }
    }
    Some(Answer {
        status,
        location,
        bytes,
    })
}

#[derive(Debug, PartialEq)]
pub enum Outcome {
    Found(Picture),
    /// The site has none that can be used.
    Nothing,
    /// Nobody answered. That may be the user's own connection.
    Unreachable,
}

/// The logo of an organization, from its own site.
pub async fn logo(web: &dyn Web, organization: &str) -> Outcome {
    if !is_public(organization) {
        return Outcome::Nothing;
    }
    tokio::time::timeout(ONE_SITE, look(web, organization))
        .await
        .unwrap_or(Outcome::Nothing)
}

async fn look(web: &dyn Web, organization: &str) -> Outcome {
    for host in [organization.to_string(), format!("www.{organization}")] {
        let Ok(start) = Url::parse(&format!("https://{host}/")) else {
            return Outcome::Nothing;
        };
        let (page, answer) = match follow(web, start.clone(), PAGE_BYTES).await {
            Ok(found) => found,
            // Not every site is there without “www”.
            Err(Lost::Silent) => continue,
            Err(Lost::Elsewhere) => return Outcome::Nothing,
        };
        // Whoever sends visitors on to somebody else must not get their logo,
        // also when only the ending differs: paypal.help is not PayPal.
        if !is_theirs(&page, organization) {
            return Outcome::Nothing;
        }
        // Also a site that turns programs away may hand out its icon.
        let html = match answer.status {
            200..=299 => String::from_utf8_lossy(&answer.bytes).into_owned(),
            _ => String::new(),
        };
        return match best(web, icons(&html, &page, &start)).await {
            Some(picture) => Outcome::Found(picture),
            None => Outcome::Nothing,
        };
    }
    Outcome::Unreachable
}

fn is_theirs(page: &Url, asked: &str) -> bool {
    page.host_str().and_then(organization).as_deref() == Some(asked)
}

enum Lost {
    /// Nobody answered.
    Silent,
    /// It led to a place Sift doesn't go to, or in circles.
    Elsewhere,
}

/// Where a request ends up. Only https, only the usual port.
async fn follow(web: &dyn Web, mut url: Url, most: usize) -> Result<(Url, Answer), Lost> {
    for _ in 0..=REDIRECTS {
        if url.scheme() != "https" || url.port().is_some() || !url.username().is_empty() {
            return Err(Lost::Elsewhere);
        }
        let answer = web.get(&url, most).await.ok_or(Lost::Silent)?;
        match (answer.status, &answer.location) {
            (301 | 302 | 303 | 307 | 308, Some(to)) => {
                url = url.join(to).map_err(|_| Lost::Elsewhere)?;
            }
            _ => return Ok((url, answer)),
        }
    }
    Err(Lost::Elsewhere)
}

async fn best(web: &dyn Web, icons: Vec<Url>) -> Option<Picture> {
    let mut small: Option<Picture> = None;
    for icon in icons.into_iter().take(TRIES) {
        let Ok((_, answer)) = follow(web, icon, ICON_BYTES).await else {
            continue;
        };
        // Cut off is broken.
        if !(200..=299).contains(&answer.status) || answer.bytes.len() >= ICON_BYTES {
            continue;
        }
        let drawn = tokio::task::spawn_blocking(move || picture::draw(&answer.bytes)).await;
        let Some(picture) = drawn.ok().flatten() else {
            continue;
        };
        if picture.was >= GOOD {
            return Some(picture);
        }
        if small.as_ref().is_none_or(|s| s.was < picture.was) {
            small = Some(picture);
        }
    }
    small
}

/// The icons a page names and those that sites have without saying so, the
/// most promising first.
///
/// `start` is where the visit began: one country's site may refuse what the
/// other hands out.
fn icons(html: &str, page: &Url, start: &Url) -> Vec<Url> {
    let mut found: Vec<(u32, Url)> = vec![];
    let mut base = page.clone();
    for tag in tags(html) {
        let said = |name: &str| (tag.said.iter()).find_map(|(n, v)| (n == name).then_some(v));
        let Some(href) = said("href") else {
            continue;
        };
        if tag.name == "base" {
            base = page.join(href).unwrap_or(base);
            continue;
        }
        let rel = said("rel").map(|r| r.to_lowercase()).unwrap_or_default();
        let mut rel = rel.split_whitespace();
        let touch = rel.clone().any(|r| r.starts_with("apple-touch-icon"));
        if !touch && !rel.any(|r| r == "icon") {
            continue;
        }
        let Ok(url) = base.join(href) else {
            continue;
        };
        let kind = said("type").map(|t| t.to_lowercase()).unwrap_or_default();
        let path = url.path().to_lowercase();
        // Neither can be read here, so asking for them is a wasted visit.
        if [".svg", ".webp", ".gif", ".jpg", ".jpeg"]
            .iter()
            .any(|e| path.ends_with(e))
            || ["svg", "webp", "gif", "jpeg"]
                .iter()
                .any(|k| kind.contains(k))
        {
            continue;
        }
        let side = said("sizes").and_then(|s| largest(s));
        let rank = match (touch, side) {
            // Made for a home screen: large, square and well placed.
            (true, None | Some(96..)) => 0,
            (false, Some(96..=512)) => 1,
            (true, _) => 2,
            (false, Some(GOOD_U32..)) => 3,
            (false, None) => 5,
            (false, Some(32..)) => 6,
            _ => continue,
        };
        found.push((rank, url));
    }
    for (rank, path) in [(4, "/apple-touch-icon.png"), (7, "/favicon.ico")] {
        let sites = [page, start].into_iter();
        found.extend(sites.filter_map(|site| Some((rank, site.join(path).ok()?))));
    }
    found.sort_by_key(|(rank, _)| *rank);
    let mut seen = HashSet::new();
    (found.into_iter().map(|(_, url)| url))
        .filter(|url| seen.insert(url.clone()))
        .collect()
}

const GOOD_U32: u32 = GOOD as u32;

/// The largest of “16x16 32x32”.
fn largest(sizes: &str) -> Option<u32> {
    sizes
        .to_lowercase()
        .split_whitespace()
        .filter_map(|s| s.split_once('x')?.0.parse().ok())
        .max()
}

struct Tag {
    name: String,
    said: Vec<(String, String)>,
}

/// The `<link>` and `<base>` tags of a page. Reading a few attributes takes no
/// parser; a page that is odd enough to fool this has no logo.
fn tags(html: &str) -> Vec<Tag> {
    let mut found = vec![];
    let mut rest = html;
    while let Some(start) = rest.find('<') {
        rest = &rest[start + 1..];
        if let Some(comment) = rest.strip_prefix("!--") {
            rest = comment.find("-->").map_or("", |end| &comment[end + 3..]);
            continue;
        }
        let name: String = rest
            .chars()
            .take(5)
            .take_while(char::is_ascii_alphabetic)
            .collect::<String>()
            .to_lowercase();
        if name != "link" && name != "base" {
            continue;
        }
        let (said, after) = attributes(&rest[name.len()..]);
        found.push(Tag { name, said });
        rest = after;
    }
    found
}

/// Name and value of each attribute up to the end of the tag, and the text
/// after it.
fn attributes(text: &str) -> (Vec<(String, String)>, &str) {
    let mut said = vec![];
    let mut rest = text;
    loop {
        rest = rest.trim_start_matches(|c: char| c.is_whitespace() || c == '/');
        if rest.is_empty() {
            return (said, rest);
        }
        if let Some(after) = rest.strip_prefix('>') {
            return (said, after);
        }
        // A sign that begins nothing is stepped over.
        let first = rest.chars().next().map_or(1, char::len_utf8);
        let end = rest[first..]
            .find(|c: char| c.is_whitespace() || matches!(c, '=' | '>' | '/'))
            .map_or(rest.len(), |i| i + first);
        let name = rest[..end].to_lowercase();
        rest = rest[end..].trim_start();
        let Some(value) = rest.strip_prefix('=').map(str::trim_start) else {
            said.push((name, String::new()));
            continue;
        };
        let quote = value.chars().next().filter(|c| matches!(c, '"' | '\''));
        let (value, after) = match quote {
            Some(quote) => value[1..].split_once(quote).unwrap_or((&value[1..], "")),
            None => {
                let end = value
                    .find(|c: char| c.is_whitespace() || c == '>')
                    .unwrap_or(value.len());
                value.split_at(end)
            }
        };
        said.push((name, value.trim().replace("&amp;", "&")));
        rest = after;
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::super::picture::tests::file;
    use super::*;
    use std::collections::HashMap;
    use std::sync::Mutex;

    /// Answers that were written down, and a list of what was asked for.
    #[derive(Default)]
    pub(crate) struct Recorded {
        answers: HashMap<String, (u16, Option<String>, Vec<u8>)>,
        pub asked: Mutex<Vec<String>>,
    }

    impl Recorded {
        pub fn page(mut self, url: &str, html: &str) -> Self {
            (self.answers).insert(url.into(), (200, None, html.as_bytes().to_vec()));
            self
        }
        pub fn file(mut self, url: &str, bytes: Vec<u8>) -> Self {
            self.answers.insert(url.into(), (200, None, bytes));
            self
        }
        pub fn moved(mut self, url: &str, to: &str) -> Self {
            self.answers
                .insert(url.into(), (301, Some(to.into()), vec![]));
            self
        }
        pub fn refused(mut self, url: &str) -> Self {
            self.answers.insert(url.into(), (403, None, vec![]));
            self
        }
        fn asked(&self) -> Vec<String> {
            self.asked.lock().unwrap().clone()
        }
    }

    #[async_trait]
    impl Web for Recorded {
        async fn get(&self, url: &Url, most: usize) -> Option<Answer> {
            self.asked.lock().unwrap().push(url.to_string());
            let here = url.host_str().unwrap_or_default();
            let known = |u: &String| Url::parse(u).unwrap().host_str() == Some(here);
            match self.answers.get(url.as_str()) {
                Some((status, location, bytes)) => Some(Answer {
                    status: *status,
                    location: location.clone(),
                    bytes: bytes[..bytes.len().min(most)].to_vec(),
                }),
                // A host that is there, without that page.
                None if self.answers.keys().any(known) => Some(Answer {
                    status: 404,
                    location: None,
                    bytes: b"<!doctype html>Not found".to_vec(),
                }),
                None => None,
            }
        }
    }

    pub(crate) fn sign(side: usize, color: [u8; 3]) -> Vec<u8> {
        file(side, |x, y| {
            let [r, g, b] = color;
            let inside = (0.25..0.75).contains(&x) && (0.3..0.7).contains(&y);
            if inside {
                [255, 255, 255, 255]
            } else {
                [r, g, b, 255]
            }
        })
    }

    #[tokio::test]
    async fn the_icon_for_a_home_screen_comes_first() {
        let web = Recorded::default()
            .page(
                "https://shop.com/",
                r#"<!doctype html><head>
                <!-- <link rel="apple-touch-icon" href="/old.png"> -->
                <link rel="icon" type="image/svg+xml" href="/icon.svg">
                <LINK REL='shortcut icon' HREF='/favicon.ico'>
                <link rel=icon sizes="16x16 32x32" href=/small.png>
                <link data-x href="/touch.png?a=1&amp;b=2" rel="apple-touch-icon" sizes="180x180"/>"#,
            )
            .file("https://shop.com/touch.png?a=1&b=2", sign(180, [200, 30, 40]));
        let Outcome::Found(picture) = logo(&web, "shop.com").await else {
            panic!("no picture");
        };
        assert_eq!(picture.was, 180);
        assert_eq!(
            web.asked(),
            ["https://shop.com/", "https://shop.com/touch.png?a=1&b=2"]
        );
    }

    #[tokio::test]
    async fn a_small_icon_is_used_when_there_is_nothing_better() {
        let web = Recorded::default()
            .page("https://shop.com/", "<link rel=icon href=/a.png>")
            .file("https://shop.com/a.png", sign(32, [200, 30, 40]));
        let Outcome::Found(picture) = logo(&web, "shop.com").await else {
            panic!("no picture");
        };
        assert_eq!(picture.was, 32);
        let tiny = Recorded::default()
            .page("https://shop.com/", "<link rel=icon href=/a.png>")
            .file("https://shop.com/a.png", sign(16, [200, 30, 40]));
        assert_eq!(logo(&tiny, "shop.com").await, Outcome::Nothing);
    }

    #[tokio::test]
    async fn a_site_that_turns_programs_away_may_still_have_an_icon() {
        let web = Recorded::default().refused("https://shop.com/").file(
            "https://shop.com/apple-touch-icon.png",
            sign(120, [9, 90, 9]),
        );
        assert!(matches!(logo(&web, "shop.com").await, Outcome::Found(_)));
    }

    #[tokio::test]
    async fn the_first_site_may_have_what_the_next_one_refuses() {
        let web = Recorded::default()
            .moved("https://shop.com/", "https://www.shop.com/")
            .refused("https://www.shop.com/")
            .file("https://shop.com/favicon.ico", sign(48, [9, 90, 9]));
        assert!(matches!(logo(&web, "shop.com").await, Outcome::Found(_)));
    }

    #[tokio::test]
    async fn icons_may_be_somewhere_else_and_the_base_counts() {
        let web = Recorded::default()
            .moved("https://notion.so/", "https://www.notion.so/")
            .page(
                "https://www.notion.so/",
                "<base href='https://static.net/v2/'><link rel=apple-touch-icon href='logo.png'>",
            )
            .file("https://static.net/v2/logo.png", sign(180, [30, 30, 30]));
        assert!(matches!(logo(&web, "notion.so").await, Outcome::Found(_)));
    }

    /// Only the ending is another one, and anybody can buy that.
    #[tokio::test]
    async fn another_ending_is_somebody_else() {
        let web = Recorded::default()
            .moved("https://paypal.help/", "https://www.paypal.com/")
            .page("https://www.paypal.com/", "<link rel=icon href=/a.png>")
            .file("https://www.paypal.com/a.png", sign(180, [0, 60, 160]));
        assert_eq!(logo(&web, "paypal.help").await, Outcome::Nothing);
    }

    /// “paypa1.com” that sends visitors on to PayPal gets nothing.
    #[tokio::test]
    async fn a_site_that_leads_to_somebody_else_gets_no_logo() {
        let web = Recorded::default()
            .moved("https://paypa1.com/", "https://www.paypal.com/")
            .page("https://www.paypal.com/", "<link rel=icon href=/a.png>")
            .file("https://www.paypal.com/a.png", sign(180, [0, 40, 140]));
        assert_eq!(logo(&web, "paypa1.com").await, Outcome::Nothing);
        assert_eq!(web.asked().len(), 2);
    }

    #[tokio::test]
    async fn only_https_on_the_usual_port() {
        for to in [
            "http://shop.com/a",
            "https://shop.com:8443/a",
            "https://a:b@shop.com/a",
            "file:///etc/passwd",
        ] {
            let web = Recorded::default().moved("https://shop.com/", to);
            assert_eq!(logo(&web, "shop.com").await, Outcome::Nothing, "{to}");
            assert_eq!(web.asked().len(), 1, "{to}");
        }
    }

    #[tokio::test]
    async fn a_circle_of_redirects_ends() {
        let web = Recorded::default().moved("https://shop.com/", "https://shop.com/");
        assert_eq!(logo(&web, "shop.com").await, Outcome::Nothing);
        assert_eq!(web.asked().len(), REDIRECTS + 1);
    }

    #[tokio::test]
    async fn nobody_there_is_not_the_same_as_no_logo() {
        let nobody = Recorded::default();
        assert_eq!(logo(&nobody, "shop.com").await, Outcome::Unreachable);
        let plain = Recorded::default().page("https://shop.com/", "<p>Hello");
        assert_eq!(logo(&plain, "shop.com").await, Outcome::Nothing);
        assert_eq!(logo(&nobody, "nas.local").await, Outcome::Nothing);
        assert_eq!(nobody.asked().len(), 2);
    }

    #[tokio::test]
    async fn the_users_own_network_is_never_asked() {
        for url in [
            "https://127.0.0.1/",
            "https://localhost/",
            "https://192.168.1.1/",
            "https://[::1]/",
        ] {
            let url = Url::parse(url).unwrap();
            assert!(Internet.get(&url, 1000).await.is_none(), "{url}");
        }
    }

    #[test]
    fn odd_pages_are_read_to_the_end() {
        for html in [
            "<link",
            "<link rel",
            "<link rel=",
            "<link rel='icon",
            "<link =\"\" ü=ä href='/a.png' rel=icon>",
            "<link rel=\"icon\" href=\"/é.png\"<link>",
            "<<<!-- <link",
        ] {
            tags(html);
        }
        let page = Url::parse("https://a.com/x/").unwrap();
        let first = &icons(
            "<link =\"\" ü=ä href='b.png' rel=icon sizes=any>",
            &page,
            &page,
        )[1];
        assert_eq!(first.as_str(), "https://a.com/x/b.png");
    }
}
