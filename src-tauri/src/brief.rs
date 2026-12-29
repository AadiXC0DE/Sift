//! One notification a day, at a time the user chose: what waits for them, who
//! wrote, what is due or arrives, and what is first in their calendar. Worked
//! out here, without AI.

use crate::app_state::AppState;
use crate::at_hand;
use crate::calendar::{self, event::Answer, AgendaEvent};
use crate::db::{now_ms, Db};
use crate::dto::Settings;
use crate::errors::SiftError;
use chrono::{DateTime, Datelike, Days, Local, NaiveTime, Timelike, Weekday};
use std::time::Duration;
use tauri::{AppHandle, Manager};
use tauri_plugin_notification::NotificationExt;

const LAST: &str = "brief_last";
const LOOK: Duration = Duration::from_secs(30);
/// A computer that was asleep then may still show it, but not in the evening.
const LATE_MINUTES: u32 = 180;

/// Whether it is time: `last` is the day it was shown last.
fn due(now: DateTime<Local>, settings: &Settings, last: Option<&str>) -> bool {
    let weekend = matches!(now.weekday(), Weekday::Sat | Weekday::Sun);
    let wanted = match settings.brief.as_str() {
        "daily" => true,
        "weekdays" => !weekend,
        _ => false,
    };
    let Ok(at) = NaiveTime::parse_from_str(&settings.brief_at, "%H:%M") else {
        return false;
    };
    let minutes = |hour: u32, minute: u32| hour * 60 + minute;
    let (now_is, at_is) = (
        minutes(now.hour(), now.minute()),
        minutes(at.hour(), at.minute()),
    );
    // After a pause it still comes, when it is not too late for it.
    wanted
        && settings.notifications_paused_until <= now.timestamp_millis()
        && (at_is..at_is + LATE_MINUTES).contains(&now_is)
        && last != Some(now.date_naive().to_string().as_str())
}

/// More than this and nobody reads it.
const SENTENCES: usize = 3;

/// What it says, or nothing on a day without mail and meetings.
fn text(
    waiting: i64,
    people: i64,
    today: Option<String>,
    events: &[AgendaEvent],
    hide: bool,
) -> Option<String> {
    let many = |n: i64, one: &str, more: &str| match n {
        1 => format!("1 {one}"),
        n => format!("{n} {more}"),
    };
    let mut parts = Vec::new();
    if waiting > 0 {
        parts.push(format!(
            "{} for you.",
            many(waiting, "conversation waits", "conversations wait")
        ));
    }
    let unread = parts.len();
    if people > 0 {
        parts.push(format!("{people} unread from people."));
    }
    parts.extend(today);
    let mut meetings: Vec<_> = events
        .iter()
        .filter(|e| !e.when.all_day && !matches!(e.answer, Some(Answer::Declined)))
        .collect();
    meetings.sort_by_key(|e| e.when.start);
    if let Some(first) = meetings.first() {
        let time = DateTime::from_timestamp_millis(first.when.start)?
            .with_timezone(&Local)
            .format("%H:%M");
        parts.push(match (meetings.len(), hide) {
            (1, true) => format!("One meeting, at {time}."),
            (1, false) => format!("One meeting, at {time}: {}.", first.title),
            (n, true) => format!("{n} meetings, the first at {time}."),
            (n, false) => format!("{n} meetings, the first at {time}: {}.", first.title),
        });
    }
    // The app shows how much is unread. What happens today can't wait.
    if parts.len() > SENTENCES {
        parts.remove(unread);
    }
    (!parts.is_empty()).then(|| parts.join(" "))
}

async fn compose(db: &Db, settings: &Settings) -> Result<Option<String>, SiftError> {
    let db_error = |e: anyhow::Error| SiftError::app("db", e.to_string(), false);
    let accounts = db.accounts_list().await.map_err(db_error)?;
    let ids: Vec<String> = accounts
        .into_iter()
        .map(|a| a.id)
        .filter(|id| !settings.notifications_muted_accounts.contains(id))
        .collect();
    let waiting = db.split_counts(&ids).await.map_err(db_error)?.waiting;
    let people = unread_from_people(db, ids.clone())
        .await
        .map_err(db_error)?;
    let zone = calendar::system_zone();
    let end = Local::now()
        .date_naive()
        .checked_add_days(Days::new(1))
        .and_then(|d| {
            d.and_time(NaiveTime::MIN)
                .and_local_timezone(Local)
                .earliest()
        })
        .map_or(now_ms(), |d| d.timestamp_millis());
    let events = calendar::feed::agenda(db, now_ms(), end, zone).await?;
    let hide = settings.notifications_hide_subject;
    let mail = at_hand::cards::coming(db, &ids, now_ms(), end, zone).await?;
    let today = at_hand::cards::today_line(&mail, hide);
    Ok(text(waiting, people, today, &events, hide))
}

/// In whichever tab of the inbox they are.
async fn unread_from_people(db: &Db, account_ids: Vec<String>) -> anyhow::Result<i64> {
    if account_ids.is_empty() {
        return Ok(0);
    }
    let sql = format!(
        "SELECT count(*) FROM threads t WHERE t.account_id IN ({}) AND {}          AND t.unread_count>0 AND t.split='people'",
        vec!["?"; account_ids.len()].join(","),
        Db::inbox_condition()
    );
    db.read(move |c| Ok(c.query_row(&sql, rusqlite::params_from_iter(account_ids), |r| r.get(0))?))
        .await
}

async fn look(app: &AppHandle) -> Result<(), SiftError> {
    let db = app.state::<AppState>().db.clone();
    let db_error = |e: anyhow::Error| SiftError::app("db", e.to_string(), false);
    let settings = db.settings_get().await.map_err(db_error)?;
    let last = db.setting_get_raw(LAST).await.map_err(db_error)?;
    let now = Local::now();
    if !due(now, &settings, last.as_deref()) {
        return Ok(());
    }
    // Before it is shown, so that a failure doesn't repeat it every half minute.
    db.setting_set_raw(LAST, &now.date_naive().to_string())
        .await
        .map_err(db_error)?;
    let Some(body) = compose(&db, &settings).await? else {
        return Ok(());
    };
    let mut notice = app.notification().builder().title("Today").body(body);
    if settings.sound != "off" {
        notice = notice.sound("default");
    }
    notice
        .show()
        .map_err(|e| SiftError::app("notification", e.to_string(), false))
}

pub async fn run(app: AppHandle) {
    loop {
        if let Err(e) = look(&app).await {
            log::warn!("brief: {e}");
        }
        tokio::time::sleep(LOOK).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn settings(brief: &str, at: &str) -> Settings {
        Settings {
            brief: brief.into(),
            brief_at: at.into(),
            ..Default::default()
        }
    }

    #[test]
    fn it_comes_once_a_day_and_not_hours_later() {
        // A Friday and a Saturday.
        let at = |day, hour, minute| {
            Local
                .with_ymd_and_hms(2026, 12, day, hour, minute, 0)
                .unwrap()
        };
        let weekdays = settings("weekdays", "08:30");
        assert!(!due(at(25, 8, 29), &weekdays, None));
        assert!(due(at(25, 8, 30), &weekdays, Some("2026-12-24")));
        assert!(!due(at(25, 8, 31), &weekdays, Some("2026-12-25")));
        assert!(due(at(25, 11, 29), &weekdays, None), "the lid was closed");
        assert!(!due(at(25, 11, 30), &weekdays, None));
        assert!(!due(at(26, 9, 0), &weekdays, None));
        assert!(due(at(26, 9, 0), &settings("daily", "08:30"), None));
        assert!(!due(at(25, 9, 0), &settings("off", "08:30"), None));
        let quiet = Settings {
            notifications_paused_until: at(25, 9, 0).timestamp_millis(),
            ..settings("daily", "08:30")
        };
        assert!(!due(at(25, 8, 59), &quiet, None));
        assert!(due(at(25, 9, 0), &quiet, None));
        assert!(!due(at(25, 9, 0), &settings("daily", "late"), None));
    }

    #[test]
    fn it_says_what_there_is_and_nothing_on_an_empty_day() {
        assert_eq!(text(0, 0, None, &[], false), None);
        assert_eq!(
            text(1, 5, None, &[], false).unwrap(),
            "1 conversation waits for you. 5 unread from people."
        );
        let parcel = || Some("A parcel arrives.".to_string());
        assert_eq!(text(0, 0, parcel(), &[], false), parcel());
    }

    #[test]
    fn it_never_grows_longer_than_three_sentences() {
        let start = Local
            .with_ymd_and_hms(2026, 12, 25, 9, 30, 0)
            .unwrap()
            .timestamp_millis();
        let when = calendar::Times {
            start,
            end: start + 1,
            all_day: false,
            first_day: String::new(),
            last_day: String::new(),
        };
        let meeting = AgendaEvent {
            calendar_id: String::new(),
            uid: String::new(),
            title: "Standup".into(),
            when,
            repeats: None,
            location: String::new(),
            join: None,
            description: String::new(),
            organizer: None,
            people: vec![],
            tentative: false,
            answer: None,
        };
        assert_eq!(
            text(2, 5, Some("A parcel arrives.".into()), &[meeting], false).unwrap(),
            "2 conversations wait for you. A parcel arrives. One meeting, at 09:30: Standup."
        );
    }
}
