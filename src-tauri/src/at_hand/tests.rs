use super::*;
use crate::db::messages::MsgUpsert;
use crate::db::Db;
use crate::dto::MessageRef;
use chrono::TimeZone;
use std::collections::BTreeMap;

/// One mail of the corpus.
struct Sample {
    name: String,
    from: (String, String),
    subject: String,
    /// What it carries, as words.
    want: Vec<String>,
    body: String,
}

/// Mails begin with `=== name`, then come `from`, `subject` and `want`, and
/// after `---` the body: HTML when it begins with a tag, and plain text
/// otherwise. `want` is a kind and what must be found; `-` stands for nothing,
/// and words with a space are in quotes.
fn corpus(text: &str) -> Vec<Sample> {
    let mut out = vec![];
    for part in text.split("\n=== ").skip(1) {
        let (head, body) = part.split_once("\n---\n").expect("a body");
        let mut lines = head.lines();
        let name = lines.next().unwrap().to_string();
        let mut sample = Sample {
            name,
            from: Default::default(),
            subject: String::new(),
            want: vec![],
            body: body.trim_end().to_string(),
        };
        for line in lines {
            let (field, value) = line.split_once(": ").expect(line);
            match field {
                "from" => {
                    let (name, email) = value.split_once(" <").expect(line);
                    sample.from = (name.into(), email.trim_end_matches('>').into());
                }
                "subject" => sample.subject = value.into(),
                "want" => sample.want = words_of(value),
                other => panic!("{other} in {}", sample.name),
            }
        }
        out.push(sample);
    }
    out
}

fn words_of(text: &str) -> Vec<String> {
    let mut out = vec![String::new()];
    let mut quoted = false;
    for c in text.chars() {
        match c {
            '"' => quoted = !quoted,
            ' ' if !quoted => out.push(String::new()),
            c => out.last_mut().unwrap().push(c),
        }
    }
    out
}

/// When all of it was received.
fn received() -> i64 {
    chrono::Local
        .with_ymd_and_hms(2026, 12, 29, 14, 5, 0)
        .unwrap()
        .timestamp_millis()
}

fn facts_in(sample: &Sample) -> Vec<Fact> {
    let html = sample.body.starts_with('<').then_some(sample.body.as_str());
    let text = crate::render::text::body_text(html, html.is_none().then_some(&*sample.body));
    let markup = html.map(markup::read).unwrap_or_default();
    read(&Mail {
        from_name: &sample.from.0,
        from_email: &sample.from.1,
        subject: &sample.subject,
        at: received(),
        text: &text,
        markup: &markup,
        passes: vec![],
    })
}

/// A fact in the words of the corpus.
fn said(fact: &Fact) -> Vec<String> {
    let or_none = |s: &Option<String>| s.clone().unwrap_or("-".into());
    let mut out = vec![fact.kind().to_string()];
    match fact {
        Fact::Code(c) => {
            out.push(c.code.clone());
            if c.stated {
                out.push(format!("{}m", (c.until - received()) / 60_000));
            }
        }
        Fact::Parcel(p) => {
            let state = p.state.map(|s| format!("{s:?}").to_lowercase());
            out.extend([
                or_none(&p.number),
                or_none(&p.carrier),
                or_none(&p.day),
                or_none(&state),
            ]);
        }
        Fact::Trip(t) => {
            let leg = &t.legs[0];
            let name = |p: &Place| p.code.clone().unwrap_or(p.name.clone());
            let route = leg
                .to
                .iter()
                .fold(name(&leg.from), |from, to| format!("{from}>{}", name(to)));
            out.extend([
                format!("{:?}", t.mode).to_lowercase(),
                or_none(&t.reference),
                route,
                leg.start.local.clone(),
            ]);
        }
        Fact::Booking(b) => {
            out.extend([
                format!("{:?}", b.what).to_lowercase(),
                b.name.clone(),
                b.start.local.clone(),
            ]);
        }
        Fact::Bill(b) => out.extend([b.amount.clone(), b.day.clone(), or_none(&b.number)]),
    }
    out
}

/// Read some mails, print how it went for each kind, and return what is
/// wrong. Run with `--nocapture` to see the numbers.
fn faults(name: &str, samples: &[Sample]) -> Vec<String> {
    // Right, wrong and missed.
    let mut score: BTreeMap<String, [usize; 3]> = BTreeMap::new();
    let mut faults = vec![];
    for sample in samples {
        let found: Vec<Vec<String>> = facts_in(sample).iter().map(said).collect();
        let wanted = (!sample.want.is_empty()).then_some(&sample.want);
        for fact in &found {
            let right = Some(fact) == wanted;
            score.entry(fact[0].clone()).or_default()[usize::from(!right)] += 1;
        }
        if let Some(wanted) = wanted.filter(|w| !found.contains(w)) {
            score.entry(wanted[0].clone()).or_default()[2] += 1;
        }
        if found.iter().collect::<Vec<_>>() != wanted.into_iter().collect::<Vec<_>>() {
            faults.push(format!("{}: {found:?}, not {wanted:?}", sample.name));
        }
    }
    let carry = samples.iter().filter(|s| !s.want.is_empty()).count();
    println!(
        "{name}: {carry} mails with a fact, {} without",
        samples.len() - carry
    );
    for (kind, [right, wrong, missed]) in &score {
        println!(
            "  {kind}: precision {:.0} %, recall {:.0} % ({right} right, {wrong} wrong, {missed} missed)",
            100.0 * *right as f64 / (right + wrong).max(1) as f64,
            100.0 * *right as f64 / (right + missed).max(1) as f64,
        );
    }
    faults
}

#[test]
fn the_corpus() {
    let mut all = corpus(include_str!("corpus/positive.txt"));
    let negative = corpus(include_str!("corpus/negative.txt"));
    assert!(all.len() >= 60 && negative.len() >= 60);
    all.extend(negative);
    let mut wrong = faults("corpus", &all);
    wrong.extend(faults("unseen", &corpus(include_str!("corpus/unseen.txt"))));
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// Prints what is found in real templates, to look for what is wrong:
/// `SIFT_MAIL_IN=<folder of .html> cargo test --lib at_hand -- --ignored --nocapture`
#[test]
#[ignore = "needs a folder of mail"]
fn what_is_found_in_a_folder_of_mail() {
    let mut folders = vec![std::path::PathBuf::from(
        std::env::var("SIFT_MAIL_IN").unwrap(),
    )];
    let mut read_files = 0;
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(folder).unwrap().flatten() {
            let path = entry.path();
            if path.is_dir() {
                folders.push(path);
            } else if path.extension().is_some_and(|e| e == "html") {
                let body = std::fs::read(&path).unwrap();
                let sample = Sample {
                    name: path.display().to_string(),
                    from: ("Somebody".into(), "somebody@example.com".into()),
                    subject: String::new(),
                    want: vec![],
                    body: format!("<!-- -->{}", String::from_utf8_lossy(&body)),
                };
                read_files += 1;
                for fact in facts_in(&sample) {
                    println!("{}: {:?}", sample.name, said(&fact));
                }
            }
        }
    }
    println!("{read_files} files");
}

fn of(name: &str) -> Vec<Fact> {
    let all = corpus(include_str!("corpus/positive.txt"));
    facts_in(all.iter().find(|s| s.name == name).expect(name))
}

#[test]
fn a_trip_has_every_leg_with_the_clock_of_its_place() {
    let Fact::Trip(trip) = &of("trip: a flight")[0] else {
        panic!()
    };
    let leg = &trip.legs[0];
    assert_eq!(
        (leg.number.as_deref(), leg.seat.as_deref()),
        (Some("LH 1166"), Some("14C"))
    );
    assert_eq!(
        (leg.from.name.as_str(), leg.terminal.as_deref()),
        ("Frankfurt", Some("1"))
    );
    let end = leg.end.as_ref().unwrap();
    assert_eq!(end.local, "2027-01-03T11:05");
    // Three hours in the air, with an hour between the two places.
    assert_eq!(end.at.unwrap() - leg.start.at.unwrap(), 3 * 3_600_000);

    let Fact::Trip(trip) = &of("trip: there and back, sloppy")[0] else {
        panic!()
    };
    let legs: Vec<_> = trip
        .legs
        .iter()
        .map(|l| (l.number.as_deref().unwrap(), l.start.local.as_str()))
        .collect();
    assert_eq!(
        legs,
        [
            ("SH 410", "2027-02-12T06:40"),
            ("SH 411", "2027-02-15T10:30")
        ]
    );
    // No zone in the mail: the airport's own.
    let at = chrono::Utc
        .with_ymd_and_hms(2027, 2, 12, 5, 40, 0)
        .unwrap()
        .timestamp_millis();
    assert_eq!(trip.legs[0].start.at, Some(at));
}

#[test]
fn two_travellers_are_one_trip() {
    let all = corpus(include_str!("corpus/unseen.txt"));
    let sample = all
        .iter()
        .find(|s| s.name == "an airline with two travellers")
        .unwrap();
    let facts = facts_in(sample);
    let [Fact::Trip(trip)] = &facts[..] else {
        panic!("{facts:?}")
    };
    assert_eq!(trip.legs.len(), 1);
    assert_eq!(trip.legs[0].seat.as_deref(), Some("7A, 7B"));
}

/// Greenwich in the markup and the clock on the wall in the mail.
#[test]
fn the_time_the_reader_sees_is_the_right_one() {
    let around = |shown: &str| schema::Around {
        at: 0,
        sender: String::new(),
        shown: dates::clocks(shown),
    };
    let rome = Some(chrono_tz::Europe::Rome);
    let local = |text: &str, zone, shown: &str| {
        schema::moment(text, zone, &around(shown)).map(|m| (m.local, m.at.is_some()))
    };
    let some = |local: &str, known| Some((local.to_string(), known));
    assert_eq!(
        local("2027-01-20T10:15:00Z", rome, "leaves 10:15"),
        some("2027-01-20T10:15", true)
    );
    assert_eq!(
        local("2027-01-20T09:15:00Z", rome, "leaves 10:15"),
        some("2027-01-20T10:15", true)
    );
    assert_eq!(
        local("2027-01-20T10:15:00Z", rome, ""),
        some("2027-01-20", false),
        "the day is sure"
    );
    assert_eq!(
        local("2027-01-20T23:15:00Z", rome, ""),
        None,
        "not even the day is"
    );
    assert_eq!(
        local("2027-01-20T10:15:00+01:00", rome, ""),
        some("2027-01-20T10:15", true)
    );
    assert_eq!(
        local("2027-01-20T10:15:00+05:30", None, ""),
        some("2027-01-20T10:15", true)
    );
    assert_eq!(
        local("2027-01-20T10:15:00Z", None, "at 10:15"),
        some("2027-01-20T10:15", false)
    );
    assert_eq!(
        local("2027-01-20T10:15:00Z", None, "at 11:15"),
        some("2027-01-20", false)
    );
}

#[test]
fn a_parcel_leads_to_the_carriers_own_page() {
    let Fact::Parcel(parcel) = &of("parcel: markup")[0] else {
        panic!()
    };
    assert_eq!(parcel.what.as_deref(), Some("Linen tablecloth"));
    assert_eq!(parcel.shop.as_deref(), Some("Hearth & Loom"));
    assert_eq!(parcel.window, Some(("13:00".into(), "15:00".into())));
    assert_eq!(
        parcel.link.as_deref(),
        Some("https://www.ups.com/track?tracknum=1Z999AA10123456784")
    );
    let Fact::Parcel(parcel) = &of("parcel: microdata in an order")[0] else {
        panic!()
    };
    assert_eq!(
        parcel.link.as_deref(),
        Some("https://swiftly.example/t/LP00518274413")
    );
    for bad in [
        "http://a.example/",
        "javascript:alert(1)",
        "https://user:pw@a.example/",
        "https://127.0.0.1/",
        "https://localhost/",
        "file:///c:/x",
    ] {
        assert_eq!(schema::link(bad), None, "{bad}");
    }
}

// Passes -------------------------------------------------------------------

fn pkpass(pass: &serde_json::Value) -> Vec<u8> {
    use std::io::Write;
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default();
    for (name, bytes) in [
        ("icon.png", b"x".to_vec()),
        ("pass.json", pass.to_string().into_bytes()),
    ] {
        zip.start_file(name, options).unwrap();
        zip.write_all(&bytes).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

fn boarding_pass() -> serde_json::Value {
    serde_json::json!({
        "organizationName": "Lufthansa", "relevantDate": "2027-01-03T09:05+01:00",
        "barcode": { "format": "PKBarcodeFormatAztec", "message": "M1LINDQVIST/NORA", "messageEncoding": "iso-8859-1" },
        "boardingPass": {
            "transitType": "PKTransitTypeAir",
            "headerFields": [{ "key": "gate", "label": "GATE", "value": "B42" }],
            "primaryFields": [
                { "key": "origin", "label": "FRANKFURT", "value": "FRA" },
                { "key": "destination", "label": "LISBON", "value": "LIS" }
            ],
            "auxiliaryFields": [
                { "key": "flight", "label": "FLIGHT", "value": "LH1166" },
                { "key": "seat", "label": "SITZPLATZ", "value": "21F" }
            ],
            "backFields": [{ "key": "x", "label": "Booking reference", "value": "K7PWQX" }]
        }
    })
}

#[test]
fn a_boarding_pass_adds_to_what_the_mail_says() {
    let mail = |passes| Mail {
        from_name: "Lufthansa",
        at: received(),
        passes,
        ..Default::default()
    };
    let facts = read(&mail(vec![pkpass(&boarding_pass())]));
    let [Fact::Trip(trip)] = &facts[..] else {
        panic!("{facts:?}")
    };
    let leg = &trip.legs[0];
    assert_eq!(
        (
            leg.gate.as_deref(),
            leg.seat.as_deref(),
            leg.number.as_deref()
        ),
        (Some("B42"), Some("21F"), Some("LH 1166"))
    );
    assert_eq!(
        (leg.start.local.as_str(), trip.reference.as_deref()),
        ("2027-01-03T09:05", Some("K7PWQX"))
    );
    assert_eq!(
        trip.barcode,
        Some(Barcode {
            format: "aztec".into(),
            message: "M1LINDQVIST/NORA".into()
        })
    );

    // With the markup of the booking it is still one trip, and knows when it lands.
    let all = corpus(include_str!("corpus/positive.txt"));
    let body = &all
        .iter()
        .find(|s| s.name == "trip: a flight")
        .unwrap()
        .body;
    let markup = markup::read(body);
    let both = read(&Mail {
        markup: &markup,
        text: "09:05",
        ..mail(vec![pkpass(&boarding_pass())])
    });
    let [Fact::Trip(trip)] = &both[..] else {
        panic!("{both:?}")
    };
    assert_eq!(trip.legs[0].seat.as_deref(), Some("21F"));
    assert_eq!(trip.legs[0].end.as_ref().unwrap().local, "2027-01-03T11:05");
}

#[test]
fn a_ticket_is_a_booking_and_a_broken_pass_is_nothing() {
    let ticket = serde_json::json!({
        "organizationName": "Bilett", "description": "Ticket", "relevantDate": "2027-03-05T20:00+01:00",
        "eventTicket": {
            "primaryFields": [{ "key": "event", "label": "EVENT", "value": "Low Tide" }],
            "secondaryFields": [{ "key": "venue", "label": "VENUE", "value": "Kulturhuset, Sergels torg 3" }]
        }
    });
    let mail = |bytes| Mail {
        at: received(),
        passes: vec![bytes],
        ..Default::default()
    };
    let facts = read(&mail(pkpass(&ticket)));
    let [Fact::Booking(booking)] = &facts[..] else {
        panic!("{facts:?}")
    };
    assert_eq!(
        (booking.name.as_str(), booking.place.as_deref()),
        ("Low Tide", Some("Kulturhuset, Sergels torg 3"))
    );

    let mut voided = boarding_pass();
    voided["voided"] = true.into();
    let mut huge = boarding_pass();
    huge["padding"] = "x".repeat(600 * 1024).into();
    for bytes in [
        pkpass(&voided),
        pkpass(&huge),
        b"PK no zip".to_vec(),
        vec![],
    ] {
        assert_eq!(read(&mail(bytes)), []);
    }
}

// The database -------------------------------------------------------------

struct Ctx {
    db: Db,
    account: String,
    _dir: tempfile::TempDir,
}

impl Ctx {
    async fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::open(dir.path()).unwrap();
        let account = db
            .new_account("nora@post.example", None, None)
            .await
            .unwrap()
            .id;
        Self {
            db,
            account,
            _dir: dir,
        }
    }

    fn message(&self, id: &str) -> MessageRef {
        MessageRef::new(self.account.clone(), id)
    }

    async fn listed(
        &self,
        id: &str,
        thread: &str,
        minutes_ago: i64,
        subject: &str,
        labels: &[&str],
    ) {
        let message = MsgUpsert {
            id: id.into(),
            account_id: self.account.clone(),
            thread_id: thread.into(),
            internal_date: now_ms() - minutes_ago * 60_000,
            from_name: Some("Halden Bank".into()),
            from_email: Some("no-reply@halden.example".into()),
            subject: subject.into(),
            label_ids: labels.iter().map(|l| l.to_string()).collect(),
            auth_results: Some(crate::faces::demo::confirmed("no-reply@halden.example")),
            ..Default::default()
        };
        self.db.messages_upsert(message).await.unwrap();
        self.db
            .recompute_thread(&self.account, thread)
            .await
            .unwrap();
    }

    async fn arrives(&self, id: &str, thread: &str, minutes_ago: i64, subject: &str, body: &str) {
        self.listed(id, thread, minutes_ago, subject, &["INBOX"])
            .await;
        self.with_body(id, body).await;
    }

    /// The body, on the way every transport stores it.
    async fn with_body(&self, id: &str, body: &str) {
        let html = body.starts_with('<').then(|| body.to_string());
        let parsed = crate::provider::gmail::mime::ParsedMessage {
            text: html.is_none().then(|| body.to_string()),
            html,
            ..Default::default()
        };
        let sink = crate::provider::DbSink::new(self.db.clone());
        crate::provider::store_parsed(&sink, &self.message(id), &parsed)
            .await
            .unwrap();
    }

    async fn cards(&self, thread: &str) -> Vec<cards::Card> {
        cards::of_thread(&self.db, &self.account, thread)
            .await
            .unwrap()
    }

    async fn codes(&self) -> Vec<String> {
        let accounts = [self.account.clone()];
        let found = cards::codes(&self.db, &accounts).await.unwrap();
        found.into_iter().map(|c| c.code).collect()
    }

    async fn coming(&self, days: i64) -> Vec<(String, String)> {
        let accounts = [self.account.clone()];
        let to = now_ms() + days * 86_400_000;
        let found = cards::coming(&self.db, &accounts, now_ms(), to, chrono_tz::Tz::UTC)
            .await
            .unwrap();
        found
            .into_iter()
            .map(|c| (c.fact.kind().to_string(), c.when.first_day))
            .collect()
    }

    async fn count(&self, table: &str) -> i64 {
        let sql = format!("SELECT count(*) FROM {table}");
        self.db
            .read(move |c| Ok(c.query_row(&sql, [], |r| r.get(0))?))
            .await
            .unwrap()
    }
}

fn in_days(days: i64) -> String {
    (chrono::Utc::now().date_naive() + chrono::Duration::days(days)).to_string()
}

const CODE: &str = "Your verification code is 482913. It expires in 10 minutes.";

fn tracked(day: i64, status: &str) -> String {
    serde_json::json!({
        "@type": "ParcelDelivery", "trackingNumber": "1Z999AA10123456784", "carrier": { "name": "UPS" },
        "expectedArrivalUntil": in_days(day), "deliveryStatus": status,
    })
    .to_string()
}

fn html(json: &str) -> String {
    format!("<script type=\"application/ld+json\">{json}</script><p>Hello</p>")
}

#[tokio::test]
async fn a_code_is_offered_while_it_works() {
    let ctx = Ctx::new().await;
    ctx.arrives("old", "t1", 11, "Sign in", CODE).await;
    assert!(ctx.codes().await.is_empty(), "it worked for ten minutes");
    ctx.arrives("new", "t2", 1, "Sign in", CODE).await;
    ctx.arrives("newer", "t3", 0, "Sign in", "Your sign-in code is 551204.")
        .await;
    assert_eq!(ctx.codes().await, ["551204", "482913"], "the newest first");
    // The card stays, and says how it stands.
    let old = ctx.cards("t1").await;
    assert!(matches!(&old[0].fact, Fact::Code(c) if c.stated && !works(c)));
}

#[tokio::test]
async fn spam_trash_and_own_mail_say_nothing() {
    let ctx = Ctx::new().await;
    for (id, label) in [("a", "SPAM"), ("b", "TRASH")] {
        ctx.listed(id, id, 0, "Sign in", &[label]).await;
        ctx.with_body(id, CODE).await;
    }
    assert_eq!(ctx.count("facts").await, 0);
    // One that was read before it went to the bin is quiet from then on.
    ctx.arrives("c", "c", 0, "Sign in", CODE).await;
    assert_eq!(ctx.codes().await.len(), 1);
    ctx.listed("c", "c", 0, "Sign in", &["TRASH"]).await;
    assert!(ctx.codes().await.is_empty() && ctx.cards("c").await.is_empty());
}

#[tokio::test]
async fn several_mails_about_one_parcel_are_one_card_with_the_newest_state() {
    let ctx = Ctx::new().await;
    ctx.arrives(
        "m1",
        "t",
        300,
        "Shipped",
        &html(&tracked(3, "OrderInTransit")),
    )
    .await;
    ctx.arrives(
        "m2",
        "t",
        200,
        "Delayed",
        &html(&tracked(4, "OrderInTransit")),
    )
    .await;
    let cards = ctx.cards("t").await;
    assert_eq!(cards.len(), 1);
    assert_eq!(
        cards[0].message_id, "m2",
        "it stands with the newest mail about it"
    );
    assert_eq!(ctx.coming(8).await, [("parcel".to_string(), in_days(4))]);
    // The carrier writes in a conversation of its own.
    ctx.arrives(
        "m3",
        "u",
        100,
        "Your parcel",
        "Your parcel 1Z999AA10123456784 was delivered at 14:12.",
    )
    .await;
    let cards = ctx.cards("t").await;
    assert!(matches!(&cards[0].fact, Fact::Parcel(p) if p.state == Some(State::Delivered)));
    assert_eq!(ctx.coming(8).await, []);
}

#[tokio::test]
async fn what_is_not_right_is_hidden_and_stays_hidden() {
    let ctx = Ctx::new().await;
    ctx.arrives(
        "m1",
        "t",
        300,
        "Shipped",
        &html(&tracked(3, "OrderInTransit")),
    )
    .await;
    ctx.arrives(
        "m2",
        "t",
        200,
        "Delayed",
        &html(&tracked(4, "OrderInTransit")),
    )
    .await;
    ctx.db.facts_hide(&ctx.message("m2"), true).await.unwrap();
    assert!(
        ctx.cards("t").await.is_empty(),
        "the older one doesn't take its place"
    );
    assert_eq!(ctx.coming(8).await, []);
    // Better rules read it again, and it is still wrong.
    ctx.db
        .write(|c| Ok(c.execute("UPDATE facts_read SET version=0", [])?))
        .await
        .unwrap();
    store::read_older(&ctx.db, &ctx.account, (i64::MAX, String::new()), 10)
        .await
        .unwrap();
    assert!(ctx.cards("t").await.is_empty());
    ctx.db.facts_hide(&ctx.message("m2"), false).await.unwrap();
    assert_eq!(ctx.cards("t").await.len(), 1);
}

#[tokio::test]
async fn mail_from_before_is_read_once_and_markup_is_kept_for_better_rules() {
    let ctx = Ctx::new().await;
    ctx.arrives(
        "ticket",
        "t",
        60,
        "Shipped",
        &html(&tracked(3, "OrderInTransit")),
    )
    .await;
    ctx.arrives("code", "u", 90, "Sign in", CODE).await;
    // As it was before this feature: bodies, and nothing read.
    ctx.db
        .write(|c| Ok(c.execute_batch("DELETE FROM facts; UPDATE facts_read SET version=0;")?))
        .await
        .unwrap();
    let first = store::read_older(&ctx.db, &ctx.account, (i64::MAX, String::new()), 1)
        .await
        .unwrap();
    assert_eq!(
        ctx.cards("t").await.len(),
        1,
        "from the markup that was kept"
    );
    assert!(ctx.cards("u").await.is_empty(), "one at a time");
    let second = store::read_older(&ctx.db, &ctx.account, first.unwrap(), 1)
        .await
        .unwrap();
    assert_eq!(ctx.cards("u").await.len(), 1);
    assert_eq!(
        store::read_older(&ctx.db, &ctx.account, second.unwrap(), 1)
            .await
            .unwrap(),
        None
    );
    // Started again, there is nothing left to do.
    assert_eq!(
        store::read_older(&ctx.db, &ctx.account, (i64::MAX, String::new()), 9)
            .await
            .unwrap(),
        None
    );
}

#[tokio::test]
async fn turned_off_nothing_is_kept_or_read() {
    let ctx = Ctx::new().await;
    ctx.arrives("m", "t", 0, "Sign in", CODE).await;
    ctx.db
        .settings_set(serde_json::json!({ "atHand": false }))
        .await
        .unwrap();
    store::follow_setting(&ctx.db).await.unwrap();
    assert_eq!(
        (ctx.count("facts").await, ctx.count("facts_read").await),
        (0, 0)
    );
    ctx.arrives("n", "u", 0, "Sign in", CODE).await;
    assert_eq!(ctx.count("facts").await, 0);
    ctx.db
        .settings_set(serde_json::json!({ "atHand": true }))
        .await
        .unwrap();
    store::read_older(&ctx.db, &ctx.account, (i64::MAX, String::new()), 9)
        .await
        .unwrap();
    assert_eq!(ctx.count("facts").await, 2);
}

#[tokio::test]
async fn facts_go_with_their_message_and_their_account() {
    let ctx = Ctx::new().await;
    ctx.arrives("m", "t", 0, "Sign in", CODE).await;
    ctx.arrives("n", "u", 0, "Sign in", CODE).await;
    ctx.db
        .messages_delete(&ctx.message("m"), "t")
        .await
        .unwrap();
    assert_eq!(
        (ctx.count("facts").await, ctx.count("facts_read").await),
        (1, 1)
    );
    ctx.db.accounts_remove(&ctx.account).await.unwrap();
    assert_eq!(
        (ctx.count("facts").await, ctx.count("facts_read").await),
        (0, 0)
    );
}

#[tokio::test]
async fn old_codes_are_conversations_with_nothing_else() {
    const DAYS: i64 = 24 * 60;
    let ctx = Ctx::new().await;
    ctx.arrives("old", "old", 2 * DAYS, "Sign in", CODE).await;
    ctx.arrives("today", "today", 60, "Sign in", CODE).await;
    ctx.arrives("talk1", "talk", 3 * DAYS, "Sign in", CODE)
        .await;
    ctx.arrives(
        "talk2",
        "talk",
        2 * DAYS,
        "Re: Sign in",
        "Thank you, that worked!",
    )
    .await;
    ctx.listed("gone", "gone", 2 * DAYS, "Sign in", &[]).await;
    ctx.with_body("gone", CODE).await;
    let old = cards::old_codes(&ctx.db, std::slice::from_ref(&ctx.account))
        .await
        .unwrap();
    assert_eq!(
        old.iter().map(|o| o.thread_id.as_str()).collect::<Vec<_>>(),
        ["old"]
    );
}

// Days ---------------------------------------------------------------------

/// Everything has the day of the reader, and a trip several.
#[tokio::test]
async fn what_is_coming_stands_on_its_day() {
    let ctx = Ctx::new().await;
    let day = in_days(2);
    let flight = serde_json::json!({
        "@type": "FlightReservation", "reservationNumber": "K7PWQX",
        "reservationFor": {
            "@type": "Flight", "flightNumber": "NH 204",
            "departureAirport": { "iataCode": "FRA" }, "departureTime": format!("{day}T20:45:00+01:00"),
            "arrivalAirport": { "iataCode": "HND" }, "arrivalTime": format!("{}T16:50:00+09:00", in_days(3)),
        }
    });
    let car = serde_json::json!({
        "@type": "RentalCarReservation", "reservationNumber": "RL-1",
        "pickupLocation": { "name": "Rolla" }, "pickupTime": format!("{}T12:30:00+01:00", in_days(4)),
        "dropoffTime": format!("{}T10:00:00+01:00", in_days(6)),
    });
    let bill = serde_json::json!({
        "@type": "Invoice", "provider": { "name": "Halden Energy" }, "paymentDueDate": in_days(1),
        "totalPaymentDue": { "price": "84.20", "priceCurrency": "EUR" }, "paymentStatus": "PaymentDue",
    });
    ctx.arrives("f", "f", 60, "Flight", &html(&flight.to_string()))
        .await;
    ctx.arrives("c", "c", 60, "Car", &html(&car.to_string()))
        .await;
    ctx.arrives("b", "b", 60, "Bill", &html(&bill.to_string()))
        .await;
    let item = |kind: &str, days| (kind.to_string(), in_days(days));
    assert_eq!(
        ctx.coming(8).await,
        [
            item("bill", 1),
            item("trip", 2),
            item("trip", 4),
            item("trip", 6)
        ]
    );

    // In Tokyo the flight leaves on the next morning.
    let accounts = [ctx.account.clone()];
    let to = now_ms() + 8 * 86_400_000;
    let there = cards::coming(&ctx.db, &accounts, now_ms(), to, chrono_tz::Asia::Tokyo)
        .await
        .unwrap();
    let flight = there
        .iter()
        .find(|c| matches!(&c.fact, Fact::Trip(t) if t.mode == Mode::Flight))
        .unwrap();
    assert_eq!(
        (flight.when.first_day.clone(), flight.when.all_day),
        (in_days(3), false)
    );
    let bill = there.iter().find(|c| c.fact.kind() == "bill").unwrap();
    assert!(bill.when.all_day);
    assert_eq!(
        bill.when.first_day,
        in_days(1),
        "a day is the same day everywhere"
    );
}

#[test]
fn the_brief_names_one_thing_and_counts_more() {
    let item = |fact: Fact| cards::Coming {
        account_id: String::new(),
        thread_id: String::new(),
        message_id: String::new(),
        when: crate::calendar::Times {
            start: i64::MAX,
            end: i64::MAX,
            all_day: true,
            first_day: String::new(),
            last_day: String::new(),
        },
        leg: 0,
        ends: false,
        fact,
    };
    let parcel = || {
        item(Fact::Parcel(Parcel {
            shop: Some("Hearth & Loom".into()),
            ..Default::default()
        }))
    };
    let bill = item(Fact::Bill(Bill {
        who: "Halden Energy".into(),
        amount: "€84.20".into(),
        currency: None,
        day: String::new(),
        number: None,
        paid: false,
    }));
    let flight = item(of("trip: a flight").remove(0));
    let line = |items: &[cards::Coming], hide| cards::today_line(items, hide);
    assert_eq!(line(&[], false), None);
    assert_eq!(
        line(&[parcel()], false).unwrap(),
        "A parcel from Hearth & Loom arrives."
    );
    assert_eq!(line(&[parcel()], true).unwrap(), "Today: a parcel.");
    assert_eq!(
        line(std::slice::from_ref(&bill), false).unwrap(),
        "€84.20 to Halden Energy is due."
    );
    assert_eq!(
        line(std::slice::from_ref(&flight), false).unwrap(),
        "Flight to Lisbon at 09:05."
    );
    assert_eq!(
        line(&[flight, parcel(), parcel(), bill], false).unwrap(),
        "Today: a flight, 2 parcels and a bill to pay."
    );
}

#[tokio::test]
async fn the_demo_mailbox_has_one_of_each() {
    let dir = tempfile::tempdir().unwrap();
    let db = Db::open(dir.path()).unwrap();
    crate::demo::seed(&db).await.unwrap();
    let accounts = db.accounts_list().await.unwrap();
    let ids: Vec<String> = accounts.into_iter().map(|a| a.id).collect();
    let codes = cards::codes(&db, &ids).await.unwrap();
    assert_eq!(codes[0].code, "482913");
    assert_eq!(cards::old_codes(&db, &ids).await.unwrap().len(), 2);
    let zone = crate::calendar::system_zone();
    let to = now_ms() + 12 * 86_400_000;
    let coming = cards::coming(&db, &ids, now_ms(), to, zone).await.unwrap();
    let count = |kind| coming.iter().filter(|c| c.fact.kind() == kind).count();
    assert_eq!(
        (count("trip"), count("parcel"), count("booking")),
        (2, 1, 1)
    );
    assert!(count("bill") >= 1);
}

/// Every delivery used to read everything the order says was bought: one mail
/// kept an account from syncing for minutes.
#[test]
fn an_order_with_thousands_of_lines_is_read_at_once() {
    let offers: Vec<_> = (0..3_000)
        .map(|i| serde_json::json!({ "itemOffered": { "name": format!("Lamp {i}") } }))
        .collect();
    let deliveries: Vec<_> = (0..3_000)
        .map(|i| serde_json::json!({ "@type": "ParcelDelivery", "trackingNumber": format!("LAMP{i}"), "expectedArrivalUntil": "2027-03-04" }))
        .collect();
    let order = serde_json::json!({
        "@type": "Order", "acceptedOffer": offers, "orderDelivery": deliveries,
    });
    let started = std::time::Instant::now();
    let facts = super::read(&Mail {
        from_email: "shop@shop.example",
        at: chrono::Utc
            .with_ymd_and_hms(2027, 3, 1, 9, 0, 0)
            .unwrap()
            .timestamp_millis(),
        markup: &[order],
        ..Default::default()
    });
    assert!(!facts.is_empty() && facts.len() <= 12, "{}", facts.len());
    assert!(started.elapsed().as_secs() < 20, "{:?}", started.elapsed());
}

/// A bill without a number from a stranger must not take the place of a real one.
#[test]
fn two_things_without_a_number_are_two_things() {
    let bill = |who: &str| {
        Fact::Bill(Bill {
            who: who.into(),
            amount: "10.00".into(),
            currency: Some("EUR".into()),
            number: None,
            day: "2027-01-20".into(),
            paid: false,
        })
    };
    assert!(!same(&bill("Halden Energy"), &bill("Somebody")));
    assert!(!same(&bill("Halden Energy"), &bill("Halden Energy")));
}
