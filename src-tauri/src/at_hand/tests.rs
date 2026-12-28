use super::*;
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

/// Precision and recall over the whole corpus, for each kind. Run with
/// `--nocapture` to see them.
#[test]
fn the_corpus() {
    let positive = corpus(include_str!("corpus/positive.txt"));
    let negative = corpus(include_str!("corpus/negative.txt"));
    assert!(positive.len() >= 60 && negative.len() >= 60);
    // Right, wrong and missed.
    let mut score: BTreeMap<String, [usize; 3]> = BTreeMap::new();
    let mut faults = vec![];
    for sample in positive.iter().chain(&negative) {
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
    println!(
        "{} positive and {} negative mails",
        positive.len(),
        negative.len()
    );
    for (kind, [right, wrong, missed]) in &score {
        println!(
            "{kind}: precision {:.0} %, recall {:.0} % ({right} right, {wrong} wrong, {missed} missed)",
            100.0 * *right as f64 / (right + wrong).max(1) as f64,
            100.0 * *right as f64 / (right + missed).max(1) as f64,
        );
    }
    assert!(faults.is_empty(), "{}", faults.join("\n"));
}
