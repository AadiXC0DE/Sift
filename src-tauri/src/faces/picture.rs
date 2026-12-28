//! Turns whatever a site has as its icon into one small, square picture.
//!
//! What came from outside is decoded here and drawn again, so no file of a
//! stranger ever reaches the web view. PNG and ICO are read, which is what
//! sites have for this. Marks come white on nothing, black on nothing, as a
//! full square or lost in a sea of padding; after this they look like one
//! family.

use std::io::Cursor;

/// Side of the finished picture: three pixels for each at the largest size.
pub const SIDE: usize = 96;
/// Anything smaller was made for a browser tab and is mush at this size.
const SMALLEST: usize = 32;
const LARGEST: usize = 2048;
const MAX_DECODED: usize = 32 * 1024 * 1024;
const MAX_ENTRIES: usize = 32;
/// A word is unreadable at 30 pixels, however good the picture is.
const WIDEST: f32 = 2.4;
/// How much of the plate a mark takes, by area and at its longest.
const MARK_AREA: f32 = 0.62;
const MARK_LONGEST: f32 = 0.78;

/// What to put behind a picture, and whether its edge needs a line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Look {
    /// Fills the square with a colour of its own.
    Full,
    /// Fills the square and is white, or nearly, at the edge.
    Pale,
    /// Fills the square and is black, or nearly, at the edge.
    Deep,
    /// A mark that can be seen on a light and on a dark plate.
    Any,
    /// A mark that needs a light plate, such as a black one.
    Light,
    /// A mark that needs a dark plate, such as a white one.
    Dark,
}

impl Look {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Full => "full",
            Self::Pale => "pale",
            Self::Deep => "deep",
            Self::Any => "any",
            Self::Light => "light",
            Self::Dark => "dark",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Picture {
    pub png: Vec<u8>,
    pub look: Look,
    /// A few pixels of it, to notice the same picture at somebody else.
    pub likeness: Vec<u8>,
    /// Side of the original, in pixels.
    pub was: usize,
}

/// Colour and opacity, eight bits each.
struct Raster {
    w: usize,
    h: usize,
    px: Vec<[u8; 4]>,
}

impl Raster {
    fn at(&self, x: usize, y: usize) -> [u8; 4] {
        self.px[y * self.w + x]
    }

    fn cut(&self, x0: usize, y0: usize, w: usize, h: usize) -> Raster {
        let px = (y0..y0 + h)
            .flat_map(|y| (x0..x0 + w).map(move |x| (x, y)))
            .map(|(x, y)| self.at(x, y))
            .collect();
        Raster { w, h, px }
    }

    /// The smallest box around the pixels for which this holds.
    fn extent(&self, holds: impl Fn([u8; 4]) -> bool) -> Option<(usize, usize, usize, usize)> {
        let (mut x0, mut y0, mut x1, mut y1) = (self.w, self.h, 0, 0);
        for y in 0..self.h {
            for x in 0..self.w {
                if holds(self.at(x, y)) {
                    (x0, y0) = (x0.min(x), y0.min(y));
                    (x1, y1) = (x1.max(x + 1), y1.max(y + 1));
                }
            }
        }
        (x1 > x0).then(|| (x0, y0, x1 - x0, y1 - y0))
    }
}

/// The picture as Sift shows it, or `None` when there is nothing to show.
pub fn draw(file: &[u8]) -> Option<Picture> {
    let raw = decode(file)?;
    let was = raw.w.min(raw.h);
    if was < SMALLEST {
        return None;
    }
    let (x, y, w, h) = raw.extent(|p| p[3] > 24)?;
    let shape = raw.cut(x, y, w, h);
    let wide = w.max(h) as f32 / w.min(h) as f32;
    if wide > WIDEST || w.max(h) < SMALLEST / 2 {
        return None;
    }
    let (canvas, look) = if fills_a_square(&shape) {
        full(square(filled(shape)))?
    } else if brings_its_own_white(&shape) {
        let shape = Raster {
            px: shape.px.iter().map(|p| on_white(*p)).collect(),
            ..shape
        };
        let (x, y, w, h) = shape.extent(|p| apart(p, SNOW) > 40)?;
        (mark(&shape.cut(x, y, w, h)), Look::Light)
    } else {
        let look = plate_for(&shape);
        (mark(&shape), look)
    };
    Some(Picture {
        png: encode(&canvas)?,
        look,
        likeness: likeness(&canvas),
        was,
    })
}

/// A full square, also one with round corners that were cut off.
fn fills_a_square(r: &Raster) -> bool {
    let solid = r.px.iter().filter(|p| p[3] > 200).count() as f32;
    let share = solid / r.px.len() as f32;
    let shape = r.w as f32 / r.h as f32;
    // A shield is solid too, but not along each of its sides.
    let middle = |side: usize| side * 3 / 10..side * 7 / 10;
    let solid = |x: usize, y: usize| r.at(x, y)[3] > 200;
    let sides = middle(r.w).all(|x| solid(x, 1) && solid(x, r.h - 2))
        && middle(r.h).all(|y| solid(1, y) && solid(r.w - 2, y));
    share > 0.9 && sides && (0.87..1.15).contains(&shape)
}

const SNOW: [u8; 4] = [255; 4];

/// A coloured sign on a white disc, which says itself which plate it wants.
fn brings_its_own_white(r: &Raster) -> bool {
    let white = |p: [u8; 4]| brightness(p) > 0.85;
    let solid: Vec<_> = r.px.iter().filter(|p| p[3] > 200).collect();
    let (mut pale, mut rows) = (0, 0);
    for y in 0..r.h {
        let is_solid = |x: &usize| r.at(*x, y)[3] > 250;
        if let (Some(a), Some(b)) = ((0..r.w).find(is_solid), (0..r.w).rfind(is_solid)) {
            rows += 2;
            pale += usize::from(white(r.at(a, y))) + usize::from(white(r.at(b, y)));
        }
    }
    let coloured = solid.iter().filter(|p| !white(***p)).count();
    solid.len() * 10 > r.px.len() * 7 && pale * 10 > rows * 9 && coloured * 10 > solid.len()
}

/// Cut-off corners get the colour beside them, so that Sift can round every
/// picture the same way. What is see-through in the middle was made for a
/// white page.
fn filled(mut r: Raster) -> Raster {
    let solid_rows: Vec<usize> = (0..r.h)
        .filter(|y| (0..r.w).any(|x| r.at(x, *y)[3] > 250))
        .collect();
    for &y in &solid_rows {
        let solid = |x: &usize| r.at(*x, y)[3] > 250;
        let (Some(first), Some(last)) = ((0..r.w).find(solid), (0..r.w).rfind(solid)) else {
            continue;
        };
        for x in 0..r.w {
            r.px[y * r.w + x] = if (first..=last).contains(&x) {
                on_white(r.at(x, y))
            } else {
                r.at(if x < first { first } else { last }, y)
            };
        }
    }
    for y in 0..r.h {
        let nearest = solid_rows.iter().min_by_key(|s| s.abs_diff(y));
        if let Some(&from) = nearest.filter(|from| **from != y) {
            r.px.copy_within(from * r.w..(from + 1) * r.w, y * r.w);
        }
    }
    r
}

fn on_white(p: [u8; 4]) -> [u8; 4] {
    let a = u32::from(p[3]);
    let mix = |v: u8| ((u32::from(v) * a + 255 * (255 - a)) / 255) as u8;
    [mix(p[0]), mix(p[1]), mix(p[2]), 255]
}

/// The middle of a picture that is a pixel or two off square.
fn square(r: Raster) -> Raster {
    let side = r.w.min(r.h);
    r.cut((r.w - side) / 2, (r.h - side) / 2, side, side)
}

/// A picture that fills its square. A small sign on a wide plain ground is
/// brought closer.
fn full(r: Raster) -> Option<(Raster, Look)> {
    let ground = ground_of(&r);
    let side = r.w;
    let mut from = r;
    if let Some(ground) = ground {
        // Nothing on it at all: a plain square is no logo.
        let (x, y, w, h) = from.extent(|p| apart(p, ground) > 40)?;
        let longest = w.max(h);
        let share = longest as f32 / side as f32;
        if share < 0.56 {
            let new = ((longest as f32 / 0.62) as usize).max(SMALLEST / 2);
            from = window(&from, ground, (x + w / 2, y + h / 2), new);
        } else if share > 0.86 && !touches_the_edge(&from, ground) {
            let new = (longest as f32 / 0.8) as usize;
            from = window(&from, ground, (x + w / 2, y + h / 2), new);
        }
    }
    let edge = edge_brightness(&from);
    let look = match edge {
        e if e > 0.8 => Look::Pale,
        e if e < 0.035 => Look::Deep,
        _ => Look::Full,
    };
    let mut canvas = Raster {
        w: SIDE,
        h: SIDE,
        px: vec![[0; 4]; SIDE * SIDE],
    };
    paint(&from, &mut canvas, (0.0, 0.0, SIDE as f32, SIDE as f32));
    for p in &mut canvas.px {
        p[3] = 255;
    }
    Some((canvas, look))
}

/// A square around a middle, with the ground where the picture ends.
fn window(r: &Raster, ground: [u8; 4], middle: (usize, usize), side: usize) -> Raster {
    let mut px = Vec::with_capacity(side * side);
    for y in 0..side {
        for x in 0..side {
            let from_x = (middle.0 + x).checked_sub(side / 2).filter(|x| *x < r.w);
            let from_y = (middle.1 + y).checked_sub(side / 2).filter(|y| *y < r.h);
            px.push(match (from_x, from_y) {
                (Some(x), Some(y)) => r.at(x, y),
                _ => ground,
            });
        }
    }
    Raster {
        w: side,
        h: side,
        px,
    }
}

fn edge(r: &Raster) -> impl Iterator<Item = [u8; 4]> + '_ {
    let across = (0..r.w).flat_map(|x| [(x, 0), (x, r.h - 1)]);
    let down = (0..r.h).flat_map(|y| [(0, y), (r.w - 1, y)]);
    across.chain(down).map(|(x, y)| r.at(x, y))
}

/// The one colour all around the edge, if there is one.
fn ground_of(r: &Raster) -> Option<[u8; 4]> {
    let first = r.at(r.w / 2, 0);
    let (mut same, mut all) = (0, 0);
    for p in edge(r) {
        all += 1;
        same += usize::from(apart(p, first) < 24);
    }
    (same * 100 >= all * 96).then_some(first)
}

fn touches_the_edge(r: &Raster, ground: [u8; 4]) -> bool {
    edge(r).any(|p| apart(p, ground) > 40)
}

fn edge_brightness(r: &Raster) -> f32 {
    let (sum, count) = edge(r).fold((0.0, 0), |(s, n), p| (s + brightness(p), n + 1));
    sum / count as f32
}

fn apart(a: [u8; 4], b: [u8; 4]) -> i32 {
    (0..3)
        .map(|i| (i32::from(a[i]) - i32::from(b[i])).abs())
        .max()
        .unwrap_or_default()
}

/// A mark without a ground, in the middle of an empty square. Marks that are
/// broad and marks that are thin come out about equally heavy.
fn mark(r: &Raster) -> Raster {
    let (w, h) = (r.w as f32, r.h as f32);
    let scale = (MARK_AREA / (w * h).sqrt()).min(MARK_LONGEST / w.max(h)) * SIDE as f32;
    let (w, h) = (w * scale, h * scale);
    let mut canvas = Raster {
        w: SIDE,
        h: SIDE,
        px: vec![[0; 4]; SIDE * SIDE],
    };
    let middle = SIDE as f32 / 2.0;
    paint(r, &mut canvas, (middle - w / 2.0, middle - h / 2.0, w, h));
    canvas
}

/// The plates Sift has, as brightness: white, and the raised grey of the dark
/// look.
const WHITE: f32 = 1.0;
const GREY: f32 = 0.028;

/// On which plate a mark can be seen. Parts of it may be faint on one: the
/// white in a blue and white sign. If much of it is, that plate is wrong.
fn plate_for(r: &Raster) -> Look {
    let mut all = 0.0;
    let (mut lost_on_white, mut lost_on_grey) = (0.0, 0.0);
    for p in &r.px {
        let weight = f32::from(p[3]) / 255.0;
        let b = brightness(*p);
        let contrast = |plate: f32| (b.max(plate) + 0.05) / (b.min(plate) + 0.05);
        all += weight;
        lost_on_white += if contrast(WHITE) < 1.5 { weight } else { 0.0 };
        lost_on_grey += if contrast(GREY) < 2.5 { weight } else { 0.0 };
    }
    let light = lost_on_white < 0.4 * all;
    let dark = lost_on_grey < 0.15 * all;
    match (light, dark) {
        (true, true) => Look::Any,
        (false, true) => Look::Dark,
        _ => Look::Light,
    }
}

/// As the eye sees it, from 0 to 1 (WCAG's relative luminance).
fn brightness(p: [u8; 4]) -> f32 {
    0.2126 * linear(p[0]) + 0.7152 * linear(p[1]) + 0.0722 * linear(p[2])
}

fn linear(value: u8) -> f32 {
    let v = f32::from(value) / 255.0;
    if v <= 0.04045 {
        v / 12.92
    } else {
        ((v + 0.055) / 1.055).powf(2.4)
    }
}

fn stored(value: f32) -> u8 {
    let v = value.clamp(0.0, 1.0);
    let v = if v <= 0.003_130_8 {
        v * 12.92
    } else {
        1.055 * v.powf(1.0 / 2.4) - 0.055
    };
    (v * 255.0).round() as u8
}

/// For each target pixel, the source pixels under it and how much of each.
fn shares(from: usize, start: f32, size: f32, to: usize) -> Vec<Vec<(usize, f32)>> {
    let step = from as f32 / size;
    (0..to)
        .map(|i| {
            let a = (i as f32 - start) * step;
            let b = a + step;
            if b <= 0.0 || a >= from as f32 {
                return vec![];
            }
            if step < 1.0 {
                // Larger than it was: between the two nearest.
                let middle = ((a + b) / 2.0 - 0.5).clamp(0.0, (from - 1) as f32);
                let low = middle.floor() as usize;
                let part = middle - low as f32;
                // At its own edge it ends within the pixel.
                let seen = (b.min(from as f32) - a.max(0.0)) / step;
                return vec![
                    (low, (1.0 - part) * seen),
                    ((low + 1).min(from - 1), part * seen),
                ];
            }
            let first = a.max(0.0).floor() as usize;
            let last = (b.min(from as f32).ceil() as usize).min(from);
            (first..last)
                .map(|s| {
                    let part = (b.min(s as f32 + 1.0) - a.max(s as f32)).max(0.0);
                    (s, part / step)
                })
                .collect()
        })
        .collect()
}

/// Draw a picture into a box. Colours are mixed as light, weighted by how
/// opaque they are, so thin dark lines stay and edges get no fringe.
fn paint(from: &Raster, to: &mut Raster, (x, y, w, h): (f32, f32, f32, f32)) {
    let columns = shares(from.w, x, w, to.w);
    let rows = shares(from.h, y, h, to.h);
    let source: Vec<[f32; 4]> = (from.px.iter())
        .map(|p| {
            let a = f32::from(p[3]) / 255.0;
            [linear(p[0]) * a, linear(p[1]) * a, linear(p[2]) * a, a]
        })
        .collect();
    for (ty, row) in rows.iter().enumerate() {
        for (tx, column) in columns.iter().enumerate() {
            let mut sum = [0.0f32; 4];
            for (sy, part_y) in row {
                for (sx, part_x) in column {
                    let p = source[sy * from.w + sx];
                    for (s, v) in sum.iter_mut().zip(p) {
                        *s += v * part_x * part_y;
                    }
                }
            }
            let a = sum[3];
            if a > 0.002 {
                to.px[ty * to.w + tx] = [
                    stored(sum[0] / a),
                    stored(sum[1] / a),
                    stored(sum[2] / a),
                    (a.min(1.0) * 255.0).round() as u8,
                ];
            }
        }
    }
}

const CELLS: usize = 24;

/// The picture on a middle grey, very small.
fn likeness(r: &Raster) -> Vec<u8> {
    let cell = SIDE / CELLS;
    let mut out = Vec::with_capacity(CELLS * CELLS * 3);
    for cy in 0..CELLS {
        for cx in 0..CELLS {
            let mut sum = [0u32; 3];
            for y in cy * cell..(cy + 1) * cell {
                for x in cx * cell..(cx + 1) * cell {
                    let p = r.at(x, y);
                    let a = u32::from(p[3]);
                    for (s, v) in sum.iter_mut().zip(p) {
                        *s += (u32::from(v) * a + 128 * (255 - a)) / 255;
                    }
                }
            }
            out.extend(sum.map(|s| (s / (cell * cell) as u32) as u8));
        }
    }
    out
}

/// Whether two pictures are the same one, perhaps from files of two sizes.
pub fn same(a: &[u8], b: &[u8]) -> bool {
    if a.len() != CELLS * CELLS * 3 || a.len() != b.len() {
        return false;
    }
    let differ = a
        .chunks_exact(3)
        .zip(b.chunks_exact(3))
        .filter(|(a, b)| a.iter().zip(*b).any(|(a, b)| a.abs_diff(*b) > 56))
        .count();
    differ <= CELLS * CELLS / 60
}

fn encode(r: &Raster) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, r.w as u32, r.h as u32);
    let solid = r.px.iter().all(|p| p[3] == 255);
    encoder.set_color(if solid {
        png::ColorType::Rgb
    } else {
        png::ColorType::Rgba
    });
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_compression(png::Compression::High);
    let bytes: Vec<u8> = match solid {
        true => r.px.iter().flat_map(|p| [p[0], p[1], p[2]]).collect(),
        false => r.px.iter().flatten().copied().collect(),
    };
    let mut writer = encoder.write_header().ok()?;
    writer.write_image_data(&bytes).ok()?;
    writer.finish().ok()?;
    Some(out)
}

// ---------------------------------------------------------------- reading ---

fn decode(file: &[u8]) -> Option<Raster> {
    if file.starts_with(b"\x89PNG\r\n\x1a\n") {
        return decode_png(file);
    }
    if file.starts_with(&[0, 0, 1, 0]) {
        return decode_ico(file);
    }
    None
}

fn sensible(w: usize, h: usize) -> bool {
    (1..=LARGEST).contains(&w) && (1..=LARGEST).contains(&h)
}

fn decode_png(file: &[u8]) -> Option<Raster> {
    let limits = png::Limits { bytes: MAX_DECODED };
    let mut decoder = png::Decoder::new_with_limits(Cursor::new(file), limits);
    decoder.set_transformations(
        png::Transformations::normalize_to_color8() | png::Transformations::ALPHA,
    );
    let mut reader = decoder.read_info().ok()?;
    let (w, h) = reader.info().size();
    let (w, h) = (w as usize, h as usize);
    let size = reader.output_buffer_size()?;
    if !sensible(w, h) || size > MAX_DECODED {
        return None;
    }
    let mut bytes = vec![0; size];
    let frame = reader.next_frame(&mut bytes).ok()?;
    let bytes = &bytes[..frame.buffer_size()];
    let px: Vec<[u8; 4]> = match frame.color_type {
        png::ColorType::Rgba => bytes
            .chunks_exact(4)
            .map(|p| [p[0], p[1], p[2], p[3]])
            .collect(),
        png::ColorType::GrayscaleAlpha => bytes
            .chunks_exact(2)
            .map(|p| [p[0], p[0], p[0], p[1]])
            .collect(),
        _ => return None,
    };
    // An animation may begin with a part of the picture.
    (px.len() == w * h).then_some(Raster { w, h, px })
}

fn u16_at(b: &[u8], at: usize) -> Option<usize> {
    let bytes = b.get(at..at + 2)?.try_into().ok()?;
    Some(usize::from(u16::from_le_bytes(bytes)))
}

fn u32_at(b: &[u8], at: usize) -> Option<usize> {
    let bytes = b.get(at..at + 4)?.try_into().ok()?;
    usize::try_from(u32::from_le_bytes(bytes)).ok()
}

/// The largest picture in an icon file, and of two that size the one with
/// more colours.
fn decode_ico(file: &[u8]) -> Option<Raster> {
    let mut entries = vec![];
    for i in 0..u16_at(file, 4)?.min(MAX_ENTRIES) {
        let at = 6 + i * 16;
        let entry = file.get(at..at + 16)?;
        // Zero stands for 256.
        let side = usize::from(entry[0].wrapping_sub(1)) + 1;
        let (depth, size, start) = (u16_at(entry, 6)?, u32_at(entry, 8)?, u32_at(entry, 12)?);
        let end = start.checked_add(size)?;
        if let Some(data) = file.get(start..end) {
            entries.push((side, depth, data));
        }
    }
    entries.sort_by_key(|(side, depth, _)| std::cmp::Reverse((*side, *depth)));
    (entries.into_iter()).find_map(|(_, _, data)| {
        if data.starts_with(b"\x89PNG") {
            decode_png(data)
        } else {
            decode_bitmap(data)
        }
    })
}

/// A bitmap as it is inside an icon: from the bottom up, and a second one
/// that says where the first is see-through.
fn decode_bitmap(b: &[u8]) -> Option<Raster> {
    let header = u32_at(b, 0)?;
    let (w, h) = (u32_at(b, 4)?, u32_at(b, 8)? / 2);
    let (depth, packed) = (u16_at(b, 14)?, u32_at(b, 16)?);
    if header < 40 || !sensible(w, h) || !matches!(packed, 0 | 3) {
        return None;
    }
    let used = u32_at(b, 32)?;
    let colors = match depth {
        1 | 4 | 8 if used == 0 => 1 << depth,
        1 | 4 | 8 => used.min(1 << depth),
        _ => 0,
    };
    let palette = b.get(header..)?;
    let pixels = palette.get(colors * 4..)?;
    let line = (w * depth).div_ceil(32) * 4;
    let mask = pixels.get(line * h..).unwrap_or_default();
    let mask_line = w.div_ceil(32) * 4;
    let mut px = Vec::with_capacity(w * h);
    for y in (0..h).rev() {
        let row = pixels.get(y * line..(y + 1) * line)?;
        for x in 0..w {
            let indexed = |i: usize| {
                let c = palette.get(i.min(colors.saturating_sub(1)) * 4..)?;
                Some([*c.get(2)?, *c.get(1)?, *c.first()?, 255])
            };
            px.push(match depth {
                32 => [row[x * 4 + 2], row[x * 4 + 1], row[x * 4], row[x * 4 + 3]],
                24 => [row[x * 3 + 2], row[x * 3 + 1], row[x * 3], 255],
                8 => indexed(usize::from(row[x]))?,
                4 => indexed(usize::from(row[x / 2] >> (4 * (1 - x % 2)) & 15))?,
                1 => indexed(usize::from(row[x / 8] >> (7 - x % 8) & 1))?,
                _ => return None,
            });
        }
    }
    // Old files have no opacity in their 32 bits, only the second bitmap.
    if depth < 32 || px.iter().all(|p| p[3] == 0) {
        for (i, p) in px.iter_mut().enumerate() {
            let (x, y) = (i % w, h - 1 - i / w);
            let byte = mask.get(y * mask_line + x / 8).copied().unwrap_or(0);
            p[3] = if byte >> (7 - x % 8) & 1 == 1 { 0 } else { 255 };
        }
    }
    Some(Raster { w, h, px })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A made-up file: `paint` gives the colour at a place from 0 to 1.
    pub(crate) fn file(side: usize, paint: impl Fn(f32, f32) -> [u8; 4]) -> Vec<u8> {
        let at = |i: usize| (i as f32 + 0.5) / side as f32;
        let px = (0..side * side).map(|i| paint(at(i % side), at(i / side)));
        let r = Raster {
            w: side,
            h: side,
            px: px.collect(),
        };
        encode(&r).unwrap()
    }

    const NOTHING: [u8; 4] = [0; 4];
    const BLACK: [u8; 4] = [0, 0, 0, 255];
    const BLUE: [u8; 4] = [40, 120, 240, 255];

    fn disc(x: f32, y: f32, r: f32) -> bool {
        (x - 0.5).hypot(y - 0.5) < r
    }

    /// Where the finished picture is solid, as a share of its side.
    fn reach(p: &Picture) -> f32 {
        let r = decode_png(&p.png).unwrap();
        let (_, _, w, h) = r.extent(|p| p[3] > 128).unwrap();
        w.max(h) as f32 / SIDE as f32
    }

    #[test]
    fn a_black_mark_gets_a_light_plate_and_a_white_one_a_dark_plate() {
        let mark = |color| {
            file(
                180,
                move |x, y| if disc(x, y, 0.3) { color } else { NOTHING },
            )
        };
        assert_eq!(draw(&mark(BLACK)).unwrap().look, Look::Light);
        assert_eq!(draw(&mark(SNOW)).unwrap().look, Look::Dark);
        assert_eq!(draw(&mark(BLUE)).unwrap().look, Look::Any);
    }

    #[test]
    fn padding_makes_no_difference() {
        let small = file(192, |x, y| if disc(x, y, 0.12) { BLUE } else { NOTHING });
        let large = file(192, |x, y| if disc(x, y, 0.5) { BLUE } else { NOTHING });
        let (small, large) = (draw(&small).unwrap(), draw(&large).unwrap());
        assert!((reach(&small) - reach(&large)).abs() < 0.03);
        assert!((0.58..0.8).contains(&reach(&large)));
        assert!(same(&small.likeness, &large.likeness));
    }

    #[test]
    fn a_square_with_round_corners_is_filled_up() {
        let tile = file(180, |x, y| {
            let (dx, dy) = ((x - 0.5).abs() - 0.3, (y - 0.5).abs() - 0.3);
            let outside = dx.max(0.0).hypot(dy.max(0.0)) > 0.2;
            match (outside, disc(x, y, 0.25)) {
                (true, _) => NOTHING,
                (_, true) => SNOW,
                _ => BLUE,
            }
        });
        let picture = draw(&tile).unwrap();
        assert_eq!(picture.look, Look::Full);
        let r = decode_png(&picture.png).unwrap();
        for corner in [(0, 0), (95, 0), (0, 95), (95, 95)] {
            assert!(apart(r.at(corner.0, corner.1), BLUE) < 8, "{corner:?}");
        }
    }

    #[test]
    fn a_sign_on_a_white_disc_gets_a_light_plate() {
        let sign = file(180, |x, y| match () {
            _ if disc(x, y, 0.25) => BLUE,
            _ if disc(x, y, 0.5) => SNOW,
            _ => NOTHING,
        });
        let picture = draw(&sign).unwrap();
        assert_eq!(picture.look, Look::Light);
        assert!(reach(&picture) > 0.58);
    }

    #[test]
    fn a_shield_is_no_square() {
        let shield = file(180, |x, y| {
            let half = if y < 0.8 { 0.5 } else { (1.0 - y) * 2.5 };
            if (x - 0.5).abs() < half {
                BLUE
            } else {
                NOTHING
            }
        });
        assert_eq!(draw(&shield).unwrap().look, Look::Any);
    }

    #[test]
    fn a_small_sign_on_a_wide_ground_comes_closer() {
        let lost = file(180, |x, y| if disc(x, y, 0.12) { BLUE } else { SNOW });
        let picture = draw(&lost).unwrap();
        assert_eq!(picture.look, Look::Pale);
        let r = decode_png(&picture.png).unwrap();
        let (_, _, w, _) = r.extent(|p| apart(p, SNOW) > 40).unwrap();
        assert!((0.55..0.7).contains(&(w as f32 / 96.0)), "{w}");
    }

    #[test]
    fn a_black_tile_has_a_dark_edge() {
        let tile = file(180, |x, y| if disc(x, y, 0.3) { SNOW } else { BLACK });
        assert_eq!(draw(&tile).unwrap().look, Look::Deep);
    }

    #[test]
    fn what_is_no_logo_is_left_out() {
        let tiny = file(16, |_, _| BLUE);
        let word = file(200, |_, y| {
            if (0.45..0.55).contains(&y) {
                BLUE
            } else {
                NOTHING
            }
        });
        let plain = file(64, |_, _| BLUE);
        let empty = file(64, |_, _| NOTHING);
        for file in [tiny, word, plain, empty] {
            assert_eq!(draw(&file), None);
        }
    }

    #[test]
    fn broken_and_foreign_files_are_left_out() {
        let good = file(64, |x, y| if disc(x, y, 0.3) { BLUE } else { SNOW });
        assert!(draw(&good).is_some());
        assert_eq!(draw(&good[..good.len() / 2]), None);
        assert_eq!(draw(b""), None);
        assert_eq!(draw(b"<svg xmlns='http://www.w3.org/2000/svg'/>"), None);
        assert_eq!(draw(b"<!doctype html><title>Not found</title>"), None);
        // Says it is 60,000 pixels wide.
        let mut huge = good.clone();
        huge[16..20].copy_from_slice(&60_000u32.to_be_bytes());
        assert_eq!(draw(&huge), None);
        // An icon that says it has 65,535 pictures, each of four gigabytes.
        let mut icon = vec![0, 0, 1, 0, 255, 255];
        icon.extend([0xff; 64]);
        assert_eq!(draw(&icon), None);
    }

    fn icon(depth: u16, side: usize, data: &[u8]) -> Vec<u8> {
        let mut out = vec![0, 0, 1, 0, 1, 0, side as u8, side as u8, 0, 0, 1, 0];
        out.extend(depth.to_le_bytes());
        out.extend((data.len() as u32).to_le_bytes());
        out.extend(22u32.to_le_bytes());
        out.extend(data);
        out
    }

    fn bitmap(depth: u16, side: usize) -> Vec<u8> {
        let mut out = vec![];
        out.extend(40u32.to_le_bytes());
        out.extend((side as u32).to_le_bytes());
        out.extend((side as u32 * 2).to_le_bytes());
        out.extend([1, 0]);
        out.extend(depth.to_le_bytes());
        out.extend([0; 24]);
        out
    }

    /// Red in the upper half and nothing below, in each kind of icon.
    #[test]
    fn old_icons_can_be_read() {
        let side = 32;
        let mut with_opacity = bitmap(32, side);
        for y in 0..side {
            for _ in 0..side {
                // The first row in the file is the lowest.
                with_opacity.extend(if y < side / 2 {
                    [0, 0, 0, 0]
                } else {
                    [30, 20, 220, 255]
                });
            }
        }
        let mut with_palette = bitmap(8, side);
        for i in 0..256usize {
            with_palette.extend(if i == 7 { [30, 20, 220, 0] } else { [0; 4] });
        }
        for y in 0..side {
            with_palette.extend(vec![if y < side / 2 { 0 } else { 7 }; side]);
        }
        for y in 0..side {
            with_palette.extend([if y < side / 2 { 255 } else { 0 }; 4]);
        }
        for (depth, data) in [(32, with_opacity), (8, with_palette)] {
            let r = decode(&icon(depth, side, &data)).unwrap();
            assert_eq!(r.at(3, 3), [220, 20, 30, 255], "{depth}");
            assert_eq!(r.at(3, 28)[3], 0, "{depth}");
        }
        let modern = file(48, |x, y| if disc(x, y, 0.3) { BLUE } else { SNOW });
        assert_eq!(decode(&icon(32, 48, &modern)).unwrap().w, 48);
    }

    #[test]
    fn the_same_picture_is_known_again_and_another_is_not() {
        let ring = |side| file(side, |x, y| if disc(x, y, 0.3) { BLUE } else { SNOW });
        let bar = file(180, |x, y| {
            if (0.4..0.6).contains(&x) && (0.2..0.8).contains(&y) {
                BLUE
            } else {
                SNOW
            }
        });
        let [a, b, c] = [ring(180), ring(64), bar].map(|f| draw(&f).unwrap().likeness);
        assert!(same(&a, &b));
        assert!(!same(&a, &c));
        assert!(!same(&a, &[]));
    }

    #[test]
    fn a_picture_is_small() {
        let noisy = file(512, |x, y| [(x * 255.0) as u8, (y * 255.0) as u8, 120, 255]);
        assert!(draw(&noisy).unwrap().png.len() < 30_000);
    }
}
