use super::*;
use crate::db::attachments::AttPut;
use crate::db::messages::MsgUpsert;
use std::time::{Duration, Instant};

const PDF: &str = "application/pdf";
const JPG: &str = "image/jpeg";
const KB: i64 = 1024;

struct Mailbox {
    db: Db,
    work: String,
    home: String,
    _dir: tempfile::TempDir,
}

/// A part as it is stored: its name, its type, its size, and whether the text
/// of the message shows it.
struct Part(&'static str, &'static str, i64, bool);

async fn mailbox() -> Mailbox {
    let dir = tempfile::tempdir().unwrap();
    let db = Db::open(dir.path()).unwrap();
    let work = db.new_account("nora@work.example", None, None).await;
    let home = db.new_account("nora@home.example", None, None).await;
    Mailbox {
        db,
        work: work.unwrap().id,
        home: home.unwrap().id,
        _dir: dir,
    }
}

impl Mailbox {
    async fn mail(&self, account: &str, id: &str, at: i64, label: &str, parts: &[Part]) {
        let sent = label == "SENT";
        let from = if sent {
            ("Nora Lindqvist", "nora@work.example")
        } else {
            ("Åsa Weber", "asa@brightline.example")
        };
        let message = MsgUpsert {
            id: id.into(),
            account_id: account.into(),
            thread_id: format!("t-{id}"),
            internal_date: at,
            from_name: Some(from.0.into()),
            from_email: Some(from.1.into()),
            to_json: r#"[{"n":"Jonas Holm","e":"jonas@tern.example"}]"#.into(),
            subject: format!("About {id}"),
            has_attachments: !parts.is_empty(),
            is_sent_by_me: sent,
            is_draft: label == "DRAFT",
            label_ids: vec![label.into()],
            ..Default::default()
        };
        self.db.messages_upsert(message).await.unwrap();
        for (i, Part(name, mime, size, in_text)) in parts.iter().enumerate() {
            let part = AttPut {
                id: format!("{id}:{i}"),
                account_id: account.into(),
                message_id: id.into(),
                gmail_att_id: None,
                part_id: i.to_string(),
                filename: (!name.is_empty()).then(|| name.to_string()),
                mime: mime.to_string(),
                size: *size,
                content_id: in_text.then(|| format!("part{i}")),
                is_inline: *in_text,
                data: None,
            };
            self.db.attachments_put(part).await.unwrap();
        }
        let thread = format!("t-{id}");
        self.db.recompute_thread(account, &thread).await.unwrap();
    }

    async fn page(&self, wanted: Wanted, limit: usize) -> Page {
        self.db
            .read(move |c| find(c, &wanted, limit))
            .await
            .unwrap()
    }

    fn all(&self) -> Wanted {
        Wanted {
            account_ids: vec![self.work.clone(), self.home.clone()],
            ..Default::default()
        }
    }

    async fn names(&self, wanted: Wanted) -> Vec<String> {
        let page = self.page(wanted, 100).await;
        page.files.into_iter().filter_map(|f| f.name).collect()
    }
}

#[tokio::test]
async fn files_of_every_account_come_newest_first() {
    let m = mailbox().await;
    m.mail(&m.work, "a", 1, "INBOX", &[Part("old.pdf", PDF, KB, false)])
        .await;
    m.mail(&m.home, "b", 2, "INBOX", &[Part("mid.pdf", PDF, KB, false)])
        .await;
    m.mail(&m.work, "c", 3, "SENT", &[Part("new.pdf", PDF, KB, false)])
        .await;
    assert_eq!(m.names(m.all()).await, ["new.pdf", "mid.pdf", "old.pdf"]);

    let home = Wanted {
        account_ids: vec![m.home.clone()],
        ..Default::default()
    };
    assert_eq!(m.names(home).await, ["mid.pdf"]);

    // Somebody else's file says who sent it, and the user's own whom it went to.
    let files = m.page(m.all(), 100).await.files;
    assert!(files[0].sent && !files[1].sent);
    assert_eq!(files[0].people[0].e, "jonas@tern.example");
    assert_eq!(files[1].people[0].e, "asa@brightline.example");
    assert_eq!(files[1].subject, "About b");
}

#[tokio::test]
async fn what_is_thrown_away_junk_or_a_draft_has_no_files() {
    let m = mailbox().await;
    for (i, label) in ["TRASH", "SPAM", "DRAFT"].into_iter().enumerate() {
        let part = [Part("no.pdf", PDF, KB, false)];
        m.mail(&m.work, label, i as i64, label, &part).await;
    }
    assert!(m.names(m.all()).await.is_empty());
}

#[tokio::test]
async fn logos_and_what_only_programs_read_are_left_out() {
    let m = mailbox().await;
    let parts = [
        Part("logo.png", "image/png", 20 * KB, true),
        Part("line.gif", "image/gif", KB, false),
        Part("invite.ics", "application/ics", KB, false),
        Part("", "text/calendar", KB, true),
        Part("smime.p7s", "application/pkcs7-signature", KB, false),
        Part("", "text/html", KB, true),
        // These are files, wherever the program put them.
        Part("photo.jpg", JPG, 900 * KB, true),
        Part("offer.pdf", PDF, 90 * KB, true),
        Part("small.jpg", JPG, 30 * KB, false),
    ];
    m.mail(&m.work, "a", 1, "INBOX", &parts).await;
    let mut names = m.names(m.all()).await;
    names.sort();
    assert_eq!(names, ["offer.pdf", "photo.jpg", "small.jpg"]);
}

#[test]
fn the_kind_comes_from_the_name_and_then_from_the_type() {
    let any = "application/octet-stream";
    for (name, mime, kind) in [
        ("Offer.PDF", any, Kind::Pdf),
        ("", "application/pdf; name=x", Kind::Pdf),
        ("a.HEIC", any, Kind::Picture),
        ("plan.docx", any, Kind::Document),
        ("talk.key", any, Kind::Document),
        ("costs.xlsx", any, Kind::Sheet),
        ("list.csv", "text/plain", Kind::Sheet),
        ("", "application/vnd.ms-excel", Kind::Sheet),
        ("fonts.zip", any, Kind::Other),
        ("README", any, Kind::Other),
        ("holiday.jpg.scr", JPG, Kind::Other),
        ("invoice.exe", PDF, Kind::Other),
        ("scan.bin", PDF, Kind::Pdf),
    ] {
        assert_eq!(kind_of(Some(name), mime), kind, "{name} {mime}");
    }
}

#[tokio::test]
async fn words_find_the_name_and_the_people_in_any_order() {
    let m = mailbox().await;
    let costs = [Part("Costs 2026.xlsx", "", KB, false)];
    m.mail(&m.work, "a", 1, "INBOX", &costs).await;
    m.mail(&m.work, "b", 2, "SENT", &[Part("plan.pdf", PDF, KB, false)])
        .await;
    for (text, found) in [
        ("costs", vec!["Costs 2026.xlsx"]),
        ("ÅSA 2026", vec!["Costs 2026.xlsx"]),
        ("jonas", vec!["plan.pdf"]),
        ("tern.example plan", vec!["plan.pdf"]),
        ("costs jonas", vec![]),
        ("100%", vec![]),
        ("  ", vec!["plan.pdf", "Costs 2026.xlsx"]),
    ] {
        let wanted = Wanted {
            text: text.into(),
            ..m.all()
        };
        assert_eq!(m.names(wanted).await, found, "{text}");
    }
    let sheets = Wanted {
        kind: Some(Kind::Sheet),
        ..m.all()
    };
    assert_eq!(m.names(sheets).await, ["Costs 2026.xlsx"]);
}

#[tokio::test]
async fn pages_follow_each_other_without_a_gap_or_a_repeat() {
    let m = mailbox().await;
    for i in 0..6 {
        let account = if i % 2 == 0 { &m.work } else { &m.home };
        let parts = [
            Part("one.pdf", PDF, KB, false),
            Part("two.pdf", PDF, KB, false),
        ];
        // Several at the same moment, over both accounts.
        m.mail(account, &format!("m{i}"), i / 3, "INBOX", &parts)
            .await;
    }
    let whole = m.page(m.all(), 100).await;
    assert_eq!((whole.files.len(), whole.more), (12, false));
    let (mut walked, mut after) = (vec![], None);
    loop {
        let wanted = Wanted { after, ..m.all() };
        let page = m.page(wanted, 5).await;
        after = page.files.last().map(|f| f.place.clone());
        walked.extend(page.files);
        if !page.more {
            break;
        }
    }
    assert_eq!(walked, whole.files);
}

/// A hundred thousand messages, a quarter of them with a file.
#[tokio::test]
async fn a_big_mailbox_is_walked_along_its_index() {
    let m = mailbox().await;
    let account = m.work.clone();
    let fill = move |c: &Connection| {
        let numbers =
            "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<100000)";
        for sql in [
            "INSERT INTO threads (account_id,id,last_message_at,first_message_at) SELECT ?1,'t'||i,i,i FROM n",
            "INSERT INTO messages (account_id,id,thread_id,internal_date,from_name,from_email,has_attachments)
             SELECT ?1,'m'||i,'t'||i,i,'Person '||(i%500),'p'||(i%500)||'@x.example',i%4=0 FROM n",
            "INSERT INTO attachments (account_id,id,message_id,part_id,filename,mime,size)
             SELECT ?1,'a'||i,'m'||i,'1','file-'||i||'.pdf','application/pdf',9999 FROM n WHERE i%4=0",
        ] {
            c.execute(&with_first(sql, numbers), [&account])?;
        }
        Ok(())
    };
    m.db.write(fill).await.unwrap();

    let account = m.work.clone();
    let plan = m.db.read(move |c| {
        let mut s = c.prepare(&format!("EXPLAIN QUERY PLAN {WALK}"))?;
        let rows = s.query_map(params![account, i64::MAX], |r| r.get::<_, String>(3))?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?.join("\n"))
    });
    let plan = plan.await.unwrap();
    assert!(!plan.contains("SCAN"), "{plan}");
    // Only ties are sorted, so the first page never waits for the whole mailbox.
    assert!(!plan.contains("TEMP B-TREE FOR ORDER BY"), "{plan}");

    let started = Instant::now();
    let first = m.page(m.all(), PAGE).await;
    let first_took = started.elapsed();
    assert_eq!(first.files[0].name.as_deref(), Some("file-100000.pdf"));
    assert!(first.more);
    let started = Instant::now();
    let nothing = Wanted {
        text: "nowhere".into(),
        ..m.all()
    };
    assert!(m.names(nothing).await.is_empty());
    let whole_took = started.elapsed();
    println!("first page {first_took:?}, whole mailbox {whole_took:?}");
    // Generous, for a busy machine and a build without optimization.
    assert!(first_took < Duration::from_millis(250), "{first_took:?}");
    assert!(whole_took < Duration::from_secs(4), "{whole_took:?}");
}

/// `INSERT … SELECT` takes its numbers between the two.
fn with_first(sql: &str, numbers: &str) -> String {
    sql.replacen("SELECT", &format!("{numbers} SELECT"), 1)
}
