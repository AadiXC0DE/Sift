//! Which senders are asked, what is kept, and which messages carry a logo.

use super::fetch::tests::{sign, Recorded};
use super::store::{self, Sender};
use super::*;
use crate::db::messages::MsgUpsert;
use crate::dto::{ThreadsQuery, View};
use std::sync::Mutex;

const DAY: i64 = 86_400_000;

struct Mailbox {
    db: Db,
    account: String,
    count: std::cell::Cell<usize>,
    _dir: tempfile::TempDir,
}

fn passed(domain: &str) -> Option<String> {
    Some(format!(
        "mx.google.com; dkim=pass header.i=@{domain} header.s=s1; dmarc=pass (p=NONE) header.from={domain}"
    ))
}

impl Mailbox {
    async fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(dir.path()).unwrap();
        let account = db.new_account("me@gmail.com", None, None).await.unwrap().id;
        Self {
            db,
            account,
            count: Default::default(),
            _dir: dir,
        }
    }

    /// A message with what Gmail said about it. Each is a conversation of its
    /// own unless `thread` says otherwise.
    async fn mail(&self, days_ago: i64, from: (&str, &str), thread: &str, change: Edit) {
        let n = self.count.get() + 1;
        self.count.set(n);
        let domain = from.1.rsplit('@').next().unwrap();
        let mut m = MsgUpsert {
            id: format!("m{n}"),
            account_id: self.account.clone(),
            thread_id: if thread.is_empty() {
                format!("t{n}")
            } else {
                thread.into()
            },
            internal_date: now_ms() - days_ago * DAY,
            from_name: Some(from.0.into()),
            from_email: Some(from.1.into()),
            subject: "Hello".into(),
            auth_results: passed(domain),
            label_ids: vec!["INBOX".into()],
            ..Default::default()
        };
        change(&mut m);
        let (account, thread) = (m.account_id.clone(), m.thread_id.clone());
        self.db.messages_upsert(m).await.unwrap();
        self.db.recompute_thread(&account, &thread).await.unwrap();
    }

    async fn due(&self) -> Vec<String> {
        let due = self.db.read(|c| store::due(c, now_ms(), 50)).await;
        due.unwrap().into_iter().map(|s| s.domain).collect()
    }

    /// The faces of the inbox, newest first.
    async fn rows(&self, view: View) -> Vec<Option<String>> {
        let query = ThreadsQuery {
            account_ids: vec![self.account.clone()],
            view,
            cursor: None,
            limit: 50,
            unread_only: false,
            has_attachment: false,
            split: None,
        };
        let mut page = self.db.threads_query(query).await.unwrap();
        mark(&self.db, &mut page.rows).await;
        page.rows.into_iter().map(|r| r.face).collect()
    }

    async fn known(&self) -> Vec<String> {
        let mut known: Vec<String> = known(&self.db)
            .await
            .unwrap()
            .into_iter()
            .map(|f| f.domain)
            .collect();
        known.sort();
        known
    }

    async fn stored(&self) -> i64 {
        let count = |c: &rusqlite::Connection| {
            Ok(c.query_row("SELECT count(*) FROM faces", [], |r| r.get(0))?)
        };
        self.db.read(count).await.unwrap()
    }

    async fn round(&self, web: &Recorded) -> Vec<Change> {
        let told = Mutex::new(vec![]);
        let tell = |c: &Change| told.lock().unwrap().push(c.clone());
        round(&self.db, web, &tell).await.unwrap();
        told.into_inner().unwrap()
    }
}

type Edit = fn(&mut MsgUpsert);
const AS_IS: Edit = |_| {};
const SHOP: (&str, &str) = ("Shop", "news@shop.com");

fn site(web: Recorded, domain: &str, color: [u8; 3]) -> Recorded {
    web.page(&format!("https://{domain}/"), "")
        .file(&format!("https://{domain}/favicon.ico"), vec![])
        .file(
            &format!("https://{domain}/apple-touch-icon.png"),
            sign(180, color),
        )
}

#[tokio::test]
async fn only_known_and_confirmed_organizations_are_asked() {
    let b = Mailbox::new().await;
    b.mail(9, SHOP, "", AS_IS).await;
    b.mail(1, SHOP, "", AS_IS).await;
    // Wrote once.
    b.mail(9, ("Once", "news@once.com"), "", AS_IS).await;
    // Twice, but only since today.
    b.mail(0, ("Today", "news@today.com"), "", AS_IS).await;
    b.mail(0, ("Today", "news@today.com"), "", AS_IS).await;
    for days in [3, 9] {
        b.mail(days, ("Fake", "news@fake.com"), "", |m| {
            m.auth_results = Some("mx.google.com; dmarc=fail header.from=fake.com".into());
        })
        .await;
        b.mail(days, ("Unknown", "news@unknown.com"), "", |m| {
            m.auth_results = None;
        })
        .await;
        b.mail(days, ("Prizes", "news@prizes.com"), "", |m| {
            m.label_ids = vec!["SPAM".into()];
        })
        .await;
        b.mail(days, ("Gone", "news@gone.com"), "", |m| {
            m.label_ids = vec!["TRASH".into()];
        })
        .await;
        b.mail(days, ("Jonas Weber", "jonas@brightline.com"), "", AS_IS)
            .await;
        b.mail(days, ("Ann", "ann@gmail.com"), "", AS_IS).await;
        b.mail(days, ("Printer", "info@office.local"), "", AS_IS)
            .await;
    }
    assert_eq!(b.due().await, ["shop.com"]);
}

#[tokio::test]
async fn a_site_is_asked_once_and_then_after_a_while() {
    let b = Mailbox::new().await;
    for (name, address) in [SHOP, ("Bare", "news@bare.com")] {
        for days in [2, 9] {
            b.mail(days, (name, address), "", AS_IS).await;
        }
    }
    let web = site(Recorded::default(), "shop.com", [200, 30, 40]).page("https://bare.com/", "");
    let told = b.round(&web).await;
    assert_eq!(told.len(), 1);
    assert_eq!(told[0].found[0].domain, "shop.com");
    assert_eq!(told[0].found[0].look, "full");
    assert_eq!(b.known().await, ["shop.com"]);
    let asked = web.asked.lock().unwrap().len();
    assert!(b.round(&web).await.is_empty());
    assert_eq!(web.asked.lock().unwrap().len(), asked);

    let at = |days: i64| async move { now_ms() + days * DAY };
    let later = |days| {
        let db = b.db.clone();
        async move {
            let now = at(days).await;
            let due = db.read(move |c| store::due(c, now, 50)).await.unwrap();
            due.into_iter().map(|s| s.domain).collect::<Vec<_>>()
        }
    };
    assert_eq!(later(6).await, [""; 0]);
    assert_eq!(later(8).await, ["bare.com"]);
    assert_eq!(later(31).await.len(), 2);
}

#[tokio::test]
async fn a_lost_connection_is_not_a_missing_logo() {
    let b = Mailbox::new().await;
    for i in 0..9 {
        let address = format!("news@shop{i}.com");
        for days in [2, 9] {
            b.mail(days, ("Shop", &address), "", AS_IS).await;
        }
    }
    let nobody = Recorded::default();
    b.round(&nobody).await;
    // It stopped early, and all of them have their turn tomorrow.
    assert!(b.due().await.len() >= 4);
    let tomorrow = now_ms() + DAY + 1;
    let due = b.db.read(move |c| store::due(c, tomorrow, 50)).await;
    assert_eq!(due.unwrap().len(), 9);
}

#[tokio::test]
async fn nothing_is_asked_unless_images_load_and_logos_are_wanted() {
    let b = Mailbox::new().await;
    for days in [2, 9] {
        b.mail(days, SHOP, "", AS_IS).await;
    }
    let web = site(Recorded::default(), "shop.com", [200, 30, 40]);
    for (off, on) in [
        (
            r#"{"remoteContentMode":"ask"}"#,
            r#"{"remoteContentMode":"allow"}"#,
        ),
        (
            r#"{"remoteContentMode":"block"}"#,
            r#"{"remoteContentMode":"allow"}"#,
        ),
        (r#"{"showLogos":false}"#, r#"{"showLogos":true}"#),
    ] {
        let json = |s| serde_json::from_str(s).unwrap();
        b.db.settings_set(json(off)).await.unwrap();
        b.round(&web).await;
        assert!(web.asked.lock().unwrap().is_empty(), "{off}");
        b.db.settings_set(json(on)).await.unwrap();
    }
    b.round(&web).await;
    assert_eq!(b.known().await, ["shop.com"]);
}

#[tokio::test]
async fn switching_logos_off_deletes_them() {
    let b = Mailbox::new().await;
    for days in [2, 9] {
        b.mail(days, SHOP, "", AS_IS).await;
    }
    let web = site(Recorded::default(), "shop.com", [200, 30, 40]);
    b.round(&web).await;
    assert_eq!(b.rows(View::Inbox).await, vec![Some("shop.com".into()); 2]);
    let patch = serde_json::json!({ "showLogos": false });
    b.db.settings_set(patch.clone()).await.unwrap();
    settings_changed(&b.db, &patch).await.unwrap();
    assert_eq!(b.rows(View::Inbox).await, [None, None]);
    assert_eq!(b.stored().await, 0);
    // An answer that was still on its way.
    let late = Sender {
        domain: "shop.com".into(),
        since: 0,
    };
    let picture = picture::draw(&sign(180, [1, 90, 200])).unwrap();
    let kept =
        b.db.write(move |c| store::keep(c, &late, &Outcome::Found(picture), now_ms()));
    assert_eq!(kept.await.unwrap(), Change::default());
}

/// A setup from a file changes the settings without the switch.
#[tokio::test]
async fn logos_that_were_switched_off_elsewhere_go_with_the_next_round() {
    let b = Mailbox::new().await;
    for days in [2, 9] {
        b.mail(days, SHOP, "", AS_IS).await;
    }
    let web = site(Recorded::default(), "shop.com", [200, 30, 40]);
    b.round(&web).await;
    assert_eq!(b.stored().await, 1);
    let off = serde_json::json!({ "showLogos": false });
    b.db.settings_set(off).await.unwrap();
    b.round(&web).await;
    assert_eq!(b.stored().await, 0);
}

/// Whoever dresses up as somebody else, and a host that gives every site the
/// same icon.
#[tokio::test]
async fn the_same_picture_belongs_to_who_wrote_first() {
    let b = Mailbox::new().await;
    let blue = [0, 60, 160];
    for (address, oldest) in [
        ("service@paypal.com", 900),
        ("service@paypa1.com", 20),
        ("service@paypal.de", 10),
    ] {
        for days in [2, oldest] {
            b.mail(days, ("PayPal", address), "", AS_IS).await;
        }
    }
    let mut web = Recorded::default();
    for domain in ["paypal.com", "paypa1.com", "paypal.de"] {
        web = site(web, domain, blue);
    }
    for _ in 0..3 {
        b.round(&web).await;
    }
    assert_eq!(b.known().await, ["paypal.com"]);
    assert_eq!(b.due().await, [""; 0]);
}

#[tokio::test]
async fn a_newcomer_loses_the_picture_when_the_older_one_is_found() {
    let b = Mailbox::new().await;
    let picture = || Outcome::Found(picture::draw(&sign(180, [0, 60, 160])).unwrap());
    let sender = |domain: &str, since| Sender {
        domain: domain.into(),
        since,
    };
    let (young, old) = (sender("paypa1.com", 500), sender("paypal.com", 100));
    let change =
        b.db.write(move |c| {
            store::keep(c, &young, &picture(), 1000)?;
            store::keep(c, &old, &picture(), 1000)
        })
        .await
        .unwrap();
    assert_eq!(change.gone, ["paypa1.com"]);
    assert_eq!(change.found[0].domain, "paypal.com");
}

/// Whatever order they are asked in.
#[tokio::test]
async fn the_picture_stays_with_who_wrote_first() {
    let all = [("paypal.com", 100), ("paypa1.com", 500), ("paypal.de", 700)];
    for order in [
        [0, 1, 2],
        [0, 2, 1],
        [1, 0, 2],
        [1, 2, 0],
        [2, 0, 1],
        [2, 1, 0],
    ] {
        let b = Mailbox::new().await;
        b.db.write(move |c| {
            let picture = || picture::draw(&sign(180, [0, 60, 160])).unwrap();
            let mut waiting: Vec<_> = order.iter().map(|i| all[*i]).collect();
            for _ in 0..3 {
                for (domain, since) in std::mem::take(&mut waiting) {
                    let sender = Sender {
                        domain: domain.into(),
                        since,
                    };
                    store::keep(c, &sender, &Outcome::Found(picture()), 1000)?;
                }
                for (domain, since) in all {
                    let asked: i64 =
                        c.query_row("SELECT tried_at FROM faces WHERE domain=?", [domain], |r| {
                            r.get(0)
                        })?;
                    if asked == 0 {
                        waiting.push((domain, since));
                    }
                }
            }
            assert!(waiting.is_empty(), "{order:?}");
            Ok(())
        })
        .await
        .unwrap();
        assert_eq!(b.known().await, ["paypal.com"], "{order:?}");
    }
}

#[tokio::test]
async fn one_fake_message_takes_the_logo_from_its_conversation() {
    let b = Mailbox::new().await;
    b.mail(3, SHOP, "real", AS_IS).await;
    b.mail(3, SHOP, "mixed", AS_IS).await;
    b.mail(1, SHOP, "mixed", |m| {
        m.auth_results = Some("mx.google.com; dmarc=fail header.from=shop.com".into());
    })
    .await;
    assert_eq!(
        b.rows(View::Inbox).await,
        [None, Some("shop.com".to_string())]
    );
}

#[tokio::test]
async fn people_spam_and_unchecked_mail_keep_initials() {
    let b = Mailbox::new().await;
    b.mail(1, ("Jonas Weber", "jonas@shop.com"), "", AS_IS)
        .await;
    b.mail(2, SHOP, "", |m| m.auth_results = None).await;
    // The user began this one, and the shop answered.
    b.mail(5, ("Me", "me@gmail.com"), "asked", |m| {
        m.is_sent_by_me = true;
        m.auth_results = None;
    })
    .await;
    b.mail(3, SHOP, "asked", AS_IS).await;
    assert_eq!(
        b.rows(View::Inbox).await,
        [None, None, Some("shop.com".to_string())]
    );
    b.mail(1, SHOP, "", |m| m.label_ids = vec!["SPAM".into()])
        .await;
    assert_eq!(b.rows(View::Spam).await, [None]);
    b.mail(1, SHOP, "", |m| m.label_ids = vec!["TRASH".into()])
        .await;
    assert_eq!(b.rows(View::Trash).await, [None]);
}

/// A site is only asked about when somebody read what came from there.
#[tokio::test]
async fn mail_nobody_opened_asks_no_site() {
    let b = Mailbox::new().await;
    for days in [2, 9] {
        b.mail(days, SHOP, "", |m| m.is_unread = true).await;
    }
    assert_eq!(b.due().await, [""; 0]);
    b.mail(1, SHOP, "", AS_IS).await;
    assert_eq!(b.due().await, ["shop.com"]);
}

#[tokio::test]
async fn removing_the_account_removes_who_wrote_to_it() {
    let b = Mailbox::new().await;
    for days in [2, 9] {
        b.mail(days, SHOP, "", AS_IS).await;
    }
    b.round(&site(Recorded::default(), "shop.com", [200, 30, 40]))
        .await;
    b.db.accounts_remove(&b.account).await.unwrap();
    assert_eq!(b.stored().await, 0);
}

/// Asks real sites, and leaves what it finds as files to look at:
/// `FACES_OUT=<folder> cargo test --lib faces::tests::real_sites -- --ignored`
#[tokio::test]
#[ignore = "asks real sites on the internet"]
async fn real_sites() {
    let out = std::path::PathBuf::from(std::env::var("FACES_OUT").expect("FACES_OUT"));
    let names = std::fs::read_to_string(out.join("domains.txt")).unwrap();
    let found = futures::stream::iter(names.split_whitespace().map(str::to_string))
        .map(|domain| async move {
            let outcome = fetch::logo(&Internet, &domain).await;
            (domain, outcome)
        })
        .buffered(AT_A_TIME)
        .collect::<Vec<_>>()
        .await;
    let mut list = vec![];
    for (domain, outcome) in found {
        let (look, was, size) = match &outcome {
            Outcome::Found(p) => {
                std::fs::write(out.join(format!("{domain}.png")), &p.png).unwrap();
                (p.look.as_str(), p.was, p.png.len())
            }
            Outcome::Nothing => ("nothing", 0, 0),
            Outcome::Unreachable => ("unreachable", 0, 0),
        };
        println!("{domain:24} {look:12} {was:4} px {size:6} bytes");
        list.push(serde_json::json!({ "domain": domain, "look": look, "was": was }));
    }
    std::fs::write(
        out.join("found.json"),
        serde_json::to_string(&list).unwrap(),
    )
    .unwrap();
}

/// What the demo and its screenshots show.
#[tokio::test]
async fn the_demo_has_logos_for_its_companies_and_none_for_people() {
    let dir = tempfile::tempdir().unwrap();
    let db = Db::open(dir.path()).unwrap();
    crate::demo::seed(&db).await.unwrap();
    let accounts = db.accounts_list().await.unwrap();
    let query = ThreadsQuery {
        account_ids: accounts.into_iter().map(|a| a.id).collect(),
        view: View::AllMail,
        cursor: None,
        limit: 100,
        unread_only: false,
        has_attachment: false,
        split: None,
    };
    let mut rows = db.threads_query(query).await.unwrap().rows;
    mark(&db, &mut rows).await;
    let known: Vec<String> = known(&db)
        .await
        .unwrap()
        .into_iter()
        .map(|f| f.domain)
        .collect();
    let of = |name: &str| {
        let row = (rows.iter()).find(|r| r.participants[0].n.as_deref() == Some(name));
        row.unwrap_or_else(|| panic!("{name}")).face.clone()
    };
    for company in ["Rail Europe Desk", "Print Works", "Dr. Berg’s practice"] {
        assert!(known.contains(&of(company).unwrap()), "{company}");
    }
    for person in ["Jonas Weber", "Mei Tanaka", "Karin Lindqvist"] {
        assert_eq!(of(person).filter(|d| known.contains(d)), None, "{person}");
    }
}
