//! Which organization an address belongs to, and whether that is one that
//! writes for itself.
//!
//! The full public suffix list would be a large file for one question, so
//! these are the rules that matter for mail. Where they are too careful a name
//! is taken as more specific than it is, and then no picture is found. That is
//! the right way to be wrong.

/// Under a country's own ending, these are not names of organizations.
const SECOND_LEVEL: &[&str] = &[
    "ac", "asn", "asso", "bank", "co", "com", "edu", "fin", "firm", "gen", "go", "gob", "gouv",
    "gov", "govt", "gv", "id", "ind", "ltd", "me", "mil", "ne", "net", "nhs", "nic", "nom", "or",
    "org", "plc", "police", "res", "sch", "school", "web",
];

/// Where people have their mail. What comes from here is from a person, so it
/// never gets a logo.
const FOR_PEOPLE: &[&str] = &[
    "126.com",
    "139.com",
    "163.com",
    "189.cn",
    "21cn.com",
    "abv.bg",
    "alice.it",
    "aliyun.com",
    "arcor.de",
    "att.net",
    "bbox.fr",
    "bellsouth.net",
    "bigpond.com",
    "bigpond.net.au",
    "bk.ru",
    "blueyonder.co.uk",
    "bluewin.ch",
    "bol.com.br",
    "btinternet.com",
    "centrum.cz",
    "charter.net",
    "comcast.net",
    "cox.net",
    "daum.net",
    "disroot.org",
    "docomo.ne.jp",
    "duck.com",
    "earthlink.net",
    "email.com",
    "email.cz",
    "ezweb.ne.jp",
    "foxmail.com",
    "free.fr",
    "freenet.de",
    "gmail.com",
    "googlemail.com",
    "hanmail.net",
    "hey.com",
    "hispeed.ch",
    "home.nl",
    "hushmail.com",
    "i.ua",
    "icloud.com",
    "ig.com.br",
    "inbox.lv",
    "inbox.ru",
    "interia.pl",
    "internet.ru",
    "kakao.com",
    "kpnmail.nl",
    "laposte.net",
    "libero.it",
    "list.ru",
    "lycos.com",
    "mac.com",
    "mail.bg",
    "mail.com",
    "mail.ru",
    "mailbox.org",
    "mailfence.com",
    "me.com",
    "msn.com",
    "nate.com",
    "naver.com",
    "neuf.fr",
    "ntlworld.com",
    "o2.pl",
    "onet.eu",
    "onet.pl",
    "op.pl",
    "optusnet.com.au",
    "orange.fr",
    "passport.com",
    "planet.nl",
    "pm.me",
    "proton.me",
    "qq.com",
    "rambler.ru",
    "rediffmail.com",
    "riseup.net",
    "rocketmail.com",
    "rogers.com",
    "runbox.com",
    "sbcglobal.net",
    "seznam.cz",
    "sfr.fr",
    "shaw.ca",
    "sina.cn",
    "sina.com",
    "skynet.be",
    "softbank.ne.jp",
    "sohu.com",
    "startmail.com",
    "sympatico.ca",
    "t-online.de",
    "talktalk.net",
    "telenet.be",
    "terra.com.br",
    "tim.it",
    "tiscali.it",
    "ukr.net",
    "uol.com.br",
    "usa.com",
    "verizon.net",
    "virgilio.it",
    "virginmedia.com",
    "walla.co.il",
    "wanadoo.fr",
    "web.de",
    "wp.pl",
    "xs4all.nl",
    "ya.ru",
    "yeah.net",
    "ymail.com",
    "ziggo.nl",
    "zoho.com",
];

/// The same, for providers with an address in many countries.
const FOR_PEOPLE_ANYWHERE: &[&str] = &[
    "aol",
    "fastmail",
    "gmx",
    "hotmail",
    "live",
    "outlook",
    "posteo",
    "protonmail",
    "tuta",
    "tutamail",
    "tutanota",
    "yahoo",
    "yandex",
];

/// Shared by many senders: shops, sites, newsletters and mail services. Their
/// logo would say nothing about who wrote.
const SHARED: &[&str] = &[
    "amazonaws.com",
    "amazonses.com",
    "appspot.com",
    "azurewebsites.net",
    "beehiiv.com",
    "blogspot.com",
    "bravosend.net",
    "buttondown.email",
    "cloudfront.net",
    "convertkit-mail.com",
    "convertkit-mail2.com",
    "createsend.com",
    "firebaseapp.com",
    "fly.dev",
    "getrevue.co",
    "ghost.io",
    "github.io",
    "gitlab.io",
    "herokuapp.com",
    "hubspotemail.net",
    "kit.com",
    "klaviyomail.com",
    "mailchimpapp.com",
    "mailchimpapp.net",
    "mailerlite.com",
    "mailgun.org",
    "mandrillapp.com",
    "mcsv.net",
    "myshopify.com",
    "netlify.app",
    "onmicrosoft.com",
    "onrender.com",
    "pages.dev",
    "rsgsv.net",
    "sendgrid.net",
    "sendinblue.com",
    "sparkpostmail.com",
    "squarespace-mail.com",
    "substack.com",
    "vercel.app",
    "web.app",
    "webflow.io",
    "weebly.com",
    "wixsite.com",
    "wordpress.com",
    "workers.dev",
];

/// Endings that no site on the internet has.
const RESERVED: &[&str] = &[
    "alt",
    "arpa",
    "corp",
    "example",
    "home",
    "internal",
    "invalid",
    "lan",
    "local",
    "localdomain",
    "localhost",
    "onion",
    "test",
];

/// “shop.example.co.uk” belongs to “example.co.uk”. `None` for what is no
/// ordinary name, which includes international names: the letters of another
/// alphabet can spell somebody else's name.
pub fn organization(domain: &str) -> Option<String> {
    let domain = domain.trim().trim_end_matches('.').to_ascii_lowercase();
    if domain.len() > 253 {
        return None;
    }
    let labels: Vec<&str> = domain.split('.').collect();
    let ordinary = |l: &&str| {
        !l.is_empty()
            && l.len() <= 63
            && !l.starts_with('-')
            && !l.ends_with('-')
            && !l.starts_with("xn--")
            && l.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
    };
    if !labels.iter().all(|l| ordinary(&l)) {
        return None;
    }
    let ending = labels.last()?;
    if !ending.bytes().all(|b| b.is_ascii_alphabetic()) {
        return None;
    }
    let second = labels.len().checked_sub(2).map(|i| labels[i])?;
    let shared_ending = ending.len() == 2
        && (SECOND_LEVEL.contains(&second) || (*ending == "us" && second.len() == 2));
    let taken = if shared_ending { 3 } else { 2 };
    (labels.len() >= taken).then(|| labels[labels.len() - taken..].join("."))
}

/// The name without its ending: “amazon” of amazon.de and amazon.com.
pub fn label(organization: &str) -> &str {
    organization.split('.').next().unwrap_or_default()
}

/// The organization behind an address, if its mail can have a logo at all.
pub fn of_address(address: &str) -> Option<String> {
    let (_, domain) = address.trim().rsplit_once('@')?;
    let found = organization(domain)?;
    let theirs = !FOR_PEOPLE.contains(&found.as_str())
        && !FOR_PEOPLE_ANYWHERE.contains(&label(&found))
        && !SHARED.contains(&found.as_str());
    theirs.then_some(found)
}

/// Whether there can be a site with this name.
pub fn is_public(organization: &str) -> bool {
    let ending = organization.rsplit('.').next().unwrap_or_default();
    !RESERVED.contains(&ending)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_is_cut_down_to_who_owns_it() {
        for (domain, owner) in [
            ("github.com", "github.com"),
            ("mail.notion.so", "notion.so"),
            ("a.b.c.shop.co.uk", "shop.co.uk"),
            ("news.example.com.br", "example.com.br"),
            ("alerts.hdfc.bank.in", "hdfc.bank.in"),
            ("City.K12.ca.us", "k12.ca.us"),
            ("DHL.de.", "dhl.de"),
            ("co.com", "co.com"),
        ] {
            assert_eq!(organization(domain).as_deref(), Some(owner), "{domain}");
        }
    }

    #[test]
    fn what_is_no_name_of_an_organization_has_none() {
        for domain in [
            "co.uk",
            "com",
            "",
            "localhost",
            "192.168.1.4",
            "[10.0.0.1]",
            "xn--pypal-4ve.com",
            "pаypal.com", // a Cyrillic “а”
            "a..com",
            "-a.com",
            "under_score.com",
        ] {
            assert_eq!(organization(domain), None, "{domain}");
        }
    }

    #[test]
    fn people_and_shared_services_have_no_logo() {
        for address in [
            "anna@gmail.com",
            "anna@Outlook.de",
            "a@yahoo.co.jp",
            "a@gmx.net",
            "a@web.de",
            "a@qq.com",
            "a@mail.ru",
            "bounce@em1234.sendgrid.net",
            "someone@substack.com",
            "shop@my-shop.myshopify.com",
            "nobody",
        ] {
            assert_eq!(of_address(address), None, "{address}");
        }
        assert_eq!(
            of_address("no-reply@accounts.google.com").as_deref(),
            Some("google.com")
        );
    }

    #[test]
    fn made_up_names_have_no_site() {
        assert!(!is_public("printworks.example"));
        assert!(!is_public("nas.local"));
        assert!(is_public("github.com"));
    }
}
