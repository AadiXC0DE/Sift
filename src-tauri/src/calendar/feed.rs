//! Keeps a copy of each calendar the user added.
//!
//! The address of a private calendar opens it for anybody who has it, so it is
//! handled like a password: it lives in the system keychain, travels only over
//! https to the server it names, and is cut out of everything that is stored,
//! logged or shown.

use super::event::Calendar;
use super::store::{self, CalendarRow, Version};
use super::{ics, slots, AgendaEvent};
use crate::db::Db;
use crate::errors::SiftError;
use chrono_tz::Tz;
use futures::StreamExt;
use reqwest::{header, StatusCode};
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};
use url::Url;

const EVERY: Duration = Duration::from_secs(15 * 60);
const TIMEOUT: Duration = Duration::from_secs(45);
/// Decades of a busy calendar are about a tenth of this.
const MAX_BYTES: usize = 25 * 1024 * 1024;
const MAX_CALENDARS: usize = 20;
/// Windows keeps at most 1280 characters in one entry.
const MAX_ADDRESS: usize = 1_200;
/// Past events are only kept for the days around today.
const KEEP_PAST: i64 = 14 * 86_400_000;
/// Sent to the interface when a copy changed.
pub const CHANGED: &str = "calendar:changed";

fn failed(message: &str, retryable: bool) -> SiftError {
    SiftError::app("calendar", message, retryable)
}

fn secret_key(id: &str) -> String {
    format!("calendar:{id}")
}

const NOT_A_CALENDAR: &str =
    "That address doesn’t lead to a calendar. Copy the secret address in iCal format, not the link to the calendar’s page.";
const GONE: &str =
    "The address no longer works. If it was reset, remove this calendar and add the new address.";
const NO_ADDRESS: &str =
    "Its address is no longer with your sign-ins. Remove this calendar and add it again.";
const UNREACHABLE: &str = "The calendar can’t be reached right now. Sift tries again by itself.";

/// Check an address before anything is sent to it. What it is never appears in
/// the message.
fn check_address(address: &str) -> Result<Url, SiftError> {
    let address = address.trim();
    let address = match address.split_at_checked(9) {
        Some((scheme, rest)) if scheme.eq_ignore_ascii_case("webcal://") => {
            format!("https://{rest}")
        }
        _ => address.to_string(),
    };
    if address.len() > MAX_ADDRESS {
        return Err(failed("That address is too long to be kept safely.", false));
    }
    let url = Url::parse(&address).map_err(|_| {
        failed(
            "That isn’t a full address. It starts with https:// and usually ends in .ics.",
            false,
        )
    })?;
    if url.scheme() != "https" || url.host_str().is_none() {
        return Err(failed(
            "Only addresses that start with https:// are safe for a private calendar.",
            false,
        ));
    }
    Ok(url)
}

#[derive(Debug)]
enum Fetched {
    Same,
    New { text: String, version: Version },
}

fn client() -> Result<reqwest::Client, SiftError> {
    crate::http_client()
        .user_agent(concat!("Sift/", env!("CARGO_PKG_VERSION")))
        .timeout(TIMEOUT)
        // A redirect may move the calendar, but never out of https.
        .redirect(reqwest::redirect::Policy::custom(|attempt| {
            if attempt.previous().len() > 5 || attempt.url().scheme() != "https" {
                attempt.stop()
            } else {
                attempt.follow()
            }
        }))
        .referer(false)
        .build()
        .map_err(|_| failed(UNREACHABLE, true))
}

async fn fetch(url: &Url, known: &Version) -> Result<Fetched, SiftError> {
    // An error of the client repeats the address, so none is ever passed on.
    let unreachable = |_: reqwest::Error| failed(UNREACHABLE, true);
    let mut request = client()?
        .get(url.clone())
        .header(header::ACCEPT, "text/calendar, text/plain;q=0.5, */*;q=0.1");
    if let Some(etag) = &known.etag {
        request = request.header(header::IF_NONE_MATCH, etag);
    }
    if let Some(date) = &known.last_modified {
        request = request.header(header::IF_MODIFIED_SINCE, date);
    }
    let response = request.send().await.map_err(unreachable)?;
    match response.status() {
        StatusCode::NOT_MODIFIED => return Ok(Fetched::Same),
        StatusCode::NOT_FOUND
        | StatusCode::GONE
        | StatusCode::FORBIDDEN
        | StatusCode::UNAUTHORIZED => return Err(failed(GONE, false)),
        status if status.is_success() => {}
        status if status.is_redirection() => return Err(failed(NOT_A_CALENDAR, false)),
        _ => return Err(failed(UNREACHABLE, true)),
    }
    let kept = |name: header::HeaderName| {
        response
            .headers()
            .get(name)
            .and_then(|v| v.to_str().ok())
            .filter(|v| v.len() <= 300)
            .map(str::to_string)
    };
    let version = Version {
        etag: kept(header::ETAG),
        last_modified: kept(header::LAST_MODIFIED),
    };
    let too_large = || failed("This calendar is larger than Sift can read.", false);
    if response.content_length().unwrap_or(0) > MAX_BYTES as u64 {
        return Err(too_large());
    }
    // The length is only what the server says, and says nothing about a
    // compressed answer.
    let mut bytes = Vec::new();
    let mut stream = response.bytes_stream();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(unreachable)?;
        if bytes.len() + chunk.len() > MAX_BYTES {
            return Err(too_large());
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(Fetched::New {
        text: without(&ics::unfold(&bytes), url),
        version,
    })
}

/// Some calendars name their own address inside.
fn without(text: &str, url: &Url) -> String {
    let address = url.as_str();
    let after_scheme = address.trim_start_matches("https://");
    let mut text = text.replace(after_scheme, "");
    // Escaped in the file, or with the host left out.
    let path = url.path();
    if path.len() > 12 {
        text = text.replace(path, "");
    }
    text
}

/// One at a time: a click on Refresh during the regular round waits for it.
static ROUND: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// Read copies, so opening the agenda does not parse a large file each time.
static READ: LazyLock<Mutex<HashMap<String, Arc<Calendar>>>> = LazyLock::new(Default::default);

fn read_copies() -> std::sync::MutexGuard<'static, HashMap<String, Arc<Calendar>>> {
    READ.lock().unwrap_or_else(|e| e.into_inner())
}

fn read(text: &str) -> Option<Calendar> {
    Calendar::read(text, crate::db::now_ms() - KEEP_PAST)
}

async fn calendar(db: &Db, id: &str) -> Result<Option<Arc<Calendar>>, SiftError> {
    if let Some(ready) = read_copies().get(id) {
        return Ok(Some(ready.clone()));
    }
    let Some(text) = store::copy(db, id).await? else {
        return Ok(None);
    };
    let parsed = tokio::task::spawn_blocking(move || read(&text))
        .await
        .unwrap_or_default();
    let Some(parsed) = parsed.map(Arc::new) else {
        return Ok(None);
    };
    read_copies().insert(id.to_string(), parsed.clone());
    Ok(Some(parsed))
}

/// Add a calendar. It is read first, so one that is listed always works.
pub async fn add(db: &Db, address: &str, name: &str, color: &str) -> Result<(), SiftError> {
    add_from(db, check_address(address)?, name, color).await
}

async fn add_from(db: &Db, url: Url, name: &str, color: &str) -> Result<(), SiftError> {
    let _round = ROUND.lock().await;
    let known = store::calendars(db).await?;
    if known.len() >= MAX_CALENDARS {
        return Err(failed("Sift reads up to 20 calendars.", false));
    }
    for calendar in &known {
        if crate::secrets::load(&secret_key(&calendar.id))?.as_deref() == Some(url.as_str()) {
            return Err(failed(
                &format!("This calendar is already here as “{}”.", calendar.name),
                false,
            ));
        }
    }
    let Fetched::New { text, version } = fetch(&url, &Version::default()).await? else {
        return Err(failed(UNREACHABLE, true));
    };
    let id = uuid::Uuid::now_v7().to_string();
    let (text, parsed) = tokio::task::spawn_blocking(move || {
        let parsed = read(&text);
        (text, parsed)
    })
    .await
    .map_err(|_| failed(NOT_A_CALENDAR, false))?;
    let parsed = parsed.ok_or_else(|| failed(NOT_A_CALENDAR, false))?;
    let name = [name.trim(), parsed.name.trim(), "Calendar"]
        .into_iter()
        .find(|n| !n.is_empty())
        .unwrap_or_default()
        .to_string();
    crate::secrets::store(&secret_key(&id), url.as_str())?;
    let kept = async {
        store::add(db, &id, &name, color).await?;
        store::save(db, &id, text, version).await
    }
    .await;
    if kept.is_err() {
        let _ = crate::secrets::remove(&secret_key(&id));
    }
    kept?;
    read_copies().insert(id, Arc::new(parsed));
    Ok(())
}

pub async fn remove(db: &Db, id: &str) -> Result<(), SiftError> {
    let _round = ROUND.lock().await;
    crate::secrets::remove(&secret_key(id))?;
    store::remove(db, id).await?;
    read_copies().remove(id);
    Ok(())
}

/// Ask every server for changes. True when something is different now.
pub async fn refresh(db: &Db) -> Result<bool, SiftError> {
    let _round = ROUND.lock().await;
    let mut changed = false;
    for row in store::calendars(db).await? {
        // The calendar of the demo mailbox has no address to ask.
        if row.id == DEMO {
            continue;
        }
        let url = crate::secrets::load(&secret_key(&row.id)).and_then(|address| match address {
            Some(address) => check_address(&address),
            None => Err(failed(NO_ADDRESS, false)),
        });
        let read = match url {
            Ok(url) => refresh_from(db, &row.id, &url).await,
            Err(e) => Err(e),
        };
        match read {
            Ok(new) => {
                changed |= new || row.error.is_some();
                if !new {
                    store::checked(db, &row.id, None).await?;
                }
            }
            Err(e) => {
                changed = true;
                store::checked(db, &row.id, Some(e.to_string())).await?;
            }
        }
    }
    Ok(changed)
}

async fn refresh_from(db: &Db, id: &str, url: &Url) -> Result<bool, SiftError> {
    let known = store::version(db, id).await?;
    let Fetched::New { text, version } = fetch(url, &known).await? else {
        return Ok(false);
    };
    let (text, parsed) = tokio::task::spawn_blocking(move || {
        let parsed = read(&text);
        (text, parsed)
    })
    .await
    .map_err(|_| failed(UNREACHABLE, true))?;
    // A sign-in page or an error in place of the calendar never replaces it.
    let parsed = parsed.ok_or_else(|| failed(GONE, false))?;
    store::save(db, id, text, version).await?;
    read_copies().insert(id.to_string(), Arc::new(parsed));
    Ok(true)
}

/// Read at start and every quarter of an hour.
pub fn spawn(app: AppHandle) {
    if crate::demo::is_demo() {
        return;
    }
    tauri::async_runtime::spawn(async move {
        // The inbox comes first.
        tokio::time::sleep(Duration::from_secs(4)).await;
        loop {
            let db = app.state::<crate::app_state::AppState>().db.clone();
            match refresh(&db).await {
                Ok(true) => {
                    let _ = app.emit(CHANGED, ());
                }
                Ok(false) => {}
                Err(e) => log::warn!("calendars could not be refreshed: {}", e.code()),
            }
            tokio::time::sleep(EVERY).await;
        }
    });
}

/// Every calendar with its events.
async fn all(db: &Db) -> Result<Vec<(CalendarRow, Arc<Calendar>)>, SiftError> {
    let mut found = vec![];
    for row in store::calendars(db).await? {
        if let Some(calendar) = calendar(db, &row.id).await? {
            found.push((row, calendar));
        }
    }
    Ok(found)
}

async fn my_addresses(db: &Db) -> Result<Vec<String>, SiftError> {
    let accounts = db.accounts_list().await;
    Ok(accounts
        .map_err(|e| SiftError::app("db", e.to_string(), false))?
        .into_iter()
        .map(|a| a.email)
        .collect())
}

/// What happens between two moments, in every calendar.
pub async fn agenda(db: &Db, from: i64, to: i64, user: Tz) -> Result<Vec<AgendaEvent>, SiftError> {
    let me = my_addresses(db).await?;
    let mut events: Vec<AgendaEvent> = vec![];
    for (row, calendar) in all(db).await? {
        for i in calendar.between(from, to, user) {
            let event = AgendaEvent::of(&row.id, &i, &me, user);
            // The same meeting in two calendars is still one meeting.
            let twice = |e: &AgendaEvent| {
                !e.uid.is_empty() && e.uid == event.uid && e.when.start == event.when.start
            };
            if !events.iter().any(twice) {
                events.push(event);
            }
        }
    }
    events.sort_by_key(|e| (e.when.start, !e.when.all_day, e.when.end));
    Ok(events)
}

/// The free time to offer. None when no calendar is connected: without one,
/// every hour would look free.
pub async fn free_time(
    db: &Db,
    length: Option<u32>,
    user: Tz,
) -> Result<Option<Vec<slots::FreeDay>>, SiftError> {
    let Some(busy) = busy_time(db, user).await? else {
        return Ok(None);
    };
    let mut hours = store::hours(db).await?;
    if let Some(length) = length {
        hours.length = length.clamp(5, 8 * 60);
    }
    Ok(Some(slots::find(&busy, &hours, crate::db::now_ms(), user)))
}

/// When the user is taken in the coming weeks, without saying by what. None
/// without a calendar, and an error when one of them is out of date.
pub async fn busy_time(db: &Db, user: Tz) -> Result<Option<Vec<(i64, i64)>>, SiftError> {
    let calendars = all(db).await?;
    if calendars.is_empty() {
        return Ok(None);
    }
    let old = crate::db::now_ms() - 26 * 3_600_000;
    let stuck = |r: &CalendarRow| r.error.is_some() && r.fetched_at.is_none_or(|t| t < old);
    if let Some((row, _)) = calendars.iter().find(|(r, _)| stuck(r)) {
        // Better none than hours that were taken since.
        return Err(SiftError::app(
            "calendar_old",
            format!(
                "The calendar “{}” no longer updates, so the free times could be wrong. Check it in Settings, under Calendar.",
                row.name
            ),
            false,
        ));
    }
    let me: HashSet<String> = my_addresses(db).await?.into_iter().collect();
    let now = crate::db::now_ms();
    let busy = calendars
        .iter()
        .flat_map(|(_, c)| c.busy(now, slots::horizon(now), user, &me));
    Ok(Some(busy.collect()))
}

/// The calendar that comes with the demo mailbox.
pub const DEMO: &str = "demo";

pub async fn add_demo(db: &Db, text: String) -> Result<(), SiftError> {
    store::add(db, DEMO, "Studio", "violet").await?;
    store::save(db, DEMO, text, Version::default()).await?;
    read_copies().remove(DEMO);
    Ok(())
}

/// One event of the agenda, found again by what the interface knows of it.
pub async fn event(
    db: &Db,
    calendar_id: &str,
    uid: &str,
    start: i64,
    user: Tz,
) -> Result<Option<AgendaEvent>, SiftError> {
    let found = agenda(db, start, start + 1, user).await?;
    Ok(found
        .into_iter()
        .find(|e| e.calendar_id == calendar_id && e.uid == uid && e.when.start == start))
}

#[cfg(test)]
mod tests {
    use super::*;
    use wiremock::matchers::header as sent;
    use wiremock::{Mock, MockServer, ResponseTemplate};

    const TOKEN: &str = "private-5e4d3c2b1a";

    fn calendar_text(address: &str) -> String {
        format!(
            "BEGIN:VCALENDAR\r\nX-WR-CALNAME:Work\r\nSOURCE;VALUE=URI:{address}\r\nBEGIN:VEVENT\r\nUID:1\r\nSUMMARY:Standup\r\nDTSTART:20260105T090000Z\r\nDURATION:PT15M\r\nRRULE:FREQ=DAILY\r\nDESCRIPTION:From {}\r\n {} today\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n",
            &address[..20],
            &address[20..]
        )
    }

    struct Setup {
        server: MockServer,
        url: Url,
        db: Db,
        dir: tempfile::TempDir,
    }

    async fn setup() -> Setup {
        let server = MockServer::start().await;
        let url = Url::parse(&format!("{}/ical/me/{TOKEN}/basic.ics", server.uri())).unwrap();
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(dir.path()).unwrap();
        Setup {
            server,
            url,
            db,
            dir,
        }
    }

    impl Setup {
        async fn answers(&self, response: ResponseTemplate) {
            self.server.reset().await;
            Mock::given(wiremock::matchers::any())
                .respond_with(response)
                .mount(&self.server)
                .await;
        }
        async fn added(&self) -> String {
            let text = calendar_text(self.url.as_str());
            let response = ResponseTemplate::new(200)
                .set_body_string(text)
                .insert_header("ETag", "\"v1\"");
            self.answers(response).await;
            add_from(&self.db, self.url.clone(), "", "green")
                .await
                .unwrap();
            store::calendars(&self.db).await.unwrap()[0].id.clone()
        }
    }

    #[tokio::test]
    async fn the_address_is_only_in_the_keychain() {
        let s = setup().await;
        let id = s.added().await;
        let kept = crate::secrets::load(&secret_key(&id)).unwrap().unwrap();
        assert!(kept.contains(TOKEN));

        let row = &store::calendars(&s.db).await.unwrap()[0];
        assert_eq!((row.name.as_str(), row.color.as_str()), ("Work", "green"));
        assert!(!serde_json::to_string(row).unwrap().contains(TOKEN));
        // Stored packed, so the text is looked at as well as the files.
        let copy = store::copy(&s.db, &id).await.unwrap().unwrap();
        assert!(
            copy.contains("SUMMARY:Standup") && !copy.contains(TOKEN),
            "{copy}"
        );

        // No failure repeats it either.
        for response in [
            ResponseTemplate::new(404),
            ResponseTemplate::new(500),
            ResponseTemplate::new(302).insert_header("Location", s.url.as_str()),
            ResponseTemplate::new(200).set_body_string("<html>Sign in</html>"),
        ] {
            s.answers(response).await;
            let e = refresh_from(&s.db, &id, &s.url).await.unwrap_err();
            assert!(!format!("{e} {e:?}").contains(TOKEN), "{e}");
            store::checked(&s.db, &id, Some(e.to_string()))
                .await
                .unwrap();
        }
        let nobody = Url::parse(&format!("http://127.0.0.1:1/{TOKEN}")).unwrap();
        let e = fetch(&nobody, &Version::default()).await.unwrap_err();
        assert!(!format!("{e} {e:?}").contains(TOKEN));

        for file in std::fs::read_dir(s.dir.path()).unwrap() {
            let bytes = std::fs::read(file.unwrap().path()).unwrap_or_default();
            let found = bytes.windows(TOKEN.len()).any(|w| w == TOKEN.as_bytes());
            assert!(!found, "the address reached the database");
        }
        remove(&s.db, &id).await.unwrap();
        assert_eq!(crate::secrets::load(&secret_key(&id)).unwrap(), None);
        assert!(store::calendars(&s.db).await.unwrap().is_empty());
    }

    #[tokio::test]
    async fn the_last_good_copy_stays_when_the_server_fails() {
        let s = setup().await;
        let id = s.added().await;
        s.answers(ResponseTemplate::new(200).set_body_string("<html>Sign in</html>"))
            .await;
        assert!(refresh_from(&s.db, &id, &s.url).await.is_err());
        // Read again from the database, as after a restart.
        read_copies().remove(&id);
        let now = crate::db::now_ms();
        let week = agenda(&s.db, now, now + 7 * 86_400_000, Tz::UTC)
            .await
            .unwrap();
        assert!(week.len() >= 7);
        assert_eq!(week[0].title, "Standup");
        assert!(free_time(&s.db, None, Tz::UTC).await.unwrap().is_some());
    }

    #[tokio::test]
    async fn an_unchanged_calendar_is_not_sent_again() {
        let s = setup().await;
        let id = s.added().await;
        s.server.reset().await;
        Mock::given(sent("If-None-Match", "\"v1\""))
            .respond_with(ResponseTemplate::new(304))
            .expect(1)
            .mount(&s.server)
            .await;
        assert!(!refresh_from(&s.db, &id, &s.url).await.unwrap());
        // Nothing about the user goes along.
        let request = &s.server.received_requests().await.unwrap()[0];
        for name in ["cookie", "referer", "authorization", "from"] {
            assert!(!request.headers.contains_key(name));
        }
    }

    #[tokio::test]
    async fn a_calendar_that_stopped_updating_offers_no_times() {
        let s = setup().await;
        let id = s.added().await;
        store::checked(&s.db, &id, Some("gone".into()))
            .await
            .unwrap();
        let free = || free_time(&s.db, None, Tz::UTC);
        assert!(free().await.unwrap().is_some(), "an hour offline is fine");
        s.db.write(|c| {
            c.execute("UPDATE calendars SET fetched_at=1", [])?;
            Ok(())
        })
        .await
        .unwrap();
        assert!(free()
            .await
            .unwrap_err()
            .to_string()
            .contains("no longer updates"));
    }

    #[tokio::test]
    async fn without_a_calendar_there_is_no_free_time_to_offer() {
        let s = setup().await;
        assert!(free_time(&s.db, None, Tz::UTC).await.unwrap().is_none());
    }

    #[tokio::test]
    async fn a_calendar_that_never_ends_is_refused() {
        let s = setup().await;
        s.answers(ResponseTemplate::new(200).set_body_bytes(vec![b'A'; MAX_BYTES + 1]))
            .await;
        let e = fetch(&s.url, &Version::default()).await.unwrap_err();
        assert!(e.to_string().contains("larger"), "{e}");
    }

    /// `SIFT_CALENDAR=https://… cargo test --lib a_real_calendar -- --ignored --nocapture`
    #[tokio::test]
    #[ignore = "needs an address in SIFT_CALENDAR"]
    async fn a_real_calendar() {
        let s = setup().await;
        let address = std::env::var("SIFT_CALENDAR").unwrap();
        add(&s.db, &address, "", "blue").await.unwrap();
        println!("{:?}", store::calendars(&s.db).await.unwrap());
        println!("changed since: {}", refresh(&s.db).await.unwrap());
        let now = crate::db::now_ms();
        let user = super::super::system_zone();
        for e in agenda(&s.db, now, now + 60 * 86_400_000, user)
            .await
            .unwrap()
        {
            println!("{} {} {:?}", e.when.first_day, e.title, e.repeats);
        }
    }

    #[test]
    fn only_a_full_https_address_is_accepted() {
        let ok = |a: &str| check_address(a).map(|u| u.to_string());
        assert_eq!(
            ok(" webcal://p1.icloud.example/published/2/x ").unwrap(),
            "https://p1.icloud.example/published/2/x"
        );
        for bad in [
            "http://calendar.example/private-1/basic.ics",
            "calendar.example/private-1",
            "file:///private-1",
            "",
        ] {
            let e = ok(bad).unwrap_err().to_string();
            assert!(!e.contains("private-1"), "{e}");
        }
        assert!(ok(&format!("https://x.example/{}", "a".repeat(1_300))).is_err());
    }
}
