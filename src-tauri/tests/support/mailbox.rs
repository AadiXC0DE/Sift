//! A large made-up mailbox: a hundred thousand messages with threads, labels,
//! texts and files, for measuring and for the test that guards what was
//! measured. Every address ends in `.example`, and the same number always makes
//! the same mail.
//!
//! It is stored by the code that stores real mail: each message is written as
//! MIME, parsed, cleaned, indexed and read for what is in it.

use rusqlite::params;
use sift::db::{attachments::AttPut, imap::FolderCursor, messages::MsgUpsert, Db};
use sift::dto::{Label, MessageRef};
use sift::provider::imap::convert::parse_raw;
use sift::provider::{store_parsed, DbSink, MetadataBatch, SyncSink};
use std::collections::VecDeque;

/// Goes up when the same number makes other mail than before.
pub const VERSION: u32 = 1;

pub const LABELS: [&str; 24] = [
    "Travel",
    "Receipts",
    "Clients",
    "Clients/Acme",
    "Clients/Globex",
    "Family",
    "School",
    "House",
    "Taxes",
    "Hiring",
    "Legal",
    "Events",
    "Press",
    "Design",
    "Support",
    "Health",
    "Car",
    "Music",
    "Garden",
    "Books",
    "Team",
    "Board",
    "Newsletters",
    "Later",
];
const FIRST: [&str; 30] = [
    "Maya", "Jonas", "Priya", "Tomas", "Leila", "Anders", "Mei", "Samuel", "Karin", "Omar",
    "Julia", "Diego", "Hanna", "Yusuf", "Clara", "Ivan", "Noor", "Peter", "Aisha", "Lars", "Elena",
    "Marcus", "Sofia", "Daniel", "Ingrid", "Paulo", "Nina", "Viktor", "Ruth", "Emil",
];
const LAST: [&str; 30] = [
    "Chen",
    "Weber",
    "Raman",
    "Reyes",
    "Haddad",
    "Holm",
    "Tanaka",
    "Okafor",
    "Lindqvist",
    "Farouk",
    "Stern",
    "Marin",
    "Koski",
    "Demir",
    "Novak",
    "Petrov",
    "Rahman",
    "Bauer",
    "Diallo",
    "Berg",
    "Costa",
    "Hughes",
    "Rossi",
    "Klein",
    "Dahl",
    "Silva",
    "Varga",
    "Orlov",
    "Adler",
    "Lund",
];
const SHOPS: [&str; 40] = [
    "northwind",
    "contoso",
    "fabrikam",
    "adventure",
    "tailspin",
    "wingtip",
    "litware",
    "proseware",
    "lucerne",
    "coho",
    "alpine",
    "humongous",
    "margies",
    "treyresearch",
    "woodgrove",
    "datum",
    "citypower",
    "consolidated",
    "fourthcoffee",
    "graphicdesign",
    "meridian",
    "gardensupply",
    "printworks",
    "railways",
    "airways",
    "parcels",
    "bookshelf",
    "cinema",
    "gym",
    "grocer",
    "bank",
    "insurer",
    "telecom",
    "energy",
    "water",
    "museum",
    "theatre",
    "hotels",
    "bikes",
    "records",
];
/// Words people search for, between all the others.
const COMMON: [&str; 40] = [
    "meeting",
    "invoice",
    "budget",
    "contract",
    "report",
    "quarterly",
    "project",
    "update",
    "please",
    "tomorrow",
    "schedule",
    "review",
    "customer",
    "delivery",
    "payment",
    "draft",
    "question",
    "weekend",
    "travel",
    "team",
    "design",
    "launch",
    "proposal",
    "feedback",
    "agenda",
    "office",
    "summer",
    "ticket",
    "account",
    "offer",
    "change",
    "plan",
    "photos",
    "address",
    "phone",
    "order",
    "thanks",
    "numbers",
    "call",
    "friday",
];

/// The same numbers every time, on every computer.
pub struct Dice(u64);

impl Dice {
    pub fn new(seed: u64) -> Self {
        Self(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1)
    }

    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    pub fn below(&mut self, n: usize) -> usize {
        (self.next() >> 11) as usize % n
    }

    /// True in so many of a thousand cases.
    fn chance(&mut self, of_1000: usize) -> bool {
        self.below(1000) < of_1000
    }

    pub fn of<'a, T>(&mut self, all: &'a [T]) -> &'a T {
        &all[self.below(all.len())]
    }

    /// A made-up word. A few are said all the time and most hardly ever.
    fn word(&mut self) -> String {
        const PARTS: [&str; 24] = [
            "ba", "lo", "ri", "ten", "mu", "sha", "ve", "kor", "ni", "pel", "dra", "so", "gim",
            "ta", "hu", "wen", "fi", "zar", "o", "len", "cas", "tro", "yu", "bel",
        ];
        let rare = self.below(100) * self.below(100) * self.below(100) / 160;
        let mut own = Dice::new(rare as u64 + 7);
        let mut word: String = (0..2 + own.below(3)).map(|_| *own.of(&PARTS)).collect();
        if self.chance(150) {
            word = self.of(&COMMON).to_string();
        }
        word
    }

    fn words(&mut self, n: usize) -> String {
        let words: Vec<String> = (0..n).map(|_| self.word()).collect();
        words.join(" ")
    }
}

struct Thread {
    id: String,
    subject: String,
    person: (String, String),
}

/// One message as a server gives it.
pub struct Mail {
    pub meta: MsgUpsert,
    pub raw: Vec<u8>,
}

/// Writes mail for some accounts, from the oldest to the newest.
pub struct Writer {
    dice: Dice,
    accounts: Vec<String>,
    recent: Vec<VecDeque<Thread>>,
    written: u64,
}

impl Writer {
    pub fn new(accounts: Vec<String>, seed: u64) -> Self {
        Self {
            dice: Dice::new(seed),
            recent: accounts.iter().map(|_| VecDeque::new()).collect(),
            accounts,
            // Ids of mail that arrives later never meet those that are here.
            written: seed << 32,
        }
    }

    /// The next message, sent at `at`. `age` is 0 for the newest mail and 1 for
    /// the oldest: old mail was mostly archived.
    pub fn write(&mut self, at: i64, age: f64) -> Mail {
        self.written += 1;
        let d = &mut self.dice;
        let which = match d.below(10) {
            0..=5 => 0,
            6..=8 => 1,
            _ => 2,
        } % self.accounts.len();
        let account = self.accounts[which].clone();
        let id = format!("{:x}", 0x1700_0000_0000_0000u64 + self.written * 7919);
        let kind = d.below(100);
        let (people, letter) = (kind < 36, kind >= 58);
        let again = people && !self.recent[which].is_empty() && d.chance(720);
        let thread = if again {
            let at = d.below(self.recent[which].len());
            let t = &self.recent[which][at];
            Thread {
                id: t.id.clone(),
                subject: format!("Re: {}", t.subject.trim_start_matches("Re: ")),
                person: t.person.clone(),
            }
        } else {
            let (first, last) = (*d.of(&FIRST), *d.of(&LAST));
            let shop = *d.of(&SHOPS);
            let person = if people {
                let house = *d.of(&SHOPS[..12]);
                let address = format!(
                    "{}.{}@{house}.example",
                    first.to_lowercase(),
                    last.to_lowercase()
                );
                (format!("{first} {last}"), address)
            } else {
                let name = format!("{}{}", shop[..1].to_uppercase(), &shop[1..]);
                let local = if letter { "news" } else { "no-reply" };
                (name, format!("{local}@{shop}.example"))
            };
            let n = 2 + d.below(5);
            Thread {
                id: id.clone(),
                subject: d.words(n),
                person,
            }
        };
        if people && !again {
            self.recent[which].push_back(Thread {
                id: thread.id.clone(),
                subject: thread.subject.clone(),
                person: thread.person.clone(),
            });
            if self.recent[which].len() > 80 {
                self.recent[which].pop_front();
            }
        }
        let mine = again && d.chance(400);
        let gone = d.below(1000);
        let mut labels: Vec<String> = Vec::new();
        if gone < 20 {
            labels.push("TRASH".into());
        } else if gone < 40 {
            labels.push("SPAM".into());
        } else if mine {
            labels.push("SENT".into());
        } else if d.chance(if age < 0.25 { 750 } else { 180 }) {
            labels.push("INBOX".into());
        }
        let unread = !mine && d.chance(if people { 40 } else { 450 });
        if unread {
            labels.push("UNREAD".into());
        }
        let starred = d.chance(12);
        if starred {
            labels.push("STARRED".into());
        }
        if d.chance(330) {
            labels.push(format!("Label_{}", d.below(LABELS.len())));
        }

        let me = format!("me{which}@sift.example");
        let own = ("Me Myself".to_string(), me.clone());
        let (from, to) = if mine {
            (&own, &thread.person)
        } else {
            (&thread.person, &own)
        };
        let n = 30 + d.below(170);
        let mut text = d.words(n);
        if d.chance(1) {
            text.push_str(" terracotta");
        }
        if d.chance(5) {
            text.push_str(" the quarterly report");
        }
        if !people && !letter {
            let says = match d.below(4) {
                0 => format!(
                    "Your sign-in code is {:06}. It is valid for 10 minutes.",
                    d.below(1_000_000)
                ),
                1 => format!(
                    "Order number {}-{}. We have sent your parcel.",
                    d.below(900),
                    d.below(90_000)
                ),
                2 => format!(
                    "Amount due: €{}.40. Please pay by {} March 2027.",
                    10 + d.below(400),
                    1 + d.below(27)
                ),
                _ => String::new(),
            };
            text = format!("{says} {text}");
        }
        let file = d.chance(100).then(|| {
            let parts = 1 + d.below(2);
            let name = d.words(parts).replace(' ', "-");
            // Said in one file of forty, and in no message.
            let said = if d.chance(25) { "blueprint;" } else { "" };
            match d.below(3) {
                0 => (
                    format!("{name}.csv"),
                    "text/csv",
                    said.to_string() + &d.words(60).replace(' ', ";\r\n"),
                ),
                1 => (
                    format!("{name}.pdf"),
                    "application/pdf",
                    "%PDF-1.4 nothing".into(),
                ),
                _ => (format!("{name}.png"), "image/png", "\u{89}PNG".into()),
            }
        });
        let meta = MsgUpsert {
            id: id.clone(),
            account_id: account,
            thread_id: thread.id.clone(),
            internal_date: at,
            from_name: Some(from.0.clone()),
            from_email: Some(from.1.clone()),
            to_json: serde_json::json!([{ "n": to.0, "e": to.1 }]).to_string(),
            subject: thread.subject.clone(),
            snippet: text.chars().take(140).collect(),
            rfc_message_id: Some(format!("<{id}@sift.example>")),
            list_unsubscribe: letter.then(|| format!("<https://{}/leave>", from.1.split('@').nth(1).unwrap())),
            auth_results: Some(format!(
                "mx.google.com; dkim=pass header.i=@{0}; spf=pass smtp.mailfrom={0}; dmarc=pass header.from={0}",
                from.1.split('@').nth(1).unwrap()
            )),
            auth_results_trusted: true,
            size_estimate: Some(text.len() as i64 * 2),
            has_attachments: file.is_some(),
            is_unread: unread,
            is_starred: starred,
            is_sent_by_me: mine,
            label_ids: labels,
            ..Default::default()
        };
        let raw = mime(&meta, from, to, &text, letter, file.as_ref());
        Mail { meta, raw }
    }
}

fn mime(
    meta: &MsgUpsert,
    from: &(String, String),
    to: &(String, String),
    text: &str,
    letter: bool,
    file: Option<&(String, &str, String)>,
) -> Vec<u8> {
    let paragraphs: Vec<String> = (text.split(' ').collect::<Vec<_>>())
        .chunks(40)
        .map(|c| c.join(" "))
        .collect();
    let html = if letter {
        let rows: String = (paragraphs.iter())
            .map(|p| format!("<tr><td style=\"padding:12px 24px;font-family:Arial\"><p>{p}</p><a href=\"https://shop.example/{}\">More</a></td></tr>", p.len()))
            .collect();
        format!("<html><head><style>td{{color:#333}}</style></head><body><table width=\"600\" align=\"center\">{rows}</table></body></html>")
    } else {
        paragraphs.iter().map(|p| format!("<p>{p}</p>")).collect()
    };
    let list = meta.list_unsubscribe.as_deref();
    let list = list.map_or(String::new(), |l| format!("List-Unsubscribe: {l}\r\n"));
    let mut raw = format!(
        "From: \"{}\" <{}>\r\nTo: \"{}\" <{}>\r\nSubject: {}\r\nMessage-ID: {}\r\n{list}MIME-Version: 1.0\r\nContent-Type: multipart/mixed; boundary=\"m\"\r\n\r\n--m\r\nContent-Type: multipart/alternative; boundary=\"a\"\r\n\r\n--a\r\nContent-Type: text/plain; charset=utf-8\r\n\r\n{}\r\n--a\r\nContent-Type: text/html; charset=utf-8\r\n\r\n{html}\r\n--a--\r\n",
        from.0, from.1, to.0, to.1, meta.subject, meta.rfc_message_id.as_deref().unwrap(),
        paragraphs.join("\r\n\r\n"),
    );
    if let Some((name, mime, content)) = file {
        raw.push_str(&format!(
            "--m\r\nContent-Type: {mime}; name=\"{name}\"\r\nContent-Disposition: attachment; filename=\"{name}\"\r\n\r\n{content}\r\n"
        ));
    }
    raw.push_str("--m--\r\n");
    raw.into_bytes()
}

/// Three accounts with their labels, and no mail yet.
pub async fn accounts(db: &Db) -> Vec<String> {
    let mut ids = vec![];
    for n in 0..3 {
        let account = db
            .new_account(&format!("me{n}@sift.example"), None, None)
            .await
            .unwrap();
        db.accounts_set_auth_kind(&account.id, "app_password")
            .await
            .unwrap();
        let system = [
            "INBOX",
            "STARRED",
            "SENT",
            "DRAFT",
            "SPAM",
            "TRASH",
            "UNREAD",
            "IMPORTANT",
        ];
        let system = system.map(|id| (id.to_string(), id, "system"));
        let own = LABELS.iter().enumerate();
        let own = own.map(|(i, name)| (format!("Label_{i}"), *name, "user"));
        for (order, (id, name, kind)) in system.into_iter().chain(own).enumerate() {
            let label = Label {
                account_id: account.id.clone(),
                id,
                name: name.into(),
                kind: kind.into(),
                visible: true,
                sort_order: order as i64,
                ..Default::default()
            };
            db.labels_upsert(&label).await.unwrap();
        }
        let sink = DbSink::new(db.clone());
        sink.imap_set_folder(&account.id, &folder(0)).await.unwrap();
        ids.push(account.id);
    }
    ids
}

/// Fill an empty database with mail of the last six years, and say now and then
/// how far it is. Without `texts` there are only headers, which is what a sync
/// brings first and takes a fraction of the time.
pub async fn fill(db: &Db, messages: usize, texts: bool, progress: impl Fn(usize)) -> Vec<String> {
    const AT_ONCE: usize = 500;
    const DAYS: i64 = 6 * 365;
    assert!(db.accounts_list().await.unwrap().is_empty(), "not empty");
    let accounts = accounts(db).await;
    let sink = DbSink::new(db.clone());
    let mut writer = Writer::new(accounts.clone(), 1);
    let now = sift::db::now_ms();
    let step = DAYS * 86_400_000 / messages as i64;
    let mut uid = 0;
    let mut done = 0;
    while done < messages {
        let batch: Vec<Mail> = (done..messages.min(done + AT_ONCE))
            .map(|i| {
                let age = 1.0 - i as f64 / messages as f64;
                writer.write(now - (messages - i) as i64 * step, age)
            })
            .collect();
        for account in &accounts {
            let own: Vec<&Mail> = (batch.iter())
                .filter(|m| m.meta.account_id == *account)
                .collect();
            store_headers(&sink, account, &own, &mut uid).await;
            if texts {
                store_texts(&sink, account, &own).await;
            }
        }
        done += batch.len();
        progress(done);
    }
    for account in &accounts {
        db.accounts_set_state(account, "partial").await.unwrap();
    }
    // What a mailbox from before today has had read already.
    db.write(|c| Ok(c.execute_batch("DELETE FROM headers_to_read; DELETE FROM rule_queue;")?))
        .await
        .unwrap();
    sift::attachments::text::read_new_files(db).await.unwrap();
    accounts
}

fn folder(uid: i64) -> FolderCursor {
    FolderCursor {
        role: "all".into(),
        name: "[Gmail]/All Mail".into(),
        uidvalidity: 1,
        uidnext: uid + 1,
        highestmodseq: Some(uid),
        exists_count: uid,
        last_full_scan: None,
    }
}

/// Store mail the way a sync does: all the headers in one commit.
pub async fn store_headers(sink: &DbSink, account: &str, mail: &[&Mail], uid: &mut i64) {
    let uid_pairs = (mail.iter())
        .map(|m| {
            *uid += 1;
            (*uid, m.meta.id.clone())
        })
        .collect();
    let batch = MetadataBatch {
        account_id: account.into(),
        cursor: folder(*uid),
        messages: mail.iter().map(|m| m.meta.clone()).collect(),
        attachments: Vec::<AttPut>::new(),
        uid_pairs,
    };
    sink.commit_metadata_batch(&batch).await.unwrap();
}

/// And then the texts, one by one.
pub async fn store_texts(sink: &DbSink, account: &str, mail: &[&Mail]) {
    for m in mail {
        let parsed = parse_raw(&m.raw).unwrap();
        let message = MessageRef::new(account, &m.meta.id);
        store_parsed(sink, &message, &parsed).await.unwrap();
    }
}

/// What an AI and the user would have added over time: lines and answers for
/// new mail, a sorted tab, logos.
pub async fn work_on(db: &Db, tab: &str) {
    let tab = tab.to_string();
    db.write(move |c| {
        c.execute_batch(
            "INSERT INTO prepared (account_id,thread_id,message_id,state,line,needs,replies)
               SELECT t.account_id, t.id, (SELECT m.id FROM messages m WHERE m.account_id=t.account_id AND m.thread_id=t.id ORDER BY m.internal_date DESC LIMIT 1),
                 'ready', 'Asks whether Friday still works', CASE WHEN rowid%5=0 THEN 'reply' ELSE 'nothing' END, '[]'
               FROM threads t WHERE t.in_inbox=1 AND t.split='people' ORDER BY t.last_message_at DESC LIMIT 1500;
             INSERT OR IGNORE INTO faces (domain,png,look,likeness,since,tried_at,found)
               SELECT DISTINCT substr(from_email, instr(from_email,'@')+1), x'00', 'plain', x'00', 0, 4000000000000, 1 FROM messages WHERE is_sent_by_me=0;",
        )?;
        c.execute(
            "INSERT INTO sorted (account_id,thread_id,message_id,tab_id,reason)
               SELECT p.account_id, p.thread_id, p.message_id, CASE WHEN p.rowid%4=0 THEN ?1 END, 'about money' FROM prepared p",
            params![tab],
        )?;
        Ok(())
    })
    .await
    .unwrap();
}
