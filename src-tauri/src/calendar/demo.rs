//! The calendar and the invitations of the demo mailbox. They are written as
//! calendar files and read like any other, so the demo shows what Sift does.

use super::event::Answer;
use super::feed;
use super::ics::{escaped, Component, Property};
use crate::db::{attachments::AttPut, Db};
use crate::errors::SiftError;
use chrono::{Datelike, Days, Duration, Local, NaiveDate, NaiveDateTime, NaiveTime};
use serde::Deserialize;
use std::collections::HashMap;

#[derive(Deserialize)]
struct Demo {
    events: Vec<DemoEvent>,
    /// By the id of the message that carries it.
    invitations: HashMap<String, DemoEvent>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct DemoEvent {
    id: Option<String>,
    version: i64,
    /// Days from today, or days from today without weekends.
    day: Option<u64>,
    workday: Option<u64>,
    /// Without a start it lasts whole `days`.
    start: Option<String>,
    minutes: i64,
    days: u64,
    zone: Option<String>,
    repeats: Option<String>,
    title: String,
    place: String,
    link: String,
    notes: String,
    tentative: bool,
    organizer: Option<(String, String)>,
    people: Vec<(String, String, Answer)>,
}

fn demo() -> Result<Demo, SiftError> {
    Ok(serde_json::from_str(include_str!(
        "../../assets/demo-calendar.json"
    ))?)
}

impl DemoEvent {
    fn date(&self, today: NaiveDate) -> NaiveDate {
        let Some(mut left) = self.workday else {
            return today + Days::new(self.day.unwrap_or(0));
        };
        let mut day = today;
        loop {
            if day.weekday().number_from_monday() <= 5 {
                if left == 0 {
                    return day;
                }
                left -= 1;
            }
            day = day + Days::new(1);
        }
    }

    fn write(&self, uid: &str, today: NaiveDate) -> Component {
        let date = self.date(today);
        let text = |name: &str, value: &str| Property::new(name, escaped(value));
        let time = |name: &str, at: NaiveDateTime| Property {
            name: name.into(),
            params: (self.zone.iter())
                .map(|z| ("TZID".to_string(), z.clone()))
                .collect(),
            value: at.format("%Y%m%dT%H%M%S").to_string(),
        };
        let person = |name: &str, (who, email): (&str, &str), answer: Option<Answer>| Property {
            name: name.into(),
            params: [("CN".to_string(), who.to_string())]
                .into_iter()
                .chain(answer.map(|a| ("PARTSTAT".to_string(), a.as_ics().to_string())))
                .collect(),
            value: format!("mailto:{email}"),
        };
        let mut properties = vec![
            Property::new("UID", uid),
            Property::new("SEQUENCE", self.version.to_string()),
            Property::new("DTSTAMP", format!("2026010{}T080000Z", self.version + 1)),
            text("SUMMARY", &self.title),
            text("LOCATION", &self.place),
            text("DESCRIPTION", &self.notes),
            Property::new(
                "STATUS",
                if self.tentative {
                    "TENTATIVE"
                } else {
                    "CONFIRMED"
                },
            ),
        ];
        if !self.link.is_empty() {
            properties.push(Property::new("URL", self.link.clone()));
        }
        match self
            .start
            .as_deref()
            .map(|s| NaiveTime::parse_from_str(s, "%H:%M"))
        {
            Some(Ok(start)) => {
                let at = date.and_time(start);
                properties.push(time("DTSTART", at));
                properties.push(time("DTEND", at + Duration::minutes(self.minutes)));
            }
            _ => {
                let day = |d: NaiveDate| d.format("%Y%m%d").to_string();
                properties.push(Property::new("DTSTART", day(date)));
                properties.push(Property::new(
                    "DTEND",
                    day(date + Days::new(self.days.max(1))),
                ));
                properties.push(Property::new("TRANSP", "TRANSPARENT"));
            }
        }
        if self.repeats.as_deref() == Some("weekdays") {
            properties.push(Property::new("RRULE", "FREQ=WEEKLY;BYDAY=MO,TU,WE,TH,FR"));
        }
        if let Some((name, email)) = &self.organizer {
            properties.push(person("ORGANIZER", (name, email), None));
        }
        for (name, email, answer) in &self.people {
            properties.push(person("ATTENDEE", (name, email), Some(*answer)));
        }
        Component {
            name: "VEVENT".into(),
            properties,
            children: vec![],
        }
    }
}

fn file(method: Option<&str>, children: Vec<Component>) -> String {
    let mut out = String::new();
    Component {
        name: "VCALENDAR".into(),
        properties: [Property::new("VERSION", "2.0")]
            .into_iter()
            .chain(method.map(|m| Property::new("METHOD", m)))
            .collect(),
        children,
    }
    .write(&mut out);
    out
}

pub async fn seed(db: &Db) -> Result<(), SiftError> {
    let today = Local::now().date_naive();
    let events = (demo()?.events.iter().enumerate())
        .map(|(i, e)| e.write(&format!("demo-{i}"), today))
        .collect();
    let text = super::ics::unfold(file(None, events).as_bytes());
    feed::add_demo(db, text).await
}

/// The invitation a demo message carries, as Outlook would attach it.
pub fn invitation(account_id: &str, message_id: &str) -> Result<Option<AttPut>, SiftError> {
    let Some(event) = demo()?.invitations.remove(message_id) else {
        return Ok(None);
    };
    let uid = event.id.clone().unwrap_or_else(|| message_id.to_string());
    let today = Local::now().date_naive();
    let data = file(Some("REQUEST"), vec![event.write(&uid, today)]).into_bytes();
    Ok(Some(AttPut {
        id: format!("{message_id}-invite"),
        account_id: account_id.into(),
        message_id: message_id.into(),
        gmail_att_id: None,
        part_id: "invite".into(),
        filename: None,
        mime: "text/calendar".into(),
        size: data.len() as i64,
        content_id: None,
        is_inline: true,
        data: Some(data),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app_state::AppState;
    use crate::calendar::invite;
    use crate::dto::MessageRef;

    #[tokio::test]
    async fn the_demo_has_a_week_and_an_invitation_that_changed() {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(dir.path()).unwrap();
        crate::demo::seed(&db).await.unwrap();
        let now = crate::db::now_ms();
        let user = chrono_tz::Europe::Stockholm;
        let week = feed::agenda(&db, now - 86_400_000, now + 7 * 86_400_000, user)
            .await
            .unwrap();
        assert!(week.len() > 10, "{}", week.len());
        assert!(week.iter().any(|e| e.join.is_some() && e.repeats.is_some()));
        assert!(week.iter().any(|e| e.when.all_day));

        let work = db.accounts_list().await.unwrap()[0].id.clone();
        let state = AppState::new(db, dir.path().to_path_buf());
        let card = |id: &str| {
            let message = MessageRef::new(work.clone(), id);
            let state = &state;
            async move { invite::get(state, &message, user).await.unwrap().unwrap() }
        };
        let planning = card("w-invite-1").await;
        assert!(planning.can_answer && !planning.changed);
        assert_eq!(planning.join.unwrap().service, "Google Meet");
        let moved = card("w-kickoff-2").await;
        assert!(moved.changed && moved.before.unwrap().when.is_some());
        assert_eq!(moved.theirs.unwrap().place, "London");
        assert!(card("w-kickoff-1").await.outdated);
    }
}
