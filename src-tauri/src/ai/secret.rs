//! Codes for signing in, on their way out of mail that an AI reads.
//!
//! Whoever has such a code gets into an account, so no request carries one,
//! whatever it is for. A message or a part of one that is about a code is left
//! out whole. Elsewhere only what looks like a code is, beside the words for
//! one. This is about shapes and words, so a code can still slip through.

use crate::at_hand::{codes, words};

/// What an AI reads instead.
pub(crate) const HIDDEN: &str =
    "This message holds a code for signing in. Sift shows it to nobody.";
const COVERED: &str = "•••";
/// A code stands on the line that names it or on one of these after it, and
/// codes for later come as a list.
const NEAR: usize = 4;
const NEAR_LIST: usize = 14;
const LISTS: [&str; 6] = [
    "recovery code",
    "backup code",
    "back-up code",
    "wiederherstellungscode",
    "codes de secours",
    "codigos de respaldo",
];

/// A subject and a text without the codes in them, forwards and quotes
/// included.
pub(crate) fn without_codes(subject: &str, text: &str) -> (String, String) {
    let mut parts: Vec<Vec<&str>> = vec![vec![]];
    for line in text.lines() {
        if words::begins_history(unquoted(line)) {
            parts.push(vec![]);
        }
        if let Some(part) = parts.last_mut() {
            part.push(line);
        }
    }
    let mut out: Vec<String> = Vec::new();
    let mut in_subject = codes::names_one(subject);
    for (i, part) in parts.into_iter().enumerate() {
        let own = if i == 0 { subject } else { "" };
        let plain: Vec<&str> = part
            .iter()
            .map(|l| unquoted(l))
            .filter(|l| !words::begins_history(l))
            .collect();
        if codes::read(own, &words::lines(&plain.join("\n"))).is_some() {
            in_subject |= i == 0;
            if out.last().is_none_or(|l| l != HIDDEN) {
                out.push(HIDDEN.into());
            }
        } else {
            out.push(cover_near(&part));
        }
    }
    let subject = if in_subject {
        cover(subject)
    } else {
        subject.to_string()
    };
    (subject, out.join("\n"))
}

fn unquoted(line: &str) -> &str {
    line.trim_start_matches(['>', ' ']).trim()
}

/// Cover what looks like a code beside the words for one.
fn cover_near(lines: &[&str]) -> String {
    let mut left = 0usize;
    let mut out = Vec::with_capacity(lines.len());
    for line in lines {
        let low = words::Line::new(line).low;
        if LISTS.iter().any(|l| low.contains(l)) {
            left = NEAR_LIST + 1;
        } else if codes::names_one(line) {
            left = left.max(NEAR + 1);
        }
        let near = left > 0;
        if near && !line.trim().is_empty() {
            left -= 1;
        }
        out.push(if near {
            cover(line)
        } else {
            (*line).to_string()
        });
    }
    out.join("\n")
}

fn cover(line: &str) -> String {
    let covered = |word: &str| {
        let edge = |c: char| !c.is_alphanumeric();
        let core = word.trim_matches(edge);
        let digits = core.chars().filter(|c| c.is_numeric()).count();
        let long = core.chars().count() >= 6;
        let whole = core.chars().all(|c| c.is_alphanumeric() || c == '-');
        let is_code = whole && (digits >= 3 || (digits >= 1 && long));
        if is_code {
            word.replacen(core, COVERED, 1)
        } else {
            word.to_string()
        }
    };
    line.split(' ').map(covered).collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(text: &str) -> String {
        without_codes("Hello", text).1
    }

    #[test]
    fn a_message_about_a_code_is_left_out() {
        let (subject, text) = without_codes(
            "482 913 is your sign-in code",
            "Your sign-in code is 482 913. It works for ten minutes.",
        );
        assert_eq!(text, HIDDEN);
        assert!(!subject.contains("482") && subject.contains("sign-in code"));
    }

    #[test]
    fn a_code_is_covered_in_whatever_shape_it_comes() {
        for (mail, code) in [
            ("Can you log in for me?\n\n---------- Forwarded message ---------\nFrom: Bank\n\nYour verification code is 482913.", "482913"),
            ("Two codes came: verification code 482913 and verification code 771204.", "771204"),
            ("Your recovery codes:\nk4jd9-2mdp1\n8s7dk-19fma\n77aa1-qq20x", "19fma"),
            ("Your verification code is 482913775.", "482913775"),
            ("> Your one-time code is ab12cd34", "ab12cd34"),
            ("On Mon, Ann wrote:\n> Your security code: 5512", "5512"),
        ] {
            assert!(!text(mail).contains(code), "{mail}\n→ {}", text(mail));
        }
        let (_, forward) = without_codes("Fwd", "Can you log in?\n\n---------- Forwarded message ---------\nYour verification code is 482913.");
        assert!(forward.starts_with("Can you log in?"), "{forward}");
    }

    #[test]
    fn everything_else_stays_as_it_is() {
        for mail in [
            "Invoice 2041 is due on 16 January 2026. The total is €1,840.00.",
            "We should add a verification step in 2027.\n\nThe budget is 12000.",
            "Call me at +46 70 555 01 23.\n\n> The code review is on Friday at 15:00.",
        ] {
            assert_eq!(text(mail), mail);
        }
    }
}
