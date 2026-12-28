//! Numbers of parcels that prove themselves with a check digit, and the page
//! where each carrier shows where the parcel is.

use super::words::{any, Line};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Carrier {
    Ups,
    FedEx,
    /// DHL Express, all over the world.
    Dhl,
    /// DHL Paket in Germany, which has pages of its own.
    DhlPaket,
    Usps,
    /// A post office: the number says in which country it was sent.
    Post,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Number {
    pub carrier: Carrier,
    pub number: String,
}

impl Number {
    pub fn carrier_name(&self) -> &'static str {
        match self.carrier {
            Carrier::Ups => "UPS",
            Carrier::FedEx => "FedEx",
            Carrier::Dhl | Carrier::DhlPaket => "DHL",
            Carrier::Usps => "USPS",
            Carrier::Post => match self.country() {
                "GB" => "Royal Mail",
                "US" => "USPS",
                "DE" => "Deutsche Post",
                "SE" | "DK" => "PostNord",
                "FR" => "La Poste",
                "CH" => "Swiss Post",
                "NL" => "PostNL",
                "IN" => "India Post",
                "JP" => "Japan Post",
                "CN" => "China Post",
                "ES" => "Correos",
                "PT" => "CTT",
                "IT" => "Poste Italiane",
                "PL" => "Poczta Polska",
                "AU" => "Australia Post",
                "CA" => "Canada Post",
                "AT" => "Austrian Post",
                "BE" => "bpost",
                "NO" => "Posten",
                "FI" => "Posti",
                _ => "Post",
            },
        }
    }

    fn country(&self) -> &str {
        &self.number[self.number.len() - 2..]
    }

    /// The carrier's own page for this parcel.
    pub fn page(&self) -> Option<String> {
        let n = &self.number;
        Some(match self.carrier {
            Carrier::Ups => format!("https://www.ups.com/track?tracknum={n}"),
            Carrier::FedEx => format!("https://www.fedex.com/fedextrack/?trknbr={n}"),
            Carrier::Dhl => {
                format!("https://www.dhl.com/global-en/home/tracking.html?tracking-id={n}")
            }
            Carrier::DhlPaket => {
                format!("https://www.dhl.de/de/privatkunden/pakete-empfangen/verfolgen.html?piececode={n}")
            }
            Carrier::Usps => usps(n),
            Carrier::Post => match self.country() {
                "GB" => format!("https://www.royalmail.com/track-your-item#/tracking-results/{n}"),
                "US" => usps(n),
                "FR" => format!("https://www.laposte.fr/outils/suivre-vos-envois?code={n}"),
                _ => return None,
            },
        })
    }
}

fn usps(number: &str) -> String {
    format!("https://tools.usps.com/go/TrackConfirmAction?tLabels={number}")
}

/// What a number from markup is, when it is one of ours. The name of the
/// carrier stands beside it there.
pub fn recognize(number: &str, carrier: &str) -> Option<Number> {
    let number: String = number
        .chars()
        .filter(|c| !matches!(c, ' ' | '-'))
        .collect::<String>()
        .to_ascii_uppercase();
    kind(&number, &Line::new(carrier).low).map(|carrier| Number { carrier, number })
}

/// Every number in a line that belongs to a carrier. `mail` is the whole text
/// in small letters: some numbers only count beside the carrier's name.
pub fn numbers(line: &Line, mail: &str) -> Vec<Number> {
    const LONGEST: usize = 26;
    let groups: Vec<(usize, &str)> = line
        .text
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|g| !g.is_empty())
        .map(|g| (g.as_ptr() as usize - line.text.as_ptr() as usize, g))
        .collect();
    let mut out = vec![];
    let mut at = 0;
    while at < groups.len() {
        let mut number = String::new();
        let mut taken = None;
        for (i, (start, group)) in groups[at..].iter().enumerate() {
            let one_apart = i == 0 || {
                let (before, text) = groups[at + i - 1];
                *start == before + text.len() + 1
            };
            if !one_apart || number.len() + group.len() > LONGEST {
                break;
            }
            number.push_str(group);
            if let Some(carrier) = kind(&number, mail) {
                taken = Some((
                    i + 1,
                    Number {
                        carrier,
                        number: number.clone(),
                    },
                ));
            }
        }
        match taken {
            Some((used, number)) => {
                out.push(number);
                at += used;
            }
            None => at += 1,
        }
    }
    out
}

fn kind(number: &str, near: &str) -> Option<Carrier> {
    let digits: Option<Vec<u32>> = number.chars().map(|c| c.to_digit(10)).collect();
    let Some(digits) = digits else {
        return match number.len() {
            18 if ups(number) => Some(Carrier::Ups),
            13 if post(number) => Some(Carrier::Post),
            _ => None,
        };
    };
    // Ten and twelve digits could be anything, and one in ten passes by chance.
    match digits.len() {
        10 if dhl(number) && any(near, &["dhl", "dhl express"]) => Some(Carrier::Dhl),
        12 if fedex_express(&digits) && any(near, &["fedex"]) => Some(Carrier::FedEx),
        15 if by_tens(&digits) && any(near, &["fedex"]) => Some(Carrier::FedEx),
        20 if number.starts_with("0034") && by_tens(&digits) => Some(Carrier::DhlPaket),
        22 if number.starts_with('9') && by_tens(&digits) => Some(Carrier::Usps),
        _ => None,
    }
}

/// `1Z`, fifteen letters and digits, and one that proves them.
fn ups(number: &str) -> bool {
    let Some(rest) = number.strip_prefix("1Z") else {
        return false;
    };
    let value = |b: u8| match b {
        b'0'..=b'9' => Some(u32::from(b - b'0')),
        b'A'..=b'Z' => Some(u32::from(b - 3) % 10),
        _ => None,
    };
    let values: Option<Vec<u32>> = rest.bytes().map(value).collect();
    let Some((last, first)) = values.as_deref().and_then(|v| v.split_last()) else {
        return false;
    };
    let sum: u32 = first
        .iter()
        .enumerate()
        .map(|(i, v)| v * if i % 2 == 0 { 1 } else { 2 })
        .sum();
    rest.as_bytes()[15].is_ascii_digit() && (10 - sum % 10) % 10 == *last
}

/// `RR123456785GB`, as all post offices agreed (UPU S10).
fn post(number: &str) -> bool {
    let (service, rest) = number.split_at(2);
    let (digits, country) = rest.split_at(9);
    let letters = |s: &str| s.bytes().all(|b| b.is_ascii_uppercase());
    if !letters(service) || !letters(country) || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return false;
    }
    // Registered mail, parcels, express and tracked letters.
    if !matches!(
        service.as_bytes()[0],
        b'A' | b'C' | b'E' | b'H' | b'L' | b'R' | b'U' | b'V'
    ) {
        return false;
    }
    const WEIGHTS: [u32; 8] = [8, 6, 4, 2, 3, 5, 9, 7];
    let values: Vec<u32> = digits.bytes().map(|b| u32::from(b - b'0')).collect();
    let sum: u32 = values.iter().zip(WEIGHTS).map(|(v, w)| v * w).sum();
    let check = match 11 - sum % 11 {
        10 => 0,
        11 => 5,
        n => n,
    };
    check == values[8]
}

fn fedex_express(digits: &[u32]) -> bool {
    const WEIGHTS: [u32; 11] = [3, 1, 7, 3, 1, 7, 3, 1, 7, 3, 1];
    let sum: u32 = digits.iter().zip(WEIGHTS).map(|(v, w)| v * w).sum();
    sum % 11 % 10 == digits[11] && digits.iter().any(|d| *d != digits[0])
}

fn dhl(number: &str) -> bool {
    let (first, last) = number.split_at(9);
    let first: u64 = first.parse().unwrap_or(0);
    first > 0 && (first % 7).to_string() == last
}

/// The check digit of bar codes: every second digit counts three times.
fn by_tens(digits: &[u32]) -> bool {
    let Some((last, first)) = digits.split_last() else {
        return false;
    };
    let sum: u32 = first
        .iter()
        .rev()
        .enumerate()
        .map(|(i, v)| v * if i % 2 == 0 { 3 } else { 1 })
        .sum();
    (10 - sum % 10) % 10 == *last && first.iter().any(|d| *d != first[0])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(text: &str) -> Vec<(Carrier, String)> {
        let line = Line::new(text);
        let all = numbers(&line, &line.low);
        all.into_iter().map(|n| (n.carrier, n.number)).collect()
    }

    #[test]
    fn numbers_with_the_right_check_digit() {
        for (text, carrier, number) in [
            (
                "Tracking number: 1Z999AA10123456784",
                Carrier::Ups,
                "1Z999AA10123456784",
            ),
            (
                "1Z 999 AA1 01 2345 6784",
                Carrier::Ups,
                "1Z999AA10123456784",
            ),
            ("Item RR123456785GB.", Carrier::Post, "RR123456785GB"),
            ("RR 123 456 785 GB", Carrier::Post, "RR123456785GB"),
            (
                "FedEx tracking 986578788855",
                Carrier::FedEx,
                "986578788855",
            ),
            (
                "FedEx Ground 041441760228964",
                Carrier::FedEx,
                "041441760228964",
            ),
            ("DHL Express waybill 3318810025", Carrier::Dhl, "3318810025"),
            (
                "Sendungsnummer 00340434161094042557",
                Carrier::DhlPaket,
                "00340434161094042557",
            ),
            (
                "USPS 9400 1112 0255 5842 3326 69",
                Carrier::Usps,
                "9400111202555842332669",
            ),
        ] {
            assert_eq!(found(text), [(carrier, number.to_string())], "{text}");
        }
    }

    #[test]
    fn numbers_that_are_something_else() {
        for text in [
            "1Z999AA10123456785",
            "RR123456784GB",
            "Order 986578788855",
            "FedEx 986578788854",
            "Call 3318810025",
            "DHL 3318810026",
            "Card 0000 0000 0000",
            "FedEx 000000000000",
            "AB123456785CD12",
        ] {
            assert_eq!(found(text), [], "{text}");
        }
    }

    #[test]
    fn pages_are_the_carriers_own() {
        let page = |number: &str, carrier: &str| recognize(number, carrier).and_then(|n| n.page());
        assert_eq!(
            page("1Z999AA10123456784", "").as_deref(),
            Some("https://www.ups.com/track?tracknum=1Z999AA10123456784")
        );
        assert_eq!(page("3318810025", ""), None);
        assert!(page("3318810025", "DHL Express")
            .unwrap()
            .starts_with("https://www.dhl.com/"));
        assert!(recognize("LX123456785ES", "").is_some());
        assert_eq!(page("LX123456785ES", ""), None);
    }
}
