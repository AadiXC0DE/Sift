//! The words on the pages of a PDF, in the order they are drawn.
//!
//! A PDF has no lines or spaces, only letters at positions. `lopdf` reads the
//! file and the letters; this follows the pen to see where a word or a line
//! ends. Pictures, shapes and scripts are never touched.

use super::{Page, Stop};
use lopdf::content::Content;
use lopdf::{Dictionary, Document, LoadOptions, Object, ObjectId, Stream};
use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;

const MAX_PAGES: usize = 300;
/// Unpacked size of one stream: a page, a font table, a group of objects.
const MAX_STREAM: usize = 8 * 1024 * 1024;
/// Values in a file. Each takes about 120 bytes once it is read.
const MAX_VALUES: usize = 2_500_000;
/// Pages can draw forms, which can draw forms.
const MAX_FORM_DEPTH: usize = 8;
const MAX_FORMS: usize = 5_000;
const MAX_SAVED_STATES: usize = 256;

pub fn read(bytes: &[u8], page: &mut Page) -> Result<(), Stop> {
    let head = &bytes[..bytes.len().min(1024)];
    if find(head, b"%PDF-").is_none() {
        return Err(Stop::Broken);
    }
    if values(bytes) > MAX_VALUES {
        return Err(Stop::TooLarge);
    }
    page.check()?;
    let options = LoadOptions::with_max_decompressed_size(MAX_STREAM);
    // A file that only restricts printing or copying opens without a password.
    let doc = match Document::load_mem_with_options(bytes, options) {
        Ok(doc) if doc.is_encrypted() && doc.encryption_state.is_none() => {
            return Err(Stop::Locked);
        }
        Ok(doc) => doc,
        Err(lopdf::Error::InvalidPassword | lopdf::Error::Decryption(_)) => {
            return Err(Stop::Locked);
        }
        Err(_) => return Err(Stop::Broken),
    };
    let mut reader = Reader {
        doc: &doc,
        page,
        fonts: HashMap::new(),
        forms: 0,
        end: None,
    };
    for id in doc.page_iter().take(MAX_PAGES) {
        reader.page(id)?;
        reader.end = None;
        reader.page.push("\n\n")?;
    }
    Ok(())
}

fn find(bytes: &[u8], what: &[u8]) -> Option<usize> {
    bytes.windows(what.len()).position(|w| w == what)
}

/// About how many values reading this file creates. Groups of objects are
/// packed, and the reader unpacks all of them before the first page.
fn values(bytes: &[u8]) -> usize {
    let (mut total, mut at) = (0, 0);
    while let Some(start) = find(&bytes[at..], b"stream").map(|i| at + i) {
        let head = &bytes[at..start];
        total += count(head);
        let own = &head[head.len().saturating_sub(2_048)..];
        let own = own
            .windows(3)
            .rposition(|w| w == b"obj")
            .map_or(own, |i| &own[i..]);
        let body = start + b"stream".len();
        // A name can be written with escapes, so those are looked at as well.
        let packed = find(own, b"ObjStm").is_some() || own.contains(&b'#');
        let end = find(&bytes[body..], b"endstream").map_or(bytes.len(), |i| body + i);
        if packed {
            let data = bytes[body..end].trim_ascii_start().to_vec();
            let mut dict = Dictionary::new();
            dict.set("Filter", Object::Name(b"FlateDecode".to_vec()));
            // One that is too large is refused again when it is really read.
            if let Ok(plain) = Stream::new(dict, data).get_plain_content_with_limit(MAX_STREAM) {
                total += count(&plain);
            }
        }
        if total > MAX_VALUES {
            return total;
        }
        at = (end + b"endstream".len()).min(bytes.len());
    }
    total + count(&bytes[at..])
}

/// Words, numbers and brackets.
fn count(bytes: &[u8]) -> usize {
    let (mut total, mut between) = (0, true);
    for b in bytes {
        if b.is_ascii_whitespace() || *b == 0 {
            between = true;
        } else if matches!(b, b'[' | b']' | b'<' | b'>' | b'(' | b')' | b'/') {
            total += 1;
            between = true;
        } else if between {
            total += 1;
            between = false;
        }
    }
    total
}

// ------------------------------------------------------------------- positions

/// `[a b c d e f]`, as PDF writes it: a point is a row in front of it.
#[derive(Clone, Copy)]
struct Matrix([f64; 6]);

impl Matrix {
    const START: Self = Self([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);

    fn moved(x: f64, y: f64) -> Self {
        Self([1.0, 0.0, 0.0, 1.0, x, y])
    }

    /// First this one, then `next`.
    fn then(self, next: Self) -> Self {
        let ([a, b, c, d, e, f], [k, l, m, n, o, p]) = (self.0, next.0);
        Self([
            a * k + b * m,
            a * l + b * n,
            c * k + d * m,
            c * l + d * n,
            e * k + f * m + o,
            e * l + f * n + p,
        ])
    }
}

fn number(object: &Object) -> Option<f64> {
    match object {
        Object::Integer(n) => Some(*n as f64),
        Object::Real(n) => Some(*n),
        _ => None,
    }
}

fn matrix(values: &[Object]) -> Option<Matrix> {
    let mut out = [0.0; 6];
    if values.len() != 6 {
        return None;
    }
    for (slot, value) in out.iter_mut().zip(values) {
        *slot = number(value)?;
    }
    Some(Matrix(out))
}

// ----------------------------------------------------------------------- fonts

/// Turns the numbers of letters into text.
type Letters<'a> = Box<dyn Fn(&[u8]) -> String + 'a>;

struct Font<'a> {
    /// `None` when the file does not say what its letters mean.
    letters: Option<Letters<'a>>,
    /// The width of a letter, in thousandths of the size.
    widths: Widths,
    /// Letters are numbered with two bytes.
    wide: bool,
}

enum Widths {
    Simple {
        first: i64,
        widths: Vec<f64>,
    },
    /// First letter of a range, to its last one and their width.
    Ranges {
        ranges: BTreeMap<u32, (u32, f64)>,
        other: f64,
    },
    /// One of the fonts every reader has, so the file does not say.
    Unknown,
}

impl Widths {
    fn of(&self, code: u32) -> f64 {
        match self {
            Self::Simple { first, widths } => usize::try_from(i64::from(code) - first)
                .ok()
                .and_then(|i| widths.get(i).copied())
                .unwrap_or(500.0),
            Self::Ranges { ranges, other } => ranges
                .range(..=code)
                .next_back()
                .filter(|(_, (last, _))| code <= *last)
                .map_or(*other, |(_, (_, width))| *width),
            Self::Unknown => match u8::try_from(code).unwrap_or(b'n') {
                b' ' | b'i' | b'j' | b'l' | b't' | b'f' | b'I' => 270.0,
                b'.' | b',' | b':' | b';' | b'!' | b'\'' | b'|' => 270.0,
                b'm' | b'w' | b'M' | b'W' | b'@' => 850.0,
                b'A'..=b'Z' => 690.0,
                _ => 540.0,
            },
        }
    }
}

impl<'a> Font<'a> {
    fn new(doc: &'a Document, dict: &'a Dictionary) -> Self {
        let name = |key: &[u8]| dict.get_deref(key, doc).and_then(Object::as_name).ok();
        let wide = name(b"Subtype") == Some(b"Type0");
        let widths = if wide {
            Self::wide_widths(doc, dict)
        } else {
            Self::simple_widths(doc, dict)
        };
        let encoding = dict.get_font_encoding_with_limit(doc, MAX_STREAM / 2);
        let letters = encoding.ok().map(|encoding| {
            Box::new(move |bytes: &[u8]| {
                let mut text = String::new();
                let _ = encoding.write_to_string(bytes, &mut text);
                text
            }) as Letters<'a>
        });
        Self {
            letters,
            widths: widths.unwrap_or(Widths::Unknown),
            wide,
        }
    }

    fn simple_widths(doc: &Document, dict: &Dictionary) -> Option<Widths> {
        let list = dict.get_deref(b"Widths", doc).ok()?.as_array().ok()?;
        let first = dict.get_deref(b"FirstChar", doc).ok()?.as_i64().ok()?;
        // Drawn fonts have a scale of their own; everything else uses 1/1000.
        let scale = dict
            .get_deref(b"FontMatrix", doc)
            .ok()
            .and_then(|m| m.as_array().ok())
            .and_then(|m| m.first().and_then(number))
            .map_or(1.0, |a| a.abs() * 1000.0);
        let widths = list.iter().take(256).map(|w| {
            let w = doc.dereference(w).ok().and_then(|(_, w)| number(w));
            w.unwrap_or(500.0) * scale
        });
        Some(Widths::Simple {
            first,
            widths: widths.collect(),
        })
    }

    fn wide_widths(doc: &Document, dict: &Dictionary) -> Option<Widths> {
        let inner = dict.get_deref(b"DescendantFonts", doc).ok()?;
        let inner = inner.as_array().ok()?.first()?;
        let inner = doc.dereference(inner).ok()?.1.as_dict().ok()?;
        let other = inner
            .get_deref(b"DW", doc)
            .ok()
            .and_then(number)
            .unwrap_or(1000.0);
        let mut ranges = BTreeMap::new();
        if let Ok(list) = inner.get_deref(b"W", doc).and_then(Object::as_array) {
            // Either `first [w w w]` or `first last w`.
            let mut at = 0;
            let code = |i: usize| {
                let n = list.get(i).and_then(|o| o.as_i64().ok());
                n.and_then(|n| u32::try_from(n).ok())
            };
            while let Some(first) = code(at) {
                let next = list.get(at + 1).and_then(|o| doc.dereference(o).ok());
                if let Some(widths) = next.and_then(|(_, o)| o.as_array().ok()) {
                    for (i, width) in widths.iter().take(65_536).enumerate() {
                        let code = first.saturating_add(i as u32);
                        ranges.insert(code, (code, number(width).unwrap_or(other)));
                    }
                    at += 2;
                } else {
                    let (Some(last), Some(width)) = (code(at + 1), list.get(at + 2)) else {
                        break;
                    };
                    ranges.insert(first, (last, number(width).unwrap_or(other)));
                    at += 3;
                }
            }
        }
        Some(Widths::Ranges { ranges, other })
    }
}

// --------------------------------------------------------------------- drawing

#[derive(Clone)]
struct State<'a> {
    page: Matrix,
    font: Option<Rc<Font<'a>>>,
    size: f64,
    leading: f64,
    letter_space: f64,
    word_space: f64,
    stretch: f64,
}

/// Where a piece of text ended, which way it ran and how large it was.
#[derive(Clone, Copy)]
struct End {
    at: (f64, f64),
    way: (f64, f64),
    size: f64,
}

struct Reader<'a, 'p> {
    doc: &'a Document,
    page: &'p mut Page,
    /// By address: the document outlives them and does not move.
    fonts: HashMap<*const Dictionary, Rc<Font<'a>>>,
    forms: usize,
    end: Option<End>,
}

impl<'a> Reader<'a, '_> {
    fn page(&mut self, id: ObjectId) -> Result<(), Stop> {
        self.page.check()?;
        // A page that is broken or too large is passed over; the others count.
        if let Ok(content) = self.doc.get_page_content_with_limit(id, MAX_STREAM) {
            let resources = self.resources(id);
            self.draw(&content, &resources, Matrix::START, 0)?;
        }
        self.fields(id)
    }

    fn resources(&self, id: ObjectId) -> Vec<&'a Dictionary> {
        let Ok((own, shared)) = self.doc.get_page_resources(id) else {
            return vec![];
        };
        let shared = shared.into_iter();
        own.into_iter()
            .chain(shared.filter_map(|id| self.doc.get_dictionary(id).ok()))
            .collect()
    }

    /// What `/Font` or `/XObject` calls `name`.
    fn resource(&self, all: &[&'a Dictionary], kind: &[u8], name: &[u8]) -> Option<&'a Object> {
        all.iter().find_map(|resources| {
            let group = resources.get_deref(kind, self.doc).ok()?.as_dict().ok()?;
            group.get_deref(name, self.doc).ok()
        })
    }

    fn font(&mut self, resources: &[&'a Dictionary], name: &[u8]) -> Option<Rc<Font<'a>>> {
        let dict = self.resource(resources, b"Font", name)?.as_dict().ok()?;
        let key: *const Dictionary = dict;
        if self.fonts.len() > 500 {
            self.fonts.clear();
        }
        let font = self
            .fonts
            .entry(key)
            .or_insert_with(|| Rc::new(Font::new(self.doc, dict)));
        Some(font.clone())
    }

    fn draw(
        &mut self,
        content: &[u8],
        resources: &[&'a Dictionary],
        start: Matrix,
        depth: usize,
    ) -> Result<(), Stop> {
        if count(content) > MAX_VALUES {
            return Ok(());
        }
        let mut state = State {
            page: start,
            font: None,
            size: 0.0,
            leading: 0.0,
            letter_space: 0.0,
            word_space: 0.0,
            stretch: 1.0,
        };
        let mut saved: Vec<State<'a>> = Vec::new();
        // The pen, and the start of its line.
        let (mut pen, mut line) = (Matrix::START, Matrix::START);
        for operation in Content::decode_iter(content) {
            self.page.check()?;
            // The rest of a damaged page cannot be understood.
            let Ok(operation) = operation else { break };
            let args = &operation.operands;
            let n = |i: usize| args.get(i).and_then(number).unwrap_or(0.0);
            match operation.operator.as_str() {
                "q" if saved.len() < MAX_SAVED_STATES => saved.push(state.clone()),
                "Q" => state = saved.pop().unwrap_or(state),
                "cm" => {
                    if let Some(change) = matrix(args) {
                        state.page = change.then(state.page);
                    }
                }
                "BT" => (pen, line) = (Matrix::START, Matrix::START),
                "Tf" => {
                    if let Some(name) = args.first().and_then(|o| o.as_name().ok()) {
                        state.font = self.font(resources, name);
                    }
                    state.size = n(1);
                }
                "TL" => state.leading = n(0),
                "Tc" => state.letter_space = n(0),
                "Tw" => state.word_space = n(0),
                "Tz" => state.stretch = n(0) / 100.0,
                "Tm" => {
                    if let Some(place) = matrix(args) {
                        (pen, line) = (place, place);
                    }
                }
                "Td" | "TD" => {
                    if operation.operator == "TD" {
                        state.leading = -n(1);
                    }
                    line = Matrix::moved(n(0), n(1)).then(line);
                    pen = line;
                }
                "T*" => {
                    line = Matrix::moved(0.0, -state.leading).then(line);
                    pen = line;
                }
                "Tj" => self.show(args, &state, &mut pen)?,
                "'" | "\"" => {
                    if operation.operator == "\"" {
                        (state.word_space, state.letter_space) = (n(0), n(1));
                    }
                    line = Matrix::moved(0.0, -state.leading).then(line);
                    pen = line;
                    self.show(
                        args.last().map(std::slice::from_ref).unwrap_or(&[]),
                        &state,
                        &mut pen,
                    )?;
                }
                "TJ" => {
                    if let Some(parts) = args.first().and_then(|o| o.as_array().ok()) {
                        self.show(parts, &state, &mut pen)?;
                    }
                }
                "Do" => {
                    let form = args.first().and_then(|o| o.as_name().ok());
                    let form = form.and_then(|n| self.resource(resources, b"XObject", n));
                    if let Some(form) = form.and_then(|o| o.as_stream().ok()) {
                        self.form(form, resources, state.page, depth)?;
                    }
                }
                _ => {}
            }
        }
        Ok(())
    }

    fn form(
        &mut self,
        form: &'a Stream,
        around: &[&'a Dictionary],
        start: Matrix,
        depth: usize,
    ) -> Result<(), Stop> {
        let kind = form.dict.get(b"Subtype").and_then(Object::as_name).ok();
        self.forms += 1;
        if kind != Some(b"Form") || depth >= MAX_FORM_DEPTH || self.forms > MAX_FORMS {
            return Ok(());
        }
        let Ok(content) = form.get_plain_content_with_limit(MAX_STREAM) else {
            return Ok(());
        };
        let place = form.dict.get_deref(b"Matrix", self.doc).ok();
        let place = place.and_then(|m| matrix(m.as_array().ok()?));
        let start = place.unwrap_or(Matrix::START).then(start);
        let own = form.dict.get_deref(b"Resources", self.doc);
        match own.and_then(Object::as_dict) {
            Ok(own) => self.draw(&content, &[own], start, depth + 1),
            Err(_) => self.draw(&content, around, start, depth + 1),
        }
    }

    /// Text, and in `TJ` the small moves between its letters.
    fn show(&mut self, parts: &[Object], state: &State<'a>, pen: &mut Matrix) -> Result<(), Stop> {
        let Some(font) = &state.font else {
            return Ok(());
        };
        for part in parts {
            if let Some(back) = number(part) {
                let x = -back / 1000.0 * state.size * state.stretch;
                *pen = Matrix::moved(x, 0.0).then(*pen);
                continue;
            }
            let Ok(bytes) = part.as_str() else {
                continue;
            };
            let mut width = 0.0;
            for letter in bytes.chunks(if font.wide { 2 } else { 1 }) {
                let code = letter.iter().fold(0, |n, b| n << 8 | u32::from(*b));
                width += font.widths.of(code) / 1000.0 * state.size + state.letter_space;
                if letter == b" " {
                    width += state.word_space;
                }
            }
            let text = font.letters.as_ref().map(|l| l(bytes)).unwrap_or_default();
            let start = pen.then(state.page);
            *pen = Matrix::moved(width * state.stretch, 0.0).then(*pen);
            let end = pen.then(state.page);
            self.place(start, end, state.size);
            self.page.push(&text)?;
        }
        Ok(())
    }

    /// Compare where this text starts with where the last one ended.
    fn place(&mut self, start: Matrix, end: Matrix, size: f64) {
        let [a, b, c, d, x, y] = start.0;
        let length = a.hypot(b);
        let way = if length > 0.0 {
            (a / length, b / length)
        } else {
            (1.0, 0.0)
        };
        let size = (size * c.hypot(d)).abs();
        if let Some(last) = self.end {
            let (dx, dy) = (x - last.at.0, y - last.at.1);
            let along = dx * last.way.0 + dy * last.way.1;
            let across = dy * last.way.0 - dx * last.way.1;
            let turned = (way.0 * last.way.0 + way.1 * last.way.1) < 0.9;
            // The smaller of the two: a note number is small and raised.
            let tall = size.max(last.size);
            if turned || across.abs() > tall * 0.6 {
                self.page.gap('\n');
            } else if along > size.min(last.size) * 0.16 || along < -tall {
                self.page.gap(' ');
            }
        }
        self.end = Some(End {
            at: (end.0[4], end.0[5]),
            way,
            size,
        });
    }

    /// What was filled in on a form, which is kept apart from the page.
    fn fields(&mut self, id: ObjectId) -> Result<(), Stop> {
        let Ok(page) = self.doc.get_dictionary(id) else {
            return Ok(());
        };
        let list = page
            .get_deref(b"Annots", self.doc)
            .and_then(Object::as_array);
        for item in list.into_iter().flatten().take(2_000) {
            self.page.check()?;
            let Some(note) = self
                .doc
                .dereference(item)
                .ok()
                .and_then(|(_, o)| o.as_dict().ok())
            else {
                continue;
            };
            let kind = note.get(b"Subtype").and_then(Object::as_name).ok();
            let key: &[u8] = match kind {
                Some(b"Widget") => b"V",
                Some(b"FreeText") => b"Contents",
                _ => continue,
            };
            let said = note.get_deref(key, self.doc).or_else(|_| {
                let parent = note.get_deref(b"Parent", self.doc)?.as_dict()?;
                parent.get_deref(key, self.doc)
            });
            if let Ok(text) = said.and_then(lopdf::decode_text_string) {
                self.page.gap('\n');
                self.page.push(&text)?;
            }
        }
        Ok(())
    }
}
