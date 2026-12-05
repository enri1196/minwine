//! The dialog manager's logic (D397): dialog templates (DLGTEMPLATE and
//! DLGTEMPLATEEX), dialog units, the tab and group order, and
//! GetDlgItemInt's number.
//!
//! A template is a format (D688 rule 12): each fixed head is an
//! `nt_types::abi` struct decoded from the template's units with
//! [`Plain`], and the variable fields after it (names, ordinals, the font,
//! creation data) are parsed unit by unit.

use core::mem::size_of;

use nt_types::abi::{DlgItemTemplate, DlgItemTemplateEx, DlgTemplate, DlgTemplateEx, Plain};

/// A template read by 16-bit unit from its start (user32 reads guest
/// memory; the host tests a slice).
pub trait Words {
    fn word(&self, at: usize) -> u16;
    fn dword(&self, at: usize) -> u32 {
        u32::from(self.word(at)) | (u32::from(self.word(at + 2)) << 16)
    }
}

impl Words for [u16] {
    fn word(&self, at: usize) -> u16 {
        self.get(at / 2).copied().unwrap_or(0)
    }
}

/// A name or ordinal field (sz_Or_Ord): none, an ordinal, or a string
/// of `len` units at byte offset `at`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Name {
    #[default]
    None,
    Ordinal(u16),
    Text {
        at: usize,
        len: usize,
    },
}

/// The template's header.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Header {
    pub ex: bool,
    pub help_id: u32,
    pub style: u32,
    pub ex_style: u32,
    pub count: u16,
    pub x: i16,
    pub y: i16,
    pub cx: i16,
    pub cy: i16,
    pub menu: Name,
    pub class: Name,
    pub title: Name,
    /// With DS_SETFONT: the point size, weight, italic, charset and face.
    pub font: Option<Font>,
    /// Where the first item starts (bytes).
    pub items: usize,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Font {
    pub points: u16,
    pub weight: u16,
    pub italic: bool,
    pub charset: u8,
    pub face: Name,
}

/// One item.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Item {
    pub help_id: u32,
    pub style: u32,
    pub ex_style: u32,
    pub x: i16,
    pub y: i16,
    pub cx: i16,
    pub cy: i16,
    pub id: u32,
    pub class: Name,
    pub title: Name,
    /// The creation data: its size and where its bytes start (after the
    /// size word).
    pub data_len: u16,
    pub data_at: usize,
    /// Where the next item starts.
    pub next: usize,
}

pub const DS_SETFONT: u32 = 0x40;

fn name(t: &(impl Words + ?Sized), at: usize) -> (Name, usize) {
    match t.word(at) {
        0 => (Name::None, at + 2),
        0xFFFF => (Name::Ordinal(t.word(at + 2)), at + 4),
        _ => {
            let mut n = 0;
            while t.word(at + 2 * n) != 0 {
                n += 1;
            }
            (Name::Text { at, len: n }, at + 2 * n + 2)
        }
    }
}

fn align4(at: usize) -> usize {
    (at + 3) & !3
}

/// The fixed head `T` at byte offset `at`: its units, read one by one
/// (only those `T` covers), decoded.
fn head<T: Plain + Default>(t: &(impl Words + ?Sized), at: usize) -> T {
    let mut b = [0u8; 32];
    for i in 0..T::SIZE / 2 {
        b[2 * i..2 * i + 2].copy_from_slice(&t.word(at + 2 * i).to_le_bytes());
    }
    T::read_from(&b[..T::SIZE]).unwrap_or_default()
}

/// The header of the template (DLGTEMPLATEEX when it starts with version 1
/// and signature 0xFFFF).
pub fn header(t: &(impl Words + ?Sized)) -> Header {
    let ex = t.word(0) == 1 && t.word(2) == 0xFFFF;
    let mut h = Header { ex, ..Header::default() };
    let mut at = if ex {
        let d: DlgTemplateEx = head(t, 0);
        (h.help_id, h.ex_style, h.style) = (d.help_id, d.ex_style, d.style);
        (h.count, h.x, h.y, h.cx, h.cy) = (d.c_dlg_items, d.x, d.y, d.cx, d.cy);
        size_of::<DlgTemplateEx>()
    } else {
        let d: DlgTemplate = head(t, 0);
        (h.style, h.ex_style) = (d.style, d.extended_style);
        (h.count, h.x, h.y, h.cx, h.cy) = (d.cdit, d.x, d.y, d.cx, d.cy);
        size_of::<DlgTemplate>()
    };
    (h.menu, at) = name(t, at);
    (h.class, at) = name(t, at);
    (h.title, at) = name(t, at);
    if h.style & DS_SETFONT != 0 {
        let mut f = Font { points: t.word(at), weight: 400, ..Font::default() };
        at += 2;
        if ex {
            f.weight = t.word(at);
            let b = t.word(at + 2);
            f.italic = b & 0xFF != 0;
            f.charset = (b >> 8) as u8;
            at += 4;
        }
        (f.face, at) = name(t, at);
        h.font = Some(f);
    }
    h.items = align4(at);
    h
}

/// The item at byte offset `at`.
pub fn item(t: &(impl Words + ?Sized), ex: bool, at: usize) -> Item {
    let mut it = Item::default();
    let mut p = at;
    if ex {
        let d: DlgItemTemplateEx = head(t, p);
        (it.help_id, it.ex_style, it.style) = (d.help_id, d.ex_style, d.style);
        (it.x, it.y, it.cx, it.cy, it.id) = (d.x, d.y, d.cx, d.cy, d.id);
        p += size_of::<DlgItemTemplateEx>();
    } else {
        let d: DlgItemTemplate = head(t, p);
        (it.style, it.ex_style) = (d.style, d.extended_style);
        (it.x, it.y, it.cx, it.cy, it.id) = (d.x, d.y, d.cx, d.cy, u32::from(d.id));
        p += size_of::<DlgItemTemplate>();
    }
    (it.class, p) = name(t, p);
    (it.title, p) = name(t, p);
    it.data_len = t.word(p);
    it.data_at = p + 2;
    p += 2 + it.data_len as usize;
    it.next = align4(p);
    it
}

/// A predefined item class ordinal's name: 0x80 Button, 0x81 Edit, 0x82
/// Static, 0x83 ListBox, 0x84 ScrollBar, 0x85 ComboBox.
pub fn class_name(ordinal: u16) -> Option<&'static str> {
    match ordinal {
        0x80 => Some("Button"),
        0x81 => Some("Edit"),
        0x82 => Some("Static"),
        0x83 => Some("ListBox"),
        0x84 => Some("ScrollBar"),
        0x85 => Some("ComboBox"),
        _ => None,
    }
}

/// `MulDiv` as Windows rounds it: half away from zero.
pub fn mul_div(a: i32, b: i32, c: i32) -> i32 {
    if c == 0 {
        return -1;
    }
    let p = i64::from(a) * i64::from(b);
    let c = i64::from(c);
    let q = if (p < 0) != (c < 0) { (p - c / 2) / c } else { (p + c / 2) / c };
    q as i32
}

/// Dialog units to pixels with base units (`bx`, `by`): x a quarter of
/// `bx`, y an eighth of `by` (MapDialogRect; run r3
/// dlg-mapdialogrect-4-8 6,13 at 6 by 13).
pub fn to_pixels(v: i32, base: i32, horizontal: bool) -> i32 {
    mul_div(v, base, if horizontal { 4 } else { 8 })
}

/// A font's horizontal base unit from the width of the 52 letters
/// `A`-`Z` and `a`-`z` (Windows' average character width for dialogs).
pub fn base_x(letters_width: i32) -> i32 {
    (letters_width / 26 + 1) / 2
}

// ------------------------------------------------------------ navigation

/// What navigation knows of a dialog's control.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Ctl {
    pub style: u32,
    /// Visible and enabled.
    pub usable: bool,
}

pub const WS_TABSTOP: u32 = 0x0001_0000;
pub const WS_GROUP: u32 = 0x0002_0000;

/// GetNextDlgTabItem over the controls in z-order: the next (or with
/// `prev` the previous) usable WS_TABSTOP control after `from`, wrapping;
/// from none, the first (or last). None when no control qualifies other
/// than `from` itself, which is then answered.
pub fn next_tab(ctls: &[Ctl], from: Option<usize>, prev: bool) -> Option<usize> {
    let n = ctls.len();
    if n == 0 {
        return None;
    }
    let ok = |i: usize| ctls[i].usable && ctls[i].style & WS_TABSTOP != 0;
    let start = match from {
        Some(f) => f,
        None => {
            return if prev { (0..n).rev().find(|&i| ok(i)) } else { (0..n).find(|&i| ok(i)) };
        }
    };
    for k in 1..=n {
        let i = if prev { (start + n * 2 - k) % n } else { (start + k) % n };
        if ok(i) {
            return Some(i);
        }
    }
    None
}

/// The group holding control `i`: from the WS_GROUP control at or before
/// it to the control before the next WS_GROUP one (the first control
/// starts a group).
pub fn group_of(ctls: &[Ctl], i: usize) -> (usize, usize) {
    let mut s = i.min(ctls.len().saturating_sub(1));
    while s > 0 && ctls[s].style & WS_GROUP == 0 {
        s -= 1;
    }
    let mut e = s + 1;
    while e < ctls.len() && ctls[e].style & WS_GROUP == 0 {
        e += 1;
    }
    (s, e)
}

/// GetNextDlgGroupItem: the next (or previous) usable control in `from`'s
/// group, wrapping within it (run r3 dlg-nextgroup-*); `from` itself when
/// none other is.
pub fn next_group(ctls: &[Ctl], from: usize, prev: bool) -> usize {
    if from >= ctls.len() {
        return from;
    }
    let (s, e) = group_of(ctls, from);
    let n = e - s;
    for k in 1..n {
        let i = s + if prev { (from - s + n - k) % n } else { (from - s + k) % n };
        if ctls[i].usable {
            return i;
        }
    }
    from
}

// ------------------------------------------------------------ numbers

/// GetDlgItemInt's reading of `t`: leading spaces, a sign when `signed`,
/// digits; the value and whether all of the text was a number in range
/// (run r3 dlg-getitemint-*: " 12a" is 12 and FALSE, "99999999999" is 0
/// and FALSE, "-5" unsigned is 0 and FALSE).
pub fn item_int(t: &[u16], signed: bool) -> (u32, bool) {
    let mut i = 0;
    while i < t.len() && (t[i] == b' ' as u16 || t[i] == b'\t' as u16) {
        i += 1;
    }
    let mut neg = false;
    if i < t.len() && t[i] == b'-' as u16 {
        if !signed {
            return (0, false);
        }
        neg = true;
        i += 1;
    } else if i < t.len() && t[i] == b'+' as u16 {
        i += 1;
    }
    let first = i;
    let mut v: u64 = 0;
    while i < t.len() && (b'0' as u16..=b'9' as u16).contains(&t[i]) {
        v = v * 10 + u64::from(t[i] - b'0' as u16);
        if v > u64::from(u32::MAX) + 1 {
            return (0, false);
        }
        i += 1;
    }
    if i == first {
        return (0, false);
    }
    let limit = if !signed {
        u64::from(u32::MAX)
    } else if neg {
        1u64 << 31
    } else {
        (1u64 << 31) - 1
    };
    if v > limit {
        return (0, false);
    }
    let value = if neg { (v as u32).wrapping_neg() } else { v as u32 };
    (value, i == t.len())
}
