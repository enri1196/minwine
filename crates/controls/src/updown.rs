//! `msctls_updown32`'s rules (D1223): the position and its range, which may
//! run downwards, the number its buddy shows, the acceleration and where the
//! two arrows and the buddy are.

use crate::theme::Rect;

pub const UDS_WRAP: u32 = 0x1;
pub const UDS_SETBUDDYINT: u32 = 0x2;
pub const UDS_ALIGNRIGHT: u32 = 0x4;
pub const UDS_ALIGNLEFT: u32 = 0x8;
pub const UDS_AUTOBUDDY: u32 = 0x10;
pub const UDS_ARROWKEYS: u32 = 0x20;
pub const UDS_HORZ: u32 = 0x40;
pub const UDS_NOTHOUSANDS: u32 = 0x80;

/// UDM_GETACCEL's entries before a UDM_SETACCEL, as seconds and units
/// (inferred: Learn does not give them).
pub const DEFAULT_ACCEL: [(u32, u32); 3] = [(0, 1), (2, 5), (5, 20)];

/// The range and the position. "Up" moves toward `high`, which may be the
/// smaller of the two (Learn, "Position and Acceleration").
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UpDown {
    pub low: i32,
    pub high: i32,
    pub pos: i32,
}

impl Default for UpDown {
    /// 100 to 0, so that the up arrow counts down (Learn, "Using
    /// CSpinButtonCtrl").
    fn default() -> Self {
        UpDown { low: 100, high: 0, pos: 0 }
    }
}

impl UpDown {
    fn ends(&self) -> (i32, i32) {
        (self.low.min(self.high), self.low.max(self.high))
    }

    pub fn contains(&self, v: i32) -> bool {
        let (min, max) = self.ends();
        (min..=max).contains(&v)
    }

    /// UDM_SETPOS: the nearest position in the range (Learn). The one
    /// before.
    pub fn set(&mut self, v: i32) -> i32 {
        let (min, max) = self.ends();
        core::mem::replace(&mut self.pos, v.clamp(min, max))
    }

    /// The change `by` units of an arrow propose: up is negative when the
    /// range runs downwards.
    pub fn delta(&self, up: bool, by: u32) -> i32 {
        let by = by.min(i32::MAX as u32) as i32;
        if up == (self.high >= self.low) { by } else { -by }
    }

    /// Where a change of `delta` goes: past an end it stays there, or goes to
    /// the other end under UDS_WRAP (Learn).
    pub fn moved(&self, delta: i32, wrap: bool) -> i32 {
        let (min, max) = self.ends();
        let to = i64::from(self.pos) + i64::from(delta);
        if wrap && delta > 0 && to > max.into() {
            min
        } else if wrap && delta < 0 && to < min.into() {
            max
        } else {
            to.clamp(min.into(), max.into()) as i32
        }
    }
}

/// The units of a step `seconds` after the arrow was pressed: those of the
/// last entry whose time has come.
pub fn increment(entries: impl Iterator<Item = (u32, u32)>, seconds: u32) -> u32 {
    entries.enumerate().take_while(|&(i, (sec, _))| i == 0 || sec <= seconds).last().map_or(1, |(_, (_, inc))| inc)
}

/// The longest number: the sign, ten digits and three separators of up to
/// [`SEPARATOR`] units.
pub const TEXT: usize = 11 + 3 * SEPARATOR;
/// LOCALE_STHOUSAND's longest value (Learn: four characters with the NUL).
pub const SEPARATOR: usize = 3;

/// The number the buddy shows into `out`, without a NUL; its length.
/// Decimal is signed, with `separator` between every three digits (empty for
/// none); hexadecimal is unsigned (Learn, UDM_SETBASE), written as 0x and at
/// least four digits (inferred).
pub fn format(v: i32, base: u32, separator: &[u16], out: &mut [u16; TEXT]) -> usize {
    let mut digits = [0u16; 10];
    let mut left = if base == 16 { v as u32 } else { v.unsigned_abs() };
    let mut n = 0;
    while left != 0 || n < if base == 16 { 4 } else { 1 } {
        let d = (left % base) as u16;
        digits[n] = d + if d < 10 { u16::from(b'0') } else { u16::from(b'A') - 10 };
        left /= base;
        n += 1;
    }
    let mut len = 0;
    let mut put = |u: u16| {
        out[len] = u;
        len += 1;
    };
    if base == 16 {
        put(u16::from(b'0'));
        put(u16::from(b'x'));
    } else if v < 0 {
        put(u16::from(b'-'));
    }
    for i in (0..n).rev() {
        put(digits[i]);
        if base == 10 && i > 0 && i % 3 == 0 {
            separator.iter().take(SEPARATOR).for_each(|&u| put(u));
        }
    }
    len
}

/// The number in the buddy's text, whatever separators it has; `None` for
/// what is no number of 32 bits.
pub fn parse(text: &[u16], base: u32, separator: &[u16]) -> Option<i32> {
    let is_space = |u: &u16| *u == u16::from(b' ');
    let start = text.iter().position(|u| !is_space(u))?;
    let end = text.iter().rposition(|u| !is_space(u))? + 1;
    let mut t = &text[start..end];
    let negative = base == 10 && t[0] == u16::from(b'-');
    if negative {
        t = &t[1..];
    }
    if base == 16 && t.len() > 2 && t[0] == u16::from(b'0') && t[1] | 0x20 == u16::from(b'x') {
        t = &t[2..];
    }
    let mut v = 0u32;
    let mut any = false;
    while let Some(&u) = t.first() {
        if any && base == 10 && !separator.is_empty() && t.starts_with(separator) {
            t = &t[separator.len()..];
            continue;
        }
        let d = char::from_u32(u.into())?.to_digit(base)?;
        v = v.checked_mul(base)?.checked_add(d)?;
        any = true;
        t = &t[1..];
    }
    let v = i64::from(v);
    let v = if base == 16 {
        i64::from(v as u32 as i32)
    } else if negative {
        -v
    } else {
        v
    };
    if any { i32::try_from(v).ok() } else { None }
}

/// The two arrows' rectangles, the up one first: the upper half, or the right
/// one under UDS_HORZ.
pub fn arrows(c: Rect, horizontal: bool) -> [Rect; 2] {
    if horizontal {
        let mid = c.l + c.width() / 2;
        [Rect { l: mid, ..c }, Rect { r: mid, ..c }]
    } else {
        let mid = c.t + c.height() / 2;
        [Rect { b: mid, ..c }, Rect { t: mid, ..c }]
    }
}

/// The arrow at a point: `true` for up.
pub fn hit(c: Rect, horizontal: bool, x: i32, y: i32) -> Option<bool> {
    let on = |r: &Rect| x >= r.l && x < r.r && y >= r.t && y < r.b;
    arrows(c, horizontal).iter().position(on).map(|i| i == 0)
}

/// The buddy made `width` narrower and the control in the room that gives, at
/// its left (UDS_ALIGNLEFT) or right edge (Learn): the buddy's rectangle and
/// the control's.
pub fn place(buddy: Rect, width: i32, left: bool) -> (Rect, Rect) {
    let width = width.clamp(0, buddy.width().max(0));
    if left {
        let at = buddy.l + width;
        (Rect { l: at, ..buddy }, Rect { r: at, ..buddy })
    } else {
        let at = buddy.r - width;
        (Rect { r: at, ..buddy }, Rect { l: at, ..buddy })
    }
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;
    use std::{string::String, vec::Vec};

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().collect()
    }

    fn shown(v: i32, base: u32, separator: &str) -> String {
        let mut out = [0; TEXT];
        let n = format(v, base, &wide(separator), &mut out);
        String::from_utf16(&out[..n]).unwrap()
    }

    #[test]
    fn up_goes_to_the_maximum_whichever_way_the_range_runs() {
        let mut u = UpDown::default();
        assert_eq!((u.delta(true, 1), u.delta(false, 1)), (-1, 1));
        assert_eq!((u.moved(-1, false), u.moved(-1, true), u.moved(1, false)), (0, 100, 1));
        u = UpDown { low: 0, high: 10, pos: 8 };
        assert_eq!((u.delta(true, 5), u.delta(false, 5)), (5, -5));
        assert_eq!((u.moved(5, false), u.moved(5, true), u.moved(-9, true)), (10, 0, 10));
        assert_eq!((u.set(99), u.pos, u.set(-1), u.pos), (8, 10, 10, 0));
        u = UpDown { low: i32::MIN, high: i32::MAX, pos: i32::MAX };
        assert_eq!((u.moved(i32::MAX, false), u.moved(i32::MAX, true)), (i32::MAX, i32::MIN));
        // A position left outside the range by a new one comes back into it.
        u = UpDown { low: 10, high: 20, pos: 0 };
        assert_eq!((u.contains(0), u.moved(1, true)), (false, 10));
        assert_eq!(u.delta(true, u32::MAX), i32::MAX);
    }

    #[test]
    fn the_increment_follows_the_time() {
        let at = |s| increment(DEFAULT_ACCEL.into_iter(), s);
        assert_eq!([at(0), at(1), at(2), at(4), at(5), at(900)], [1, 1, 5, 5, 20, 20]);
        assert_eq!(increment([(3, 7)].into_iter(), 0), 7);
        assert_eq!(increment([].into_iter(), 0), 1);
    }

    #[test]
    fn numbers_are_written_and_read_back() {
        for (v, base, sep, s) in [
            (0, 10, ",", "0"),
            (999, 10, ",", "999"),
            (-1234567, 10, ",", "-1,234,567"),
            (1234567, 10, "", "1234567"),
            (i32::MIN, 10, "\u{a0}.x", "-2\u{a0}.x147\u{a0}.x483\u{a0}.x648"),
            (255, 16, ",", "0x00FF"),
            (-1, 16, ",", "0xFFFFFFFF"),
        ] {
            assert_eq!(shown(v, base, sep), s);
            assert_eq!(parse(&wide(s), base, &wide(sep)), Some(v), "{s}");
        }
        let read = |s: &str, base| parse(&wide(s), base, &wide(","));
        assert_eq!((read("  12 ", 10), read("ff", 16), read("0XfF", 16)), (Some(12), Some(255), Some(255)));
        for s in ["", " ", "-", ",", ",1", "1x", "1 2", "2147483648", "99999999999"] {
            assert_eq!(read(s, 10), None, "{s}");
        }
        assert_eq!(parse(&[0xD800], 10, &[]), None);
        assert_eq!((read("0x", 16), read("100000000", 16), read("-1", 16)), (None, None, None));
    }

    #[test]
    fn the_arrows_and_the_buddy_share_the_room() {
        let c = Rect { l: 0, t: 0, r: 16, b: 21 };
        assert_eq!(hit(c, false, 3, 9), Some(true));
        assert_eq!(hit(c, false, 3, 10), Some(false));
        assert_eq!((hit(c, true, 8, 3), hit(c, true, 7, 3), hit(c, true, 16, 3)), (Some(true), Some(false), None));
        let b = Rect { l: 10, t: 5, r: 110, b: 25 };
        assert_eq!(place(b, 16, false), (Rect { r: 94, ..b }, Rect { l: 94, ..b }));
        assert_eq!(place(b, 16, true), (Rect { l: 26, ..b }, Rect { r: 26, ..b }));
        assert_eq!(place(b, 400, false).0.width(), 0);
    }
}
