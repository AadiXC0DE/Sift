//! Word and Excel files: XML in a zip. Only the parts that hold text are
//! unpacked, as a stream, and never more than [`MAX_PART`] of one.
//!
//! The XML reader knows no external entities and opens nothing by itself.

use super::{Page, Stop};
use quick_xml::events::{BytesStart, Event};
use quick_xml::Reader;
use std::io::{BufReader, Cursor, Read};

/// Unpacked size of one part.
const MAX_PART: u64 = 64 * 1024 * 1024;
/// Real documents stay far below this; a file made to explode does not.
const MAX_RATIO: u64 = 300;
/// A small part may be as repetitive as it likes.
const RATIO_FROM: u64 = 4 * 1024 * 1024;
/// Text cells share their words in one table, which has to be kept whole.
const MAX_SHARED: usize = 16 * 1024 * 1024;
const MAX_SHARED_CELLS: usize = 500_000;
const MAX_SHEETS: usize = 100;

type Zip<'a> = zip::ZipArchive<Cursor<&'a [u8]>>;

/// Counts what comes out of a part and stops one that grows too large.
struct Capped<R> {
    inner: R,
    packed: u64,
    read: u64,
}

impl<R: Read> Read for Capped<R> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let n = self.inner.read(buf)?;
        self.read += n as u64;
        let explodes = self.read > RATIO_FROM && self.read / self.packed.max(1) > MAX_RATIO;
        if self.read > MAX_PART || explodes {
            return Err(std::io::Error::other(TooLarge));
        }
        Ok(n)
    }
}

#[derive(Debug)]
struct TooLarge;

impl std::fmt::Display for TooLarge {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("unpacks to too much")
    }
}

impl std::error::Error for TooLarge {}

fn stop(error: quick_xml::Error) -> Stop {
    match error {
        quick_xml::Error::Io(e) if e.get_ref().is_some_and(|e| e.is::<TooLarge>()) => {
            Stop::TooLarge
        }
        _ => Stop::Broken,
    }
}

fn open(bytes: &[u8]) -> Result<Zip<'_>, Stop> {
    // Office puts a protected document inside the format it used before.
    if bytes.starts_with(&[0xd0, 0xcf, 0x11, 0xe0]) {
        let name: Vec<u8> = "EncryptedPackage"
            .encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect();
        let locked = bytes.windows(name.len()).any(|w| w == name);
        return Err(if locked { Stop::Locked } else { Stop::Broken });
    }
    zip::ZipArchive::new(Cursor::new(bytes)).map_err(|_| Stop::Broken)
}

/// Go through one part. `Ok(false)` when the file has no such part.
fn each(
    zip: &mut Zip<'_>,
    name: &str,
    mut on: impl FnMut(Event<'_>) -> Result<(), Stop>,
) -> Result<bool, Stop> {
    let part = match zip.by_name(name) {
        Ok(part) => part,
        Err(zip::result::ZipError::FileNotFound) => return Ok(false),
        Err(_) => return Err(Stop::Broken),
    };
    let packed = part.compressed_size();
    let mut reader = Reader::from_reader(BufReader::new(Capped {
        inner: part,
        packed,
        read: 0,
    }));
    let mut buffer = Vec::new();
    loop {
        match reader.read_event_into(&mut buffer).map_err(stop)? {
            Event::Eof => return Ok(true),
            // Written `<x/>` or `<x></x>`, it means the same.
            Event::Empty(tag) => {
                let end = tag.to_end().into_owned();
                on(Event::Start(tag.borrow()))?;
                on(Event::End(end))?;
            }
            event => on(event)?,
        }
        buffer.clear();
    }
}

fn attribute(tag: &BytesStart<'_>, name: &str) -> Option<String> {
    // Checking for repeated names is slow on a tag made to be.
    tag.attributes()
        .with_checks(false)
        .flatten()
        .find(|a| a.key.as_ref() == name)
        .map(|a| match quick_xml::escape::unescape(&a.value) {
            Ok(value) => value.into_owned(),
            Err(_) => a.value.to_string(),
        })
}

/// `&amp;`, `&#8364;` and the like. Any other entity is left out: a document
/// that defines its own is not one Office wrote.
fn entity(name: &str) -> Option<char> {
    if let Some(number) = name.strip_prefix('#') {
        let code = match number.strip_prefix(['x', 'X']) {
            Some(hex) => u32::from_str_radix(hex, 16),
            None => number.parse(),
        };
        return code.ok().and_then(char::from_u32);
    }
    Some(match name {
        "amp" => '&',
        "lt" => '<',
        "gt" => '>',
        "quot" => '"',
        "apos" => '\'',
        _ => return None,
    })
}

// ---------------------------------------------------------------------- Word

pub fn word(bytes: &[u8], page: &mut Page) -> Result<(), Stop> {
    let mut zip = open(bytes)?;
    if !word_part(&mut zip, "word/document.xml", page)? {
        return Err(Stop::Broken);
    }
    let around: Vec<String> = zip
        .file_names()
        .flatten()
        .filter(|n| {
            n.strip_prefix("word/").is_some_and(|n| {
                n.ends_with(".xml")
                    && ["header", "footer", "footnotes", "endnotes"]
                        .iter()
                        .any(|p| n.starts_with(p))
            })
        })
        .take(12)
        .map(|n| n.into_owned())
        .collect();
    for name in around {
        page.gap('\n');
        match word_part(&mut zip, &name, page) {
            Ok(_) => {}
            Err(Stop::Enough) => return Err(Stop::Enough),
            // The document itself is there.
            Err(_) => break,
        }
    }
    Ok(())
}

fn word_part(zip: &mut Zip<'_>, name: &str, page: &mut Page) -> Result<bool, Stop> {
    let (mut in_text, mut cells, mut second_copy) = (false, 0usize, 0usize);
    each(zip, name, |event| {
        page.check()?;
        match event {
            Event::Start(tag) => match tag.local_name().as_ref() {
                // A shape for older versions of Word, with the same text again.
                "Fallback" => second_copy += 1,
                "t" => in_text = true,
                "tc" => cells += 1,
                "tab" => page.gap(' '),
                "br" | "cr" => page.gap('\n'),
                _ => {}
            },
            Event::End(tag) => match tag.local_name().as_ref() {
                "Fallback" => second_copy = second_copy.saturating_sub(1),
                "t" => in_text = false,
                "p" if cells == 0 => page.push("\n")?,
                "p" => page.gap(' '),
                "tc" => {
                    cells = cells.saturating_sub(1);
                    page.gap('\t');
                }
                "tr" => page.gap('\n'),
                _ => {}
            },
            Event::Text(text) if in_text && second_copy == 0 => page.push(&text)?,
            Event::CData(text) if in_text && second_copy == 0 => page.push(&text)?,
            Event::GeneralRef(name) if in_text && second_copy == 0 => {
                if let Some(c) = entity(&name) {
                    page.push(c.encode_utf8(&mut [0; 4]))?;
                }
            }
            _ => {}
        }
        Ok(())
    })
}

// --------------------------------------------------------------------- Excel

pub fn excel(bytes: &[u8], page: &mut Page) -> Result<(), Stop> {
    let mut zip = open(bytes)?;
    let mut sheets: Vec<(String, String)> = Vec::new();
    let mut from_1904 = false;
    let found = each(&mut zip, "xl/workbook.xml", |event| {
        page.check()?;
        if let Event::Start(tag) = event {
            match tag.local_name().as_ref() {
                "sheet" if sheets.len() < MAX_SHEETS => {
                    sheets.push((
                        attribute(&tag, "name").unwrap_or_default(),
                        attribute(&tag, "r:id").unwrap_or_default(),
                    ));
                }
                "workbookPr" => {
                    from_1904 =
                        matches!(attribute(&tag, "date1904").as_deref(), Some("1" | "true"));
                }
                _ => {}
            }
        }
        Ok(())
    })?;
    if !found {
        return Err(Stop::Broken);
    }
    let paths = relations(&mut zip, page)?;
    let book = Book {
        words: shared_strings(&mut zip, page)?,
        dates: date_styles(&mut zip, page)?,
        from_1904,
    };
    for (index, (name, id)) in sheets.iter().enumerate() {
        let path = paths
            .iter()
            .find(|(i, _)| i == id)
            .map(|(_, target)| match target.strip_prefix('/') {
                Some(whole) => whole.to_string(),
                None => format!("xl/{target}"),
            })
            .unwrap_or_else(|| format!("xl/worksheets/sheet{}.xml", index + 1));
        page.gap('\n');
        page.push(name)?;
        page.push("\n")?;
        sheet(&mut zip, &path, &book, page)?;
        page.push("\n")?;
    }
    Ok(())
}

/// What the sheets of a file share.
struct Book {
    words: Vec<String>,
    /// For every cell style, whether it shows a number as a date.
    dates: Vec<bool>,
    from_1904: bool,
}

fn relations(zip: &mut Zip<'_>, page: &Page) -> Result<Vec<(String, String)>, Stop> {
    let mut out = Vec::new();
    each(zip, "xl/_rels/workbook.xml.rels", |event| {
        page.check()?;
        if let Event::Start(tag) = event {
            if tag.local_name().as_ref() == "Relationship" && out.len() < 1_000 {
                out.push((
                    attribute(&tag, "Id").unwrap_or_default(),
                    attribute(&tag, "Target").unwrap_or_default(),
                ));
            }
        }
        Ok(())
    })?;
    Ok(out)
}

fn shared_strings(zip: &mut Zip<'_>, page: &Page) -> Result<Vec<String>, Stop> {
    let (mut all, mut size) = (Vec::<String>::new(), 0usize);
    let (mut in_text, mut spoken) = (false, false);
    each(zip, "xl/sharedStrings.xml", |event| {
        page.check()?;
        let mut add = |text: &str| {
            size += text.len();
            if let Some(last) = all.last_mut().filter(|_| size <= MAX_SHARED) {
                last.push_str(text);
            }
        };
        match event {
            Event::Text(text) if in_text && !spoken => add(&text),
            Event::CData(text) if in_text && !spoken => add(&text),
            Event::GeneralRef(name) if in_text && !spoken => {
                if let Some(c) = entity(&name) {
                    add(c.encode_utf8(&mut [0; 4]));
                }
            }
            Event::Start(tag) => match tag.local_name().as_ref() {
                "si" => {
                    if all.len() >= MAX_SHARED_CELLS {
                        return Err(Stop::TooLarge);
                    }
                    all.push(String::new());
                }
                // How to pronounce it, in Japanese files.
                "rPh" => spoken = true,
                "t" => in_text = true,
                _ => {}
            },
            Event::End(tag) => match tag.local_name().as_ref() {
                "rPh" => spoken = false,
                "t" => in_text = false,
                _ => {}
            },
            _ => {}
        }
        Ok(())
    })?;
    Ok(all)
}

fn date_styles(zip: &mut Zip<'_>, page: &Page) -> Result<Vec<bool>, Stop> {
    let (mut own, mut styles, mut in_cells) = (Vec::new(), Vec::new(), false);
    each(zip, "xl/styles.xml", |event| {
        page.check()?;
        match event {
            Event::Start(tag) => match tag.local_name().as_ref() {
                "numFmt" if own.len() < 1_000 => {
                    let code = attribute(&tag, "formatCode").unwrap_or_default();
                    let id = attribute(&tag, "numFmtId").and_then(|id| id.parse::<u32>().ok());
                    own.extend(id.filter(|_| is_date_format(&code)));
                }
                "cellXfs" => in_cells = true,
                "xf" if in_cells && styles.len() < 100_000 => {
                    let id = attribute(&tag, "numFmtId")
                        .and_then(|id| id.parse::<u32>().ok())
                        .unwrap_or(0);
                    styles.push(matches!(id, 14..=22 | 45..=47) || own.contains(&id));
                }
                _ => {}
            },
            Event::End(tag) if tag.local_name().as_ref() == "cellXfs" => in_cells = false,
            _ => {}
        }
        Ok(())
    })?;
    Ok(styles)
}

/// `dd/mm/yyyy` is a date and `#,##0 "days"` is not.
pub(super) fn is_date_format(code: &str) -> bool {
    let (mut quoted, mut colour) = (false, false);
    code.chars().any(|c| {
        match c {
            '"' => quoted = !quoted,
            '[' => colour = true,
            ']' => colour = false,
            _ => {}
        }
        !quoted && !colour && matches!(c.to_ascii_lowercase(), 'y' | 'd' | 'h')
    })
}

fn sheet(zip: &mut Zip<'_>, path: &str, book: &Book, page: &mut Page) -> Result<(), Stop> {
    let (mut kind, mut date, mut in_value) = (String::new(), false, false);
    let (mut value, mut first) = (String::new(), true);
    each(zip, path, |event| {
        page.check()?;
        match event {
            Event::Text(text) if in_value => value.push_str(&text),
            Event::CData(text) if in_value => value.push_str(&text),
            Event::GeneralRef(name) if in_value => value.extend(entity(&name)),
            Event::Start(tag) => match tag.local_name().as_ref() {
                "row" => first = true,
                "c" => {
                    kind = attribute(&tag, "t").unwrap_or_default();
                    date = attribute(&tag, "s")
                        .and_then(|s| s.parse::<usize>().ok())
                        .and_then(|s| book.dates.get(s).copied())
                        .unwrap_or(false);
                    value.clear();
                }
                "v" | "t" => in_value = true,
                _ => {}
            },
            Event::End(tag) => match tag.local_name().as_ref() {
                "v" | "t" => in_value = false,
                "c" => {
                    let shown = match kind.as_str() {
                        "s" => value
                            .trim()
                            .parse::<usize>()
                            .ok()
                            .and_then(|i| book.words.get(i).cloned())
                            .unwrap_or_default(),
                        "b" if value == "1" => "TRUE".to_string(),
                        "b" => "FALSE".to_string(),
                        "" | "n" => number(&value, date, book.from_1904),
                        _ => std::mem::take(&mut value),
                    };
                    if !shown.trim().is_empty() {
                        if !first {
                            page.push("\t")?;
                        }
                        first = false;
                        page.push(&shown)?;
                    }
                }
                "row" if !first => page.push("\n")?,
                _ => {}
            },
            _ => {}
        }
        Ok(())
    })?;
    Ok(())
}

/// A number the way it is meant: `0.1`, not `0.10000000000000001`.
fn number(value: &str, date: bool, from_1904: bool) -> String {
    let Ok(n) = value.trim().parse::<f64>() else {
        return value.to_string();
    };
    if date && (0.0..2_958_466.0).contains(&n) {
        // Excel counts days from here, with a 29 February 1900 that never was.
        let start = if from_1904 {
            chrono::NaiveDate::from_ymd_opt(1904, 1, 1)
        } else {
            chrono::NaiveDate::from_ymd_opt(1899, 12, 30)
        };
        let seconds = (n * 86_400.0).round() as i64;
        let at = start
            .and_then(|d| d.and_hms_opt(0, 0, 0))
            .and_then(|d| d.checked_add_signed(chrono::TimeDelta::seconds(seconds)));
        if let Some(at) = at {
            let form = match (n < 1.0, seconds % 86_400 == 0) {
                (true, _) => "%H:%M",
                (false, true) => "%Y-%m-%d",
                (false, false) => "%Y-%m-%d %H:%M",
            };
            return at.format(form).to_string();
        }
    }
    // Excel itself keeps 15 digits.
    let rounded: f64 = format!("{n:.14e}").parse().unwrap_or(n);
    if rounded == 0.0 || (1e-6..1e15).contains(&rounded.abs()) {
        rounded.to_string()
    } else {
        value.to_string()
    }
}
