//! An invitation inside a message: what it says now, and the answer to it
//! (iTIP and iMIP, RFC 5546 and RFC 6047).
//!
//! Anybody can send one, so a card only repeats what the file says, and an
//! answer goes out only when the user presses a button, to the organizer
//! named on the card.

use super::event::{same_address, Answer, Event, Person};
use super::ics::{self, Component, Item, Property};
use super::zone::{Zone, Zones};
use super::{store, Join, Times};
use crate::app_state::AppState;
use crate::db::Db;
use crate::dto::{
    Account, Address, AttachmentRecord, AttachmentRef, Draft, MessageRef, SendHandle,
};
use crate::errors::SiftError;
use crate::outgoing::{self, Identity, PreparedSend};
use chrono_tz::Tz;
use mail_builder::mime::MimePart;
use rusqlite::params;
use serde::Serialize;

/// An invitation with files inside can be large; anything above this is not
/// one that a person sent.
const MAX_BYTES: usize = 5 * 1024 * 1024;
/// Other messages looked at for an earlier or a newer version.
const MAX_RELATED: usize = 40;
/// The user can still take the answer back within this many seconds.
const MAX_UNDO: i64 = 60;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Kind {
    /// The user is asked to come.
    Request,
    Cancel,
    /// Somebody answered the user's own invitation.
    Reply,
    /// Somebody proposes another time.
    Counter,
    /// An event to look at, with nothing to answer.
    Event,
}

/// A file as it was read, with the original beside it for the answer.
#[derive(Debug)]
struct Invite {
    kind: Kind,
    event: Event,
    source: Component,
    zones: Vec<Component>,
    /// Other events in the same file.
    others: usize,
}

impl Invite {
    fn read(bytes: &[u8]) -> Option<Self> {
        if bytes.len() > MAX_BYTES {
            return None;
        }
        let text = ics::unfold(bytes);
        let (mut zones, mut sources, mut explained) = (Zones::default(), vec![], vec![]);
        let mut method = String::new();
        for item in ics::items(&text) {
            match item {
                Item::Header(p) if p.name == "METHOD" => method = p.value.trim().to_uppercase(),
                Item::Component(c) if c.name == "VTIMEZONE" => {
                    zones.learn(&c);
                    explained.push(c);
                }
                Item::Component(c) if c.name == "VEVENT" && sources.len() < 500 => sources.push(c),
                _ => {}
            }
        }
        let mut events: Vec<(Event, Component)> = sources
            .into_iter()
            .filter_map(|c| Some((Event::read(&c, &zones)?, c)))
            .collect();
        // The series comes before the changes to single days of it.
        let main = (events.iter())
            .position(|(e, _)| e.replaces.is_none())
            .unwrap_or(0);
        if events.is_empty() {
            return None;
        }
        let (event, source) = events.swap_remove(main);
        let others = events.iter().filter(|(e, _)| e.uid != event.uid).count();
        let kind = match method.as_str() {
            "CANCEL" => Kind::Cancel,
            _ if event.cancelled => Kind::Cancel,
            "REQUEST" => Kind::Request,
            "REPLY" => Kind::Reply,
            "COUNTER" => Kind::Counter,
            _ => Kind::Event,
        };
        Some(Self {
            kind,
            event,
            source,
            zones: explained,
            others,
        })
    }

    /// Which happening of a series this is about; empty for all of it.
    fn occurrence(&self) -> String {
        self.event
            .replaces
            .as_ref()
            .map(|w| w.instant(Tz::UTC).to_string())
            .unwrap_or_default()
    }

    /// Later versions compare greater.
    fn version(&self) -> (i64, i64) {
        (self.event.sequence, self.event.stamp)
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Invitation {
    pub kind: Kind,
    /// It is not the first version of this event.
    pub changed: bool,
    /// A later message changed or cancelled it.
    pub outdated: bool,
    pub title: String,
    pub when: Times,
    /// The same time where the organizer is, when the clocks differ.
    pub theirs: Option<Theirs>,
    pub repeats: Option<String>,
    /// Only one day of a repeated event.
    pub single: bool,
    pub location: String,
    pub join: Option<Join>,
    pub organizer: Option<Person>,
    /// The user organizes it.
    pub mine: bool,
    pub people: Vec<Person>,
    pub others: usize,
    /// What the previous version said, where it differs.
    pub before: Option<Before>,
    /// The address that was invited.
    pub invited: Option<String>,
    pub can_answer: bool,
    pub answer: Answer,
    /// What happened to the answer that was sent from here, if not sent yet.
    pub delivery: Option<Delivery>,
    /// The answer to the previous version.
    pub earlier: Answer,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Theirs {
    pub place: String,
    pub start: String,
    pub end: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Before {
    pub when: Option<Times>,
    pub location: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Delivery {
    Waiting,
    Failed,
}

/// Whose mail the message is, and who sent it.
struct Reader {
    accounts: Vec<Account>,
    account: usize,
    from: String,
    sent_by_me: bool,
}

/// The user on the list of guests.
struct Invited<'a> {
    account: &'a Account,
    /// The one of its addresses that was invited.
    address: &'a str,
    /// As the organizer wrote it down, unless a group was invited.
    person: Option<&'a Person>,
}

impl<'a> Invited<'a> {
    fn of(account: &'a Account, event: &'a Event) -> Option<Self> {
        let others = account.addresses.iter().map(|a| a.email.as_str());
        let mut all = std::iter::once(account.email.as_str()).chain(others);
        all.find_map(|address| {
            let person = Some(event.has(address)?);
            Some(Self {
                account,
                address,
                person,
            })
        })
    }
}

impl Reader {
    /// The account that was invited: this one, or another one whose mail is
    /// forwarded here.
    fn invited<'a>(&'a self, event: &'a Event) -> Option<Invited<'a>> {
        let this = &self.accounts[self.account];
        let own = Invited::of(this, event);
        let other = own.or_else(|| self.accounts.iter().find_map(|a| Invited::of(a, event)));
        // A guest list can hold a group the user is in. Then the organizer
        // wrote directly; a friend who passed the invitation on did not.
        other.or_else(|| {
            let organizer = event.organizer.as_ref()?;
            same_address(&organizer.email, &self.from).then_some(Invited {
                account: this,
                address: &this.email,
                person: None,
            })
        })
    }

    fn is_me(&self, email: &str) -> bool {
        let others = |a: &Account| a.addresses.iter().any(|o| same_address(&o.email, email));
        (self.accounts.iter()).any(|a| same_address(&a.email, email) || others(a))
    }
}

fn db_error(e: anyhow::Error) -> SiftError {
    SiftError::app("db", e.to_string(), false)
}

fn is_calendar(mime: &str, name: Option<&str>) -> bool {
    let mime = mime.to_ascii_lowercase();
    mime.starts_with("text/calendar")
        || mime == "application/ics"
        || name.is_some_and(|n| n.to_ascii_lowercase().ends_with(".ics"))
}

/// The invitation in a message, downloaded if it has to be.
async fn load(state: &AppState, message: &MessageRef) -> Result<Option<Invite>, SiftError> {
    let mut files: Vec<AttachmentRecord> = state
        .db
        .attachments_records(message)
        .await
        .map_err(db_error)?
        .into_iter()
        .filter(|a| is_calendar(&a.mime, a.filename.as_deref()))
        .filter(|a| a.size <= MAX_BYTES as i64)
        .take(6)
        .collect();
    // Of the same invitation twice, the part meant for calendars comes first.
    files.sort_by_key(|a| !a.mime.to_ascii_lowercase().starts_with("text/calendar"));
    let mut plain = None;
    let mut failure = None;
    for file in files {
        let stored = crate::attachments::stored_bytes(&state.db, message, &file.id).await?;
        let bytes = match stored {
            Some((bytes, _)) => bytes,
            None => {
                let provider = match state.provider_for(&message.account_id).await {
                    Ok(provider) => provider,
                    Err(e) => {
                        failure = Some(e);
                        continue;
                    }
                };
                match crate::attachments::resolve_bytes(&state.db, &*provider, message, &file.id)
                    .await
                {
                    Ok((bytes, _)) => bytes,
                    Err(e) => {
                        failure = Some(e);
                        continue;
                    }
                }
            }
        };
        match Invite::read(&bytes) {
            Some(invite) if invite.kind != Kind::Event => return Ok(Some(invite)),
            found => plain = plain.or(found),
        }
    }
    match (plain, failure) {
        (None, Some(e)) => Err(e),
        (plain, _) => Ok(plain),
    }
}

async fn reader(db: &Db, message: &MessageRef) -> Result<Option<Reader>, SiftError> {
    let accounts = db.accounts_list().await.map_err(db_error)?;
    let Some(account) = accounts.iter().position(|a| a.id == message.account_id) else {
        return Ok(None);
    };
    let (a, id) = (message.account_id.clone(), message.message_id.clone());
    let row: Option<(String, bool)> = db
        .read(move |c| {
            use rusqlite::OptionalExtension;
            Ok(c.query_row(
                "SELECT COALESCE(from_email,''), is_sent_by_me FROM messages WHERE account_id=? AND id=?",
                params![a, id],
                |r| Ok((r.get(0)?, r.get::<_, i64>(1)? != 0)),
            )
            .optional()?)
        })
        .await
        .map_err(db_error)?;
    Ok(row.map(|(from, sent_by_me)| Reader {
        accounts,
        account,
        from,
        sent_by_me,
    }))
}

/// The same event in other messages that are on this computer.
async fn related(
    db: &Db,
    message: &MessageRef,
    from: &str,
    title: &str,
    uid: &str,
) -> Result<Vec<(String, Invite)>, SiftError> {
    if uid.is_empty() {
        return Ok(vec![]);
    }
    let escape = |t: &str| {
        t.replace('\\', "\\\\")
            .replace('%', "\\%")
            .replace('_', "\\_")
    };
    let like = match title.trim() {
        "" => String::new(),
        title => format!("%{}%", escape(title)),
    };
    let (account, id, from) = (
        message.account_id.clone(),
        message.message_id.clone(),
        from.to_string(),
    );
    let files: Vec<(String, Vec<u8>)> = db
        .read(move |c| {
            let mut s = c.prepare(&format!(
                "SELECT coalesce(m.from_email,''), a.data_z FROM messages m JOIN attachments a ON a.account_id=m.account_id AND a.message_id=m.id
                 WHERE m.account_id=?1 AND m.id<>?2 AND m.is_draft=0 AND a.data_z IS NOT NULL
                   AND (lower(a.mime) LIKE 'text/calendar%' OR lower(a.mime)='application/ics' OR lower(a.filename) LIKE '%.ics')
                   AND (m.from_email=?3 OR m.subject LIKE ?4 ESCAPE '\\')
                 ORDER BY m.internal_date DESC LIMIT {MAX_RELATED}"
            ))?;
            let rows = s.query_map(params![account, id, from, like], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })?;
            Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
        })
        .await
        .map_err(db_error)?;
    Ok(files
        .into_iter()
        .filter_map(|(from, z)| Some((from, zstd::decode_all(z.as_slice()).ok()?)))
        .filter_map(|(from, bytes)| Some((from, Invite::read(&bytes)?)))
        .filter(|(_, i)| i.event.uid == uid)
        .collect())
}

/// Everything known about the invitation in a message. None when it has none.
async fn look(
    state: &AppState,
    message: &MessageRef,
    user: Tz,
) -> Result<Option<(Invite, Reader, Invitation)>, SiftError> {
    let Some(invite) = load(state, message).await? else {
        return Ok(None);
    };
    let Some(reader) = reader(&state.db, message).await? else {
        return Ok(None);
    };
    let event = &invite.event;
    // Only the organizer can change it: a guest who knows its identity, or
    // anybody it was passed on to, must not be able to silence the real one.
    // A file can claim any organizer, so who sent it counts as well: calendars
    // write from the organizer's address or from one of their own.
    let organizer = |e: &Event| e.organizer.clone().unwrap_or_default().email.to_lowercase();
    let theirs = organizer(event);
    let related: Vec<Invite> = related(&state.db, message, &reader.from, &event.title, &event.uid)
        .await?
        .into_iter()
        .filter(|(from, i)| {
            let from = from.to_lowercase();
            organizer(&i.event) == theirs && (from == theirs || from == reader.from.to_lowercase())
        })
        .map(|(_, i)| i)
        .collect();
    let given = match reader.invited(event) {
        Some(Invited { account, .. }) => {
            store::answer(&state.db, &account.id, &event.uid, &invite.occurrence()).await?
        }
        None => None,
    };
    let card = card(&invite, &reader, &related, given, crate::db::now_ms(), user);
    Ok(Some((invite, reader, card)))
}

pub async fn get(
    state: &AppState,
    message: &MessageRef,
    user: Tz,
) -> Result<Option<Invitation>, SiftError> {
    Ok(look(state, message, user).await?.map(|(_, _, card)| card))
}

fn card(
    invite: &Invite,
    reader: &Reader,
    related: &[Invite],
    given: Option<store::Given>,
    now: i64,
    user: Tz,
) -> Invitation {
    let event = &invite.event;
    let occurrence = invite.occurrence();
    let asks = |i: &&Invite| matches!(i.kind, Kind::Request | Kind::Cancel);
    // A change to the whole series also replaces what was said about one day.
    let outdated = matches!(invite.kind, Kind::Request | Kind::Cancel)
        && (related.iter().filter(asks))
            .filter(|i| i.occurrence() == occurrence || i.occurrence().is_empty())
            .any(|i| i.version() > invite.version());
    let previous = related
        .iter()
        .filter(|i| i.kind == Kind::Request && i.occurrence() == occurrence)
        .filter(|i| i.version() < invite.version())
        .max_by_key(|i| i.version());
    let when = Times::of(event.span(user), user);
    let before = previous.and_then(|p| {
        let then = Times::of(p.event.span(user), user);
        let before = Before {
            when: (then != when).then_some(then),
            location: (p.event.location != event.location).then(|| p.event.location.clone()),
        };
        (before.when.is_some() || before.location.is_some()).then_some(before)
    });
    let theirs = event
        .start
        .zone
        .place()
        .filter(|_| !event.start.whole_day)
        .and_then(|place| {
            let clock = |ms| event.start.zone.local(ms, user);
            let here = Zone::Named(user).local(when.start, user);
            (clock(when.start) != here).then(|| Theirs {
                place,
                start: clock(when.start).format("%Y-%m-%dT%H:%M").to_string(),
                end: clock(when.end).format("%Y-%m-%dT%H:%M").to_string(),
            })
        });

    let mine =
        reader.sent_by_me || (event.organizer.as_ref()).is_some_and(|o| reader.is_me(&o.email));
    let invited = reader.invited(event).filter(|_| !mine);
    let listed = invited
        .as_ref()
        .and_then(|i| i.person)
        .map(|p| p.answer)
        .unwrap_or_default();
    let given_now = given.filter(|g| g.sequence >= event.sequence);
    let given_before = given.filter(|g| g.sequence < event.sequence);
    // What was said from here counts first. An organizer who keeps an answer
    // through a change says so in the new version.
    let answer = given_now.map(|g| g.answer).unwrap_or(listed);
    let over = event.rule.is_none() && event.also.is_empty() && when.end.max(when.start) < now;
    Invitation {
        kind: invite.kind,
        changed: invite.kind == Kind::Request && (event.sequence > 0 || before.is_some()),
        outdated,
        title: event.title.clone(),
        theirs,
        repeats: (event.rule.as_ref()).map(|r| r.describe(event.start.local.date())),
        single: event.replaces.is_some(),
        location: event.location.clone(),
        join: event.link.as_ref().map(Join::of),
        organizer: event.organizer.clone(),
        mine,
        people: event.people.clone(),
        others: invite.others,
        before,
        invited: (invited.as_ref())
            .map(|i| i.person.map_or(i.address, |p| p.email.as_str()).to_string()),
        can_answer: invite.kind == Kind::Request
            && !outdated
            && !over
            && !event.uid.is_empty()
            && invited.is_some()
            && organizer(event).is_ok(),
        answer,
        delivery: given_now.and_then(|g| g.delivery),
        earlier: match answer {
            Answer::None => given_before.map(|g| g.answer).unwrap_or_default(),
            _ => Answer::None,
        },
        when,
    }
}

/// Who gets the answer, as an address mail can be sent to.
fn organizer(event: &Event) -> Result<outgoing::Mailbox, SiftError> {
    let person = event.organizer.clone().unwrap_or_default();
    outgoing::parse_mailbox(
        "The organizer",
        &Address {
            n: Some(person.name),
            e: person.email,
            me: None,
        },
    )
}

/// The file that tells the organizer's calendar.
fn reply(
    invite: &Invite,
    me: &Identity,
    listed: Option<&Person>,
    answer: Answer,
    now: i64,
) -> String {
    let source = &invite.source;
    // Times are repeated exactly as they came: a calendar finds the right day
    // of a series by comparing them.
    let copied = |name: &str| source.get(name).cloned();
    let zone_of = |p: &Property| p.param("TZID").map(str::to_string);
    let times: Vec<Property> = ["RECURRENCE-ID", "DTSTART", "DTEND", "DURATION", "RRULE"]
        .into_iter()
        .filter_map(copied)
        .collect();
    let used: Vec<String> = times.iter().filter_map(zone_of).collect();
    let stamp = chrono::DateTime::from_timestamp_millis(now)
        .unwrap_or_default()
        .format("%Y%m%dT%H%M%SZ")
        .to_string();
    let person = |name: &str, cn: &str, value: String| Property {
        name: name.into(),
        params: match cn {
            "" => vec![],
            cn => vec![("CN".into(), cn.to_string())],
        },
        value,
    };
    let my_name = (me.display_name.clone())
        .filter(|n| !n.trim().is_empty())
        .or_else(|| listed.map(|p| p.name.clone()))
        .unwrap_or_default();
    let my_address = listed.map_or(me.email.as_str(), |p| p.email.as_str());
    let mut attendee = person("ATTENDEE", &my_name, format!("mailto:{my_address}"));
    attendee
        .params
        .insert(0, ("PARTSTAT".into(), answer.as_ics().into()));

    let mut properties: Vec<Property> = copied("UID").into_iter().collect();
    properties.push(Property::new("SEQUENCE", invite.event.sequence.to_string()));
    properties.push(Property::new("DTSTAMP", stamp));
    properties.extend(times);
    properties.push(Property::new("SUMMARY", ics::escaped(&invite.event.title)));
    let to = invite.event.organizer.clone().unwrap_or_default();
    properties.push(person(
        "ORGANIZER",
        &to.name,
        format!("mailto:{}", to.email),
    ));
    properties.push(attendee);
    let calendar = Component {
        name: "VCALENDAR".into(),
        properties: vec![
            Property::new(
                "PRODID",
                concat!("-//Sift//Sift ", env!("CARGO_PKG_VERSION"), "//EN"),
            ),
            Property::new("VERSION", "2.0"),
            Property::new("METHOD", "REPLY"),
        ],
        children: (invite.zones.iter())
            .filter(|z| z.get("TZID").is_some_and(|id| used.contains(&id.value)))
            .cloned()
            .chain([Component {
                name: "VEVENT".into(),
                properties,
                children: vec![],
            }])
            .collect(),
    };
    let mut out = String::new();
    calendar.write(&mut out);
    out
}

/// The same in words, for people and for programs without a calendar.
fn words(invite: &Invite, name: &str, answer: Answer, user: Tz) -> (String, String) {
    let event = &invite.event;
    let title = match event.title.as_str() {
        "" => "the event",
        title => title,
    };
    let (subject, did) = match answer {
        Answer::Accepted => ("Accepted", "accepted"),
        Answer::Declined => ("Declined", "declined"),
        _ => ("Maybe", "might come to"),
    };
    let local = event.start.local;
    let zone = event.start.zone.place().or_else(|| match event.start.zone {
        Zone::Utc => Some("UTC".into()),
        Zone::Floating => Zone::Named(user).place(),
        _ => None,
    });
    let when = match (event.start.whole_day, zone) {
        (true, _) => local.format("%A %-d %B %Y").to_string(),
        (_, Some(zone)) => format!("{} ({zone})", local.format("%A %-d %B %Y, %H:%M")),
        _ => local.format("%A %-d %B %Y, %H:%M").to_string(),
    };
    (
        format!("{subject}: {title}"),
        format!("{name} {did} “{title}”.\n{when}"),
    )
}

/// Send the user's answer to the organizer, through the outbox like any other
/// message, with the same time to take it back.
pub async fn answer(
    state: &AppState,
    message: &MessageRef,
    answer: Answer,
    user: Tz,
) -> Result<(SendHandle, Invitation), SiftError> {
    let refused = |text: &str| SiftError::app("invitation", text, false);
    if answer == Answer::None {
        return Err(refused("Choose an answer first."));
    }
    let Some((invite, reader, card)) = look(state, message, user).await? else {
        return Err(SiftError::NotFound("invitation".into()));
    };
    if card.outdated {
        return Err(refused(
            "A newer message changed this invitation. Answer that one.",
        ));
    }
    let Some(asked) = reader.invited(&invite.event).filter(|_| card.can_answer) else {
        return Err(refused("There is nothing to answer here."));
    };
    let Invited {
        account, address, ..
    } = asked;
    crate::addresses::check(&state.db, &account.id, address).await?;
    let to = organizer(&invite.event)?;
    // Changing an answer that has not left yet replaces it.
    let occurrence = invite.occurrence();
    if let Some(given) =
        store::answer(&state.db, &account.id, &invite.event.uid, &occurrence).await?
    {
        match given.delivery {
            Some(Delivery::Waiting) => {
                take_back(state, given.op_id).await?;
            }
            // Trying that one again later would send the old answer last.
            Some(Delivery::Failed) => {
                if let Some(draft) = store::drop_failed(&state.db, given.op_id).await? {
                    forget_draft(state, &draft).await?;
                }
            }
            None => {}
        }
    }

    let identity = account.identity(Some(address));
    let name = (identity.display_name.clone())
        .filter(|n| !n.trim().is_empty())
        .unwrap_or(identity.email.clone());
    let now = crate::db::now_ms();
    let file = reply(&invite, &identity, asked.person, answer, now);
    let (subject, text) = words(&invite, &name, answer, user);
    let html = format!("<p>{}</p>", html_escape(&text).replace('\n', "<br>"));

    // The draft keeps the file as an attachment, so an answer that could not
    // be sent and is opened as a draft is still an answer.
    let local_id = uuid::Uuid::now_v7().to_string();
    let dir = outgoing::draft_send_dir(&state.data_dir, &local_id);
    let path = outgoing::write_raw(&dir, "invite.ics", file.as_bytes())?;
    let own_mail = account.id == message.account_id;
    let draft = state
        .db
        .drafts_upsert(
            &Draft {
                local_id,
                account_id: account.id.clone(),
                from_email: Some(identity.email.clone()),
                in_reply_to_message_id: own_mail.then(|| message.message_id.clone()),
                to_json: vec![Address {
                    n: to.name.clone(),
                    e: to.email.clone(),
                    me: None,
                }],
                subject: subject.clone(),
                body_html: html.clone(),
                attachments_json: vec![AttachmentRef {
                    name: "invite.ics".into(),
                    mime: "text/calendar; method=REPLY; charset=UTF-8".into(),
                    size: file.len() as i64,
                    path: path.to_string_lossy().into_owned(),
                    gmail: None,
                }],
                ..Default::default()
            },
            None,
        )
        .await
        .map_err(db_error)?;
    let rfc_message_id = outgoing::generated_message_id(&identity.email);
    let raw = message_bytes(&Outgoing {
        from: &identity,
        to: &to,
        subject: &subject,
        text: &text,
        html: &html,
        file: &file,
        id: &rfc_message_id,
        parent: draft.parent_rfc_message_id.as_deref(),
        references: &draft.references_json,
        now,
    })?;
    let path = outgoing::write_raw(&dir, &outgoing::raw_file_name(&rfc_message_id), &raw)?;
    let delay = (state.db.settings_get().await.map_err(db_error)?).undo_send_delay;
    let leaves = now + delay.clamp(0, MAX_UNDO) * 1000;
    let handle = state
        .db
        .drafts_enqueue_send(
            &PreparedSend {
                raw_path: path.to_string_lossy().into_owned(),
                raw_size: raw.len() as i64,
                account_id: account.id.clone(),
                from: identity.email.clone(),
                envelope_recipients: vec![to.email.clone()],
                bcc_recipients: vec![],
                rfc_message_id,
                draft_id: draft.local_id.clone(),
                revision: draft.revision,
                // Its own subject, so its own conversation.
                thread_id: None,
            },
            &crate::db::drafts::SendSchedule::now(leaves),
            false,
        )
        .await
        .map_err(db_error)?;
    store::remember_answer(
        &state.db,
        store::NewAnswer {
            account_id: account.id.clone(),
            uid: invite.event.uid.clone(),
            occurrence,
            sequence: invite.event.sequence,
            answer,
            op_id: handle.op_id,
        },
    )
    .await?;
    state.kick_outbox(&account.id).await;
    let card = get(state, message, user)
        .await?
        .ok_or_else(|| SiftError::NotFound("invitation".into()))?;
    Ok((handle, card))
}

/// Cancel an answer that has not left yet. Nothing is kept of it.
pub async fn take_back(state: &AppState, op_id: i64) -> Result<bool, SiftError> {
    let cancelled = (state.db.drafts_cancel_send(op_id).await).map_err(db_error)?;
    let Some(draft) = cancelled else {
        return Ok(false);
    };
    forget_draft(state, &draft.local_id).await?;
    state.kick_outbox(&draft.account_id).await;
    Ok(true)
}

async fn forget_draft(state: &AppState, local_id: &str) -> Result<(), SiftError> {
    state.db.drafts_delete(local_id).await.map_err(db_error)?;
    let dir = outgoing::draft_send_dir(&state.data_dir, local_id);
    let _ = tokio::fs::remove_dir_all(dir).await;
    Ok(())
}

struct Outgoing<'a> {
    from: &'a Identity,
    to: &'a outgoing::Mailbox,
    subject: &'a str,
    text: &'a str,
    html: &'a str,
    file: &'a str,
    id: &'a str,
    parent: Option<&'a str>,
    references: &'a [String],
    now: i64,
}

/// RFC 6047: the answer is an alternative form of the text, so calendars read
/// it and everybody else sees a sentence.
fn message_bytes(m: &Outgoing) -> Result<Vec<u8>, SiftError> {
    use mail_builder::headers::{
        address::Address, content_type::ContentType, date::Date, message_id::MessageId,
    };
    let address = |name: Option<&str>, email: &str| match name.filter(|n| !n.is_empty()) {
        Some(name) => Address::from((name.to_string(), email.to_string())),
        None => Address::from(email.to_string()),
    };
    outgoing::reject_header_injection("Subject", m.subject)?;
    let mut builder = mail_builder::MessageBuilder::new()
        .from(address(m.from.display_name.as_deref(), &m.from.email))
        .to(address(m.to.name.as_deref(), &m.to.email))
        .subject(m.subject)
        .message_id(MessageId::new(outgoing::bare_message_id(m.id)))
        .date(Date::new(m.now / 1000));
    if let Some(parent) = m.parent {
        builder = builder.in_reply_to(MessageId::new(outgoing::bare_message_id(parent)));
    }
    if !m.references.is_empty() {
        let ids: Vec<&str> = (m.references.iter())
            .map(|r| outgoing::bare_message_id(r))
            .collect();
        builder = builder.references(MessageId::from(ids));
    }
    builder
        .body(MimePart::new(
            "multipart/alternative",
            vec![
                MimePart::new("text/plain", m.text),
                MimePart::new("text/html", m.html),
                MimePart::new(
                    ContentType::new("text/calendar")
                        .attribute("method", "REPLY")
                        .attribute("charset", "utf-8"),
                    m.file,
                ),
            ],
        ))
        .write_to_vec()
        .map_err(|e| SiftError::app("mime", format!("could not write the answer: {e}"), false))
}

fn html_escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

#[cfg(test)]
mod tests;
