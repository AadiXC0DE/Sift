//! What a model is asked about meetings: getting ready for one, and drafting
//! a message that proposes a time.

use super::*;
use crate::calendar::event::{same_address, Person};
use crate::calendar::{feed, slots, user_zone, AgendaEvent};
use chrono_tz::Tz;

/// Who is looked up for one meeting, and how much of their mail is read.
const MAX_PEOPLE: usize = 8;
const MAX_THREADS_EACH: usize = 3;
const MAX_THREADS: usize = 10;
const MESSAGES_EACH: usize = 4;

/// Which event, as the agenda knows it.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EventRef {
    pub calendar_id: String,
    pub uid: String,
    pub start: i64,
    pub timezone: String,
}

/// The free times for a draft, when the user's words ask for them.
pub(super) async fn free_times(
    state: &AppState,
    wish: &str,
) -> Result<Option<serde_json::Value>, SiftError> {
    if !slots::wants_times(wish) {
        return Ok(None);
    }
    let user = crate::calendar::system_zone();
    // A draft without times is better than one with wrong times.
    let free = feed::free_time(&state.db, None, user)
        .await
        .unwrap_or_default();
    Ok(free
        .filter(|days| !days.is_empty())
        .map(|days| slots::as_data(&days, user)))
}

/// When the user is taken in the coming days, for an answer to somebody who
/// names a time. None without a calendar that is up to date.
pub(super) async fn taken(state: &AppState, asked: &str) -> Option<serde_json::Value> {
    if !slots::names_a_time(asked) {
        return None;
    }
    let user = crate::calendar::system_zone();
    let busy = feed::busy_time(&state.db, user).await.ok()??;
    Some(slots::taken_as_data(&busy, crate::db::now_ms(), user))
}

/// The next meeting with the person a text is for.
pub(super) async fn next_meeting(state: &AppState, email: &str) -> Option<serde_json::Value> {
    let user = crate::calendar::system_zone();
    let next = crate::people::meeting_with(&state.db, email, user)
        .await
        .ok()??;
    Some(json!({ "title": next.title, "when": mail::local_date(next.when.start) }))
}

impl Runner<'_> {
    /// What is open with the people in a meeting. The searches are Sift's own:
    /// recent mail with each address, and nothing the event asks for.
    pub(super) async fn prepare(
        &self,
        account_ids: &[String],
        event: &EventRef,
    ) -> Result<Output, SiftError> {
        let accounts = self.allowed(account_ids)?;
        let user = user_zone(&event.timezone);
        let event = feed::event(
            &self.state.db,
            &event.calendar_id,
            &event.uid,
            event.start,
            user,
        )
        .await?
        .ok_or_else(|| SiftError::NotFound("event".into()))?;
        let all = self.state.db.accounts_list().await;
        let mine = all.map_err(|e| SiftError::app("db", e.to_string(), false))?;
        let everyone = || event.organizer.iter().chain(&event.people);
        let is = |account: &crate::dto::Account, p: &Person| {
            let mut others = account.addresses.iter().map(|a| &a.email);
            same_address(&p.email, &account.email) || others.any(|a| same_address(&p.email, a))
        };
        // A meeting of an account that is off belongs to that account.
        for account in &mine {
            if everyone().any(|p| is(account, p)) {
                self.config.check_account(&account.id)?;
            }
        }
        let mut people: Vec<&Person> = vec![];
        for person in everyone() {
            let is_me = mine.iter().any(|a| is(a, person));
            let known = people.iter().any(|p| same_address(&p.email, &person.email));
            if !is_me && !known && person.email.contains('@') {
                people.push(person);
            }
        }
        people.truncate(MAX_PEOPLE);
        if people.is_empty() {
            return Ok(Output::text(
                "Nobody else is on this event, so there is no mail to look at.".into(),
            ));
        }

        let mut threads: Vec<Vec<(String, String)>> = vec![];
        for person in &people {
            threads.push(
                mail::recent_with(&self.state.db, &accounts, &person.email, MAX_THREADS_EACH)
                    .await?,
            );
        }
        // One from each person before a second from anybody.
        let mut chosen: Vec<(String, String)> = vec![];
        for turn in 0..MAX_THREADS_EACH {
            for thread in threads.iter().filter_map(|t| t.get(turn)) {
                if chosen.len() < MAX_THREADS && !chosen.contains(thread) {
                    chosen.push(thread.clone());
                }
            }
        }
        let mut found = vec![];
        for (account, thread) in &chosen {
            let mail = mail::conversation(self.state, account, thread).await?;
            let (messages, _) = mail::fit(mail, self.budget() / chosen.len());
            let skip = messages.len().saturating_sub(MESSAGES_EACH);
            found.extend(messages.into_iter().skip(skip));
        }
        if found.is_empty() {
            return Ok(Output::text(
                "There is no mail with these people from the last three months.".into(),
            ));
        }
        let (sources, messages) = numbered(&found);
        (self.on_event)(Event::Sources {
            sources: sources.clone(),
        });
        let data = json!({
            "me": self.me(&accounts[0]).await?,
            "today": mail::local_date(crate::db::now_ms()),
            "event": event_data(&event, &people, user),
            "messages": messages,
        });
        let mut output = self.text(prompt::prepare(), data, false).await?;
        let cited = cited(&output.text);
        output.sources = sources
            .into_iter()
            .filter(|s| cited.contains(&s.n))
            .collect();
        Ok(output)
    }
}

fn event_data(event: &AgendaEvent, people: &[&Person], user: Tz) -> serde_json::Value {
    let zone = crate::calendar::zone::Zone::Named(user);
    let clock = |ms| zone.local(ms, user);
    let when = if event.when.all_day {
        clock(event.when.start).format("%a %Y-%m-%d").to_string()
    } else {
        format!(
            "{} to {}",
            clock(event.when.start).format("%a %Y-%m-%d %H:%M"),
            clock(event.when.end).format("%H:%M")
        )
    };
    let people: Vec<String> = people
        .iter()
        .map(|p| match p.name.as_str() {
            "" => p.email.clone(),
            name => format!("{name} <{}>", p.email),
        })
        .collect();
    json!({
        "title": event.title,
        "when": when,
        "place": event.location,
        "people": people,
        "notes": clip(&event.description, 3_000),
    })
}
