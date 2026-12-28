//! One request about a few texts the user changed before sending them: which
//! habits show in more than one. When is decided in `lessons`.

use super::*;
use crate::ai::background::Failed;
use crate::lessons::{Lesson, Pair, MAX_CHARS};

/// New sentences from one request.
const MOST_NEW: usize = 3;
/// A habit shows more than once.
const LEAST_SEEN: usize = 2;

/// Sentences to keep, each with the one it takes the place of.
pub async fn learn(
    state: &AppState,
    config: &AiConfig,
    session: &Session,
    pairs: &[Pair],
    known: &[Lesson],
) -> Result<Vec<(String, Option<i64>)>, Failed> {
    let runner = Runner {
        state,
        config,
        session,
        on_event: &|_| {},
    };
    let request = Request {
        instructions: prompt::learn(),
        data: json!({
            "style": config.style,
            "known": known.iter().enumerate()
                .map(|(i, l)| json!({ "n": i + 1, "text": l.text })).collect::<Vec<_>>(),
            "changes": pairs.iter().enumerate()
                .map(|(i, p)| json!({ "n": i + 1, "written": p.written, "sent": p.sent })).collect::<Vec<_>>(),
        }),
        schema: Some(prompt::learn_schema()),
        quick: false,
    };
    let answer = runner
        .request(&request, false)
        .await
        .map_err(|error| Failed {
            error,
            answered: false,
        })?;
    read(&answer, pairs, known).map_err(|error| Failed {
        error,
        answered: true,
    })
}

fn read(
    answer: &str,
    pairs: &[Pair],
    known: &[Lesson],
) -> Result<Vec<(String, Option<i64>)>, SiftError> {
    #[derive(Deserialize)]
    struct Lines {
        lessons: Vec<Line>,
    }
    #[derive(Deserialize)]
    struct Line {
        text: String,
        seen_in: Vec<usize>,
        #[serde(default)]
        replaces: usize,
    }
    let mut taken = HashSet::new();
    Ok(parse_json::<Lines>(answer)?
        .lessons
        .into_iter()
        .filter(|line| {
            let seen: HashSet<_> = line.seen_in.iter().collect();
            seen.iter()
                .filter(|n| (1..=pairs.len()).contains(n))
                .count()
                >= LEAST_SEEN
        })
        .filter_map(|line| {
            let text = line.text.split_whitespace().collect::<Vec<_>>().join(" ");
            let fits = !text.is_empty() && text.chars().count() <= MAX_CHARS && !is_content(&text);
            let new = !known.iter().any(|l| l.text.eq_ignore_ascii_case(&text));
            let instead = line.replaces.checked_sub(1).and_then(|i| known.get(i));
            let once = instead.is_none_or(|l| taken.insert(l.id));
            (fits && new && once).then(|| (text, instead.map(|l| l.id)))
        })
        .take(MOST_NEW)
        .collect())
}

/// A habit has no addresses, links and long numbers in it: that would be
/// something out of a message, on its way into all others.
fn is_content(text: &str) -> bool {
    text.contains('@')
        || text.contains("://")
        || text
            .split_whitespace()
            .any(|w| w.chars().filter(char::is_ascii_digit).count() >= 3)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_lesson_has_to_show_twice_and_is_about_no_message() {
        let pair = |id| Pair {
            id,
            account_id: "a".into(),
            written: String::new(),
            sent: String::new(),
            at: 0,
        };
        let known = [
            Lesson {
                id: 7,
                text: "Signs with Nora".into(),
                seen: true,
            },
            Lesson {
                id: 8,
                text: "No thanks at the start".into(),
                seen: true,
            },
        ];
        let answer = json!({ "lessons": [
            { "text": " Leaves out  “Best regards” ", "seen_in": [1, 3], "replaces": 0 },
            { "text": "Only once", "seen_in": [2, 2], "replaces": 0 },
            { "text": "Made up", "seen_in": [1, 9], "replaces": 0 },
            { "text": "Write to ana@bank.example", "seen_in": [1, 2], "replaces": 0 },
            { "text": "The price is 1840", "seen_in": [1, 2], "replaces": 0 },
            { "text": "signs with nora", "seen_in": [1, 2], "replaces": 0 },
            { "text": "Signs with N", "seen_in": [1, 2], "replaces": 1 },
            { "text": "Signs with NL", "seen_in": [1, 2], "replaces": 1 },
        ] });
        let read = read(&answer.to_string(), &[pair(1), pair(2), pair(3)], &known).unwrap();
        assert_eq!(
            read,
            [
                ("Leaves out “Best regards”".to_string(), None),
                ("Signs with N".to_string(), Some(7)),
            ]
        );
    }
}
