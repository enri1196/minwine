//! Text output for minwine's GDI (M9 Task 26, D385): a Windows LOGFONT
//! realized on the system's fonts, its TEXTMETRIC, the extents of a string
//! and the string rendered as a coverage mask. cosmic-text finds the fonts
//! (fontdb, which scans the font folders itself), shapes the text
//! (harfrust) and rasterizes it (swash).
//!
//! The rules are Windows' documented ones for TrueType fonts:
//! - a negative `lfHeight` is the em height in pixels, a positive one the
//!   cell height (usWinAscent + usWinDescent);
//! - tmAscent and tmDescent come from usWinAscent and usWinDescent;
//! - tmInternalLeading is the cell less the em;
//! - tmExternalLeading is what hhea's line gap adds beyond the cell.
//!
//! The glyph shapes and widths are the installed fonts', not Windows'.
//! A process may add its own fonts (AddFontResourceExW, D439), and
//! [`glyph`] gives the glyph data of GetGlyphOutlineW and its kin.

mod files;
mod glyph;
pub mod shape;
pub use files::KernPair;
pub use files::Ranges;
pub use glyph::{
    Curve, Figure, GGO_GLYPH_INDEX, GGO_UNHINTED, Glyph, GlyphFormat, GlyphMetrics, GlyphRequest, Mat2, OTM_SIZE,
    Outline,
};

use cosmic_text::skrifa::raw::TableProvider;
use cosmic_text::{
    Attrs, Buffer, Family, FontSystem, Shaping, Style, SwashCache, SwashContent, Weight, fontdb, skrifa,
};
use std::collections::{HashMap, HashSet};

use nt_types::abi::{
    EnumLogFontExW, FontSignature, LogFontW, NewTextMetricExW, NewTextMetricW, Plain, TextMetricA, TextMetricW,
};

/// A LOGFONTW's fields.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct LogFont {
    pub height: i32,
    pub width: i32,
    pub escapement: i32,
    pub orientation: i32,
    pub weight: i32,
    pub italic: bool,
    pub underline: bool,
    pub strikeout: bool,
    pub charset: u8,
    pub out_precision: u8,
    pub clip_precision: u8,
    pub quality: u8,
    pub pitch_family: u8,
    /// lfFaceName, up to its NUL.
    pub face: Vec<u16>,
}

impl LogFont {
    /// From LOGFONTW's 92 bytes (fewer read as zeros).
    pub fn from_w(b: &[u8]) -> LogFont {
        let mut v = [0u8; 92];
        let n = b.len().min(92);
        v[..n].copy_from_slice(&b[..n]);
        LogFont::from(&LogFontW::read_from(&v).expect("92 bytes"))
    }

    /// The LOGFONTW: the face up to 31 units, NUL-terminated.
    pub fn to_log_font_w(&self) -> LogFontW {
        let mut lf = LogFontW {
            height: self.height,
            width: self.width,
            escapement: self.escapement,
            orientation: self.orientation,
            weight: self.weight,
            italic: u8::from(self.italic),
            underline: u8::from(self.underline),
            strike_out: u8::from(self.strikeout),
            char_set: self.charset,
            out_precision: self.out_precision,
            clip_precision: self.clip_precision,
            quality: self.quality,
            pitch_and_family: self.pitch_family,
            face_name: [0; 32],
        };
        for (d, &c) in lf.face_name.iter_mut().zip(self.face.iter().take(31)) {
            *d = c;
        }
        lf
    }

    /// LOGFONTW's 92 bytes.
    pub fn to_w(&self) -> [u8; 92] {
        let mut b = [0u8; 92];
        self.to_log_font_w().write_to(&mut b);
        b
    }

    fn face_name(&self) -> String {
        String::from_utf16_lossy(&self.face)
    }
}

impl From<&LogFontW> for LogFont {
    /// The fields, the face up to its NUL.
    fn from(lf: &LogFontW) -> LogFont {
        LogFont {
            height: lf.height,
            width: lf.width,
            escapement: lf.escapement,
            orientation: lf.orientation,
            weight: lf.weight,
            italic: lf.italic != 0,
            underline: lf.underline != 0,
            strikeout: lf.strike_out != 0,
            charset: lf.char_set,
            out_precision: lf.out_precision,
            clip_precision: lf.clip_precision,
            quality: lf.quality,
            pitch_family: lf.pitch_and_family,
            face: lf.face_name.iter().copied().take_while(|&c| c != 0).collect(),
        }
    }
}

/// TEXTMETRICW's values.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TextMetrics {
    pub height: i32,
    pub ascent: i32,
    pub descent: i32,
    pub internal_leading: i32,
    pub external_leading: i32,
    pub ave_char_width: i32,
    pub max_char_width: i32,
    pub weight: i32,
    pub overhang: i32,
    pub digitized_x: i32,
    pub digitized_y: i32,
    pub first_char: u16,
    pub last_char: u16,
    pub default_char: u16,
    pub break_char: u16,
    pub italic: bool,
    pub underlined: bool,
    pub struck_out: bool,
    pub pitch_and_family: u8,
    pub charset: u8,
}

impl TextMetrics {
    /// The TEXTMETRICW.
    pub fn to_text_metric_w(&self) -> TextMetricW {
        TextMetricW {
            height: self.height,
            ascent: self.ascent,
            descent: self.descent,
            internal_leading: self.internal_leading,
            external_leading: self.external_leading,
            ave_char_width: self.ave_char_width,
            max_char_width: self.max_char_width,
            weight: self.weight,
            overhang: self.overhang,
            digitized_aspect_x: self.digitized_x,
            digitized_aspect_y: self.digitized_y,
            first_char: self.first_char,
            last_char: self.last_char,
            default_char: self.default_char,
            break_char: self.break_char,
            italic: u8::from(self.italic),
            underlined: u8::from(self.underlined),
            struck_out: u8::from(self.struck_out),
            pitch_and_family: self.pitch_and_family,
            char_set: self.charset,
            _pad0: [0; 3],
        }
    }

    /// TEXTMETRICW's 60 bytes.
    pub fn to_w(&self) -> [u8; 60] {
        let mut b = [0u8; 60];
        self.to_text_metric_w().write_to(&mut b);
        b
    }

    /// TEXTMETRICA's 56 bytes (the characters as bytes, clamped to 0xFF).
    pub fn to_a(&self) -> [u8; 56] {
        let w = self.to_text_metric_w();
        let byte = |c: u16| c.min(0xFF) as u8;
        let a = TextMetricA {
            height: w.height,
            ascent: w.ascent,
            descent: w.descent,
            internal_leading: w.internal_leading,
            external_leading: w.external_leading,
            ave_char_width: w.ave_char_width,
            max_char_width: w.max_char_width,
            weight: w.weight,
            overhang: w.overhang,
            digitized_aspect_x: w.digitized_aspect_x,
            digitized_aspect_y: w.digitized_aspect_y,
            first_char: byte(w.first_char),
            last_char: byte(w.last_char),
            default_char: byte(w.default_char),
            break_char: byte(w.break_char),
            italic: w.italic,
            underlined: w.underlined,
            struck_out: w.struck_out,
            pitch_and_family: w.pitch_and_family,
            char_set: w.char_set,
            _pad0: [0; 3],
        };
        let mut b = [0u8; 56];
        a.write_to(&mut b);
        b
    }
}

/// What a DC adds to its text (P10, D1310), in pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Spacing {
    /// SetTextCharacterExtra: after every character.
    pub extra: i32,
    /// SetTextJustification: so much more in all, over so many break
    /// characters (none for a count that is not positive).
    pub justify: (i32, i32),
}

/// A pen's position has 28.4 bits, a device coordinate's 27 and the parts of
/// a pixel.
const PEN_UNIT: i64 = 16;

impl Spacing {
    /// What each break character gets, in sixteenths of a pixel: every one the
    /// same, a smaller part lost (native run 51923981536, D1404).
    fn of_break(&self) -> i64 {
        let (all, breaks) = self.justify;
        if breaks <= 0 { 0 } else { i64::from(all) * PEN_UNIT / i64::from(breaks) }
    }

    /// The pen after `chars` characters `width` pixels wide, `breaks` of which
    /// are break characters. An extra that would make them narrower than
    /// nothing is left out, as in run 51923981536 (one character at a time:
    /// inferred).
    fn after(&self, pen: i64, width: i32, chars: usize, breaks: usize) -> i64 {
        let extra = i64::from(self.extra) * chars as i64;
        let extra = if i64::from(width) + extra < 0 { 0 } else { extra };
        let most = i64::from(MAX_PEN) * PEN_UNIT;
        let add = (i64::from(width) + extra) * PEN_UNIT + self.of_break() * breaks as i64;
        pen.saturating_add(add).clamp(-most, most)
    }
}

/// A pen's position in whole pixels, halves upwards.
fn pixel_of(pen: i64) -> i32 {
    (pen + PEN_UNIT / 2).div_euclid(PEN_UNIT) as i32
}

/// The whole pixels a pen has gone.
fn passed(pen: i64) -> i32 {
    pen.div_euclid(PEN_UNIT) as i32
}

/// A LOGFONT realized: the face chosen and its metrics at the size asked.
#[derive(Clone, Debug, PartialEq)]
pub struct Font {
    id: fontdb::ID,
    /// The face's family name.
    pub family: String,
    /// The em height in pixels.
    pub size: f32,
    pub weight: u16,
    pub italic: bool,
    pub metrics: TextMetrics,
    /// The underline's top below the baseline, and its thickness.
    underline: Option<(i32, i32)>,
    /// The strikeout's top above the baseline, and its thickness.
    strikeout: Option<(i32, i32)>,
    /// What [`Engine::layout`], [`Engine::render`] and [`Engine::outline`]
    /// add to the text; none in a font just realized.
    pub spacing: Spacing,
    /// Whether text is kerned by the face's `GPOS` table. A font just realized
    /// is as DrawText uses it, kerned when the face has such kerning; its
    /// `kern` table alone changes no text (native run 51923981536, D1404).
    pub kerned: bool,
}

/// One font EnumFontFamiliesW reports: the ENUMLOGFONTW and
/// NEWTEXTMETRICW the callback gets.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Enumerated {
    pub log: LogFont,
    pub metrics: TextMetrics,
    /// elfFullName: the family, then the style unless it is "Regular".
    pub full_name: String,
    /// elfStyle: "Regular", "Bold", "Italic" or "Bold Italic".
    pub style: String,
    /// NTM_ITALIC (1), NTM_BOLD (0x20), NTM_REGULAR (0x40).
    pub ntm_flags: u32,
    /// ntmSizeEM, ntmCellHeight and ntmAvgWidth, in font units.
    pub size_em: u32,
    pub cell_height: u32,
    pub avg_width: u32,
    /// elfScript: the charset's script name ("Western" for ANSI_CHARSET).
    pub script: String,
    /// FONTSIGNATURE: fsUsb[4], then fsCsb[2].
    pub signature: [u32; 6],
}

impl Enumerated {
    /// ENUMLOGFONTEXW's 348 bytes: LOGFONTW, elfFullName[64], elfStyle[32],
    /// elfScript[32]; its first 284 are ENUMLOGFONTW.
    pub fn logfont_w(&self) -> [u8; 348] {
        let mut e = EnumLogFontExW { elf_log_font: self.log.to_log_font_w(), ..EnumLogFontExW::default() };
        for (to, from) in [
            (&mut e.elf_full_name[..], &self.full_name),
            (&mut e.elf_style[..], &self.style),
            (&mut e.elf_script[..], &self.script),
        ] {
            let n = to.len() - 1;
            for (d, c) in to[..n].iter_mut().zip(from.encode_utf16()) {
                *d = c;
            }
        }
        let mut b = [0u8; 348];
        e.write_to(&mut b);
        b
    }

    /// NEWTEXTMETRICEXW's 100 bytes: TEXTMETRICW (60 with its padding),
    /// ntmFlags, ntmSizeEM, ntmCellHeight and ntmAvgWidth (the 76 bytes of
    /// NEWTEXTMETRICW), then FONTSIGNATURE.
    pub fn metrics_w(&self) -> [u8; 100] {
        let [u0, u1, u2, u3, c0, c1] = self.signature;
        let m = NewTextMetricExW {
            ntm_tm: NewTextMetricW {
                tm: self.metrics.to_text_metric_w(),
                ntm_flags: self.ntm_flags,
                ntm_size_em: self.size_em,
                ntm_cell_height: self.cell_height,
                ntm_avg_width: self.avg_width,
            },
            ntm_font_sig: FontSignature { usb: [u0, u1, u2, u3], csb: [c0, c1] },
        };
        let mut b = [0u8; 100];
        m.write_to(&mut b);
        b
    }
}

/// DEFAULT_CHARSET: in EnumFontFamiliesEx's LOGFONT, every charset.
pub const DEFAULT_CHARSET: u8 = 1;

/// The charsets of FONTSIGNATURE's fsCsb[0] bits, with their elfScript
/// names, in bit order (Windows' documented code page bit table).
const CHARSETS: [(u32, u8, &str); 16] = [
    (0, 0, "Western"),
    (1, 238, "Central European"),
    (2, 204, "Cyrillic"),
    (3, 161, "Greek"),
    (4, 162, "Turkish"),
    (5, 177, "Hebrew"),
    (6, 178, "Arabic"),
    (7, 186, "Baltic"),
    (8, 163, "Vietnamese"),
    (16, 222, "Thai"),
    (17, 128, "Japanese"),
    (18, 134, "CHINESE_GB2312"),
    (19, 129, "Hangul"),
    (20, 136, "CHINESE_BIG5"),
    (21, 130, "Hangul(Johab)"),
    (31, 2, "Symbol"),
];

/// The charsets a face's code page bits cover, with their script names;
/// none known: ANSI_CHARSET.
fn charsets_of(csb0: u32) -> Vec<(u8, &'static str)> {
    let v: Vec<(u8, &str)> =
        CHARSETS.iter().filter(|(bit, _, _)| csb0 & (1 << bit) != 0).map(|&(_, c, n)| (c, n)).collect();
    if v.is_empty() { vec![(0, "Western")] } else { v }
}

/// The style names of a weight and slant, and its NTM_* flags.
fn style_of(weight: u16, italic: bool) -> (&'static str, u32) {
    match (weight >= 600, italic) {
        (false, false) => ("Regular", 0x40),
        (true, false) => ("Bold", 0x20),
        (false, true) => ("Italic", 1),
        (true, true) => ("Bold Italic", 0x21),
    }
}

/// A string laid out: each UTF-16 unit's extent from the start (where the
/// text up to and including it ends), the whole width, and how far drawing
/// the text moves the pen. With parts of a pixel in SetTextJustification's
/// space the extents and the width are rounded, but the last extent and the
/// pen's way are cut (native run 51923981536, D1404).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Layout {
    pub extents: Vec<i32>,
    pub width: i32,
    pub drawn: i32,
}

impl Layout {
    /// From each unit's end as a pen's position, the last of them the text's.
    fn of(ends: &[i64]) -> Layout {
        let pen = ends.last().copied().unwrap_or(0);
        let mut extents: Vec<i32> = ends.iter().map(|&e| pixel_of(e)).collect();
        if let Some(last) = extents.last_mut() {
            *last = passed(pen);
        }
        Layout { extents, width: pixel_of(pen), drawn: passed(pen) }
    }
}

/// Coverage (0 to 255) over a rectangle at (`left`, `top`) from the
/// text's origin (the top-left of its first character cell).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Mask {
    pub left: i32,
    pub top: i32,
    pub width: i32,
    pub height: i32,
    pub alpha: Vec<u8>,
}

/// How far text goes from where it starts, the 27 bits of a device
/// coordinate; and the most pixels a mask has, past which it stays as it is.
pub const MAX_PEN: i32 = 1 << 27;
const MAX_MASK: i64 = 1 << 28;
/// The largest em, in pixels, whose glyphs [`Engine::render`] may be asked
/// for: a glyph is one mask.
pub const MAX_DRAWN: f32 = 16384.0;

impl Mask {
    /// Grow to hold the rectangle too; what [`Mask::put`] puts outside is
    /// dropped.
    fn union(&mut self, left: i32, top: i32, width: i32, height: i32) {
        let far = |a: i32, b: i32, c: i32, d: i32| i64::from(a.max(b)) - i64::from(c.min(d));
        let (w, h) = if self.width == 0 || self.height == 0 {
            (i64::from(width), i64::from(height))
        } else {
            let ends = |a: i32, n: i32| a.saturating_add(n);
            (
                far(ends(self.left, self.width), ends(left, width), self.left, left),
                far(ends(self.top, self.height), ends(top, height), self.top, top),
            )
        };
        if width <= 0 || height <= 0 || w > i64::from(i32::MAX) || h > i64::from(i32::MAX) || w * h > MAX_MASK {
            return;
        }
        if self.width == 0 || self.height == 0 {
            *self = Mask { left, top, width, height, alpha: vec![0; (width * height) as usize] };
            return;
        }
        let (l, t) = (self.left.min(left), self.top.min(top));
        let (r, b) = ((self.left + self.width).max(left + width), (self.top + self.height).max(top + height));
        if (l, t, r, b) == (self.left, self.top, self.left + self.width, self.top + self.height) {
            return;
        }
        let mut alpha = vec![0u8; ((r - l) * (b - t)) as usize];
        for y in 0..self.height {
            let src = (y * self.width) as usize;
            let dst = ((y + self.top - t) * (r - l) + (self.left - l)) as usize;
            alpha[dst..dst + self.width as usize].copy_from_slice(&self.alpha[src..src + self.width as usize]);
        }
        *self = Mask { left: l, top: t, width: r - l, height: b - t, alpha };
    }

    /// Add `other`'s coverage moved by (`dx`, `dy`).
    pub fn merge(&mut self, other: &Mask, dx: i32, dy: i32) {
        self.union(other.left + dx, other.top + dy, other.width, other.height);
        for y in 0..other.height {
            for x in 0..other.width {
                let a = other.alpha[(y * other.width + x) as usize];
                if a != 0 {
                    self.put(other.left + dx + x, other.top + dy + y, a);
                }
            }
        }
    }

    /// The mask `by` times as wide about the origin: each column covered as
    /// much as the source under it is (a DC whose units are longer along
    /// one axis than along the other, D1200).
    pub fn stretch(&self, by: f64) -> Mask {
        if self.width <= 0 || self.height <= 0 || !by.is_finite() || by <= 0.0 {
            return Mask::default();
        }
        // Past what a mask may hold the columns are left out.
        let far = (1i64 << 20).min(MAX_MASK / 2 / i64::from(self.height)) as f64;
        let left = (f64::from(self.left) * by).floor().clamp(-far, far) as i32;
        let right = (f64::from(self.left + self.width) * by).ceil().clamp(-far, far) as i32;
        let (w, src_w) = ((right - left).max(1), self.width as usize);
        let mut alpha = vec![0u8; w as usize * self.height as usize];
        for x in 0..w {
            // The source columns under this one, in the mask's units.
            let from = (f64::from(left + x) / by - f64::from(self.left)).max(0.0);
            let to = (f64::from(left + x + 1) / by - f64::from(self.left)).min(f64::from(self.width));
            if to <= from {
                continue;
            }
            for y in 0..self.height as usize {
                let row = &self.alpha[y * src_w..(y + 1) * src_w];
                let mut sum = 0.0;
                for (c, &a) in row.iter().enumerate().take(to.ceil() as usize).skip(from as usize) {
                    let part = to.min(c as f64 + 1.0) - from.max(c as f64);
                    sum += f64::from(a) * part;
                }
                alpha[y * w as usize + x as usize] = (sum * by).round().min(255.0) as u8;
            }
        }
        Mask { left, top: self.top, width: w, height: self.height, alpha }
    }

    /// Cover `(x, y)` with `a` (the larger coverage wins).
    fn put(&mut self, x: i32, y: i32, a: u8) {
        let (cx, cy) = (x - self.left, y - self.top);
        if cx >= 0 && cy >= 0 && cx < self.width && cy < self.height {
            let p = &mut self.alpha[(cy * self.width + cx) as usize];
            *p = (*p).max(a);
        }
    }

    fn fill(&mut self, left: i32, top: i32, width: i32, height: i32) {
        self.union(left, top, width, height);
        for y in top..top + height {
            for x in left..left + width {
                self.put(x, y, 255);
            }
        }
    }
}

/// The font engine of a process: the system's fonts, found at the first
/// need.
pub struct Engine {
    fonts: Option<FontSystem>,
    cache: SwashCache,
    realized: HashMap<LogFont, Option<Font>>,
    /// The latest layouts, newest last (D426): an Edit control measures its
    /// line several times per key, and shaping is the costly part.
    layouts: std::collections::VecDeque<(LayoutKey, Layout)>,
    /// The font files the process added (D439), newest last.
    added: Vec<Added>,
    /// Faces added with FR_NOT_ENUM: realized, never enumerated.
    hidden: HashSet<fontdb::ID>,
    /// The latest AddFontMemResourceEx handle (P10, D1310).
    next_memory: u32,
    /// usp10's latest shaping results, newest last (D752 §6).
    placed: shape::PlacedMemo,
}

/// A font file the process added, its faces, and each addition of it.
#[derive(Clone, Debug)]
struct Added {
    data: std::sync::Arc<Vec<u8>>,
    ids: Vec<fontdb::ID>,
    additions: Vec<files::Addition>,
}

/// What a layout depends on: the face, its size and style, and the text.
#[derive(Clone, Debug, PartialEq, Eq)]
struct LayoutKey {
    id: fontdb::ID,
    size: u32,
    weight: u16,
    italic: bool,
    kerned: bool,
    spacing: Spacing,
    text: Vec<u16>,
}

/// How many layouts [`Engine`] keeps.
const LAYOUTS_KEPT: usize = 64;

impl std::fmt::Debug for Engine {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Engine").field("loaded", &self.fonts.is_some()).finish_non_exhaustive()
    }
}

impl Default for Engine {
    fn default() -> Self {
        Engine {
            fonts: None,
            cache: SwashCache::new(),
            realized: HashMap::new(),
            layouts: std::collections::VecDeque::new(),
            added: Vec::new(),
            hidden: HashSet::new(),
            next_memory: 0,
            placed: shape::PlacedMemo::new(),
        }
    }
}

/// Installed families standing in for Windows' generic faces, in order of
/// preference: Windows' own if installed, then common free ones.
const SANS: [&str; 8] =
    ["Segoe UI", "Noto Sans", "Adwaita Sans", "DejaVu Sans", "Liberation Sans", "Cantarell", "Arial", "FreeSans"];
const SERIF: [&str; 6] = ["Times New Roman", "Noto Serif", "DejaVu Serif", "Liberation Serif", "Georgia", "FreeSerif"];
const MONO: [&str; 8] = [
    "Consolas",
    "Courier New",
    "Noto Sans Mono",
    "Adwaita Mono",
    "DejaVu Sans Mono",
    "Liberation Mono",
    "Cascadia Mono",
    "FreeMono",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Generic {
    Sans,
    Serif,
    Mono,
}

/// The generic family a Windows face stands for when it is not installed;
/// an unknown face goes by lfPitchAndFamily (FIXED_PITCH or FF_MODERN:
/// monospace, FF_ROMAN: serif, else sans serif).
fn generic_of(face: &str, pitch_family: u8) -> Generic {
    if let Some(known) = known(face) {
        return known;
    }
    if pitch_family & 3 == 1 || pitch_family & 0xF0 == 0x30 {
        Generic::Mono
    } else if pitch_family & 0xF0 == 0x10 {
        Generic::Serif
    } else {
        Generic::Sans
    }
}

/// The generic family that a face of Windows' own stands for.
fn known(face: &str) -> Option<Generic> {
    let f = face.to_ascii_lowercase();
    let mono = ["courier new", "courier", "consolas", "lucida console", "fixedsys", "terminal", "cascadia mono"];
    let serif = ["times new roman", "ms serif", "georgia", "cambria", "times", "garamond"];
    if mono.contains(&f.as_str()) {
        return Some(Generic::Mono);
    }
    if serif.contains(&f.as_str()) {
        return Some(Generic::Serif);
    }
    let known_sans = [
        "",
        "segoe ui",
        "tahoma",
        "ms shell dlg",
        "ms shell dlg 2",
        "ms sans serif",
        "microsoft sans serif",
        "arial",
        "verdana",
        "system",
        "calibri",
    ];
    known_sans.contains(&f.as_str()).then_some(Generic::Sans)
}

/// The em in font units that [`Engine::family`] measures at.
pub const FAMILY_EM: i32 = 2048;

/// A face's tables, in font units.
struct Tables {
    upem: f32,
    win_ascent: f32,
    win_descent: f32,
    hhea_ascent: f32,
    hhea_descent: f32,
    line_gap: f32,
    avg_width: f32,
    max_advance: f32,
    weight: u16,
    underline: Option<(f32, f32)>,
    strikeout: Option<(f32, f32)>,
    /// FONTSIGNATURE: OS/2's ulUnicodeRange1-4 and ulCodePageRange1-2
    /// (no code page ranges, as in a version 0 table: Latin 1 alone).
    signature: [u32; 6],
}

fn tables(data: &[u8], index: u32) -> Option<Tables> {
    let f = skrifa::FontRef::from_index(data, index).ok()?;
    let head = f.head().ok()?;
    let hhea = f.hhea().ok()?;
    let os2 = f.os2().ok();
    let post = f.post().ok();
    let (ha, hd) = (f32::from(hhea.ascender().to_i16()), f32::from(hhea.descender().to_i16()));
    let (wa, wd) = os2
        .as_ref()
        .map(|o| (f32::from(o.us_win_ascent()), f32::from(o.us_win_descent())))
        .filter(|(a, d)| a + d > 0.0)
        .unwrap_or((ha, -hd));
    Some(Tables {
        upem: f32::from(head.units_per_em().max(1)),
        win_ascent: wa,
        win_descent: wd,
        hhea_ascent: ha,
        hhea_descent: hd,
        line_gap: f32::from(hhea.line_gap().to_i16()),
        avg_width: os2.as_ref().map_or(0.0, |o| f32::from(o.x_avg_char_width())),
        max_advance: f32::from(hhea.advance_width_max().to_u16()),
        weight: os2.as_ref().map_or(400, |o| o.us_weight_class()),
        underline: post
            .map(|p| (f32::from(p.underline_position().to_i16()), f32::from(p.underline_thickness().to_i16()))),
        signature: os2.as_ref().map_or([0, 0, 0, 0, 1, 0], |o| {
            let cp = o.ul_code_page_range_1().map(|c| (c, o.ul_code_page_range_2().unwrap_or(0)));
            let (c1, c2) = cp.filter(|&(c1, _)| c1 != 0).unwrap_or((1, 0));
            [o.ul_unicode_range_1(), o.ul_unicode_range_2(), o.ul_unicode_range_3(), o.ul_unicode_range_4(), c1, c2]
        }),
        strikeout: os2.map(|o| (f32::from(o.y_strikeout_position()), f32::from(o.y_strikeout_size()))),
    })
}

/// The TEXTMETRIC of a face with tables `t` realized for `lf` (`face` its
/// lfFaceName), and the scale from font units to pixels. tmAveCharWidth is
/// 0 when OS/2 has none, and TMPF_FIXED_PITCH is unset: both need the
/// glyphs.
fn metrics_of(t: &Tables, lf: &LogFont, face: &str) -> (TextMetrics, f32) {
    // The em and the scale (font units to pixels).
    let cell = t.win_ascent + t.win_descent;
    let s = match lf.height {
        h if h < 0 => -(h as f32) / t.upem,
        h if h > 0 => h as f32 / cell,
        // The font mapper's default height: a 16-pixel cell.
        _ => 16.0 / cell,
    };
    let ascent = round(t.win_ascent * s);
    let descent = round(t.win_descent * s);
    let em = t.upem * s;
    let height = ascent.saturating_add(descent);
    let external = round((t.line_gap - (cell - (t.hhea_ascent - t.hhea_descent))).max(0.0) * s);
    let family_bits = match generic_of(face, lf.pitch_family) {
        Generic::Mono => 0x30,
        Generic::Serif => 0x10,
        Generic::Sans => 0x20,
    };
    // 6 is TMPF_VECTOR | TMPF_TRUETYPE; TMPF_FIXED_PITCH (1), meaning a
    // variable pitch, is the caller's to set once the glyphs are measured.
    let pitch = family_bits | 6;
    let metrics = TextMetrics {
        height,
        ascent,
        descent,
        internal_leading: height.saturating_sub(round(em)),
        external_leading: external,
        ave_char_width: round(t.avg_width * s),
        max_char_width: round(t.max_advance * s),
        weight: if lf.weight <= 0 { i32::from(t.weight) } else { lf.weight },
        overhang: 0,
        digitized_x: 96,
        digitized_y: 96,
        first_char: 0x20,
        last_char: 0xFFFC,
        default_char: 0x1F,
        break_char: 0x20,
        italic: lf.italic,
        underlined: lf.underline,
        struck_out: lf.strikeout,
        pitch_and_family: pitch,
        charset: if lf.charset == 1 { 0 } else { lf.charset },
    };
    (metrics, s)
}

/// The advances of 'i', 'W' and 'x' in font units (0 for a character the
/// face lacks).
fn advances(data: &[u8], index: u32) -> Option<[f32; 3]> {
    use skrifa::MetadataProvider;
    let f = skrifa::FontRef::from_index(data, index).ok()?;
    let map = f.charmap();
    let m = f.glyph_metrics(skrifa::instance::Size::unscaled(), skrifa::instance::LocationRef::default());
    Some(['i', 'W', 'x'].map(|c| map.map(c).and_then(|g| m.advance_width(g)).unwrap_or(0.0)))
}

fn round(v: f32) -> i32 {
    v.round() as i32
}

impl Engine {
    /// The system's fonts, read at the first need, with Windows' generic
    /// faces pointed at installed families.
    fn system(&mut self) -> &mut FontSystem {
        self.fonts.get_or_insert_with(|| {
            let mut fs = FontSystem::new();
            let names: HashSet<String> =
                fs.db().faces().flat_map(|f| f.families.iter().map(|(n, _)| n.to_ascii_lowercase())).collect();
            let pick =
                |list: &[&str]| list.iter().find(|n| names.contains(&n.to_ascii_lowercase())).map(|s| s.to_string());
            let db = fs.db_mut();
            if let Some(n) = pick(&SANS) {
                db.set_sans_serif_family(n);
            }
            if let Some(n) = pick(&SERIF) {
                db.set_serif_family(n);
            }
            if let Some(n) = pick(&MONO) {
                db.set_monospace_family(n);
            }
            fs
        })
    }

    /// Whether any font is installed.
    pub fn has_fonts(&mut self) -> bool {
        self.system().db().faces().next().is_some()
    }

    /// Realize `lf` (CreateFontIndirect's mapping, done at its first use):
    /// the face named if installed, else its generic stand-in; `None` with
    /// no usable font.
    pub fn realize(&mut self, lf: &LogFont) -> Option<Font> {
        if let Some(f) = self.realized.get(lf) {
            return f.clone();
        }
        let f = self.realize_new(lf);
        self.realized.insert(lf.clone(), f.clone());
        f
    }

    fn realize_new(&mut self, lf: &LogFont) -> Option<Font> {
        let mut face = lf.face_name();
        if face.encode_utf16().count() == 31
            && let Some(long) = self.long_family(&face)
        {
            face = long;
        }
        let generic = match generic_of(&face, lf.pitch_family) {
            Generic::Sans => fontdb::Family::SansSerif,
            Generic::Serif => fontdb::Family::Serif,
            Generic::Mono => fontdb::Family::Monospace,
        };
        let weight = if lf.weight <= 0 { 400 } else { lf.weight.clamp(1, 1000) as u16 };
        let style = if lf.italic { fontdb::Style::Italic } else { fontdb::Style::Normal };
        let private = self.added_face(&face, weight, lf.italic);
        let fs = self.system();
        let mut families = Vec::new();
        if !face.is_empty() {
            families.push(fontdb::Family::Name(&face));
        }
        families.push(generic);
        families.push(fontdb::Family::SansSerif);
        let q = fontdb::Query {
            families: &families,
            weight: fontdb::Weight(weight),
            stretch: fontdb::Stretch::Normal,
            style,
        };
        let id = match private {
            Some(id) => id,
            None => fs.db().query(&q).or_else(|| fs.db().faces().next().map(|f| f.id))?,
        };
        let family = fs.db().face(id)?.families.first()?.0.clone();
        let t = fs.db().with_face_data(id, tables)??;
        let (metrics, s) = metrics_of(&t, lf, &face);
        let em = t.upem * s;
        let thick = |v: f32| round(v * s).max(1);
        let mut font = Font {
            id,
            family,
            size: em,
            weight,
            italic: lf.italic,
            metrics,
            underline: lf
                .underline
                .then(|| t.underline.map_or((1, thick(t.upem / 14.0)), |(p, th)| (round(-p * s).max(1), thick(th)))),
            strikeout: lf.strikeout.then(|| {
                t.strikeout.map_or((round(em / 3.0), thick(t.upem / 14.0)), |(p, th)| (round(p * s), thick(th)))
            }),
            spacing: Spacing::default(),
            kerned: false,
        };
        font.kerned = self.gpos_kerning(&font);
        if font.metrics.ave_char_width <= 0 {
            font.metrics.ave_char_width = self.layout(&font, &[u16::from(b'x')]).width.max(1);
        }
        // A variable pitch: 'i' and 'W' differ (a face's fixed-pitch flag
        // is not always set, as in variable fonts).
        if self.layout(&font, &[u16::from(b'i')]).width != self.layout(&font, &[u16::from(b'W')]).width {
            font.metrics.pitch_and_family |= 1;
        }
        Some(font)
    }

    /// The font family `name` as GDI+ finds it (D1623): its name as the font
    /// has it, and the metrics of its regular face at [`FAMILY_EM`] pixels. A
    /// family of the process's own is found though it is not enumerated, and
    /// one of Windows' own though another stands in for it.
    pub fn family(&mut self, name: &str) -> Option<(String, TextMetrics)> {
        let want = name.to_lowercase();
        let installed = self.system().db().faces().flat_map(|f| f.families.iter());
        let found = installed.map(|(n, _)| n).find(|n| n.to_lowercase() == want).cloned();
        let own = || (!name.is_empty() && known(name).is_some()).then(|| name.to_string());
        let family = found.or_else(own)?;
        let face = family.encode_utf16().collect();
        let lf = LogFont { height: -FAMILY_EM, charset: DEFAULT_CHARSET, face, ..LogFont::default() };
        Some((family, self.realize(&lf)?.metrics))
    }

    /// AddFontResourceExW's font file `data` (D439): the number of faces
    /// added, 0 when none can be read. The same file added again answers
    /// its faces again without loading them twice. With `not_enum`
    /// (FR_NOT_ENUM) the faces are realized but never enumerated. Every
    /// LOGFONT is realized afresh afterwards, since its face name may now
    /// name an added face.
    pub fn add_font(&mut self, data: Vec<u8>, not_enum: bool) -> usize {
        self.add_from(data, files::Origin::Process, not_enum)
    }

    /// The added face of the family `face`, the slant asked for first, then
    /// the nearest weight: a private font is chosen over an installed one
    /// of the same name (Learn, AddFontResourceExW).
    fn added_face(&mut self, face: &str, weight: u16, italic: bool) -> Option<fontdb::ID> {
        if face.is_empty() || self.added.is_empty() {
            return None;
        }
        let want = face.to_lowercase();
        let ids: Vec<fontdb::ID> = self.added.iter().flat_map(|a| a.ids.iter().copied()).collect();
        let db = self.system().db();
        ids.into_iter()
            .filter_map(|id| db.face(id).map(|f| (id, f)))
            .filter(|(_, f)| f.families.iter().any(|(n, _)| n.to_lowercase() == want))
            .min_by_key(|(_, f)| {
                ((f.style != fontdb::Style::Normal) != italic, (i32::from(f.weight.0) - i32::from(weight)).abs())
            })
            .map(|(id, _)| id)
    }

    /// The installed family whose name `face` begins, when `face` fills
    /// lfFaceName (31 characters) and is no family itself: EnumFontFamilies
    /// reports a longer name cut to fit, and the font mapper finds it again.
    fn long_family(&mut self, face: &str) -> Option<String> {
        let want = face.to_lowercase();
        let db = self.system().db();
        let names = || db.faces().filter_map(|f| f.families.first()).map(|(n, _)| n);
        if names().any(|n| n.to_lowercase() == want) {
            return None;
        }
        names().find(|n| n.encode_utf16().count() > 31 && n.to_lowercase().starts_with(&want)).cloned()
    }

    /// The fonts EnumFontFamilies reports: with no face, one per installed
    /// family (its regular style, else the nearest), sorted by name; with a
    /// face, that family's styles, each the normal-width face nearest its
    /// weight (400, or 700 for bold) (no match: none). The families are the
    /// installed ones: a Windows face name that only stands for a generic
    /// family is not reported.
    ///
    /// `charset` `None` is EnumFontFamiliesW: each font once, in the first
    /// charset its code page bits cover. EnumFontFamiliesExW passes its
    /// lfCharSet: [`DEFAULT_CHARSET`] gives each font once per charset it
    /// covers, another charset only the fonts covering it.
    pub fn enumerate(&mut self, face: Option<&str>, charset: Option<u8>) -> Vec<Enumerated> {
        // (family, weight, italic, normal width, the face) for each one;
        // not the faces added with FR_NOT_ENUM.
        let hidden = self.hidden.clone();
        let mut faces: Vec<(String, u16, bool, bool, fontdb::ID)> = self
            .system()
            .db()
            .faces()
            .filter(|f| !hidden.contains(&f.id))
            .filter_map(|f| {
                let name = f.families.first()?.0.clone();
                Some((name, f.weight.0, f.style != fontdb::Style::Normal, f.stretch == fontdb::Stretch::Normal, f.id))
            })
            .collect();
        // By family, then style; within a style, the normal width and the
        // weight nearest the style's (400 regular, 700 bold) first.
        faces.sort_by_cached_key(|f| {
            let bold = f.1 >= 600;
            let near = (i32::from(f.1) - if bold { 700 } else { 400 }).abs();
            (f.0.to_lowercase(), f.2, bold, !f.3, near, f.1)
        });
        // A name cut to lfFaceName's 31 characters stands for its family.
        let want = face.map(|f| self.long_family(f).unwrap_or_else(|| f.to_string()).to_lowercase());
        let mut picked: Vec<(String, u16, bool, bool, fontdb::ID)> = Vec::new();
        for f in faces {
            let same_family = |o: &(String, u16, bool, bool, fontdb::ID)| o.0.to_lowercase() == f.0.to_lowercase();
            let keep = match &want {
                // The first of each family: its regular style, else the
                // nearest.
                None => picked.last().is_none_or(|l| !same_family(l)),
                // One entry per style name, as Windows lists styles.
                Some(name) => {
                    f.0.to_lowercase() == *name && !picked.iter().any(|o| o.2 == f.2 && (o.1 >= 600) == (f.1 >= 600))
                }
            };
            if keep {
                picked.push(f);
            }
        }
        let mut out = Vec::new();
        for (family, weight, italic, _, id) in picked {
            let Some(base) = self.enumerated(id, &family, weight, italic) else {
                continue;
            };
            for (c, script) in charsets_of(base.signature[4]) {
                if charset.is_some_and(|want| want != DEFAULT_CHARSET && want != c) {
                    continue;
                }
                let mut f = base.clone();
                f.log.charset = c;
                f.metrics.charset = c;
                f.script = script.to_string();
                out.push(f);
                if charset.is_none() {
                    break;
                }
            }
        }
        out
    }

    /// Face `id` as EnumFontFamilies reports it, from its tables alone:
    /// realizing every installed face (loading and shaping each) would make
    /// the first enumeration take seconds. The TEXTMETRIC follows
    /// [`Engine::realize`]'s rules for the default 16-pixel cell, with the
    /// advances of 'i', 'W' and 'x' from hmtx in place of shaped ones: the
    /// LOGFONT realizes to the same TEXTMETRIC.
    fn enumerated(&mut self, id: fontdb::ID, family: &str, weight: u16, italic: bool) -> Option<Enumerated> {
        let (t, [i, w, x]) = self.system().db().with_face_data(id, |d, n| Some((tables(d, n)?, advances(d, n)?)))??;
        let face: Vec<u16> = family.encode_utf16().take(31).collect();
        let want = LogFont { weight: i32::from(weight), italic, face: face.clone(), ..LogFont::default() };
        let (mut m, s) = metrics_of(&t, &want, &want.face_name());
        if m.ave_char_width <= 0 {
            m.ave_char_width = round(x * s).max(1);
        }
        // A variable pitch as realize finds it: 'i' and 'W' differ, or one
        // is missing (realize shapes it in a fallback face). A fixed pitch
        // is FF_MODERN, as realize maps FIXED_PITCH.
        if i == 0.0 || w == 0.0 || i != w {
            m.pitch_and_family |= 1;
        } else {
            m.pitch_and_family = (m.pitch_and_family & 0x0F) | 0x30;
        }
        // LOGFONT's pitch is FIXED_PITCH (1) or VARIABLE_PITCH (2);
        // TEXTMETRIC's bit 1 means a variable pitch.
        let pitch = if m.pitch_and_family & 1 != 0 { 2 } else { 1 };
        let log = LogFont {
            height: m.height,
            width: m.ave_char_width,
            weight: m.weight,
            italic,
            charset: m.charset,
            // OUT_STROKE_PRECIS, CLIP_STROKE_PRECIS, DRAFT_QUALITY: what
            // Windows reports for TrueType faces.
            out_precision: 3,
            clip_precision: 2,
            quality: 1,
            pitch_family: (m.pitch_and_family & 0xF0) | pitch,
            face,
            ..LogFont::default()
        };
        let (style, ntm_flags) = style_of(weight, italic);
        let full_name = if style == "Regular" { family.to_string() } else { format!("{family} {style}") };
        Some(Enumerated {
            log,
            metrics: m,
            full_name,
            style: style.to_string(),
            ntm_flags,
            size_em: t.upem as u32,
            cell_height: (t.win_ascent + t.win_descent).max(0.0) as u32,
            avg_width: if t.avg_width > 0.0 { t.avg_width } else { x }.max(0.0) as u32,
            script: String::new(),
            signature: t.signature,
        })
    }

    /// Whether the face's `GPOS` table has kerning (the feature `kern`).
    fn gpos_kerning(&mut self, f: &Font) -> bool {
        self.with_face(f, |face, _| {
            let list = face.gpos().ok()?.feature_list().ok()?;
            Some(list.feature_records().iter().any(|r| r.feature_tag() == skrifa::Tag::new(b"kern")))
        })
        .unwrap_or(false)
    }

    fn attrs(f: &Font) -> Attrs<'_> {
        let mut features = cosmic_text::FontFeatures::new();
        if !f.kerned {
            use cosmic_text::FeatureTag as Feature;
            // Each character is as wide as alone (native run 51923981536), so
            // none are joined either (D1404, inferred).
            for tag in [Feature::KERNING, Feature::STANDARD_LIGATURES, Feature::CONTEXTUAL_LIGATURES] {
                features.disable(tag);
            }
        }
        let style = if f.italic { Style::Italic } else { Style::Normal };
        Attrs::new().family(Family::Name(&f.family)).weight(Weight(f.weight)).style(style).font_features(features)
    }

    /// Shape `text` on one line: the glyphs with their pixel-aligned pen
    /// positions, and the layout.
    fn shape(&mut self, f: &Font, text: &[u16]) -> (Buffer, Vec<i32>, Layout) {
        // The string, and the UTF-16 unit each byte of it starts in.
        let mut s = String::new();
        let mut unit_of = Vec::new();
        let mut at = 0usize;
        for c in char::decode_utf16(text.iter().copied()) {
            let c = c.unwrap_or(char::REPLACEMENT_CHARACTER);
            let units = c.len_utf16().min(text.len() - at);
            for _ in 0..c.len_utf8() {
                unit_of.push(at);
            }
            s.push(c);
            at += units.max(1);
        }
        unit_of.push(text.len());
        let fs = self.fonts.as_mut().expect("loaded");
        let mut buffer = Buffer::new(fs, cosmic_text::Metrics::new(f.size, f.size * 2.0));
        buffer.set_size(None, None);
        buffer.set_text(&s, &Self::attrs(f), Shaping::Advanced, None);
        buffer.shape_until_scroll(fs, false);
        let mut ends = vec![0i64; text.len()];
        let mut pens = Vec::new();
        // The pen before this cluster, and the glyphs of the cluster so far.
        let (mut pen, mut wide) = (0i64, 0i32);
        for run in buffer.layout_runs() {
            for (i, g) in run.glyphs.iter().enumerate() {
                pens.push(pixel_of(pen).saturating_add(wide));
                wide = wide.saturating_add(round(g.w));
                // The DC's spacing follows a cluster's last glyph.
                let mut end = pen + i64::from(wide) * PEN_UNIT;
                if run.glyphs.get(i + 1).is_none_or(|n| n.start != g.start) {
                    let cluster = s.get(g.start..g.end).unwrap_or_default();
                    let n = cluster.chars().filter(|&c| u32::from(c) == u32::from(f.metrics.break_char)).count();
                    pen = f.spacing.after(pen, wide, cluster.chars().count(), n);
                    (end, wide) = (pen, 0);
                }
                let (a, b) = (unit_of[g.start.min(unit_of.len() - 1)], unit_of[g.end.min(unit_of.len() - 1)]);
                for e in ends.iter_mut().take(b.max(a + 1).min(text.len())).skip(a) {
                    *e = end;
                }
            }
        }
        // Units no glyph covered (inside a cluster) take the extent before.
        let mut last = 0;
        for e in &mut ends {
            if *e == 0 {
                *e = last;
            }
            last = *e;
        }
        let layout = Layout { width: pixel_of(pen), drawn: passed(pen), ..Layout::of(&ends) };
        (buffer, pens, layout)
    }

    /// GetTextExtentPoint32 and GetTextExtentExPoint's layout of `text`.
    /// The same text in the same font is shaped once while it stays among
    /// the [`LAYOUTS_KEPT`] latest.
    pub fn layout(&mut self, f: &Font, text: &[u16]) -> Layout {
        let like = |k: &LayoutKey| {
            k.id == f.id
                && k.size == f.size.to_bits()
                && (k.weight, k.italic, k.kerned, k.spacing) == (f.weight, f.italic, f.kerned, f.spacing)
                && k.text == text
        };
        if let Some(i) = self.layouts.iter().rposition(|(k, _)| like(k)) {
            if i + 1 < self.layouts.len() {
                let hit = self.layouts.remove(i).expect("found");
                self.layouts.push_back(hit);
            }
            return self.layouts.back().expect("found").1.clone();
        }
        let key = LayoutKey {
            id: f.id,
            size: f.size.to_bits(),
            weight: f.weight,
            italic: f.italic,
            kerned: f.kerned,
            spacing: f.spacing,
            text: text.to_vec(),
        };
        self.system();
        let l = self.shape(f, text).2;
        if self.layouts.len() >= LAYOUTS_KEPT {
            self.layouts.pop_front();
        }
        self.layouts.push_back((key, l.clone()));
        l
    }

    /// `text` rendered from its cell's top-left: the coverage of its glyphs
    /// and of the underline and strikeout lines, and its layout.
    pub fn render(&mut self, f: &Font, text: &[u16]) -> (Layout, Mask) {
        self.system();
        let (buffer, pens, layout) = self.shape(f, text);
        let mut mask = Mask::default();
        let ascent = f.metrics.ascent as f32;
        let mut images = Vec::new();
        {
            let fs = self.fonts.as_mut().expect("loaded");
            let mut i = 0;
            for run in buffer.layout_runs() {
                for g in run.glyphs {
                    let pen = pens.get(i).copied().unwrap_or(0);
                    i += 1;
                    let p = g.physical((pen as f32 - g.x, ascent), 1.0);
                    if let Some(img) = self.cache.get_image_uncached(fs, p.cache_key) {
                        images.push((p.x + img.placement.left, p.y - img.placement.top, img));
                    }
                }
            }
        }
        for (x, y, img) in &images {
            mask.union(*x, *y, img.placement.width as i32, img.placement.height as i32);
        }
        for (x, y, img) in images {
            let (w, h) = (img.placement.width as i32, img.placement.height as i32);
            for yy in 0..h {
                for xx in 0..w {
                    let k = (yy * w + xx) as usize;
                    let a = match img.content {
                        SwashContent::Mask => img.data.get(k).copied().unwrap_or(0),
                        SwashContent::Color | SwashContent::SubpixelMask => {
                            img.data.get(4 * k + 3).copied().unwrap_or(0)
                        }
                    };
                    if a != 0 {
                        mask.put(x + xx, y + yy, a);
                    }
                }
            }
        }
        let base = f.metrics.ascent;
        if let Some((pos, th)) = f.underline {
            mask.fill(0, base + pos, layout.width, th);
        }
        if let Some((pos, th)) = f.strikeout {
            mask.fill(0, base - pos, layout.width, th);
        }
        (layout, mask)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lf(height: i32, face: &str) -> LogFont {
        LogFont { height, weight: 400, face: face.encode_utf16().collect(), ..LogFont::default() }
    }

    fn w(s: &str) -> Vec<u16> {
        s.encode_utf16().collect()
    }

    #[test]
    fn logfont_bytes_round_trip() {
        let mut f = lf(-12, "Segoe UI");
        f.italic = true;
        f.charset = 1;
        f.quality = 5;
        let b = f.to_w();
        assert_eq!(LogFont::from_w(&b), f);
        assert_eq!(&b[28..32], &[b'S', 0, b'e', 0]);
    }

    /// A stretched mask covers what its source covers, scaled about the
    /// origin (D1200).
    #[test]
    fn stretch_scales_the_columns() {
        let m = Mask { left: 2, top: -1, width: 2, height: 1, alpha: vec![255, 100] };
        let wide = m.stretch(2.0);
        assert_eq!((wide.left, wide.top, wide.width, wide.height), (4, -1, 4, 1));
        assert_eq!(wide.alpha, [255, 255, 100, 100]);
        let half = m.stretch(0.5);
        assert_eq!((half.left, half.width), (1, 1));
        assert_eq!(half.alpha, [178]);
        // Half a column at each end.
        let shifted = Mask { left: 1, top: 0, width: 2, height: 1, alpha: vec![200, 200] }.stretch(0.5);
        assert_eq!((shifted.left, shifted.width), (0, 2));
        assert_eq!(shifted.alpha, [100, 100]);
        for bad in [0.0, -1.0, f64::NAN] {
            assert_eq!(m.stretch(bad).width, 0);
        }
    }

    /// SetTextCharacterExtra's and SetTextJustification's space (D1310).
    #[test]
    fn spacing_follows_each_character() {
        let test = include_bytes!("../../../tests/conformance/gdi_glyph/minwine-test.ttf");
        let mut e = Engine::default();
        e.add_font(test.to_vec(), false);
        let mut f = e.realize(&lf(-16, "Minwine Test")).unwrap();
        // A is 11 pixels, the space 4.
        let text = w("A A A");
        assert_eq!(e.layout(&f, &text).extents, [11, 15, 26, 30, 41]);
        f.spacing.extra = 2;
        assert_eq!(e.layout(&f, &text).extents, [13, 19, 32, 38, 51]);
        // Five pixels over two breaks: two and a half each.
        f.spacing = Spacing { justify: (5, 2), ..Spacing::default() };
        let (l, m) = e.render(&f, &text);
        assert_eq!(l.extents, [11, 18, 29, 35, 46]);
        assert_eq!((l.width, l.drawn), (46, 46));
        // The A's square begins two pixels in.
        let row = &m.alpha[..m.width as usize];
        let starts: Vec<usize> = (0..row.len())
            .filter(|&i| row[i] != 0 && (i == 0 || row[i - 1] == 0))
            .map(|i| i + m.left as usize)
            .collect();
        assert_eq!(starts, [2, 20, 37]);
        f.spacing.justify = (-3, 2);
        assert_eq!(e.layout(&f, &text).width, 38);
        // GetTextExtentExPointI's glyphs: A, the space, A.
        f.spacing = Spacing { extra: 1, justify: (5, 1) };
        assert_eq!(e.glyph_layout(&f, &[2, 1, 2]).unwrap(), Layout { extents: vec![12, 22, 34], width: 34, drawn: 34 });
        assert_eq!(e.glyph_layout(&f, &[]).unwrap().width, 0);
        f.spacing.extra = 0;
        for none in [(7, 0), (7, -1)] {
            f.spacing.justify = none;
            assert_eq!(e.layout(&f, &text).width, 41);
        }
        // Run 51923981536 (D1404): B is 10 pixels, the space 4.
        for (justify, ends, two) in [
            ((10, 3), [10, 17, 27, 35, 45, 52, 61], (27, 27)),
            ((2, 3), [10, 15, 25, 29, 39, 44, 53], (25, 24)),
            ((-3, 2), [10, 13, 23, 25, 35, 38, 47], (23, 22)),
        ] {
            f.spacing.justify = justify;
            let l = e.layout(&f, &w("B B B B"));
            assert_eq!((&l.extents[..], l.width), (&ends[..], ends[6] + 1));
            let l = e.layout(&f, &w("B B"));
            assert_eq!((l.width, l.drawn), two);
        }
        for (extra, ends) in [(-3, [7, 8, 15, 16, 23]), (-20, [10, 14, 24, 28, 38])] {
            f.spacing = Spacing { extra, justify: (0, 0) };
            assert_eq!(e.layout(&f, &w("B B B")).extents, ends);
        }
        assert_eq!(e.layout(&f, &[]), Layout::default());
        f.spacing = Spacing { justify: (i32::MIN, i32::MAX), extra: 0 };
        assert_eq!(e.layout(&f, &text).width, 41 - 2);
        // No spacing makes a mask that cannot be held.
        for extra in [i32::MAX, i32::MIN] {
            f.spacing = Spacing { extra, justify: (extra, 1) };
            let (l, m) = e.render(&f, &text);
            assert!((MAX_PEN - 41..=MAX_PEN).contains(&l.width.abs()));
            assert!(m.width > 0 && i64::from(m.width) * i64::from(m.height) <= MAX_MASK);
        }
    }

    /// LOGFONTW, TEXTMETRICW/A and GLYPHMETRICS at `wingdi.h`'s literal
    /// offsets, every field distinct: the to_w/to_a round trips and the
    /// OTM test compare these codecs with themselves (D688 rule 13).
    #[test]
    fn structures_keep_their_sdk_bytes() {
        let f = LogFont {
            height: -1,
            width: 2,
            escapement: 3,
            orientation: 4,
            weight: 5,
            italic: true,
            underline: false,
            strikeout: true,
            charset: 6,
            out_precision: 7,
            clip_precision: 8,
            quality: 9,
            pitch_family: 10,
            face: w("Ab"),
        };
        let b = f.to_w();
        let d = |b: &[u8], at: usize| i32::from_le_bytes(b[at..at + 4].try_into().unwrap());
        assert_eq!([d(&b, 0), d(&b, 4), d(&b, 8), d(&b, 12), d(&b, 16)], [-1, 2, 3, 4, 5]);
        assert_eq!(&b[20..28], &[1, 0, 1, 6, 7, 8, 9, 10]);
        assert_eq!(&b[28..34], &[b'A', 0, b'b', 0, 0, 0]);
        let m = TextMetrics {
            height: 11,
            ascent: 12,
            descent: 13,
            internal_leading: 14,
            external_leading: 15,
            ave_char_width: 16,
            max_char_width: 17,
            weight: 18,
            overhang: 19,
            digitized_x: 20,
            digitized_y: 21,
            first_char: 0x20,
            last_char: 0x2122,
            default_char: 0x1F,
            break_char: 0x41,
            italic: true,
            underlined: false,
            struck_out: true,
            pitch_and_family: 0x36,
            charset: 0xEE,
        };
        let tw = m.to_w();
        for (i, v) in (11..=21).enumerate() {
            assert_eq!(d(&tw, 4 * i), v);
        }
        assert_eq!(&tw[44..52], &[0x20, 0, 0x22, 0x21, 0x1F, 0, 0x41, 0]);
        assert_eq!(&tw[52..60], &[1, 0, 1, 0x36, 0xEE, 0, 0, 0]);
        let ta = m.to_a();
        assert_eq!(&ta[..44], &tw[..44]);
        assert_eq!(&ta[44..56], &[0x20, 0xFF, 0x1F, 0x41, 1, 0, 1, 0x36, 0xEE, 0, 0, 0]);
        let g = GlyphMetrics { black_box: (1, 0x0102_0304), origin: (-2, 3), cell_inc: (-4, 5) };
        assert_eq!(g.to_bytes(), [1, 0, 0, 0, 4, 3, 2, 1, 0xFE, 0xFF, 0xFF, 0xFF, 3, 0, 0, 0, 0xFC, 0xFF, 5, 0],);
    }

    #[test]
    fn enumerated_bytes() {
        let e = Enumerated {
            log: lf(16, "Face"),
            metrics: TextMetrics { height: 16, ..TextMetrics::default() },
            full_name: "Face Bold".into(),
            style: "Bold".into(),
            ntm_flags: 0x20,
            size_em: 2048,
            cell_height: 2400,
            avg_width: 900,
            script: "Western".into(),
            signature: [1, 2, 3, 4, 0x8000_0001, 6],
        };
        let b = e.logfont_w();
        assert_eq!(LogFont::from_w(&b[..92]), lf(16, "Face"));
        assert_eq!(&b[92..96], &[b'F', 0, b'a', 0]);
        assert_eq!(&b[220..224], &[b'B', 0, b'o', 0]);
        assert_eq!(&b[284..288], &[b'W', 0, b'e', 0]);
        let m = e.metrics_w();
        assert_eq!(&m[..4], &16i32.to_le_bytes());
        assert_eq!(&m[60..64], &0x20u32.to_le_bytes());
        assert_eq!(&m[64..68], &2048u32.to_le_bytes());
        assert_eq!(&m[72..76], &900u32.to_le_bytes());
        assert_eq!(&m[76..80], &1u32.to_le_bytes(), "fsUsb[0]");
        assert_eq!(&m[92..96], &0x8000_0001u32.to_le_bytes(), "fsCsb[0]");
        assert_eq!(charsets_of(0x8000_0001), vec![(0, "Western"), (2, "Symbol")]);
        assert_eq!(charsets_of(0), vec![(0, "Western")], "no code page bits: ANSI");
        assert_eq!(style_of(400, false), ("Regular", 0x40));
        assert_eq!(style_of(700, true), ("Bold Italic", 0x21));
    }

    #[test]
    fn enumerate_families_and_styles() {
        let mut e = Engine::default();
        assert!(e.has_fonts(), "the host has no fonts installed");
        let all = e.enumerate(None, None);
        assert!(!all.is_empty());
        let names: Vec<String> = all.iter().map(|f| String::from_utf16_lossy(&f.log.face)).collect();
        let mut sorted = names.clone();
        sorted.sort_by_key(|n| n.to_lowercase());
        sorted.dedup_by(|a, b| a.eq_ignore_ascii_case(b));
        assert_eq!(names, sorted, "one per family, sorted");
        for f in &all {
            assert!(f.log.height > 0 && f.metrics.height == f.log.height, "{f:?}");
            assert!(f.size_em > 0, "{f:?}");
            assert!(matches!(f.log.pitch_family & 3, 1 | 2));
        }
        // A family's styles: each named once, the family's name kept.
        let styles = e.enumerate(Some(&names[0].to_uppercase()), None);
        assert!(!styles.is_empty());
        assert!(styles.iter().all(|s| s.log.face == all[0].log.face));
        let mut seen: Vec<&str> = styles.iter().map(|s| s.style.as_str()).collect();
        seen.dedup();
        assert_eq!(seen.len(), styles.len());
        assert!(e.enumerate(Some("No Such Family 1234"), None).is_empty());
        // EnumFontFamiliesExW: DEFAULT_CHARSET lists each charset a family
        // covers, a charset only the families covering it.
        let every = e.enumerate(None, Some(DEFAULT_CHARSET));
        assert!(every.len() >= all.len());
        for f in &all {
            let n = every.iter().filter(|x| x.log.face == f.log.face).count();
            assert_eq!(n, charsets_of(f.signature[4]).len(), "{}", f.full_name);
            assert_eq!(f.log.charset, charsets_of(f.signature[4])[0].0, "W: the first charset");
        }
        let ansi = e.enumerate(None, Some(0));
        assert!(ansi.iter().all(|f| f.log.charset == 0 && f.script == "Western"));
        assert!(ansi.len() <= all.len());
        assert!(e.enumerate(None, Some(0xEE)).iter().all(|f| f.log.charset == 0xEE && f.metrics.charset == 0xEE));
    }

    #[test]
    fn enumerated_fonts_realize_as_reported() {
        let mut e = Engine::default();
        let all = e.enumerate(None, None);
        // Every family whose name is cut to fit lfFaceName, and a sample.
        let long = all.iter().filter(|f| f.log.face.len() == 31);
        for f in all.iter().take(30).chain(long) {
            let r = e.realize(&f.log).expect("realized");
            let face = String::from_utf16_lossy(&f.log.face);
            assert!(r.family.to_lowercase().starts_with(&face.to_lowercase()), "{face} realized as {}", r.family);
            assert_eq!(r.metrics, f.metrics, "{face}");
            if f.log.face.len() == 31 {
                let styles = e.enumerate(Some(&face), None);
                assert!(styles.iter().any(|s| s.log.face == f.log.face), "{face}: its styles by the cut name");
            }
        }
    }

    #[test]
    fn generic_faces() {
        assert_eq!(generic_of("MS Shell Dlg", 0), Generic::Sans);
        assert_eq!(generic_of("Courier New", 0), Generic::Mono);
        assert_eq!(generic_of("Times New Roman", 0), Generic::Serif);
        assert_eq!(generic_of("Unknown Face", 0x31), Generic::Mono);
        assert_eq!(generic_of("Unknown Face", 0x12), Generic::Serif);
        assert_eq!(generic_of("Unknown Face", 0x22), Generic::Sans);
    }

    #[test]
    fn metrics_follow_windows_rules() {
        let mut e = Engine::default();
        assert!(e.has_fonts(), "the host has no fonts installed");
        let f = e.realize(&lf(-12, "Segoe UI")).expect("a font");
        let m = f.metrics;
        assert_eq!(m.height, m.ascent + m.descent);
        assert_eq!(m.internal_leading, m.height - 12, "the em is 12 pixels");
        assert!(m.ave_char_width > 0 && m.max_char_width >= m.ave_char_width);
        assert_eq!(m.weight, 400);
        // A positive height is the cell.
        let c = e.realize(&lf(20, "Segoe UI")).unwrap();
        assert!((c.metrics.height - 20).abs() <= 1, "{:?}", c.metrics);
        // The same LOGFONT realizes the same font.
        assert_eq!(e.realize(&lf(-12, "Segoe UI")), Some(f));
        let mono = e.realize(&lf(-12, "Courier New")).unwrap();
        assert_eq!(mono.metrics.pitch_and_family & 0xF1, 0x30, "a fixed pitch, FF_MODERN: {}", mono.family);
    }

    /// D426: a layout asked again is the kept one; the kept ones are
    /// bounded, the oldest going first.
    #[test]
    fn layouts_are_kept_and_bounded() {
        let mut e = Engine::default();
        let f = e.realize(&lf(-12, "Segoe UI")).unwrap();
        let bold = e.realize(&LogFont { weight: 700, ..lf(-12, "Segoe UI") }).unwrap();
        // Realizing measures too.
        e.layouts.clear();
        let a = e.layout(&f, &w("hello\u{7f}world"));
        assert_eq!(e.layouts.len(), 1);
        assert_eq!(e.layout(&f, &w("hello\u{7f}world")), a);
        assert_eq!(e.layouts.len(), 1, "served from the kept layouts");
        e.layout(&bold, &w("hello\u{7f}world"));
        assert_eq!(e.layouts.len(), 2, "another font is another layout");
        for i in 0..LAYOUTS_KEPT as u16 {
            e.layout(&f, &[u16::from(b'a') + i % 26, i]);
        }
        assert_eq!(e.layouts.len(), LAYOUTS_KEPT);
        assert!(!e.layouts.iter().any(|(k, _)| k.text == w("hello\u{7f}world")), "the oldest went");
    }

    #[test]
    fn extents_and_masks() {
        let mut e = Engine::default();
        let f = e.realize(&lf(-12, "Segoe UI")).unwrap();
        let l = e.layout(&f, &w("File"));
        assert_eq!(l.extents.len(), 4);
        assert!(l.extents.windows(2).all(|p| p[0] <= p[1]));
        assert_eq!(*l.extents.last().unwrap(), l.width);
        assert!(l.width > 10 && l.width < 60, "{l:?}");
        assert_eq!(e.layout(&f, &[]), Layout::default());
        let (l2, m) = e.render(&f, &w("File"));
        assert_eq!(l2, l);
        assert!(m.width > 0 && m.height > 0);
        assert!(m.alpha.iter().any(|&a| a > 200), "some pixels fully covered");
        // Glyphs sit within the cell (a little overhang allowed).
        assert!(m.top >= -2 && m.top + m.height <= f.metrics.height + 2, "{m:?} {:?}", f.metrics);
        // An underline adds full coverage under the baseline.
        let mut u = lf(-12, "Segoe UI");
        u.underline = true;
        let fu = e.realize(&u).unwrap();
        let (_, mu) = e.render(&fu, &w("ii"));
        assert!(mu.top + mu.height > fu.metrics.ascent);
        // A surrogate pair is one character over two units.
        let l3 = e.layout(&f, &[0xD83D, 0xDE00, u16::from(b'a')]);
        assert_eq!(l3.extents.len(), 3);
        assert_eq!(l3.extents[0], l3.extents[1]);
    }
}
