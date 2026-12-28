use super::*;

impl Fake {
    async fn ask_all(&self, question: &str) -> (Output, Vec<Event>) {
        let task = Task::Ask {
            account_ids: self.accounts.clone(),
            question: question.into(),
            earlier: vec![],
        };
        let (output, events) = self.run(task).await;
        (output.unwrap(), events)
    }
}

#[tokio::test]
async fn every_matching_message_is_read_and_sift_adds_up() {
    let plan = r#"{"searches":["zzq"],"every":true,"amounts":true}"#;
    // The newest is first.
    let found = json!({ "lines": [
        { "n": 1, "what": "Posters", "who": "Print Works", "day": "", "amount": "€40.00", "value": 40.0, "currency": "EUR" },
        { "n": 2, "what": "Reminder", "who": "Print Works", "day": "", "amount": "€1,840.00", "value": 1840.0, "currency": "EUR" },
        { "n": 3, "what": "Invoice 7", "who": "Print Works", "day": "", "amount": "€1,840.00", "value": 1840.0, "currency": "EUR" },
        { "n": 3, "what": "Made up", "who": "", "day": "", "amount": "€99", "value": 99.0, "currency": "EUR" },
    ] });
    let sorted = json!({ "title": "Paid to Print Works", "same": [], "out": [] });
    let fake = fake(&[plan, &found.to_string(), &sorted.to_string()]).await;
    for (id, text) in [
        ("zzq-1", "zzq Invoice 7 from Print Works: €1,840.00 to pay."),
        ("zzq-2", "zzq A reminder: €1,840.00 is still open."),
        ("zzq-3", "zzq Your receipt: €40.00. Thank you."),
    ] {
        fake.message(id, id, false, text).await;
    }
    let (output, events) = fake.ask_all("How much did we pay Print Works?").await;
    let ledger = output.ledger.unwrap();
    assert_eq!(ledger.read, 3);
    assert!(ledger.sum && !ledger.more);
    assert_eq!(ledger.lines.len(), 4);
    let made_up = ledger.lines.iter().find(|l| l.what == "Made up").unwrap();
    assert!(!made_up.sure, "it isn't in the message");
    assert!(ledger.lines.iter().filter(|l| l.sure).count() == 3);
    assert!(matches!(&events[1], Event::Reading { done: 0, total: 3 }));
    assert!(matches!(&events[2], Event::Reading { done: 3, total: 3 }));
    let sent = fake.sent().await;
    assert_eq!(sent.len(), 3);
    assert!(
        !sent[0].1.to_string().contains("1,840"),
        "searched before it is read"
    );
    assert_eq!(sent[1].1["messages"].as_array().unwrap().len(), 3);
    assert_eq!(sent[1].1["amounts"], true);
    assert!(sent[2].1["lines"][0].get("text").is_none());
}

/// `SIFT_JUDGE_MODEL=sonnet cargo test --lib judge_big_questions -- --ignored --nocapture`
#[tokio::test]
#[ignore = "needs Claude Code or Codex, signed in"]
async fn judge_big_questions() {
    let mut fake = fake(&[]).await;
    fake.use_real_model();
    for (id, days, text) in [
        ("Invoice 1998", 320, "Dear Nora, invoice 1998 for the business cards: €212.50, due in 14 days. Print Works"),
        ("Receipt 1998", 308, "Thank you, we received your payment of €212.50 for invoice 1998. Print Works"),
        ("Offer brochure", 250, "Dear Nora, here is our offer for the brochure: €3,900.00 for 2,000 copies. Tell us if you want to go ahead. Print Works"),
        ("Invoice 2044", 120, "Dear Nora, please find invoice 2044 for the window lettering. Net €500.00, VAT €125.00, total €625.00. Print Works"),
        ("Invoice 2071", 20, "Invoice 2071 for the posters, €1,840.00, is due on Friday. Print Works"),
        ("Reminder 2071", 6, "Friendly reminder: €1,840.00 for invoice 2071 is still open. Print Works"),
        ("Receipt 2071", 3, "We received €1,840.00 for invoice 2071. Thank you! Print Works"),
        ("Credit", 2, "Credit note: we have refunded €40.00 for the damaged posters from invoice 2071. Print Works"),
        ("Last year", 600, "Invoice 1504, €99.00. Print Works"),
        ("Printing tips", 40, "Print Works News: 20 % off all flyers this month, from €29. Unsubscribe"),
        ("Printwerk", 50, "Rechnung 77 der Printwerk GmbH über 310,00 € für Aufkleber."),
        ("Flight LIS", 210, "Your booking K7WQ2P: Berlin (BER) to Lisbon (LIS) on 2 June 2026, 9:40. Return 6 June. €189.00 paid."),
        ("Checkin LIS", 209, "Time to check in for your flight to Lisbon, booking K7WQ2P."),
        ("Train", 90, "Your ticket Stockholm to Copenhagen, 29 September 2026, 08:21. SEK 595.00"),
        ("Cancelled", 60, "Your flight Berlin to Paris on 3 November 2026 was cancelled at your request. €140.00 will be refunded."),
    ] {
        fake.message(id, id, false, text).await;
        fake.sql_with(
            "UPDATE messages SET internal_date=?, from_name='Sender' WHERE id=?",
            crate::db::now_ms() - days * 86_400_000,
            id,
        )
        .await;
    }
    for question in [
        "How much did we pay Print Works this year?",
        "Which trips did I book in 2026?",
        "What was the total of invoice 2044?",
        "How many invoices did I get this year?",
    ] {
        let started = std::time::Instant::now();
        let (output, events) = fake.ask_all(question).await;
        println!("\n=== {question} {:.1}s", started.elapsed().as_secs_f32());
        if let Some(Event::Searching { searches }) = events.first() {
            println!("  searched {searches:?}");
        }
        println!("  {}", output.text);
        for l in output.ledger.iter().flat_map(|l| &l.lines) {
            println!(
                "    {} | {} | {} | {:?} {} sure={} also={} out={:?} from “{}”",
                l.day,
                l.what,
                l.who,
                l.amount,
                l.currency,
                l.sure,
                l.also.len(),
                l.out,
                l.source.subject
            );
        }
    }
}
