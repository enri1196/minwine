//! The colour dialog's arithmetic (D753 §6): the basic colours, and the
//! hue/saturation spectrum and luminance bar, over `shell`'s HLS
//! conversions (0 to 240, D738).

pub use shell::color::{HLSMAX, hls_to_rgb, rgb_to_hls};

/// `RGB(r, g, b)`: a `COLORREF`, red in the low byte.
pub const fn rgb(r: u8, g: u8, b: u8) -> u32 {
    (r as u32) | (g as u32) << 8 | (b as u32) << 16
}

/// The 48 basic colours, 8 a row, in rows of light tints, pure hues,
/// darker hues, dark hues, very dark hues, and greys with a few others
/// (minwine's values, inferred: the classic palette's arrangement).
pub const BASIC: [u32; 48] = [
    rgb(0xFF, 0x80, 0x80),
    rgb(0xFF, 0xFF, 0x80),
    rgb(0x80, 0xFF, 0x80),
    rgb(0x00, 0xFF, 0x80),
    rgb(0x80, 0xFF, 0xFF),
    rgb(0x00, 0x80, 0xFF),
    rgb(0xFF, 0x80, 0xC0),
    rgb(0xFF, 0x80, 0xFF),
    rgb(0xFF, 0x00, 0x00),
    rgb(0xFF, 0xFF, 0x00),
    rgb(0x80, 0xFF, 0x00),
    rgb(0x00, 0xFF, 0x40),
    rgb(0x00, 0xFF, 0xFF),
    rgb(0x00, 0x80, 0xC0),
    rgb(0x80, 0x80, 0xC0),
    rgb(0xFF, 0x00, 0xFF),
    rgb(0x80, 0x40, 0x40),
    rgb(0xFF, 0x80, 0x40),
    rgb(0x00, 0xFF, 0x00),
    rgb(0x00, 0x80, 0x80),
    rgb(0x00, 0x40, 0x80),
    rgb(0x80, 0x80, 0xFF),
    rgb(0x80, 0x00, 0x40),
    rgb(0xFF, 0x00, 0x80),
    rgb(0x80, 0x00, 0x00),
    rgb(0xFF, 0x80, 0x00),
    rgb(0x00, 0x80, 0x00),
    rgb(0x00, 0x80, 0x40),
    rgb(0x00, 0x00, 0xFF),
    rgb(0x00, 0x00, 0xA0),
    rgb(0x80, 0x00, 0x80),
    rgb(0x80, 0x00, 0xFF),
    rgb(0x40, 0x00, 0x00),
    rgb(0x80, 0x40, 0x00),
    rgb(0x00, 0x40, 0x00),
    rgb(0x00, 0x40, 0x40),
    rgb(0x00, 0x00, 0x80),
    rgb(0x00, 0x00, 0x40),
    rgb(0x40, 0x00, 0x40),
    rgb(0x40, 0x00, 0x80),
    rgb(0x00, 0x00, 0x00),
    rgb(0x80, 0x80, 0x00),
    rgb(0x80, 0x80, 0x40),
    rgb(0x80, 0x80, 0x80),
    rgb(0x40, 0x80, 0x80),
    rgb(0xC0, 0xC0, 0xC0),
    rgb(0x40, 0x00, 0x40),
    rgb(0xFF, 0xFF, 0xFF),
];

/// `v * num / den`, rounded to nearest, for non-negative values; 0 when
/// `den` is 0.
fn scale(v: i32, num: i32, den: i32) -> i32 {
    if den <= 0 { 0 } else { (v * num + den / 2) / den }
}

/// The hue and saturation at `(x, y)` of a `w` × `h` spectrum: hue grows
/// left to right from 0 to 239, saturation falls top to bottom from 240
/// to 0 (inferred). Points outside are clamped.
pub fn spectrum_at(x: i32, y: i32, w: i32, h: i32) -> (u16, u16) {
    let x = x.clamp(0, (w - 1).max(0));
    let y = y.clamp(0, (h - 1).max(0));
    let hue = scale(x, HLSMAX - 1, w - 1);
    let sat = HLSMAX - scale(y, HLSMAX, h - 1);
    (hue as u16, sat as u16)
}

/// The point of hue `hue` and saturation `sat` in a `w` × `h` spectrum
/// (the inverse of [`spectrum_at`], to the pixel).
pub fn spectrum_point(hue: u16, sat: u16, w: i32, h: i32) -> (i32, i32) {
    let x = scale(i32::from(hue).min(HLSMAX - 1), w - 1, HLSMAX - 1);
    let y = scale(HLSMAX - i32::from(sat).min(HLSMAX), h - 1, HLSMAX);
    (x, y)
}

/// The luminance at `y` of a luminance bar `h` high: 240 at the top, 0 at
/// the bottom (inferred).
pub fn luminance_at(y: i32, h: i32) -> u16 {
    let y = y.clamp(0, (h - 1).max(0));
    (HLSMAX - scale(y, HLSMAX, h - 1)) as u16
}

/// The row of luminance `lum` in a bar `h` high.
pub fn luminance_row(lum: u16, h: i32) -> i32 {
    scale(HLSMAX - i32::from(lum).min(HLSMAX), h - 1, HLSMAX)
}

/// The colour of the spectrum at hue `hue` and saturation `sat`: drawn at
/// the middle luminance, 120 (inferred: the classic dialog's look).
pub fn spectrum_color(hue: u16, sat: u16) -> u32 {
    hls_to_rgb(hue, (HLSMAX / 2) as u16, sat)
}

/// Parse a decimal edit value, clamped to `0..=max`; `None` when it holds
/// no digit (the edit is left as the user typed it, inferred).
pub fn parse_value(s: &[u16], max: u32) -> Option<u32> {
    let digits = s.iter().take_while(|&&c| (u16::from(b'0')..=u16::from(b'9')).contains(&c));
    let mut any = false;
    let mut v: u32 = 0;
    for &c in digits {
        any = true;
        v = v.saturating_mul(10).saturating_add(u32::from(c - u16::from(b'0')));
    }
    any.then_some(v.min(max))
}
