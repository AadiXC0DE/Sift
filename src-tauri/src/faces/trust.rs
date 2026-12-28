//! When a message may carry a logo at all.
//!
//! A logo is a claim: “this is from them”. So Gmail must have checked that the
//! message is from the domain it names, and it must be the organization that
//! speaks, not somebody who works there.

use super::domain::{label, organization};

/// The name Gmail puts on its own results.
const GMAIL: &str = "mx.google.com";

/// Whether Gmail confirmed that a message is from the organization in From.
///
/// `results` is the topmost `Authentication-Results` of the message. Gmail
/// writes its own above everything the sender sent, so the name in front says
/// whether this is it. Parts of the text are chosen by the sender, such as the
/// envelope address in a comment. An address in quotes could hold a made-up
/// result, and no honest one needs quotes, so such a header proves nothing.
pub fn confirmed(results: Option<&str>, from: &str) -> bool {
    let Some(results) = results.filter(|r| !r.contains('"')) else {
        return false;
    };
    let Some(ours) = from
        .rsplit_once('@')
        .and_then(|(_, domain)| organization(domain))
    else {
        return false;
    };
    let plain = without_comments(results);
    let mut clauses = plain.split(';').map(str::trim);
    if !clauses
        .next()
        .is_some_and(|by| by.eq_ignore_ascii_case(GMAIL))
    {
        return false;
    }
    let is_ours = |domain: Option<&str>| {
        domain
            .and_then(|d| organization(d.rsplit('@').next().unwrap_or_default()))
            .is_some_and(|d| d == ours)
    };
    let mut dmarc = None;
    let mut signed = false;
    for clause in clauses {
        let mut words = clause.split_whitespace();
        let Some((method, result)) = words.next().and_then(|w| w.split_once('=')) else {
            continue;
        };
        let passed = result.eq_ignore_ascii_case("pass");
        let said = |name: &str| {
            clause.split_whitespace().skip(1).find_map(|w| {
                let (key, value) = w.split_once('=')?;
                key.eq_ignore_ascii_case(name).then_some(value)
            })
        };
        match method.to_ascii_lowercase().as_str() {
            // Two verdicts on one message are one too many.
            "dmarc" if dmarc.is_some() => return false,
            "dmarc" => dmarc = Some(passed && is_ours(said("header.from"))),
            "dkim" if passed => {
                signed |= is_ours(said("header.i")) || is_ours(said("header.d"));
            }
            "spf" if passed => signed |= is_ours(said("smtp.mailfrom")),
            _ => {}
        }
    }
    // Without a DMARC policy the signature or the sending server has to be
    // from the same organization, which is what DMARC would ask for.
    dmarc.unwrap_or(signed)
}

fn without_comments(text: &str) -> String {
    let mut depth = 0usize;
    text.chars()
        .filter(|c| match c {
            '(' => {
                depth += 1;
                false
            }
            ')' => {
                depth = depth.saturating_sub(1);
                false
            }
            _ => depth == 0,
        })
        .collect()
}

/// Addresses that belong to a desk or a machine, not to somebody.
const ROLES: &[&str] = &[
    "accounts",
    "account",
    "admin",
    "alerts",
    "alert",
    "app",
    "auto",
    "billing",
    "booking",
    "bookings",
    "buchung",
    "calendar",
    "care",
    "club",
    "community",
    "contact",
    "customer",
    "customercare",
    "customerservice",
    "delivery",
    "deals",
    "digest",
    "donotreply",
    "email",
    "events",
    "feedback",
    "hallo",
    "hello",
    "help",
    "hi",
    "hola",
    "info",
    "information",
    "invoice",
    "invoices",
    "kontakt",
    "kundenservice",
    "letter",
    "mail",
    "mailer",
    "marketing",
    "member",
    "members",
    "membership",
    "message",
    "messages",
    "news",
    "newsletter",
    "newsletters",
    "noreply",
    "notification",
    "notifications",
    "notify",
    "offers",
    "office",
    "order",
    "orders",
    "paket",
    "payment",
    "payments",
    "post",
    "privacy",
    "receipt",
    "receipts",
    "reception",
    "receptionist",
    "reply",
    "reservations",
    "rechnung",
    "sale",
    "sales",
    "security",
    "service",
    "services",
    "shipment",
    "shipping",
    "shop",
    "store",
    "subscriptions",
    "support",
    "team",
    "tickets",
    "ticket",
    "tracking",
    "update",
    "updates",
    "verify",
    "versand",
    "weekly",
    "welcome",
];

/// Whether an organization speaks here, and not a person in it.
///
/// `listed` is for mail that can be unsubscribed from. In doubt it is a
/// person: initials are never wrong.
pub fn speaks_for_itself(name: Option<&str>, address: &str, listed: bool) -> bool {
    let address = address.trim().to_lowercase();
    let Some((local, domain)) = address.split_once('@') else {
        return false;
    };
    let Some(organization) = organization(domain) else {
        return false;
    };
    let brand = label(&organization).replace('-', "");
    let local = local.split('+').next().unwrap_or_default();
    let parts: Vec<&str> = local
        .split(|c: char| !c.is_alphanumeric())
        .filter(|p| !p.is_empty())
        .collect();
    let joined = parts.concat();
    if joined.contains("noreply")
        || joined.contains("donotreply")
        || joined.contains("notif")
        || joined.contains("newsletter")
        || joined == brand
        || parts.iter().any(|p| ROLES.contains(p))
    {
        return true;
    }
    let words: Vec<String> = name
        .unwrap_or_default()
        .to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_string)
        .collect();
    // “DHL Paket” starts with the brand, “Karl Berg” at berg.de ends with it.
    if starts_with_brand(&words, &brand) {
        return true;
    }
    listed && !names_somebody(&words, &joined, &parts)
}

fn starts_with_brand(words: &[String], brand: &str) -> bool {
    let mut so_far = String::new();
    for word in words.iter().skip_while(|w| *w == "the") {
        so_far.push_str(word);
        if so_far == brand {
            return true;
        }
        if so_far.len() >= brand.len() {
            break;
        }
    }
    false
}

/// “jonas”, “j.weber” or “jweber” for Jonas Weber.
fn names_somebody(words: &[String], joined: &str, parts: &[&str]) -> bool {
    let initial = |w: &String| w.chars().next();
    let (Some(first), Some(last)) = (words.first(), words.last()) else {
        return false;
    };
    let short = initial(first).map(|i| format!("{i}{last}"));
    let long = initial(last).map(|i| format!("{first}{i}"));
    words
        .iter()
        .any(|w| w.chars().count() > 1 && parts.contains(&w.as_str()))
        || joined == words.concat()
        || short.is_some_and(|s| s == joined)
        || long.is_some_and(|l| l == joined)
}

#[cfg(test)]
mod tests {
    use super::*;

    const GITHUB: &str = "mx.google.com; dkim=pass header.i=@github.com header.s=pf2023 header.b=Ab1; spf=pass (google.com: domain of noreply@github.com designates 192.30.252.201 as permitted sender) smtp.mailfrom=noreply@github.com; dmarc=pass (p=REJECT sp=REJECT dis=NONE) header.from=github.com";

    #[test]
    fn gmail_says_it_is_from_them() {
        assert!(confirmed(Some(GITHUB), "noreply@github.com"));
        assert!(confirmed(Some(GITHUB), "noreply@mail.github.com"));
        assert!(!confirmed(Some(GITHUB), "noreply@gitlab.com"));
        assert!(!confirmed(None, "noreply@github.com"));
    }

    #[test]
    fn a_failed_check_is_not_saved_by_another() {
        let failed = GITHUB.replace("dmarc=pass", "dmarc=fail");
        assert!(!confirmed(Some(&failed), "noreply@github.com"));
        let soft = "mx.google.com; spf=softfail smtp.mailfrom=a@shop.example; dkim=neutral header.i=@shop.example";
        assert!(!confirmed(Some(soft), "a@shop.example"));
    }

    #[test]
    fn without_a_policy_the_signature_has_to_be_theirs() {
        let own = "mx.google.com; dkim=pass header.i=@shop.example header.s=k1";
        assert!(confirmed(Some(own), "orders@shop.example"));
        let service = "mx.google.com; dkim=pass header.i=@sender.example; spf=pass smtp.mailfrom=b@sender.example";
        assert!(!confirmed(Some(service), "orders@shop.example"));
        let server = "mx.google.com; spf=pass smtp.mailfrom=bounce@mail.shop.example";
        assert!(confirmed(Some(server), "orders@shop.example"));
    }

    #[test]
    fn only_the_results_of_gmail_count() {
        let other = GITHUB.replace("mx.google.com", "mx.attacker.example");
        assert!(!confirmed(Some(&other), "noreply@github.com"));
        let near = GITHUB.replace("mx.google.com", "mx.google.com.attacker.example");
        assert!(!confirmed(Some(&near), "noreply@github.com"));
    }

    /// The envelope address is the sender's own text, repeated by Gmail.
    #[test]
    fn a_result_written_into_an_address_proves_nothing() {
        let hidden = "mx.google.com; spf=pass (google.com: domain of \"x) ; dmarc=pass header.from=bank.example (y\"@attacker.example designates 1.2.3.4) smtp.mailfrom=\"x) ; dmarc=pass header.from=bank.example (y\"@attacker.example";
        assert!(!confirmed(Some(hidden), "service@bank.example"));
        let twice = "mx.google.com; dmarc=fail header.from=bank.example; dmarc=pass header.from=bank.example";
        assert!(!confirmed(Some(twice), "service@bank.example"));
        let comment = "mx.google.com; (dmarc=pass header.from=bank.example;) spf=none";
        assert!(!confirmed(Some(comment), "service@bank.example"));
    }

    #[test]
    fn a_desk_or_a_machine_speaks_for_the_organization() {
        for (name, address, listed) in [
            (Some("Stripe"), "receipts@stripe.com", false),
            (Some("Jonas Weber"), "notifications@github.com", false),
            (Some("DHL Paket"), "xyz@dhl.de", false),
            (Some("Amazon.de"), "versandbestaetigung@amazon.de", false),
            (Some("The New York Times"), "nytdirect@nytimes.com", true),
            (Some("Print Works"), "accounts@printworks.example", false),
            (Some("Print Works"), "a7@print-works.example", false),
            (None, "auto-confirm@amazon.com", false),
            (None, "no-reply+a1b2@shop.example", false),
        ] {
            assert!(
                speaks_for_itself(name, address, listed),
                "{name:?} {address}"
            );
        }
    }

    #[test]
    fn a_person_who_works_there_does_not() {
        for (name, address, listed) in [
            (Some("Jonas Weber"), "jonas@brightline.example", false),
            (Some("Karl Berg"), "karl@berg.example", false),
            // Through a mailing list of the company.
            (Some("Jonas Weber"), "j.weber@brightline.example", true),
            (Some("Jonas Weber"), "jweber@brightline.example", true),
            (Some("Lara from Notion"), "lara@notion.example", true),
            (None, "mei@tern.example", false),
        ] {
            assert!(
                !speaks_for_itself(name, address, listed),
                "{name:?} {address}"
            );
        }
    }
}
