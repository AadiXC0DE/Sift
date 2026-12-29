//! What real mail says about people, through the real import.
//!
//! The demo mailbox and most tests store messages directly, which once hid
//! that the import kept no recipients at all. These go the whole way: a mail
//! server, the sync, the database, and then what features read from it.
#[path = "support/mod.rs"]
mod support;

use sift::db::Db;
use sift::provider::imap::{conn::ImapPool, full, provider::GmailImapProvider};
use sift::provider::DbSink;
use sift::sync::{backfill::BackfillGate, headers};
use support::fake_imap::FakeGmail;

struct Ctx {
    fake: FakeGmail,
    db: Db,
    account: String,
    provider: GmailImapProvider,
    pool: ImapPool,
    _dir: tempfile::TempDir,
}

async fn mailbox() -> Ctx {
    let fake = FakeGmail::start().await;
    let pool = ImapPool::new(
        "user@gmail.com".into(),
        "goodpassword0000".into(),
        "127.0.0.1".into(),
        fake.addr.port(),
        true,
    );
    let dir = tempfile::tempdir().unwrap();
    let db = Db::open(dir.path()).unwrap();
    let account = db
        .new_account("user@gmail.com", None, None)
        .await
        .unwrap()
        .id;
    Ctx {
        provider: GmailImapProvider::new(account.clone(), pool.clone(), db.clone()),
        fake,
        db,
        account,
        pool,
        _dir: dir,
    }
}

impl Ctx {
    /// The newest messages in All Mail, as their ids.
    fn some(&self, count: usize) -> Vec<u64> {
        let state = self.fake.state.lock().unwrap();
        let mut found: Vec<(i64, u64)> = (state.msgs.values())
            .filter(|m| m.folders.contains_key("all"))
            .map(|m| (m.date_offset_h, m.msgid))
            .collect();
        found.sort_unstable();
        found.into_iter().take(count).map(|(_, id)| id).collect()
    }

    fn write(&self, id: u64, fields: &str) {
        let block = format!("{}\r\n\r\n", fields.trim().replace('\n', "\r\n"));
        self.fake.state.lock().unwrap().headers.insert(id, block);
    }

    fn mark_sent(&self, id: u64) {
        let mut state = self.fake.state.lock().unwrap();
        let labels = &mut state.msgs.get_mut(&id).unwrap().labels;
        labels.retain(|l| l != "\\Inbox" && l != "\\Draft");
        labels.push("\\Sent".into());
    }

    async fn sync(&self) {
        let folders = self.provider.folders_cached().await.unwrap();
        let sink = DbSink::new(self.db.clone());
        let cancel = tokio_util::sync::CancellationToken::new();
        full::run_full_sync(&self.pool, &sink, &self.account, &folders, cancel)
            .await
            .unwrap();
    }

    async fn row(&self, id: u64) -> [String; 6] {
        let id = format!("{id:x}");
        self.db
            .read(move |c| {
                Ok(c.query_row(
                    "SELECT to_json, cc_json, references_json, subject, COALESCE(from_name,''), COALESCE(from_email,'')
                     FROM messages WHERE id=?",
                    [id],
                    |r| Ok([r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?]),
                )?)
            })
            .await
            .unwrap()
    }

    async fn emails(&self, json: &str) -> Vec<String> {
        let all: Vec<sift::dto::Address> = serde_json::from_str(json).unwrap();
        all.into_iter().map(|a| a.e).collect()
    }
}

const RECEIVED: &str = "From: =?iso-8859-1?Q?J=F6rg_M=FCller?= <joerg@firma.example>
To: user@gmail.com, \"Doe, Jane\" <jane@firma.example>
Cc: =?UTF-8?B?w4VzYQ==?= <asa@firma.example>,
 team: ben@firma.example;
Subject: =?utf-8?Q?Gr=C3=BC=C3=9Fe_aus?= =?utf-8?Q?_K=C3=B6ln?=
Message-ID: <r2@firma.example>
References: <r0@firma.example>
 <r1@firma.example>";

const SENT: &str = "From: Me <user@gmail.com>
To: =?iso-8859-1?Q?J=F6rg_M=FCller?= <Joerg@firma.example>
Cc: joerg@firma.example, Jane Doe <jane@firma.example>
Subject: Re: Hallo
Message-ID: <s1@gmail.com>";

async fn check(ctx: &Ctx, received: u64, sent: u64) {
    let [to, cc, references, subject, name, email] = ctx.row(received).await;
    assert_eq!(
        ctx.emails(&to).await,
        ["user@gmail.com", "jane@firma.example"]
    );
    assert_eq!(
        ctx.emails(&cc).await,
        ["asa@firma.example", "ben@firma.example"]
    );
    assert!(cc.contains("Åsa"), "{cc}");
    assert_eq!(references, r#"["<r0@firma.example>","<r1@firma.example>"]"#);
    assert_eq!(subject, "Grüße aus Köln");
    assert_eq!(
        (name.as_str(), email.as_str()),
        ("Jörg Müller", "joerg@firma.example")
    );
    assert_eq!(
        ctx.emails(&ctx.row(sent).await[0]).await,
        ["Joerg@firma.example"]
    );

    // The person written to is known, once, however often they are named.
    let people = ctx.db.contacts_suggest(&ctx.account, "firma", 9).await;
    let people = people.unwrap();
    let written: Vec<_> = (people.iter().filter(|c| c.use_count > 0))
        .map(|c| (c.email.as_str(), c.use_count))
        .collect();
    assert_eq!(written.len(), 2, "{people:?}");
    assert!(written.contains(&("joerg@firma.example", 1)));
    assert!(written.contains(&("jane@firma.example", 1)));

    // And they can be searched for.
    let query = sift::search::query::parse("to:jane subject:köln");
    let found = sift::search::local::search_page(
        &ctx.db,
        std::slice::from_ref(&ctx.account),
        &query,
        None,
        "t",
        5,
    );
    assert_eq!(found.await.unwrap().rows.len(), 1);
}

#[tokio::test]
async fn the_import_keeps_who_a_message_was_sent_to() {
    let ctx = mailbox().await;
    let [received, sent] = ctx.some(2)[..] else {
        panic!()
    };
    ctx.write(received, RECEIVED);
    ctx.write(sent, SENT);
    ctx.mark_sent(sent);
    ctx.sync().await;
    check(&ctx, received, sent).await;
}

/// A mailbox from 2.0 has none of this, and a sync skips what is stored.
#[tokio::test]
async fn mail_from_before_is_repaired_in_the_background() {
    let ctx = mailbox().await;
    let [received, sent, gone] = ctx.some(3)[..] else {
        panic!()
    };
    ctx.mark_sent(sent);
    ctx.sync().await;
    // As 2.0 left it, with one message that was deleted elsewhere since.
    ctx.db
        .write(|c| {
            c.execute_batch(
                "UPDATE messages SET to_json='[[\"Me\",\"user@gmail.com\"]]', cc_json='[]', references_json='[]', from_name='J\u{fffd}rg', subject='Gr\u{fffd}';
                 DELETE FROM contacts; DELETE FROM sent_to; DELETE FROM headers_to_read;",
            )?;
            c.execute(
                "INSERT INTO headers_to_read SELECT account_id, id, internal_date FROM messages",
                [],
            )?;
            Ok(())
        })
        .await
        .unwrap();
    ctx.write(received, RECEIVED);
    ctx.write(sent, SENT);
    ctx.fake.state.lock().unwrap().msgs.remove(&gone);

    let gate = BackfillGate::new();
    // Not while somebody waits for a message to open.
    let busy = gate.enter();
    let repair = || headers::repair(&ctx.db, &ctx.account, &ctx.provider, &gate);
    assert_eq!(repair().await.unwrap(), 0);
    drop(busy);
    // The newest first, a thousand at a time, and then never again.
    assert_eq!(repair().await.unwrap(), 1000);
    check(&ctx, received, sent).await;
    while repair().await.unwrap() > 0 {}
    let (left, broken): (i64, i64) = ctx
        .db
        .read(|c| {
            Ok(c.query_row(
                "SELECT (SELECT count(*) FROM headers_to_read), count(*) FROM messages WHERE to_json LIKE '[[%'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )?)
        })
        .await
        .unwrap();
    assert_eq!(
        (left, broken),
        (0, 1),
        "only the deleted one stays as it was"
    );
}

/// Two messages in the name of a shop. Gmail writes its verdict above the
/// headers of the sender, who may have written one as well.
const FROM_THE_SHOP: &str = "Authentication-Results: mx.google.com;
       dkim=pass header.i=@shop.example header.s=k1;
       dmarc=pass (p=REJECT sp=REJECT dis=NONE) header.from=shop.example
Authentication-Results: relay.shop.example; spf=none
From: Shop <news@shop.example>
To: user@gmail.com
Subject: Your order
Message-ID: <o1@shop.example>";
const IN_ITS_NAME: &str = "Authentication-Results: mx.google.com;
       spf=softfail smtp.mailfrom=a@attacker.example;
       dmarc=fail (p=NONE) header.from=shop.example
Authentication-Results: mx.google.com;
       dmarc=pass header.from=shop.example
From: Shop <news@shop.example>
To: user@gmail.com
Subject: Your account
Message-ID: <o2@attacker.example>";

impl Ctx {
    /// Whose logo a message may carry in a list.
    async fn face(&self, id: u64) -> Option<String> {
        let thread: String = self
            .db
            .read(move |c| {
                let id = format!("{id:x}");
                Ok(
                    c.query_row("SELECT thread_id FROM messages WHERE id=?", [id], |r| {
                        r.get(0)
                    })?,
                )
            })
            .await
            .unwrap();
        let found = sift::commands::threads::thread_row_for(&self.db, &self.account, &thread).await;
        let mut row = found.unwrap().unwrap();
        // Only this message: the made-up mailbox puts others beside it.
        row.participants.retain(|p| p.e == "news@shop.example");
        sift::faces::mark(&self.db, [&mut row]).await;
        row.face
    }
}

#[tokio::test]
async fn gmail_says_who_a_message_is_really_from() {
    let ctx = mailbox().await;
    // In two conversations: a fake one takes the logo from all of it.
    let thread = |id: &u64| ctx.fake.state.lock().unwrap().msgs[id].thrid;
    let newest = ctx.some(20);
    let real = newest[0];
    let other = newest.iter().find(|id| thread(id) != thread(&real));
    let fake = *other.unwrap();
    ctx.write(real, FROM_THE_SHOP);
    ctx.write(fake, IN_ITS_NAME);
    ctx.sync().await;
    assert_eq!(ctx.face(real).await.as_deref(), Some("shop.example"));
    assert_eq!(ctx.face(fake).await, None);

    // A mailbox from before 2.4 has mail without it, which is read again.
    ctx.db
        .write(|c| {
            c.execute_batch(
                "UPDATE messages SET auth_results=NULL;
                 INSERT OR IGNORE INTO headers_to_read SELECT account_id, id, internal_date FROM messages;",
            )?;
            Ok(())
        })
        .await
        .unwrap();
    assert_eq!(ctx.face(real).await, None);
    let gate = BackfillGate::new();
    headers::repair(&ctx.db, &ctx.account, &ctx.provider, &gate)
        .await
        .unwrap();
    assert_eq!(ctx.face(real).await.as_deref(), Some("shop.example"));
    assert_eq!(ctx.face(fake).await, None);
}
