//! RichEdit's text (D1126): an RTF document's text, and the positions of a
//! control whose paragraphs end in CR where the Edit control under it has
//! CR LF.

/// The message RichEdit configures its Edit control with, sent only straight
/// to the Edit procedure: no Windows program sends it (D1126). `wParam` is
/// one of [`set`]'s, `lParam` its value.
pub const EM_RICH: u32 = 0xDF;

/// [`EM_RICH`]'s `wParam`.
pub mod set {
    /// The control becomes a RichEdit's; the value is the RichEdit's window
    /// procedure.
    pub const START: u64 = 0;
    /// The background's and the text's colour.
    pub const BACK: u64 = 1;
    pub const TEXT: u64 = 2;
    /// The event mask, `ENM_*`.
    pub const EVENTS: u64 = 3;
    /// 0 wraps lines, 1 does not.
    pub const NO_WRAP: u64 = 4;
    /// Nothing set: the answer is the line height in pixels.
    pub const LINE_HEIGHT: u64 = 5;
}

/// The event mask's bits that the Edit control's own notifications need.
pub const ENM_CHANGE: u32 = 1;
pub const ENM_SCROLL: u32 = 4;

/// A piece of an RTF document's text, in order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Piece {
    /// A UTF-16 unit.
    Unit(u16),
    /// A byte in a code page. A character of more bytes comes in as many
    /// pieces, one after the other.
    Byte(u8, u32),
}

const CR: u16 = 13;
const LF: u16 = 10;
/// Groups nested deeper keep the state of the last one counted.
const DEPTH: usize = 64;
/// The fonts whose character set is kept.
const FONTS: usize = 128;
/// RTF's `\fcharset2`, whose characters are the font's own.
const SYMBOL: u32 = 42;

/// Does `s` start as an RTF document?
pub fn is_rtf(s: &[u8]) -> bool {
    s.starts_with(b"{\\rtf") || s.starts_with(b"{\\urtf")
}

/// The code page of a `\fcharset`; `ansi` for the ones that name none.
fn code_page(charset: i32, ansi: u32) -> u32 {
    match charset {
        2 => SYMBOL,
        77 => 10000,
        128 => 932,
        129 => 949,
        130 => 1361,
        134 => 936,
        136 => 950,
        161 => 1253,
        162 => 1254,
        163 => 1258,
        177 => 1255,
        178 => 1256,
        186 => 1257,
        204 => 1251,
        222 => 874,
        238 => 1250,
        255 => 437,
        _ => ansi,
    }
}

/// What a group's end restores.
#[derive(Clone, Copy)]
struct Group {
    /// In a destination whose text is not the document's.
    skip: bool,
    /// In the font table.
    fonts: bool,
    /// `\v`: hidden text.
    hidden: bool,
    /// `\uc`: how many characters follow a `\u` for readers without it.
    uc: u32,
    /// The code page of the font in use; 0 is the document's.
    cp: u32,
}

struct Reader<'a> {
    s: &'a [u8],
    at: usize,
    group: Group,
    outer: [Group; DEPTH],
    depth: usize,
    ansi: u32,
    /// (font number, code page), `used` of them.
    font: [(i32, u32); FONTS],
    used: usize,
    /// The font an entry of the font table describes.
    entry: i32,
    /// The characters left to pass over after a `\u`.
    after_u: u32,
}

/// Give `out` the text of the RTF document `s`: a paragraph, a line and a
/// table row end in CR LF, tabs and cells are tabs. Formatting, pictures
/// and the document's own tables are passed over. A document that ends
/// early gives what it has. False, and nothing given, when `s` is no RTF.
pub fn rtf_text(s: &[u8], out: &mut dyn FnMut(Piece)) -> bool {
    if !is_rtf(s) {
        return false;
    }
    let group = Group { skip: false, fonts: false, hidden: false, uc: 1, cp: 0 };
    let mut r = Reader {
        s,
        at: 0,
        group,
        outer: [group; DEPTH],
        depth: 0,
        ansi: 1252,
        font: [(0, 0); FONTS],
        used: 0,
        entry: 0,
        after_u: 0,
    };
    r.run(out);
    true
}

impl Reader<'_> {
    fn run(&mut self, out: &mut dyn FnMut(Piece)) {
        while let Some(&b) = self.s.get(self.at) {
            self.at += 1;
            match b {
                b'{' => {
                    if let Some(g) = self.outer.get_mut(self.depth) {
                        *g = self.group;
                    }
                    self.depth += 1;
                    self.after_u = 0;
                }
                b'}' => {
                    self.after_u = 0;
                    self.depth = self.depth.saturating_sub(1);
                    if let Some(g) = self.outer.get(self.depth) {
                        self.group = *g;
                    }
                    // The document's own group has ended.
                    if self.depth == 0 {
                        return;
                    }
                }
                b'\\' => self.control(out),
                b'\r' | b'\n' | 0 => {}
                _ => self.byte(b, out),
            }
        }
    }

    fn shown(&self) -> bool {
        !self.group.skip && !self.group.fonts && !self.group.hidden
    }

    /// A character of the text; one that stands in for a `\u` before it is
    /// passed over.
    fn byte(&mut self, b: u8, out: &mut dyn FnMut(Piece)) {
        if self.after_u > 0 {
            self.after_u -= 1;
        } else if self.shown() {
            match if self.group.cp == 0 { self.ansi } else { self.group.cp } {
                // The bullets of Symbol and Wingdings; the rest of a symbol
                // font is in the private use area.
                SYMBOL if matches!(b, 0xB7 | 0xA7) => out(Piece::Unit(0x2022)),
                SYMBOL if b >= 0x80 => out(Piece::Unit(0xF000 | u16::from(b))),
                cp => out(Piece::Byte(b, cp)),
            }
        }
    }

    fn unit(&mut self, u: u16, out: &mut dyn FnMut(Piece)) {
        if self.after_u > 0 {
            self.after_u -= 1;
        } else if self.shown() {
            out(Piece::Unit(u));
        }
    }

    fn end_line(&mut self, out: &mut dyn FnMut(Piece)) {
        self.after_u = 0;
        self.unit(CR, out);
        self.unit(LF, out);
    }

    /// The control word or symbol after a backslash.
    fn control(&mut self, out: &mut dyn FnMut(Piece)) {
        let Some(&first) = self.s.get(self.at) else { return };
        if !first.is_ascii_alphabetic() {
            self.at += 1;
            match first {
                b'\'' => {
                    let digit = |i: usize| self.s.get(self.at + i).and_then(|&c| (c as char).to_digit(16));
                    if let (Some(h), Some(l)) = (digit(0), digit(1)) {
                        self.at += 2;
                        self.byte((h * 16 + l) as u8, out);
                    }
                }
                b'\\' | b'{' | b'}' => self.byte(first, out),
                b'~' => self.unit(0xA0, out),
                b'_' => self.unit(0x2011, out),
                b'\r' | b'\n' => self.end_line(out),
                b'\t' => self.unit(9, out),
                // A destination that a reader may not know.
                b'*' => self.group.skip = true,
                _ => {}
            }
            return;
        }
        let rest = &self.s[self.at..];
        let len = rest.iter().position(|c| !c.is_ascii_alphabetic()).unwrap_or(rest.len());
        let word = &rest[..len];
        self.at += len;
        let value = self.number();
        if self.s.get(self.at) == Some(&b' ') {
            self.at += 1;
        }
        self.word(word, value, out);
    }

    /// The control word's number, if it has one.
    fn number(&mut self) -> Option<i32> {
        let negative = self.s.get(self.at) == Some(&b'-');
        let start = self.at + usize::from(negative);
        let mut n: i32 = 0;
        let mut at = start;
        while let Some(d) = self.s.get(at).filter(|c| c.is_ascii_digit()) {
            n = n.saturating_mul(10).saturating_add(i32::from(d - b'0'));
            at += 1;
        }
        if at == start {
            return None;
        }
        self.at = at;
        Some(if negative { -n } else { n })
    }

    fn word(&mut self, word: &[u8], value: Option<i32>, out: &mut dyn FnMut(Piece)) {
        let n = value.unwrap_or(0);
        match word {
            b"par" | b"line" | b"row" | b"sect" | b"page" => self.end_line(out),
            b"tab" | b"cell" => self.unit(9, out),
            b"u" => {
                // Signed 16 bits in the file; a stand-in may follow.
                self.after_u = 0;
                self.unit(n as u16, out);
                self.after_u = self.group.uc;
            }
            b"uc" => self.group.uc = n.max(0) as u32,
            b"bin" => self.at = self.at.saturating_add(n.max(0) as usize).min(self.s.len()),
            b"lquote" => self.unit(0x2018, out),
            b"rquote" => self.unit(0x2019, out),
            b"ldblquote" => self.unit(0x201C, out),
            b"rdblquote" => self.unit(0x201D, out),
            b"bullet" => self.unit(0x2022, out),
            b"endash" => self.unit(0x2013, out),
            b"emdash" => self.unit(0x2014, out),
            b"enspace" => self.unit(0x2002, out),
            b"emspace" => self.unit(0x2003, out),
            b"v" => self.group.hidden = value != Some(0),
            b"plain" => self.group.hidden = false,
            b"ansicpg" if n > 0 => self.ansi = n as u32,
            b"mac" => self.ansi = 10000,
            b"pc" => self.ansi = 437,
            b"pca" => self.ansi = 850,
            b"fonttbl" => self.group.fonts = true,
            b"f" if self.group.fonts => self.entry = n,
            b"f" => {
                let known = self.font[..self.used].iter().find(|f| f.0 == n);
                self.group.cp = known.map_or(0, |f| f.1);
            }
            b"fcharset" if self.group.fonts && self.used < FONTS => {
                // 0 for the document's, which `\ansicpg` may still set.
                self.font[self.used] = (self.entry, code_page(n, 0));
                self.used += 1;
            }
            b"colortbl" | b"stylesheet" | b"info" | b"pict" | b"object" | b"header" | b"headerl" | b"headerr"
            | b"headerf" | b"footer" | b"footerl" | b"footerr" | b"footerf" | b"footnote" | b"annotation"
            | b"fldinst" | b"filetbl" | b"revtbl" | b"listtable" | b"listoverridetable" | b"nonesttables" => {
                self.group.skip = true;
            }
            // An object's picture of itself is a picture; its text is not.
            b"result" if self.depth > 1 => {
                self.group.skip = self.outer.get(self.depth - 2).is_some_and(|g| g.skip);
            }
            _ => {}
        }
    }
}

/// Is there a paragraph end's LF at `i` of the Edit control's text?
fn is_second(text: &[u16], i: usize) -> bool {
    i > 0 && text.get(i) == Some(&LF) && text[i - 1] == CR
}

/// The RichEdit position of position `at` in the Edit control's text.
pub fn to_rich(text: &[u16], at: usize) -> usize {
    let at = at.min(text.len());
    at - (0..at).filter(|&i| is_second(text, i)).count()
}

/// The Edit control's position of RichEdit's `at`: before a paragraph end,
/// never inside it.
pub fn to_edit(text: &[u16], at: usize) -> usize {
    let mut rich = 0;
    for i in 0..text.len() {
        if is_second(text, i) {
            continue;
        }
        if rich == at {
            return i;
        }
        rich += 1;
    }
    text.len()
}

/// `text` as RichEdit gives it out: a paragraph ends in CR alone.
pub fn units(text: &[u16]) -> impl Iterator<Item = u16> + Clone + '_ {
    (0..text.len()).filter(|&i| !is_second(text, i)).map(|i| text[i])
}

/// Give `out` the text `units` as the Edit control holds it: a CR, an LF or
/// both end a paragraph, and become CR LF. The text ends at a NUL.
pub fn paragraphs(units: impl Iterator<Item = u16>, out: &mut dyn FnMut(u16)) {
    let mut cr = false;
    for u in units {
        match u {
            0 => return,
            LF if cr => {}
            CR | LF => {
                out(CR);
                out(LF);
            }
            _ => out(u),
        }
        cr = u == CR;
    }
}

/// EM_FINDTEXT's flags.
pub const FR_DOWN: u32 = 1;
pub const FR_WHOLEWORD: u32 = 2;
pub const FR_MATCHCASE: u32 = 4;

/// Where EM_FINDTEXT finds `what` in `text` between `from` and `to`
/// (RichEdit positions both ways): forwards from `from`, or backwards with
/// the match ending by it. `same` compares two units without their case.
pub fn find(
    text: &[u16],
    what: &[u16],
    flags: u32,
    (from, to): (usize, usize),
    same: &mut dyn FnMut(u16, u16) -> bool,
) -> Option<(usize, usize)> {
    if what.is_empty() {
        return None;
    }
    let (from, to) = (to_edit(text, from), to_edit(text, to));
    let (low, high) = (from.min(to), from.max(to));
    let word = |i: usize| char::from_u32(u32::from(text[i])).is_none_or(|c| c.is_alphanumeric() || c == '_');
    let mut at = |start: usize| -> Option<(usize, usize)> {
        let end = start.checked_add(what.len()).filter(|&e| e <= high)?;
        let equal =
            text[start..end].iter().zip(what).all(|(&a, &b)| a == b || (flags & FR_MATCHCASE == 0 && same(a, b)));
        let whole =
            flags & FR_WHOLEWORD == 0 || ((start == 0 || !word(start - 1)) && (end == text.len() || !word(end)));
        (equal && whole).then_some((start, end))
    };
    let found = if flags & FR_DOWN != 0 { (low..high).find_map(at) } else { (low..high).rev().find_map(&mut at) };
    found.map(|(s, e)| (to_rich(text, s), to_rich(text, e)))
}

/// Give `out` the Edit control's `text` as an RTF document in font `face`.
pub fn write_rtf(text: &[u16], face: &[u16], out: &mut dyn FnMut(&[u8])) {
    out(b"{\\rtf1\\ansi\\ansicpg1252\\deff0{\\fonttbl{\\f0\\fnil ");
    face.iter().for_each(|&u| write_unit(u, out));
    out(b";}}\r\n\\uc1\\pard\\f0 ");
    for i in 0..text.len() {
        match text[i] {
            LF if is_second(text, i) => {}
            CR | LF => out(b"\\par\r\n"),
            u => write_unit(u, out),
        }
    }
    out(b"}\r\n\0");
}

fn write_unit(u: u16, out: &mut dyn FnMut(&[u8])) {
    match u {
        9 => out(b"\\tab "),
        0x5C | 0x7B | 0x7D => out(&[b'\\', u as u8]),
        0x20..0x7F => out(&[u as u8]),
        0..0x20 => {}
        _ => {
            // `\uN?`, N signed.
            let n = i32::from(u as i16);
            let mut digits = [0u8; 5];
            let mut at = digits.len();
            let mut v = n.unsigned_abs();
            while v != 0 || at == digits.len() {
                at -= 1;
                digits[at] = b'0' + (v % 10) as u8;
                v /= 10;
            }
            out(if n < 0 { b"\\u-" } else { b"\\u" });
            out(&digits[at..]);
            out(b"?");
        }
    }
}

#[cfg(test)]
mod tests;
