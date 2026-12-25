//! The unread count on the app's icon.
//!
//! macOS and most Linux docks draw a number themselves. The Windows taskbar has
//! no such call; it shows a small overlay picture, so the number is drawn here.

use tauri::WebviewWindow;

/// Show `count` on the icon, or clear it at zero.
pub fn set(window: &WebviewWindow, count: i64) {
    #[cfg(windows)]
    {
        let icon = (count > 0)
            .then(|| tauri::image::Image::new_owned(overlay(count), SIZE as u32, SIZE as u32));
        let _ = window.set_overlay_icon(icon);
    }
    #[cfg(not(windows))]
    let _ = window.set_badge_count((count > 0).then_some(count));
}

#[cfg(any(windows, test))]
const SIZE: usize = 32;

/// 3x5 glyphs, one row per entry, most significant bit on the left.
#[cfg(any(windows, test))]
const GLYPHS: [[u8; 5]; 11] = [
    [7, 5, 5, 5, 7],
    [2, 6, 2, 2, 7],
    [7, 1, 7, 4, 7],
    [7, 1, 7, 1, 7],
    [5, 5, 7, 1, 1],
    [7, 4, 7, 1, 7],
    [7, 4, 7, 5, 7],
    [7, 1, 1, 1, 1],
    [7, 5, 7, 5, 7],
    [7, 5, 7, 1, 7],
    [0, 2, 7, 2, 0], // +
];

/// A red disc with the count in white, as RGBA. Above 9 it reads `9+`: two
/// digits are illegible at the 16 px the taskbar shows.
#[cfg(any(windows, test))]
fn overlay(count: i64) -> Vec<u8> {
    let glyphs: &[usize] = if count > 9 {
        &[9, 10]
    } else {
        &[count.max(0) as usize]
    };
    let scale = if glyphs.len() == 1 { 4 } else { 3 };
    let width = (glyphs.len() * 4 - 1) * scale;
    let (left, top) = ((SIZE - width) / 2, (SIZE - 5 * scale) / 2);
    let center = (SIZE as f32 - 1.0) / 2.0;
    let mut out = vec![0u8; SIZE * SIZE * 4];
    for y in 0..SIZE {
        for x in 0..SIZE {
            let distance = ((x as f32 - center).powi(2) + (y as f32 - center).powi(2)).sqrt();
            // One pixel of falloff keeps the edge smooth.
            let alpha = (SIZE as f32 / 2.0 - distance).clamp(0.0, 1.0);
            let ink = x >= left && y >= top && {
                let (gx, gy) = ((x - left) / scale, (y - top) / scale);
                gy < 5
                    && gx % 4 < 3
                    && glyphs
                        .get(gx / 4)
                        .is_some_and(|g| GLYPHS[*g][gy] >> (2 - gx % 4) & 1 == 1)
            };
            let color = if ink { [255, 255, 255] } else { [201, 48, 48] };
            let i = (y * SIZE + x) * 4;
            out[i..i + 3].copy_from_slice(&color);
            out[i + 3] = (alpha * 255.0) as u8;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn white(count: i64) -> usize {
        overlay(count)
            .chunks(4)
            .filter(|p| p[..3] == [255, 255, 255])
            .count()
    }

    #[test]
    fn the_overlay_draws_the_count_and_caps_it() {
        // A `1` has 8 lit cells, an `8` has 13, each 4x4 pixels.
        assert_eq!(white(1), 8 * 16);
        assert_eq!(white(8), 13 * 16);
        assert_eq!(overlay(10), overlay(250), "both read 9+");
        assert_eq!(overlay(3)[3], 0, "corners are transparent");
    }
}
