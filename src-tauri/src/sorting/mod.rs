//! Inbox tabs that are described in words, such as “Anybody who wants to
//! invest in us”: the AI the user connected decides what belongs in them.
//!
//! A sibling of `prepared`, with the same rules. It starts when the user saves
//! the first of these tabs, which says what is sent to whom. It stops at a
//! daily limit, never touches an account the user excluded, and asks again
//! before another AI gets the mail. All it stores is the tab a conversation is
//! in and a reason. When it can't go on, mail stays in the inbox without a tab.

mod store;

pub use store::{forget, of_thread, place, undo, Before};
pub(crate) use store::{keep_only, IN_TAB, PUT_BY_USER};

use crate::ai::background::{batch_size, Allowance, Conversation, Step};
use crate::ai::config::{AiConfig, Provider};
use crate::ai::providers::chatgpt::Session;
use crate::ai::tasks::{self, Described};
use crate::ai::{failed, mail};
use crate::app_state::AppState;
use crate::db::{now_ms, Db};
use crate::errors::SiftError;
use crate::tabs::{self, Tab};
use serde::{Deserialize, Serialize};
use store::{db_error, Example};
use tauri::{AppHandle, Manager};

/// Messages a day. Enough for a busy inbox, and an end to a flood.
pub const LIMIT: u32 = 500;
/// Messages in one request.
const BATCH: usize = 25;
/// How many are looked at for each one that is sent, as in `prepared`.
const CANDIDATES: usize = 3;
/// The newest conversations a description is tried on.
const TRIED: usize = 40;
/// Examples of each kind that go along with a description.
const EXAMPLES: usize = 6;

const ALLOWANCE: Allowance = Allowance {
    count: "ai_sort_count",
    pause: "ai_sort_pause",
};
/// Sent to the interface when the count or a pause changed.
const CHANGED: &str = "sorting:changed";

/// For Settings.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub used: u32,
    pub limit: u32,
    /// Why nothing is sorted at the moment.
    pub paused: Option<String>,
    /// Whose AI the user agreed to.
    pub with: Option<Provider>,
    /// Whether that is the one that is connected.
    pub agreed: bool,
}

pub async fn status(db: &Db) -> Result<Status, SiftError> {
    let config = AiConfig::load(db).await?;
    let today = ALLOWANCE.today(db).await?;
    Ok(Status {
        used: today.used,
        limit: LIMIT,
        paused: today.paused,
        with: config.sort_with,
        agreed: config.sorts(),
    })
}

/// Forget what went wrong, so the next look tries again.
pub async fn resume(db: &Db) -> Result<(), SiftError> {
    ALLOWANCE.resume(db).await
}

/// The AI that is connected now may sort new mail.
pub async fn agree(db: &Db) -> Result<(), SiftError> {
    let mut config = AiConfig::load(db).await?;
    config.agree_to_sort(now_ms());
    config.save(db).await?;
    resume(db).await
}

/// A conversation a description was tried on.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Looked {
    pub account_id: String,
    pub thread_id: String,
    pub message_id: String,
    pub from: String,
    pub subject: String,
    pub at: i64,
    pub belongs: bool,
    pub reason: String,
    /// The user said so, and not the AI.
    pub by_user: bool,
}

impl Looked {
    fn new(m: &mail::Mail, belongs: bool, reason: String, by_user: bool) -> Self {
        Self {
            account_id: m.account_id.clone(),
            thread_id: m.thread_id.clone(),
            message_id: m.id.clone(),
            from: m.from_name.clone(),
            subject: m.subject.clone(),
            at: m.at,
            belongs,
            reason,
            by_user,
        }
    }
}

fn in_words(tabs: &[Tab]) -> Vec<Tab> {
    let own = tabs.iter().filter(|t| t.words.is_some());
    own.cloned().collect()
}

/// Descriptions with the newest of what the user said about each.
async fn described(
    db: &Db,
    tabs: &[Tab],
    examples: &[Example],
) -> Result<Vec<Described>, SiftError> {
    let mut all = Vec::new();
    for tab in tabs {
        let newest = |belongs: bool| {
            let own = examples
                .iter()
                .filter(|e| e.tab_id == tab.id && e.belongs == belongs);
            let keys = own.map(|e| (e.account_id.clone(), e.message_id.clone()));
            mail::stored(db, keys.take(EXAMPLES).collect())
        };
        all.push(Described {
            id: tab.id.clone(),
            name: tab.name.clone(),
            words: tab.words.clone().unwrap_or_default(),
            belongs: newest(true).await?,
            does_not_belong: newest(false).await?,
        });
    }
    Ok(all)
}

/// Ask what a tab would have in it, before it is saved. `said` is what the
/// user answered so far. Nothing is stored.
pub async fn try_on_recent(
    state: &AppState,
    session: &Session,
    mut tab: Tab,
    said: Vec<Looked>,
) -> Result<Vec<Looked>, SiftError> {
    let db = &state.db;
    let words = tabs::check_words(tab.words.as_deref().unwrap_or_default());
    tab.words = Some(words.map_err(|e| SiftError::app("tab_invalid", e, false))?);
    let config = AiConfig::load(db).await?;
    if config.provider.is_none() {
        return Err(failed("Connect an AI in Settings first.", false));
    }
    let accounts = config.allowed(db).await?;
    if accounts.is_empty() {
        return Err(failed("You’ve turned AI off for all accounts.", false));
    }
    let tabs = tabs::load(db).await.map_err(db_error)?;
    let recent = store::recent(db, &accounts, &tabs, &tab.id, TRIED).await?;

    // What was said in this form counts before what was said when it was saved.
    let said = said
        .into_iter()
        .filter(|l| l.by_user && accounts.contains(&l.account_id));
    let mut examples: Vec<Example> = said
        .map(|l| Example {
            tab_id: tab.id.clone(),
            account_id: l.account_id,
            thread_id: l.thread_id,
            message_id: l.message_id,
            belongs: l.belongs,
        })
        .collect();
    for older in store::examples(db, &accounts).await? {
        if older.tab_id == tab.id && !examples.iter().any(|e| e.same_thread(&older)) {
            examples.push(older);
        }
    }

    let keys = recent.into_iter().map(|c| (c.account_id, c.message_id));
    let mail = mail::fetched(state, keys.collect()).await?;
    let told = |m: &mail::Mail| {
        let mut all = examples.iter();
        all.find(|e| e.account_id == m.account_id && e.thread_id == m.thread_id)
            .map(|e| e.belongs)
    };
    let mut looked = Vec::new();
    let mut ask = Vec::new();
    for m in mail {
        match told(&m) {
            Some(belongs) => looked.push(Looked::new(&m, belongs, String::new(), true)),
            None => ask.push(m),
        }
    }
    if !ask.is_empty() {
        ask.truncate(ALLOWANCE.take(db, LIMIT, ask.len()).await?);
        if ask.is_empty() {
            return Err(failed(
                format!("The {LIMIT} messages for today are used up. Try again tomorrow."),
                false,
            ));
        }
    }

    let about = described(db, std::slice::from_ref(&tab), &examples).await?;
    let requests = ask
        .chunks(BATCH)
        .map(|batch| tasks::sort_mail(state, &config, session, &about, batch));
    let mut problem = None;
    let answers = futures::future::join_all(requests).await;
    for (batch, answer) in ask.chunks(BATCH).zip(answers) {
        match answer {
            Ok(sorted) => looked.extend(batch.iter().enumerate().map(|(i, m)| {
                let own = sorted.iter().find(|s| s.index == i && s.tab.is_some());
                let reason = own.map(|s| s.reason.clone()).unwrap_or_default();
                Looked::new(m, own.is_some(), reason, false)
            })),
            Err(e) => {
                ALLOWANCE.give_back(db, &e, batch.len()).await?;
                problem = Some(e.error);
            }
        }
    }
    if let Some(e) = problem {
        return Err(e);
    }
    looked.sort_by_key(|l| std::cmp::Reverse(l.at));
    Ok(looked)
}

/// Save a tab in words, with what it was tried on. By that the user agrees that
/// the AI that is connected sorts new mail: the form says so.
pub async fn save(db: &Db, tab: Tab, looked: Vec<Looked>) -> Result<Vec<Tab>, SiftError> {
    let mut config = AiConfig::load(db).await?;
    let mut tabs = tabs::load(db).await.map_err(db_error)?;
    let id = tab.id.clone();
    let place = tabs.iter().position(|t| t.id == id);
    let same_words = place.is_some_and(|at| tabs[at].words == tab.words);
    match place {
        Some(at) => tabs[at] = tab,
        None => tabs.push(tab),
    }
    let tabs = tabs::check(tabs)?;
    if config.provider.is_some() {
        config.agree_to_sort(now_ms());
    } else if !same_words {
        return Err(failed("Connect an AI in Settings first.", false));
    }
    store::save(db, config, tabs, id, looked).await
}

/// Sort one batch, if there is something to sort and nothing forbids it.
pub async fn step(state: &AppState, session: &Session) -> Result<Step, SiftError> {
    let db = &state.db;
    let tabs = tabs::load(db).await.map_err(db_error)?;
    let own = in_words(&tabs);
    let config = AiConfig::load(db).await?;
    if own.is_empty() || !config.sorts() {
        return Ok(Step::Idle);
    }
    let Some(failures) = ALLOWANCE.failures(db).await? else {
        return Ok(Step::Idle);
    };
    if ALLOWANCE.today(db).await?.used >= LIMIT {
        return Ok(Step::Idle);
    }
    let size = batch_size(BATCH, failures);
    let accounts = config.allowed(db).await?;
    let since = accounts
        .iter()
        .map(|id| (config.sorts_since(id), id.clone()));
    let (mut batch, mut mail) = (Vec::new(), Vec::new());
    for one in store::next(db, since.collect(), &tabs, size * CANDIDATES).await? {
        if batch.len() == size {
            break;
        }
        // Its first words alone say too little. It is tried again later.
        let key = (one.account_id.clone(), one.message_id.clone());
        let found = mail::fetched(state, vec![key]).await?;
        if let Some(m) = found.into_iter().find(mail::Mail::has_text) {
            batch.push(one);
            mail.push(m);
        }
    }
    let more = batch.len() == size;
    if batch.is_empty() {
        return Ok(Step::Idle);
    }
    let granted = ALLOWANCE.take(db, LIMIT, batch.len()).await?;
    batch.truncate(granted);
    mail.truncate(granted);
    if batch.is_empty() {
        return Ok(Step::Idle);
    }
    let examples = store::examples(db, &accounts).await?;
    let about = described(db, &own, &examples).await?;
    match tasks::sort_mail(state, &config, session, &about, &mail).await {
        Ok(sorted) => {
            if failures > 0 {
                resume(db).await?;
            }
            let changed = store::keep(db, own, batch, sorted).await?;
            Ok(Step::Prepared { changed, more })
        }
        Err(e) => {
            log::warn!("sorting mail into tabs failed: {}", e.error.code());
            let to_blame = ALLOWANCE.failed(db, &e, batch.len(), failures).await?;
            if size == 1 && to_blame {
                give_up(db, own, batch).await?;
            }
            Ok(Step::Failed)
        }
    }
}

/// Whether the AI will still say which tab this conversation belongs in.
pub async fn will_decide(db: &Db, account: &str, thread: &str) -> Result<bool, SiftError> {
    let tabs = tabs::load(db).await.map_err(db_error)?;
    let config = AiConfig::load(db).await?;
    if !config.sorts()
        || !config.allowed(db).await?.iter().any(|id| id == account)
        || ALLOWANCE.failures(db).await?.is_none()
        || ALLOWANCE.today(db).await?.used >= LIMIT
    {
        return Ok(false);
    }
    let since = (config.sorts_since(account), account.to_string());
    store::is_next(db, since, &tabs, thread).await
}

/// Don't ask about these again.
async fn give_up(db: &Db, own: Vec<Tab>, batch: Vec<Conversation>) -> Result<(), SiftError> {
    for _ in 0..store::MAX_TRIES {
        store::keep(db, own.clone(), batch.clone(), vec![]).await?;
    }
    Ok(())
}

/// Runs as long as the app does.
pub async fn run(app: AppHandle) {
    let state = app.state::<AppState>();
    let ai = app.state::<crate::commands::ai::AiState>();
    let host = crate::runtime::RuntimeHost::for_app(&app);
    let next = || -> futures::future::BoxFuture<_> {
        Box::pin(async {
            let step = step(&state, ai.session()).await;
            crate::notify::arrived::sorted(&state, &host).await;
            step
        })
    };
    state.sorting.run(&app, CHANGED, next).await;
}
