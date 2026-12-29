//! Who sent a piece of bulk mail: a mailing list, a sender, or a person.
//!
//! Everything here is decided from headers that are already stored. A message
//! that could be from a person is left out, because the view must never offer to
//! get rid of one.

use crate::unsubscribe::{domain_of, post_is_one_click};
use std::collections::HashSet;

/// The stored headers a decision needs.
#[derive(Debug, Clone, Copy, Default)]
pub struct Headers<'a> {
    pub from_name: &'a str,
    pub from_email: &'a str,
    /// `to_json` and `cc_json`, as stored.
    pub to: &'a str,
    pub cc: &'a str,
    pub reply_to: &'a str,
    pub list_unsubscribe: &'a str,
    pub post_value: &'a str,
}

/// Who a message is grouped under.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Source {
    /// Stable within an account: `list:` and the list's address, or the
    /// sender's address.
    pub key: String,
    /// The address a rule compares with.
    pub address: String,
    pub is_list: bool,
}

/// The bulk sender behind a message, or nothing when it has none, when it is
/// somebody writing, or when leaving would only mute one conversation.
pub fn source(h: &Headers<'_>, own: &HashSet<String>) -> Option<Source> {
    if h.list_unsubscribe.trim().is_empty() {
        return None;
    }
    let from = h.from_email.trim().to_lowercase();
    if !from.contains('@') {
        return None;
    }
    match discussion_list(h) {
        List::Is(address) => {
            return Some(Source {
                key: format!("list:{address}"),
                address,
                is_list: true,
            })
        }
        List::Unknown => return None,
        List::No => {}
    }
    if is_person(
        h.from_name,
        &from,
        own,
        post_is_one_click(Some(h.post_value)),
    ) {
        return None;
    }
    Some(Source {
        key: from.clone(),
        address: from,
        is_list: false,
    })
}

#[derive(Debug, PartialEq)]
enum List {
    Is(String),
    /// Several people write through it, but its address is not in the message.
    Unknown,
    No,
}

/// The address of the discussion list a message came through.
///
/// Many senders put a token in the same place a list puts its name, so a list
/// only counts when the message was also addressed to it.
fn discussion_list(h: &Headers<'_>) -> List {
    let addressed = |address: &str| {
        let quoted = format!("\"{address}\"");
        h.to.to_lowercase().contains(&quoted)
            || h.cc.to_lowercase().contains(&quoted)
            || h.reply_to.to_lowercase().contains(address)
    };
    let mut hosted = false;
    // Only links that could name a list are taken apart: this runs for every
    // piece of bulk mail there is.
    let header = h.list_unsubscribe.to_lowercase();
    for link in header.split(['<', '>', ',', ' ']) {
        let candidate = if let Some(mailto) = link.strip_prefix("mailto:") {
            list_from_mailto(mailto.split('?').next().unwrap_or_default())
        } else if ["/group", "groups.io/", "/options/", "notifications/"]
            .iter()
            .any(|sign| link.contains(sign))
        {
            let Ok(url) = url::Url::parse(link) else {
                continue;
            };
            let host = url.host_str().unwrap_or_default();
            let parts: Vec<&str> = url
                .path_segments()
                .map(Iterator::collect)
                .unwrap_or_default();
            // A link into one conversation of a code host. Following it mutes
            // that conversation and leaves everything else as it was.
            if (host == "github.com" && parts.first() == Some(&"notifications"))
                || parts.contains(&"sent_notifications")
            {
                return List::Unknown;
            }
            hosted |= host == "groups.google.com" || host.ends_with("groups.io");
            list_from_path(host, &parts)
        } else {
            continue;
        };
        if let Some(address) = candidate.filter(|a| addressed(a)) {
            return List::Is(address);
        }
    }
    if hosted {
        List::Unknown
    } else {
        List::No
    }
}

/// `name-unsubscribe@host` and the other forms list software writes.
fn list_from_mailto(path: &str) -> Option<String> {
    let address = urlencoding::decode(path).ok()?;
    let (local, host) = address.split_once('@')?;
    let name = [
        "+unsubscribe",
        "-unsubscribe",
        "-request",
        "-leave",
        "+leave",
    ]
    .iter()
    .find_map(|ending| local.strip_suffix(ending))?;
    (!name.is_empty() && !host.is_empty()).then(|| format!("{name}@{host}"))
}

/// The list a web link names: Google Groups, Groups.io and Mailman.
fn list_from_path(host: &str, parts: &[&str]) -> Option<String> {
    let after = |word: &str| {
        let at = parts.iter().position(|p| *p == word)?;
        parts.get(at + 1).copied().filter(|p| !p.is_empty())
    };
    if host == "groups.google.com" {
        let name = after("group").or_else(|| after("g"))?;
        let domain = after("a").unwrap_or("googlegroups.com");
        return Some(format!("{name}@{domain}"));
    }
    if host.ends_with("groups.io") {
        return Some(format!("{}@{host}", after("g")?));
    }
    after("options").map(|name| format!("{name}@{host}"))
}

/// Mail services where an address belongs to somebody.
const PERSONAL_DOMAINS: &[&str] = &[
    "gmail.com",
    "googlemail.com",
    "icloud.com",
    "me.com",
    "mac.com",
    "aol.com",
    "msn.com",
    "ymail.com",
    "rocketmail.com",
    "proton.me",
    "protonmail.com",
    "pm.me",
    "tutanota.com",
    "fastmail.com",
    "hey.com",
    "mail.com",
    "web.de",
    "t-online.de",
    "freenet.de",
    "orange.fr",
    "free.fr",
    "laposte.net",
    "wanadoo.fr",
    "libero.it",
    "comcast.net",
    "verizon.net",
    "btinternet.com",
    "mail.ru",
    "qq.com",
    "163.com",
    "126.com",
    "naver.com",
    "hanmail.net",
    "zoho.com",
];
/// The same, for services that have one domain for each country.
const PERSONAL_NAMES: &[&str] = &["outlook", "hotmail", "live", "yahoo", "gmx", "yandex"];

fn is_personal_domain(domain: &str) -> bool {
    if PERSONAL_DOMAINS.contains(&domain) {
        return true;
    }
    let (name, rest) = domain.split_once('.').unwrap_or((domain, ""));
    // `yahoo.com`, `yahoo.co.uk`, but not `yahoo.example.com`.
    PERSONAL_NAMES.contains(&name) && rest.split('.').all(|part| part.len() <= 3)
}

/// Is this somebody's own address? `one_click` says that the mail carries the
/// header only mailing software writes.
fn is_person(name: &str, email: &str, own: &HashSet<String>, one_click: bool) -> bool {
    let domain = domain_of(email);
    if is_personal_domain(&domain) {
        return true;
    }
    // A colleague writing to a company list, or anyone whose address is their
    // own name, unless mailing software sent it.
    (!one_click || own.contains(&domain))
        && !is_role_address(email)
        && is_named_after(name, email, &domain)
}

/// `Anna Berg <anna.berg@…>`, `<aberg@…>`, `<anna@…>`.
fn is_named_after(name: &str, email: &str, domain: &str) -> bool {
    let words: Vec<String> = name
        .split(|c: char| !c.is_alphabetic())
        .filter(|w| !w.is_empty())
        .map(str::to_lowercase)
        .collect();
    let (Some(first), Some(last)) = (words.first(), words.last()) else {
        return false;
    };
    if !(2..=4).contains(&words.len()) {
        return false;
    }
    // “Morning Brew <morning@morningbrew.com>” is a name, but not a person's.
    let squashed: String = domain.chars().filter(|c| c.is_alphanumeric()).collect();
    if words.iter().all(|w| squashed.contains(w.as_str())) {
        return false;
    }
    let local = email.split(['@', '+']).next().unwrap_or_default();
    let initial = |word: &str| word.chars().next().map(String::from).unwrap_or_default();
    let parts: Vec<&str> = local.split(['.', '_', '-']).collect();
    parts.contains(&first.as_str())
        || parts.contains(&last.as_str())
        || local == format!("{first}{last}")
        || local == format!("{}{last}", initial(first))
        || local == format!("{first}{}", initial(last))
}

/// Addresses that are a desk, not somebody: writing to one once does not turn
/// its newsletter into a person.
pub fn is_role_address(email: &str) -> bool {
    const ROLES: &[&str] = &[
        "contact",
        "digest",
        "donotreply",
        "editor",
        "hello",
        "help",
        "hi",
        "info",
        "mail",
        "mailer",
        "marketing",
        "news",
        "newsletter",
        "newsletters",
        "no-reply",
        "noreply",
        "notifications",
        "offers",
        "reply",
        "sales",
        "service",
        "support",
        "team",
        "updates",
        "weekly",
    ];
    let local = email.split('@').next().unwrap_or_default();
    ROLES.contains(&local)
        || local
            .split(['.', '_', '-', '+'])
            .any(|p| ROLES.contains(&p))
}

/// Subjects of mail somebody may need: receipts, bills, orders, travel and
/// codes. Each phrase has to start at the start of a word.
const NEEDED_SUBJECTS: &[&str] = &[
    // English
    "receipt",
    "invoice",
    "your bill",
    "billing",
    "your order",
    "order confirm",
    "order #",
    "order number",
    "payment received",
    "payment confirm",
    "payment due",
    "payment failed",
    "your payment",
    "your statement",
    "account statement",
    "statement is",
    "refund",
    "verification code",
    "security code",
    "login code",
    "sign-in code",
    "access code",
    "one-time",
    "passcode",
    "code is",
    "verify your",
    "confirm your email",
    "password",
    "new sign-in",
    "new login",
    "security alert",
    "booking",
    "reservation",
    "itinerary",
    "boarding pass",
    "your ticket",
    "e-ticket",
    "your flight",
    "your trip",
    "has shipped",
    "out for delivery",
    "been delivered",
    "your parcel",
    "your package",
    "your appointment",
    "tax document",
    "tax form",
    "your policy",
    // German
    "rechnung",
    "quittung",
    "ihre bestellung",
    "deine bestellung",
    "kontoauszug",
    "bestätigungscode",
    "sicherheitscode",
    "anmeldecode",
    "passwort",
    "buchung",
    // French
    "facture",
    "reçu",
    "votre commande",
    "relevé de compte",
    "code de vérification",
    "code de sécurité",
    "mot de passe",
    "réservation",
    // Spanish, Portuguese and Italian
    "factura",
    "fatura",
    "fattura",
    "recibo",
    "ricevuta",
    "tu pedido",
    "su pedido",
    "seu pedido",
    "il tuo ordine",
    "extracto",
    "código de",
    "codice di",
    "contraseña",
    "reserva",
    "prenotazione",
    // Dutch and the Nordic languages
    "factuur",
    "je bestelling",
    "uw bestelling",
    "faktura",
    "kvitto",
    "kvittering",
    "din beställning",
    "din bestilling",
    "verifieringskod",
    "bekreftelseskode",
];

/// Words of an address that sends such mail.
const NEEDED_ADDRESSES: &[&str] = &[
    "account",
    "accounts",
    "alert",
    "alerts",
    "auth",
    "billing",
    "booking",
    "bookings",
    "invoice",
    "invoices",
    "login",
    "order",
    "orders",
    "payment",
    "payments",
    "receipt",
    "receipts",
    "reservations",
    "security",
    "statement",
    "statements",
    "tickets",
    "verify",
    "verification",
];

/// Parts of the name or domain of banks, insurers and public offices.
const NEEDED_SENDERS: &[&str] = &[
    "bank",
    "credit union",
    "creditunion",
    "insurance",
    "versicherung",
    "sparkasse",
    "paypal",
    "stripe",
    "mastercard",
    "americanexpress",
    "american express",
    "klarna",
    "revolut",
    "hospital",
    "pharmacy",
];

/// Could this message be one the reader needs?
pub fn is_needed(subject: &str, email: &str, name: &str) -> bool {
    let subject = subject.to_lowercase();
    if NEEDED_SUBJECTS
        .iter()
        .any(|phrase| starts_a_word(&subject, phrase))
    {
        return true;
    }
    // `receipts@shop.example`, and `no-reply@accounts.shop.example`.
    if email
        .split(|c: char| !c.is_alphanumeric())
        .any(|word| NEEDED_ADDRESSES.contains(&word))
    {
        return true;
    }
    let (domain, name) = (domain_of(email), name.to_lowercase());
    domain.ends_with(".gov")
        || domain.contains(".gov.")
        || domain.contains(".gouv.")
        || NEEDED_SENDERS.iter().any(|word| {
            domain.contains(word) || starts_a_word(&name, word) || ends_a_word(&name, word)
        })
}

fn starts_a_word(text: &str, phrase: &str) -> bool {
    text.match_indices(phrase).any(|(at, _)| {
        !text[..at]
            .chars()
            .next_back()
            .is_some_and(char::is_alphanumeric)
    })
}

fn ends_a_word(text: &str, phrase: &str) -> bool {
    text.match_indices(phrase).any(|(at, _)| {
        !text[at + phrase.len()..]
            .chars()
            .next()
            .is_some_and(char::is_alphanumeric)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const LINK: &str = "<https://click.example/leave?u=1>";
    const ONE_CLICK: &str = "List-Unsubscribe=One-Click";

    fn from<'a>(name: &'a str, email: &'a str) -> Headers<'a> {
        Headers {
            from_name: name,
            from_email: email,
            to: r#"[{"n":null,"e":"nora@harbor.example"}]"#,
            cc: "[]",
            list_unsubscribe: LINK,
            ..Default::default()
        }
    }
    fn key(h: &Headers<'_>) -> Option<String> {
        source(h, &HashSet::from(["harbor.example".to_string()])).map(|s| s.key)
    }

    #[test]
    fn a_newsletter_is_grouped_by_its_address_whatever_its_case() {
        let h = from("Type Weekly", "Hello@TypeWeekly.example");
        assert_eq!(key(&h).as_deref(), Some("hello@typeweekly.example"));
        assert_eq!(
            key(&Headers {
                list_unsubscribe: " ",
                ..h
            }),
            None,
            "mail without the header is not bulk mail"
        );
    }

    #[test]
    fn people_are_never_senders_of_bulk_mail() {
        for (name, email) in [
            ("Anna Berg", "anna.berg.1980@gmail.com"),
            ("Anna Berg", "anna@yahoo.co.uk"),
            ("Anna Berg", "anna.berg@tern.example"),
            ("Anna Berg", "aberg@tern.example"),
            ("Anna Maria Berg", "annab@tern.example"),
            ("Priya Raman", "priya@harbor.example"),
        ] {
            assert_eq!(key(&from(name, email)), None, "{name} <{email}>");
        }
        // Mailing software sent it, so it is a newsletter that carries a name.
        let h = Headers {
            post_value: ONE_CLICK,
            ..from("Anna Berg", "anna@berg-letters.example")
        };
        assert!(key(&h).is_some());
        // Except from a colleague, and from a private address.
        for email in ["anna@harbor.example", "anna@gmail.com"] {
            let h = Headers {
                post_value: ONE_CLICK,
                ..from("Anna Berg", email)
            };
            assert_eq!(key(&h), None);
        }
        assert!(key(&from("Morning Brew", "morning@morningbrew.example")).is_some());
        assert!(key(&from("Framework Digest", "digest@framework.example")).is_some());
        assert!(key(&from("Yahoo Sports", "sports@yahoo.sports.example")).is_some());
    }

    #[test]
    fn a_discussion_list_is_one_row_and_not_the_people_on_it() {
        for (header, list) in [
            (
                "<mailto:sailors+unsubscribe@lists.example>",
                "sailors@lists.example",
            ),
            (
                "<https://lists.example/mailman/options/sailors>, <mailto:sailors-request@lists.example?subject=unsubscribe>",
                "sailors@lists.example",
            ),
            (
                "<mailto:googlegroups-manage+123+unsubscribe@googlegroups.com>, <https://groups.google.com/group/sailors/subscribe>",
                "sailors@googlegroups.com",
            ),
            (
                "<https://groups.google.com/a/club.example/group/sailors/subscribe>",
                "sailors@club.example",
            ),
            ("<https://groups.io/g/sailors/unsub>", "sailors@groups.io"),
        ] {
            let to = format!(r#"[{{"n":"Sailors","e":"{list}"}}]"#);
            for person in [
                ("Anna Berg", "anna@gmail.com"),
                ("Tom Rey", "tom@rey.example"),
            ] {
                let h = Headers {
                    to: &to,
                    list_unsubscribe: header,
                    ..from(person.0, person.1)
                };
                let found = source(&h, &HashSet::from(["harbor.example".to_string()])).expect(header);
                assert_eq!(found.key, format!("list:{list}"), "{header}");
                assert!(found.is_list);
            }
        }
    }

    #[test]
    fn a_token_in_the_leave_address_does_not_make_a_list() {
        let h = Headers {
            list_unsubscribe: "<mailto:u-81237-unsubscribe@bounce.example>",
            ..from("Shop", "news@shop.example")
        };
        assert_eq!(key(&h).as_deref(), Some("news@shop.example"));
    }

    #[test]
    fn a_hosted_list_that_hides_its_address_is_left_out() {
        let h = Headers {
            list_unsubscribe: "<https://groups.google.com/group/sailors/subscribe>",
            ..from("Tom", "tom@rey.example")
        };
        assert_eq!(key(&h), None);
    }

    #[test]
    fn a_link_that_mutes_one_conversation_does_not_leave_a_sender() {
        for link in [
            "<mailto:unsub+abc@reply.github.com>, <https://github.com/notifications/unsubscribe/abc>",
            "<https://gitlab.example/-/sent_notifications/abc/unsubscribe>",
        ] {
            let h = Headers {
                list_unsubscribe: link,
                post_value: ONE_CLICK,
                ..from("Ada", "notifications@github.com")
            };
            assert_eq!(key(&h), None);
        }
    }

    #[test]
    fn receipts_banks_and_codes_are_recognised() {
        for (subject, email, name) in [
            ("Your receipt from Tern", "hello@tern.example", "Tern"),
            ("428113 is your sign-in code", "hello@tern.example", "Tern"),
            ("Ihre Rechnung für Mai", "info@laden.example", "Laden"),
            ("Votre commande est prête", "bonjour@boutique.example", "B"),
            ("Spring news", "no-reply@accounts.tern.example", "Tern"),
            ("Spring news", "hello@tern.example", "Nordbank"),
            ("Spring news", "news@nordbank.example", "Nord"),
            ("Spring news", "security@tern.example", "Tern"),
            ("Your statement is ready", "a@b.example", "B"),
            ("Changes", "info@service.gov.uk", "Tax"),
        ] {
            assert!(is_needed(subject, email, name), "{subject} {email} {name}");
        }
        for (subject, email, name) in [
            ("Five typefaces to try", "hello@typeweekly.example", "Type"),
            ("Free delivery this weekend", "news@shop.example", "Shop"),
            ("Nous recommandons ceci", "bonjour@boutique.example", "B"),
            ("Embankment walks", "news@walks.example", "Walks"),
        ] {
            assert!(!is_needed(subject, email, name), "{subject} {email} {name}");
        }
    }

    #[test]
    fn desks_are_not_people() {
        assert!(is_role_address("hello@shop.example"));
        assert!(is_role_address("shop.newsletter@shop.example"));
        assert!(!is_role_address("anna@shop.example"));
    }
}
