//! Replies that are there before the user asks, and finishing what they began.

use super::*;
use serde_json::Value;

/// How often a day Sift may prepare replies without being asked.
const MAX_READY_A_DAY: u32 = 50;
const COUNT: &str = "ai_ready_count";

/// One way to answer: what it does, in a few words, and the whole message.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReplyIdea {
    pub label: String,
    pub text: String,
}

/// The message being written, as far as the user has got.
pub(super) struct Writing<'a> {
    pub account_id: &'a str,
    /// The account the conversation is in, which can be another one.
    pub owner: &'a str,
    pub thread_id: Option<&'a str>,
    pub to: &'a [String],
    pub subject: &'a str,
}

impl Runner<'_> {
    /// Everything a model needs to write as the user would.
    pub(super) async fn writing(&self, about: Writing<'_>) -> Result<Value, SiftError> {
        let state = self.state;
        self.config.check_account(about.account_id)?;
        let mut data = json!({
            "me": self.me(about.account_id).await?,
            "to": about.to,
            "subject": about.subject,
            "style": self.config.style,
            "today": mail::local_date(crate::db::now_ms()),
        });
        if let Some(thread) = about.thread_id {
            self.config.check_account(about.owner)?;
            let mail = mail::conversation(state, about.owner, thread).await?;
            if mail.is_empty() {
                return Err(SiftError::NotFound("conversation".into()));
            }
            let (mut messages, omitted) = mail::fit(mail, self.budget());
            self.read_files(&mut messages, files::From::Stored).await?;
            files::share(&mut messages, self.budget());
            data["conversation"] = messages.iter().map(mail::Mail::as_data).collect();
            data["omitted_messages"] = json!(omitted);
        }
        if let Some(person) = about.to.first() {
            let earlier =
                mail::sent_to(&state.db, about.account_id, person, about.thread_id).await?;
            data["earlier_mail"] = earlier.iter().map(|m| clip(&m.text, 1_500)).collect();
        }
        Ok(data)
    }

    /// Two or three ways to answer the newest message, or none when nobody
    /// waits for an answer. This one runs without being asked each time, so
    /// it checks for itself that the user turned it on.
    pub(super) async fn replies(
        &self,
        account_id: &str,
        thread_id: &str,
    ) -> Result<Output, SiftError> {
        self.config.check_account(account_id)?;
        if !self.config.ready_replies {
            return Err(failed("Ready replies are turned off.", false));
        }
        let conversation = mail::read_thread(&self.state.db, account_id, thread_id).await?;
        let Some(newest) = conversation.last().filter(|m| !m.mine) else {
            return Ok(Output::default());
        };
        if !self.count_one().await? {
            return Ok(Output::default());
        }
        let to = [newest.address().to_string()];
        let data = self
            .writing(Writing {
                account_id,
                owner: account_id,
                thread_id: Some(thread_id),
                to: &to,
                subject: &newest.subject,
            })
            .await?;
        #[derive(Deserialize)]
        struct Replies {
            replies: Vec<ReplyIdea>,
        }
        let answer = self
            .request(
                &Request {
                    instructions: prompt::replies(),
                    data,
                    schema: Some(prompt::replies_schema()),
                    quick: true,
                },
                false,
            )
            .await?;
        Ok(Output {
            replies: usable(parse_json::<Replies>(&answer)?.replies),
            ..Default::default()
        })
    }

    /// Whether today's share is not used up, counting this one.
    async fn count_one(&self) -> Result<bool, SiftError> {
        let db_error = |e: anyhow::Error| SiftError::app("db", e.to_string(), false);
        let today = chrono::Local::now().date_naive().to_string();
        let stored = self.state.db.setting_get_raw(COUNT).await;
        let used = stored
            .map_err(db_error)?
            .and_then(|s| s.strip_prefix(&today)?.trim().parse::<u32>().ok())
            .unwrap_or(0);
        if used >= MAX_READY_A_DAY {
            return Ok(false);
        }
        self.state
            .db
            .setting_set_raw(COUNT, &format!("{today} {}", used + 1))
            .await
            .map_err(db_error)?;
        Ok(true)
    }

    /// What comes after the text the user has written so far.
    pub(super) async fn go_on(
        &self,
        about: Writing<'_>,
        current_text: &str,
    ) -> Result<Output, SiftError> {
        let mut data = self.writing(about).await?;
        data["current_text"] = json!(current_text);
        let request = Request {
            instructions: prompt::go_on(),
            data,
            schema: None,
            quick: true,
        };
        let text = self.request(&request, true).await?;
        // A line break at the start is part of the answer.
        Ok(Output {
            text: text.trim_end().to_string(),
            ..Default::default()
        })
    }
}

fn usable(ideas: Vec<ReplyIdea>) -> Vec<ReplyIdea> {
    let mut seen = HashSet::new();
    ideas
        .into_iter()
        .map(|idea| ReplyIdea {
            label: idea.label.trim().trim_end_matches('.').to_string(),
            text: idea.text.trim().to_string(),
        })
        .filter(|i| !i.label.is_empty() && !i.text.is_empty() && i.label.chars().count() <= 48)
        .filter(|i| seen.insert(i.label.to_lowercase()))
        .take(3)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn choices_are_short_different_and_at_most_three() {
        let idea = |label: &str, text: &str| ReplyIdea {
            label: label.into(),
            text: text.into(),
        };
        let long = "x".repeat(49);
        let all = usable(vec![
            idea("Yes, Friday works.", " Hi "),
            idea("yes, friday works", "Hello"),
            idea("", "Hi"),
            idea("No text", " "),
            idea(&long, "Hi"),
            idea("Ask for the price", "a"),
            idea("Not yet", "b"),
            idea("A fourth", "c"),
        ]);
        let labels: Vec<_> = all.iter().map(|i| i.label.as_str()).collect();
        assert_eq!(
            labels,
            ["Yes, Friday works", "Ask for the price", "Not yet"]
        );
        assert_eq!(all[0].text, "Hi");
    }
}
