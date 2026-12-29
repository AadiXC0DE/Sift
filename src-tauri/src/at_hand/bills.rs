//! Bills in mail without markup: only when an amount and a day to pay stand
//! beside the words for them. A bill that was paid is none.

use super::dates::{dates, day_word};
use super::words::{any, find, find_from, first, tidy, Line};
use super::Bill;
use chrono::{Duration, NaiveDate};

/// What stands before the amount to pay.
#[rustfmt::skip]
const AMOUNT: &[&str] = &[
    "amount due", "total due", "balance due", "total amount due", "amount payable", "total payable", "amount to pay",
    "please pay", "to pay", "invoice total", "invoice amount", "bill amount", "total amount", "betrag", "zahlbetrag",
    "rechnungsbetrag", "gesamtbetrag", "zu zahlen", "zu zahlender betrag", "offener betrag", "montant a payer",
    "montant du", "montant total", "total a payer", "importe a pagar", "importe total", "total a pagar", "importe",
    "valor a pagar", "valor total", "valor da fatura", "importo da pagare", "importo totale", "totale da pagare", "importo",
    "te betalen", "te betalen bedrag", "factuurbedrag", "totaalbedrag", "att betala", "belopp att betala", "belopp",
    "at betale", "a betale", "belob", "do zaplaty", "kwota do zaplaty", "kwota", "देय राशि", "कुल देय", "ご請求額", "ご請求金額",
    "請求金額", "お支払い金額", "お支払金額", "应付金额", "應付金額", "账单金额", "应缴金额",
];

/// What stands before the day to pay it.
#[rustfmt::skip]
const DUE: &[&str] = &[
    "due date", "payment due", "payment due date", "due on", "due by", "is due", "due", "pay by", "payable by", "pay before",
    "fallig am", "falligkeitsdatum", "falligkeit", "zahlbar bis", "bitte zahlen sie bis", "zahlungsziel", "zu zahlen bis",
    "date d'echeance", "echeance", "a payer avant le", "a regler avant le", "payable avant le", "fecha de vencimiento", "vencimiento",
    "vence el", "fecha limite de pago", "pagar antes del", "data de vencimento", "vencimento", "vence em", "pagar ate",
    "data di scadenza", "scadenza", "da pagare entro", "scade il", "vervaldatum", "uiterste betaaldatum", "betalen voor",
    "te betalen voor", "forfallodatum", "forfallodag", "forfaller", "betalas senast", "forfaldsdato", "forfallsdato", "betales senest",
    "termin platnosci", "platne do", "zaplac do", "देय तिथि", "भुगतान की अंतिम तिथि", "お支払期限", "お支払い期限", "支払期限", "支払期日",
    "到期日", "还款日", "最后缴费日", "缴费截止",
];

#[rustfmt::skip]
const ABOUT: &[&str] = &[
    "invoice", "bill", "statement", "payment", "premium", "rent", "rechnung", "abrechnung", "beitrag", "facture", "echeance",
    "factura", "recibo", "fatura", "conta", "boleto", "fattura", "bolletta", "factuur", "rekening", "faktura", "rakning",
    "regning", "rachunek", "faktury", "बिल", "चालान", "請求書", "ご請求", "請求", "账单", "帳單", "发票", "缴费",
];

/// Nothing is left to pay, or it isn't for paying.
#[rustfmt::skip]
const SETTLED: &[&str] = &[
    "payment received", "we received your payment", "we've received your payment", "thank you for your payment",
    "has been paid", "was paid", "paid in full", "payment confirmation", "payment successful", "receipt for your payment",
    "your receipt", "nothing to pay", "no payment is needed", "no payment required", "no action is needed",
    "will be charged automatically", "automatically charged", "will be debited", "autopay is on", "refund", "credit note",
    "zahlung erhalten", "zahlungseingang", "wurde bezahlt", "wird abgebucht", "abgebucht", "eingezogen",
    "lastschrift", "gutschrift", "paiement recu", "a ete paye", "sera preleve", "prelevement automatique",
    "pago recibido", "pagada", "se cargara", "domiciliado", "pagamento recebido", "foi pago", "debito automatico",
    "pagamento ricevuto", "e stata pagata", "addebito automatico", "betaling ontvangen", "is betaald", "automatisch afgeschreven",
    "automatische incasso", "betalning mottagen", "ar betald", "autogiro", "betaling modtaget", "otrzymalismy platnosc", "oplacona",
    "भुगतान प्राप्त", "お支払い完了", "支払い済み", "自動引き落とし", "口座振替", "已支付", "已缴清", "自动扣款",
    "estimate", "quote", "quotation", "angebot", "devis", "presupuesto", "orcamento", "preventivo", "offerte", "offert",
    "minimum payment", "minimum due", "minimum amount due",
];

#[rustfmt::skip]
const NUMBER: &[&str] = &[
    "invoice number", "invoice no", "invoice nr", "invoice #", "invoice id", "invoice", "bill number", "rechnungsnummer",
    "rechnungs-nr", "rechnung nr", "rechnung", "numero de facture", "facture n", "facture", "numero de factura", "factura n",
    "factura", "numero da fatura", "fatura", "numero fattura", "fattura n", "fattura", "factuurnummer", "factuur", "fakturanummer",
    "faktura nr", "numer faktury", "faktura", "चालान संख्या", "請求書番号", "发票号码", "账单编号",
];

pub fn read(subject: &str, lines: &[Line], from: &str, today: NaiveDate) -> Option<Bill> {
    let subject = Line::new(subject);
    let all: Vec<&Line> = std::iter::once(&subject).chain(lines).collect();
    let about = all.iter().take(16).any(|l| any(&l.low, ABOUT));
    if !about || all.iter().any(|l| any(&l.low, SETTLED)) {
        return None;
    }
    let mut amounts: Vec<String> = vec![];
    let mut days: Vec<NaiveDate> = vec![];
    for (i, line) in all.iter().enumerate() {
        let below = all.get(i + 1).map(|l| l.text.as_str());
        amounts.extend(amount(line, below));
        days.extend(day(line, below, today));
    }
    days.dedup();
    amounts.dedup_by(|a, b| digits(a) == digits(b));
    // Two sums or two days are for the reader to choose from.
    let ([amount], [day]) = (&amounts[..], &days[..]) else {
        return None;
    };
    if !(-120..200).contains(&(*day - today).num_days()) {
        return None;
    }
    Some(Bill {
        who: tidy(from, 80),
        amount: amount.clone(),
        currency: None,
        day: day.to_string(),
        number: all.iter().find_map(|l| number(l)),
        paid: false,
    })
}

/// Digits alone, so that “€84.20” and “84,20 €” are the same.
fn digits(money: &str) -> String {
    money.chars().filter(char::is_ascii_digit).collect()
}

/// The sum a line asks for: behind its name, on the line below when the name
/// stands alone, or in “your bill of €84.20 is due on 4 March”.
fn amount(line: &Line, below: Option<&str>) -> Option<String> {
    if let Some((_, end)) = first(&line.low, AMOUNT) {
        let after = &line.text[end..];
        if let Some(sum) = money(after).filter(|(at, _)| *at <= 24) {
            return Some(sum.1);
        }
        let alone = !after.contains(char::is_alphanumeric);
        if let Some(sum) = below.filter(|_| alone).and_then(money) {
            return (sum.0 <= 2).then_some(sum.1);
        }
    }
    let due = first(&line.low, DUE)?.0;
    let (at, sum) = money(&line.text)?;
    let more = money(&line.text[at + sum.len()..]).is_some();
    (at < due && !more && any(&line.low, ABOUT)).then_some(sum)
}

fn day(line: &Line, below: Option<&str>, today: NaiveDate) -> Option<NaiveDate> {
    let mut from = 0;
    // “Payment due: 4 March” and “is due by the 4th of March”.
    while let Some((start, end)) = first(&line.low[from..], DUE) {
        let after = &line.low[from + end..];
        if let Some(found) = dates(after, today).first() {
            let between = &after[..found.start];
            return (between.chars().count() <= 24 && money(between).is_none())
                .then_some(found.date);
        }
        if !after.contains(char::is_alphanumeric) {
            let low = below?.to_ascii_lowercase();
            let found = dates(&low, today).into_iter().next()?;
            return (found.start <= 12).then_some(found.date);
        }
        // “Due on Friday” and “due tomorrow”
        let next: String = after.trim_start().chars().take(14).collect();
        let first = next
            .split([' ', '.', ','])
            .find(|w| !w.is_empty() && *w != "on");
        if let Some(date) = first.and_then(|w| day_word(w, today)) {
            return Some(date);
        }
        // “Due in 14 days”
        if let Some(days) = in_days(after) {
            return today.checked_add_signed(Duration::days(days));
        }
        from += start.max(1) + (end - start);
        if from >= line.low.len() || !line.low.is_char_boundary(from) {
            break;
        }
    }
    None
}

fn in_days(after: &str) -> Option<i64> {
    let rest = after
        .trim_start()
        .strip_prefix("in ")
        .or_else(|| after.trim_start().strip_prefix("within "))?;
    let (count, unit) = rest.split_once(' ')?;
    let days: i64 = count.parse().ok()?;
    (find(unit, "days") == Some(0) && (1..=90).contains(&days)).then_some(days)
}

/// The number behind “Invoice no.”, with at least two digits in it.
fn number(line: &Line) -> Option<String> {
    for name in NUMBER {
        let mut from = 0;
        while let Some(at) = find_from(&line.low, name, from) {
            from = at + name.len();
            let after = line.text[from..].trim_start_matches(|c: char| " .:#°º-".contains(c));
            let end = after
                .find(|c: char| !c.is_ascii_alphanumeric() && !"-/_.".contains(c))
                .unwrap_or(after.len());
            let number = after[..end].trim_end_matches(['.', '-', '/']);
            let count = number.bytes().filter(u8::is_ascii_digit).count();
            let apart = line.text[from..].len() - after.len();
            if count >= 2 && apart <= 4 && number.len() <= 30 && !looks_like_a_day(number) {
                return Some(number.to_string());
            }
        }
    }
    None
}

fn looks_like_a_day(text: &str) -> bool {
    let long_ago = NaiveDate::from_ymd_opt(2026, 1, 1).unwrap_or_default();
    dates(text, long_ago)
        .first()
        .is_some_and(|d| d.start == 0 && d.end == text.len())
}

#[rustfmt::skip]
const SIGNS: &[&str] = &[
    "US$", "CA$", "AU$", "NZ$", "HK$", "MX$", "A$", "C$", "R$", "S$", "$", "€", "£", "¥", "₹", "₩", "CHF", "EUR", "USD", "GBP",
    "INR", "SEK", "NOK", "DKK", "PLN", "JPY", "CNY", "AUD", "CAD", "BRL", "Rs.", "Rs", "kr", "zl", "円", "元", "Euro",
];

/// The first sum of money in a text, the way it is written there. Zero is no
/// sum.
pub fn money(text: &str) -> Option<(usize, String)> {
    let bytes = text.as_bytes();
    let mut at = 0;
    while at < bytes.len() {
        if !bytes[at].is_ascii_digit() {
            at += 1;
            continue;
        }
        let end = number_end(text, at);
        let before = &text[..at];
        let close = before.trim_end_matches(' ');
        let whole = |sign: &str| !sign.as_bytes()[0].is_ascii_alphabetic();
        let sign_before = SIGNS.iter().find(|s| {
            before.len() - close.len() <= 1 && close.ends_with(**s) && {
                let rest = close[..close.len() - s.len()].chars().next_back();
                !rest.is_some_and(char::is_alphanumeric)
                    || whole(s) && !rest.is_some_and(|c| c.is_ascii_uppercase())
            }
        });
        let gap = usize::from(bytes.get(end) == Some(&b' '));
        let after = text.get(end + gap..).unwrap_or_default();
        let sign_after = SIGNS.iter().find(|s| {
            after.starts_with(**s)
                && !after[s.len()..].starts_with(|c: char| c.is_ascii_alphanumeric())
        });
        let nonzero = text[at..end].bytes().any(|b| (b'1'..=b'9').contains(&b));
        let bare = sign_before.map_or(close, |s| &close[..close.len() - s.len()]);
        let part = bare.ends_with('-')
            || before.ends_with(['.', ',', '/'])
            || before.ends_with(|c: char| c.is_ascii_alphanumeric()) && sign_before.is_none();
        if nonzero && !part {
            if let Some(sign) = sign_before {
                let start = close.len() - sign.len();
                return Some((start, text[start..end].to_string()));
            }
            if let Some(sign) = sign_after {
                return Some((at, text[at..end + gap + sign.len()].to_string()));
            }
        }
        at = end.max(at + 1);
    }
    None
}

/// Where a number with its thousands and cents ends.
fn number_end(text: &str, from: usize) -> usize {
    let bytes = text.as_bytes();
    let run = |at: usize| {
        bytes[at..]
            .iter()
            .take_while(|b| b.is_ascii_digit())
            .count()
    };
    let mut end = from + run(from);
    while let Some(sign) = bytes.get(end) {
        let next = if end + 1 < bytes.len() {
            run(end + 1)
        } else {
            0
        };
        let more = match sign {
            b'.' | b',' => (1..=3).contains(&next),
            b' ' | b'\'' => next == 3,
            _ => false,
        };
        if !more {
            break;
        }
        end += 1 + next;
    }
    end
}

#[cfg(test)]
mod tests {
    use super::super::words::{lines, plain};
    use super::*;

    fn read_one(subject: &str, body: &str) -> Option<(String, String, Option<String>)> {
        let today = NaiveDate::from_ymd_opt(2026, 12, 29).unwrap();
        read(subject, &lines(body), "Halden Energy", today).map(|b| (b.amount, b.day, b.number))
    }

    #[test]
    fn money_as_it_is_written() {
        let of = |text: &str| money(&plain(text)).map(|(_, m)| m);
        for (text, sum) in [
            ("Total €84.20 now", "€84.20"),
            ("84,20 €", "84,20 €"),
            ("Betrag: 1.250,00 EUR", "1.250,00 EUR"),
            ("USD 1,250.00", "USD 1,250.00"),
            ("1 250,00 kr", "1 250,00 kr"),
            ("₹1,23,456.00", "₹1,23,456.00"),
            ("12,800円", "12,800円"),
            ("R$ 84,20", "R$ 84,20"),
            ("CHF 1'250.00", "CHF 1'250.00"),
        ] {
            assert_eq!(of(text).as_deref(), Some(sum), "{text}");
        }
        for text in ["€0.00", "84.20", "4 March", "Order 12", "-€20", "12 krona"] {
            assert_eq!(of(text), None, "{text}");
        }
    }

    #[test]
    fn a_bill_with_its_amount_and_day() {
        let wanted = Some((
            "€84.20".to_string(),
            "2027-01-04".to_string(),
            Some("2026-1183".to_string()),
        ));
        assert_eq!(
            read_one(
                "Your bill",
                "Invoice number: 2026-1183\nAmount due: €84.20\nDue date: 4 January 2027"
            ),
            wanted
        );
        assert_eq!(
            read_one(
                "Your bill",
                "Invoice no. 2026-1183\nAmount due\n€84.20\nDue date\n4 January 2027"
            ),
            wanted
        );
        assert_eq!(
            read_one("", "Invoice 2026-1183 for €84.20 is due on 4 January 2027."),
            wanted
        );
    }

    #[test]
    fn a_day_by_its_name() {
        let body = "Invoice 2071 for €1,840.00 is due on Friday. If you have already paid it, please ignore this.";
        // The mail is from a Tuesday.
        let wanted = ("€1,840.00".into(), "2027-01-01".into(), Some("2071".into()));
        assert_eq!(read_one("Invoice", body), Some(wanted));
    }

    #[test]
    fn no_bill_without_both_or_when_it_is_paid() {
        for body in [
            "Invoice 1183\nAmount due: €84.20",
            "Invoice 1183\nDue date: 4 January 2027",
            "Invoice 1183\nAmount due: €84.20\nDue date: 4 January 2027\nThank you for your payment.",
            "Invoice 1183\nAmount due: €84.20\nDue date: 03/04/2027",
            "Invoice 1183\nAmount due: €84.20\nAmount due: €90.00\nDue date: 4 January 2027",
            "Invoice\nAmount due: €84.20\nDue date: 4 January 2020",
        ] {
            assert_eq!(read_one("Your bill", body), None, "{body}");
        }
    }
}
