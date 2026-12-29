//! One-time codes, found by what stands around them.
//!
//! A number is a code when the mail says so beside it, and nothing else in the
//! same breath says that it is a price, a year, an order or a telephone. When
//! two different numbers qualify, neither does.

use super::words::{any, find, find_from, first, has, Line};

/// What a mail says about its code.
#[derive(Debug, Clone, PartialEq)]
pub struct Found {
    /// The way it is typed in.
    pub code: String,
    /// How many minutes it works, when the mail says so.
    pub minutes: Option<i64>,
}

/// Names for a code that can only mean one for signing in or confirming.
#[rustfmt::skip]
const STRONG: &[&str] = &[
    // English
    "verification code", "verification pin", "verification number", "security code", "sign-in code",
    "sign in code", "signin code", "login code", "log-in code", "log in code", "login pin", "one-time code",
    "one time code", "one-time passcode", "one time passcode", "one-time password", "one time password",
    "one-time pin", "one time pin", "single-use code", "authentication code", "authenticator code", "otp",
    "2fa code", "two-factor code", "two-step code", "temporary code", "temporary sign-in code",
    "code to sign in", "code to log in", "code to verify", "code to confirm your", "code for signing in",
    "email code", "identity code", "device code",
    // German
    "bestatigungscode", "sicherheitscode", "anmeldecode", "einmalcode", "einmal-code", "einmalpasswort",
    "einmalkennwort", "verifizierungscode", "login-code", "freischaltcode", "authentifizierungscode",
    "prufcode", "tan", "mtan", "code zur anmeldung", "code zum anmelden",
    // French
    "code de verification", "code de securite", "code de connexion", "code a usage unique",
    "code d'authentification", "code temporaire", "mot de passe a usage unique", "code de validation",
    // Spanish
    "codigo de verificacion", "codigo de seguridad", "codigo de inicio de sesion", "codigo de acceso",
    "codigo de un solo uso", "codigo de autenticacion", "codigo temporal", "codigo unico",
    "contrasena de un solo uso",
    // Portuguese
    "codigo de verificacao", "codigo de seguranca", "codigo de acesso", "codigo de uso unico",
    "codigo de login", "codigo de autenticacao", "senha de uso unico",
    // Italian
    "codice di verifica", "codice di sicurezza", "codice di accesso", "codice monouso", "codice otp",
    "codice temporaneo", "codice di autenticazione", "password monouso",
    // Dutch
    "verificatiecode", "beveiligingscode", "inlogcode", "eenmalige code", "eenmalig wachtwoord",
    "authenticatiecode", "controlecode",
    // Swedish, Danish and Norwegian
    "verifieringskod", "sakerhetskod", "inloggningskod", "engangskod", "engangslosenord", "tillfallig kod",
    "engangskode", "engangsadgangskode", "sikkerhedskode", "sikkerhetskode", "innloggingskode", "loginkode",
    "verifiseringskode", "verificeringskode",
    // Polish
    "kod weryfikacyjny", "kod bezpieczenstwa", "kod logowania", "kod jednorazowy", "jednorazowy kod",
    "haslo jednorazowe", "kod uwierzytelniajacy", "kod autoryzacyjny", "kodu weryfikacyjnego",
    // Hindi
    "सत्यापन कोड", "ओटीपी", "वन-टाइम पासवर्ड", "वन टाइम पासवर्ड", "सुरक्षा कोड", "लॉगिन कोड", "साइन इन कोड",
    // Japanese
    "認証コード", "認証番号", "ワンタイムパスワード", "ワンタイムコード", "セキュリティコード", "ログインコード",
    "検証コード", "確認コード",
    // Chinese
    "验证码", "驗證碼", "校验码", "動態密碼", "动态密码", "动态码", "安全代码", "安全碼", "一次性密码",
    "一次性密碼", "登录码", "登入碼", "认证码", "認證碼",
];

/// Names that also stand for other things. They count in a mail that is about
/// signing in or confirming something.
#[rustfmt::skip]
const WEAK: &[&str] = &[
    "code", "pin", "passcode", "confirmation code", "access code", "activation code", "code de confirmation",
    "codigo", "codigo de confirmacion", "codigo de confirmacao", "codice", "codice di conferma", "kod",
    "kode", "bevestigingscode", "bekraftelsekod", "bekraftelseskode", "bekreftelseskode", "toegangscode",
    "zugangscode", "kod potwierdzajacy", "कोड", "コード", "代码", "代碼", "确认码",
];

/// What may stand before a weak name. “School code” is another kind of code.
#[rustfmt::skip]
const BEFORE_WEAK: &[&str] = &[
    "", "your", "the", "this", "that", "following", "a", "new", "digit", "enter", "use", "is", "with", "dein", "deinen",
    "deine", "ihr", "ihren", "der", "den", "diesen", "dieser", "folgenden", "votre", "ton", "le", "ce", "tu", "su", "el",
    "este", "siguiente", "seu", "o", "teu", "il", "tuo", "suo", "questo", "seguente", "je", "jouw", "uw", "de", "deze", "din",
    "koden", "denna", "denne", "twoj", "ten", "आपका", "यह",
];

/// What such a mail is about.
#[rustfmt::skip]
const SIGNING_IN: &[&str] = &[
    "sign in", "sign-in", "signing in", "log in", "log-in", "login", "logging in", "verify", "verification",
    "confirm your email", "confirm your identity", "confirm your address", "confirm it's you",
    "confirm it is you", "authenticate", "authentication", "two-factor", "two-step", "2fa", "finish signing up",
    "didn't request", "did not request", "didn't ask for", "don't share", "do not share", "never share",
    "anmelden", "anmeldung", "einloggen", "bestatige", "bestatigen sie", "nicht angefordert",
    "connexion", "connecter", "identifier", "verifier", "n'avez pas demande", "ne partagez",
    "iniciar sesion", "inicio de sesion", "verifica tu", "verificar", "no has solicitado", "no solicitaste",
    "no compartas", "entrar na sua conta", "iniciar sessao", "nao solicitou", "nao compartilhe",
    "accedere", "accesso", "verifica il", "verifica la", "non hai richiesto", "non condividere",
    "inloggen", "aanmelden", "verifieer", "niet aangevraagd", "deel deze",
    "logga in", "inloggning", "verifiera", "bekrafta din", "inte begart", "dela inte",
    "log ind", "logg inn", "bekraeft", "bekreft",
    "zaloguj", "logowanie", "logowania", "zweryfikuj", "potwierdz", "nie udostepniaj",
    "साइन इन", "लॉग इन", "लॉगिन", "सत्यापित", "साझा न करें",
    "ログイン", "サインイン", "認証", "本人確認", "登录", "登入", "登錄", "验证", "驗證",
];

/// Codes and numbers of another kind. One of these names beside a number
/// speaks for that number, whatever else the mail says.
#[rustfmt::skip]
const OTHER: &[&str] = &[
    // What saves money
    "promo", "promotion", "promotional", "discount", "coupon", "voucher", "gift", "offer code", "referral",
    "at checkout", "off your", "save", "rabatt", "rabattcode", "gutschein", "gutscheincode", "promotionnel",
    "code promo", "reduction", "descuento", "promocional", "cupon", "desconto", "cupom", "sconto",
    "promozionale", "kortingscode", "korting", "rabattkod", "rabat", "rabatowy", "छूट", "कूपन", "クーポン",
    "割引", "优惠", "優惠", "折扣",
    // Places, banks, computers
    "postal", "postcode", "post code", "postleitzahl", "plz", "zip", "area code", "country code", "sort code",
    "bank code", "swift", "bic", "iban", "tax", "vat", "source code", "error code", "code review",
    "status code", "dress code", "code of conduct", "code freeze", "exit code", "http", "item", "sku",
    "product", "model", "serial", "license", "licence", "qr", "barcode", "building code", "course code",
    // What was ordered or booked
    "order", "orders", "bestellung", "bestellnummer", "auftrag", "auftragsnummer", "commande", "pedido",
    "ordine", "bestelling", "bestelnummer", "ordernummer", "zamowienie", "zamowienia", "注文", "订单", "訂單",
    "ऑर्डर", "booking", "reservation", "buchung", "buchungscode", "buchungsnummer", "reserva",
    "prenotazione", "boeking", "bokning", "rezerwacja", "予約", "confirmation number", "record locator", "pnr",
    "check-in code", "tracking", "shipment", "parcel", "package", "sendungsnummer", "sendung", "colis",
    "envio", "spedizione", "zending", "paket", "pickup", "pick-up code", "locker", "abholcode",
    "collection code",
    // Papers and people
    "invoice", "rechnung", "rechnungsnummer", "facture", "factura", "fatura", "fattura", "factuur", "faktura",
    "receipt", "reference", "ref", "referenz", "case", "ticket", "claim", "request id", "request number",
    "vorgangsnummer", "customer", "kundennummer", "account number", "kontonummer", "membership",
    "member number", "policy", "application number", "student", "employee", "authorization code",
    "authorisation code", "approval code", "auth code",
    // Telephones, doors and meetings
    "phone", "call", "tel", "telephone", "telefon", "telefono", "telefone", "fax", "sms to", "text us",
    "whatsapp", "door code", "gate code", "door", "gate", "alarm", "meeting id", "meeting", "webinar", "dial",
    "dial-in", "conference",
    // Parts of a number, amounts and years
    "ending in", "ends with", "ending with", "last four", "last 4", "endet auf", "endend auf",
    "terminant par", "terminada en", "total", "amount", "price", "balance", "betrag", "gesamt", "montant",
    "importe", "importo", "valor", "since", "founded", "established", "copyright", "version", "build",
    "street", "avenue", "suite", "floor", "room",
];

/// Telling somebody to use what follows.
#[rustfmt::skip]
const USE: &[&str] = &[
    "use", "enter", "type", "type in", "paste", "copy", "input", "gib", "geben sie", "eingeben", "verwende",
    "verwenden sie", "saisissez", "entrez", "utilisez", "introduce", "ingresa", "usa", "utiliza", "escribe",
    "insira", "digite", "use o", "inserisci", "digita", "voer", "gebruik", "ange", "skriv in", "anvand",
    "indtast", "skriv inn", "wpisz", "wprowadz", "uzyj", "दर्ज करें", "उपयोग करें", "入力", "输入", "輸入", "使用",
];

#[rustfmt::skip]
const EXPIRY: &[&str] = &[
    "expire", "expires", "expiring", "valid", "within", "good for", "works for", "only works", "next",
    "gultig", "lauft", "verfallt", "innerhalb", "ablauf", "valable", "valide", "expirera", "dans les",
    "expira", "caduca", "valido", "validez", "vence", "dentro de", "valida", "scade", "entro", "geldig",
    "verloopt", "binnen", "giltig", "gar ut", "galler", "upphor", "inom", "gyldig", "udlober", "utloper",
    "wazny", "wygasa", "wazna", "ciagu", "मान्य", "समाप्त", "वैध", "有効", "以内", "有效", "过期", "過期", "失效", "内",
];

#[rustfmt::skip]
const MINUTES: &[&str] = &[
    "minutes", "minute", "mins", "min", "minuten", "minuti", "minuto", "minutos", "minuter", "minuut",
    "minutter", "minut", "minuty", "मिनट", "分钟", "分鐘", "分",
];
#[rustfmt::skip]
const HOURS: &[&str] = &[
    "hours", "hour", "hrs", "stunden", "stunde", "heures", "heure", "horas", "hora", "ore", "ora", "uur",
    "uren", "timmar", "timme", "timer", "godzin", "godziny", "godzine", "घंटे", "घंटा", "時間", "小时", "小時",
];
/// What else is counted, so that the number before it is no code.
#[rustfmt::skip]
const COUNTED: &[&str] = &[
    "days", "day", "people", "points", "euro", "euros", "eur", "usd", "gbp", "inr", "kr", "zl", "日", "元", "円",
];
#[rustfmt::skip]
const NUMBERS: &[(&str, i64)] = &[
    ("one", 1), ("an", 1), ("two", 2), ("three", 3), ("five", 5), ("ten", 10), ("fifteen", 15),
    ("twenty", 20), ("thirty", 30), ("sixty", 60), ("einer", 1), ("eine", 1), ("zehn", 10), ("funf", 5),
    ("funfzehn", 15), ("dreissig", 30), ("dix", 10), ("cinq", 5), ("quinze", 15), ("trente", 30), ("une", 1),
    ("diez", 10), ("cinco", 5), ("dez", 10), ("dieci", 10), ("cinque", 5), ("tien", 10), ("vijf", 5),
    ("een", 1), ("tio", 10), ("fem", 5), ("en", 1),
];

/// What links a name to its code.
#[rustfmt::skip]
const IS: &[&str] = &[
    "is", "ist", "lautet", "est", "es", "e", "ar", "er", "to", "jest", "है", "は", "が", "是", "为", "為", "आपका",
];

/// The longest a code is thought to work, whatever the mail says: a week.
const LONGEST_MINUTES: i64 = 10_080;

/// Letters and digits that belong together, such as `AB12-CD34`.
#[derive(Debug, Clone, PartialEq)]
struct Candidate {
    line: usize,
    start: usize,
    end: usize,
    code: String,
    /// Four digits are often a year or a house number, and rarely worth a guess.
    four: bool,
    letters: bool,
}

/// How sure the text around a number makes it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Sure {
    Said,
    /// Right beside its name, or on a line of its own below it.
    Plainly,
}

pub fn read(subject: &str, lines: &[Line]) -> Option<Found> {
    let subject = Line::new(subject);
    let all: Vec<&Line> = std::iter::once(&subject).chain(lines).collect();
    let strong = all.iter().any(|l| any(&l.low, STRONG));
    if !strong && !all.iter().any(|l| any(&l.low, SIGNING_IN)) {
        return None;
    }
    let mut found: Vec<(Sure, String)> = vec![];
    for (at, line) in all.iter().enumerate() {
        for candidate in candidates(at, line) {
            if let Some(sure) = judge(&all, &candidate, strong) {
                found.push((sure, candidate.code));
            }
        }
    }
    Some(Found {
        code: the_one(&found)?,
        minutes: all.iter().find_map(|l| minutes(&l.low)),
    })
}

/// Whether a line names a code for signing in or confirming.
pub(crate) fn names_one(line: &str) -> bool {
    any(&Line::new(line).low, STRONG)
}

/// Whether a subject and the first words of a mail promise a code, so that it
/// is worth reading the rest at once.
pub fn promised(subject: &str, preview: &str) -> bool {
    let (subject, preview) = (Line::new(subject), Line::new(preview));
    [&subject, &preview].iter().any(|l| any(&l.low, STRONG))
        || (has(&subject.low, "code") && !any(&subject.low, OTHER))
}

/// The only code there is, or the only one that is plainly one.
fn the_one(found: &[(Sure, String)]) -> Option<String> {
    let of = |least: Sure| {
        let sure = found.iter().filter(|(sure, _)| *sure >= least);
        let mut codes: Vec<&str> = sure.map(|(_, code)| code.as_str()).collect();
        codes.sort_unstable();
        codes.dedup();
        codes
    };
    match (&of(Sure::Said)[..], &of(Sure::Plainly)[..]) {
        ([one], _) | (_, [one]) => Some(one.to_string()),
        _ => None,
    }
}

/// Everything in a line that has the shape of a code.
fn candidates(at: usize, line: &Line) -> Vec<Candidate> {
    let bytes = line.text.as_bytes();
    let part = |i: usize| bytes.get(i).is_some_and(u8::is_ascii_alphanumeric);
    let mut out = vec![];
    let mut i = 0;
    while i < bytes.len() {
        if !part(i) {
            i += 1;
            continue;
        }
        // Groups of letters and digits, one space or hyphen apart.
        let mut groups: Vec<(usize, usize)> = vec![];
        loop {
            let end = (i..bytes.len()).find(|j| !part(*j)).unwrap_or(bytes.len());
            groups.push((i, end));
            i = end;
            if !matches!(bytes.get(end), Some(b' ' | b'-')) || !part(end + 1) {
                break;
            }
            i = end + 1;
        }
        out.extend(shaped(at, &line.text, &groups));
    }
    out.retain(|c| stands_alone(&line.text, c));
    out
}

fn shaped(line: usize, text: &str, groups: &[(usize, usize)]) -> Vec<Candidate> {
    let word = |g: usize| &text[groups[g].0..groups[g].1];
    let digits = |g: usize| word(g).bytes().all(|b| b.is_ascii_digit());
    // What stands between a group and the next one.
    let gap = |g: usize| text.as_bytes().get(groups[g].1).copied();
    let make = |from: usize, to: usize, code: String| Candidate {
        line,
        start: groups[from].0,
        end: groups[to].1,
        four: code.len() == 4,
        letters: code.bytes().any(|b| b.is_ascii_alphabetic()),
        code,
    };
    let mut out = vec![];
    let mut i = 0;
    while i < groups.len() {
        if digits(i) {
            let to = (i..groups.len())
                .take_while(|g| digits(*g))
                .last()
                .unwrap_or(i);
            if one_number(&(i..=to).map(word).collect::<Vec<_>>(), (i..to).map(gap)) {
                let number: String = (i..=to).map(word).collect();
                // “G-123456”: the letter in front belongs to it.
                let letter = (i > 0 && gap(i - 1) == Some(b'-') && word(i - 1).len() == 1)
                    .then(|| word(i - 1))
                    .filter(|w| w.bytes().all(|b| b.is_ascii_uppercase()));
                out.push(match letter {
                    Some(letter) => make(i - 1, to, format!("{letter}-{number}")),
                    None => make(i, to, number),
                });
            }
            i = to + 1;
            continue;
        }
        // `AB12-CD34`, `X7K2Q9` and `WDJB-MJHT`.
        let mut to = i;
        while gap(to) == Some(b'-') && to + 1 < groups.len() {
            to += 1;
        }
        let parts: Vec<&str> = (i..=to).map(word).collect();
        if drawn_by_lot(&parts) {
            out.push(make(i, to, parts.join("-")));
        }
        // “G-123456” is looked at again from its digits on.
        i = if parts.len() == 2 && digits(to) {
            to
        } else {
            to + 1
        };
    }
    out
}

/// Whether some groups of digits are one number: four to eight digits, all in
/// groups of the same size with the same sign between them.
fn one_number(groups: &[&str], gaps: impl Iterator<Item = Option<u8>>) -> bool {
    let mut gaps: Vec<_> = gaps.collect();
    gaps.dedup();
    let total: usize = groups.iter().map(|g| g.len()).sum();
    let even = groups.iter().all(|g| g.len() == groups[0].len());
    even && gaps.len() < 2 && (4..=8).contains(&total)
}

/// Whether these parts, with hyphens between them, look like no word and no
/// name.
fn drawn_by_lot(parts: &[&str]) -> bool {
    let all: String = parts.concat();
    let even = parts
        .iter()
        .all(|p| p.len() == parts[0].len() && p.len() >= 3);
    if all.bytes().any(|b| b.is_ascii_lowercase()) || !(5..=12).contains(&all.len()) || !even {
        return false;
    }
    let digits = all.bytes().filter(u8::is_ascii_digit).count();
    if digits == 0 {
        // Words have vowels, and codes of letters alone avoid them.
        return parts.len() == 2 && !all.bytes().any(|b| b"AEIOU".contains(&b));
    }
    if digits == all.len() {
        return false;
    }
    // “ISO27001”, “COVID19” and “FY2027” are names with a number behind them.
    let bytes = all.as_bytes();
    let turns = bytes
        .windows(2)
        .filter(|w| w[0].is_ascii_digit() != w[1].is_ascii_digit());
    parts.len() > 1 || turns.count() > 1
}

/// Not a part of a price, an address, a date, a telephone number or a range.
fn stands_alone(text: &str, c: &Candidate) -> bool {
    let (before, after) = (&text[..c.start], &text[c.end..]);
    let money = |c: char| "$€£¥₹₩₽".contains(c);
    let digit = |c: Option<char>| c.is_some_and(|c| c.is_ascii_digit());
    let left = before.trim_end().chars().next_back();
    let right = after.trim_start().chars().next();
    if left.is_some_and(|c| money(c) || "#+•*…".contains(c))
        || right.is_some_and(|c| money(c) || c == '%')
    {
        return false;
    }
    let beside = before.chars().next_back();
    if beside.is_some_and(|c| "/@_&=.".contains(c))
        || (matches!(beside, Some(':' | ',' | '-')) && digit(before.chars().rev().nth(1)))
    {
        return false;
    }
    match after.chars().next() {
        Some('.' | ',' | ':' | '/' | '-') => !digit(after.chars().nth(1)),
        Some('@' | '_' | '&' | '=') => false,
        _ => true,
    }
}

/// Where the sentence around a candidate begins and ends in its line.
fn sentence(low: &str, c: &Candidate) -> (usize, usize) {
    let (mut from, mut to) = (0, low.len());
    for (i, sign) in low.char_indices() {
        let after = i + sign.len_utf8();
        let closes = "!?。！？;|".contains(sign)
            || (sign == '.' && low[after..].chars().next().is_none_or(char::is_whitespace));
        if !closes {
            continue;
        }
        if i < c.start {
            from = after;
        } else if i >= c.end {
            to = i;
            break;
        }
    }
    (from, to)
}

fn judge(all: &[&Line], c: &Candidate, strong: bool) -> Option<Sure> {
    let low = all[c.line].low.as_str();
    let (from, to) = sentence(low, c);
    let (before, after) = (&low[from..c.start], &low[c.end..to]);
    if c.four && matches!(&c.code[..2], "19" | "20") {
        return None;
    }
    let next = after.trim_start();
    let counts = |units: &[&str]| units.iter().any(|u| find(next, u) == Some(0));
    if counts(MINUTES) || counts(HOURS) || counts(COUNTED) {
        return None;
    }
    let alone = |text: &str| !text.contains(char::is_alphanumeric);
    if alone(&low[..c.start]) && alone(&low[c.end..]) {
        return below_its_name(all, c.line).then_some(Sure::Plainly);
    }
    // The last name before a number is the number's own.
    if let Some(sure) = name_before(before, strong, c) {
        return sure;
    }
    // Plain text is broken into short lines, also between a name and its code.
    let below = all
        .get(c.line + 1)
        .filter(|_| c.line > 0 && to == low.len());
    let after_too = below.map_or(after.to_string(), |l| format!("{after} {}", l.low));
    if let Some(sure) = name_after(&after_too) {
        return Some(sure);
    }
    if c.line > 1 && alone(&low[..c.start]) {
        let above = all[c.line - 1].low.trim_end();
        let open = &above[above.rfind(['.', '!', '?']).map_or(0, |i| i + 1)..];
        let last = open.rsplit(' ').next().unwrap_or("");
        let goes_on = open.ends_with(':') || (IS.contains(&last) && last.len() < open.len());
        if goes_on && name_before(open, strong, c) == Some(Some(Sure::Plainly)) {
            return Some(Sure::Plainly);
        }
    }
    // “Enter 482913 to go on”, in a mail that says what it is.
    let told = first(before, USE).is_some_and(|(_, end)| before[end..].chars().count() <= 24)
        || first(after, USE).is_some_and(|(start, _)| after[..start].chars().count() <= 6);
    let other = any(before, OTHER) || any(after, OTHER);
    (told && strong && !other && !c.four && !c.letters).then_some(Sure::Said)
}

/// What the words before a number, in its sentence, make of it. `None` when
/// they say nothing, `Some(None)` when they say it is something else.
fn name_before(before: &str, strong: bool, c: &Candidate) -> Option<Option<Sure>> {
    let own = last(before, STRONG);
    let (end, own) = match (own, weak_name(before)) {
        (Some(a), Some(b)) if b > a => (b, false),
        (Some(a), _) => (a, true),
        (None, Some(b)) => (b, false),
        // “Order 482913”, but not “Dear customer, 482913”.
        (None, None) => {
            let link = &before[last(before, OTHER)?..];
            return (!link.contains(',') && link.chars().count() <= 16).then_some(None);
        }
    };
    let between = &before[end..];
    let start = before[..end]
        .char_indices()
        .rev()
        .nth(24)
        .map_or(0, |(i, _)| i);
    // “Promo code 482913”, and “your code for order 482913”.
    if any(between, OTHER) || (!own && any(&before[start..end], OTHER)) {
        return Some(None);
    }
    // Another number between them has the better claim.
    let other_number = between
        .split(|c: char| !c.is_ascii_digit())
        .any(|n| n.len() > 3);
    let far = between.chars().count();
    if other_number || far > 60 || (!own && !strong && far > 40) {
        return Some(None);
    }
    let link = between.trim_matches(|c: char| " :-\"'(=*：、「[『【".contains(c));
    let plainly = link.is_empty() || IS.contains(&link) || matches!(link, "below" | "is below");
    let doubtful = c.four || c.letters || (!own && !strong);
    if (doubtful && !plainly) || (c.four && !own && !strong) {
        return Some(None);
    }
    Some(Some(if plainly { Sure::Plainly } else { Sure::Said }))
}

/// “482913 is your sign-in code.”
fn name_after(after: &str) -> Option<Sure> {
    let (start, end) = first(after, STRONG).or_else(|| first(after, WEAK))?;
    if after[..start].chars().count() > 60 || any(&after[..end], OTHER) {
        return None;
    }
    let between = after[..start].trim_start_matches(|c: char| " \"')」』】],-:".contains(c));
    let linked = IS.iter().any(|w| find(between, w) == Some(0));
    linked.then_some(Sure::Plainly)
}

/// Where the last weak name in a text ends, if nothing before it makes it the
/// name of something else.
fn weak_name(low: &str) -> Option<usize> {
    let mut end = None;
    for name in WEAK {
        let mut from = 0;
        while let Some(at) = find_from(low, name, from) {
            from = at + name.len();
            let before = low[..at].trim_end_matches([' ', '"', '-', '(']);
            let word = before
                .rsplit(|c: char| !c.is_alphabetic() && c.is_ascii())
                .next()
                .unwrap_or("");
            if !name.is_ascii() || BEFORE_WEAK.contains(&word) {
                end = end.max(Some(from));
            }
        }
    }
    end
}

/// Where the last of some phrases ends.
fn last(low: &str, phrases: &[&str]) -> Option<usize> {
    let ends = |phrase: &&str| {
        let mut end = None;
        while let Some(at) = find_from(low, phrase, end.unwrap_or(0)) {
            end = Some(at + phrase.len());
        }
        end
    };
    phrases.iter().filter_map(ends).max()
}

/// Whether the lines around a number that has a line to itself say what it is.
fn below_its_name(all: &[&Line], at: usize) -> bool {
    // The subject stands above everything, and is looked at last.
    for (steps, line) in all[at.min(1)..at].iter().rev().take(4).enumerate() {
        let low = &line.low;
        if any(low, STRONG) {
            return true;
        }
        let other = any(low, OTHER);
        if steps == 0 && other {
            return false;
        }
        if steps < 2 && weak_name(low).is_some() && !other {
            return true;
        }
    }
    let subject = &all[0].low;
    all.iter().skip(at + 1).take(2).any(|l| any(&l.low, STRONG))
        || (at > 0
            && (any(subject, STRONG) || (weak_name(subject).is_some() && !any(subject, OTHER))))
}

/// How long a line says that something works.
fn minutes(low: &str) -> Option<i64> {
    if !any(low, EXPIRY) {
        return None;
    }
    let count = |before: &str| -> Option<i64> {
        let before = before.trim_end_matches([' ', '-']);
        let digits = before.bytes().rev().take_while(u8::is_ascii_digit).count();
        if digits > 0 {
            return before[before.len() - digits..].parse().ok();
        }
        let word = before.rsplit(' ').next()?;
        NUMBERS.iter().find(|(w, _)| *w == word).map(|(_, n)| *n)
    };
    for (units, length) in [(MINUTES, 1), (HOURS, 60)] {
        for unit in units {
            let mut from = 0;
            while let Some(at) = find_from(low, unit, from) {
                let all = count(&low[..at]).and_then(|n| n.checked_mul(length));
                if let Some(all) = all.filter(|n| (1..=LONGEST_MINUTES).contains(n)) {
                    return Some(all);
                }
                from = at + unit.len();
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::super::words::lines;
    use super::*;

    fn code(subject: &str, body: &str) -> Option<String> {
        read(subject, &lines(body)).map(|f| f.code)
    }

    #[test]
    fn the_shapes_a_code_has() {
        for (text, wanted) in [
            ("Your verification code is 482913.", "482913"),
            ("Your verification code: 482 913", "482913"),
            ("Your verification code: 482-913", "482913"),
            ("Your verification code: 4 8 2 9 1 3", "482913"),
            ("G-482913 is your verification code.", "G-482913"),
            ("Your security code: AB12-CD34", "AB12-CD34"),
            ("Your security code: X7K2Q9", "X7K2Q9"),
            ("Your security code: WDJB-MJHT", "WDJB-MJHT"),
            ("Your sign-in code: 4829", "4829"),
            ("Your sign-in code: 48291377", "48291377"),
        ] {
            assert_eq!(code("Hello", text).as_deref(), Some(wanted), "{text}");
        }
    }

    #[test]
    fn what_only_looks_like_one() {
        for text in [
            "Your verification code expires in 2027 minutes.",
            "Enter the verification code. Call us: +1 800 555 0199",
            "We sent the security code to the phone ending in 4821.",
            "Verification code requested from 203.0.113.55 on 2027-03-04",
            "Your security code was changed. Order 482913 is on its way.",
            "Use promo code 482913 when you sign in.",
            "Verify your account with ISO27001 and MP3.",
        ] {
            assert_eq!(code("Hello", text), None, "{text}");
        }
    }

    #[test]
    fn two_codes_are_none() {
        let two = "Your sign-in code is 482913.\nYour sign-in code is 551204.";
        assert_eq!(code("", two), None);
    }

    #[test]
    fn how_long_it_works() {
        let of = |text: &str| minutes(&Line::new(text).low);
        assert_eq!(of("This code expires in 10 minutes."), Some(10));
        assert_eq!(of("It is valid for one hour"), Some(60));
        assert_eq!(of("Der Code ist 15 Minuten gültig."), Some(15));
        assert_eq!(of("このコードの有効期限は10分です。"), Some(10));
        assert_eq!(of("验证码5分钟内有效"), Some(5));
        assert_eq!(of("Ce code expire dans dix minutes"), Some(10));
        assert_eq!(of("It took 10 minutes."), None);
    }

    #[test]
    fn hostile_text_is_read_in_time() {
        let started = std::time::Instant::now();
        let text = format!("{}\n", "code 1 ".repeat(150)).repeat(500);
        code("Your code", &text);
        assert!(started.elapsed().as_secs() < 5, "{:?}", started.elapsed());
    }
}
