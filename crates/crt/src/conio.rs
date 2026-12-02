//! The logic behind UCRT's conio functions (D656, amended by D658 item 6
//! and D660 item 2), without the console.
//!
//! - [`extended_key`]: the two-call code of a key that has no character
//!   (`_getch`'s `0x00`/`0xE0` prefix and the code from the next call);
//! - [`Fifo`]: the pushback of `_ungetch` (3 deep) and `_ungetwch` (1 deep);
//! - [`Lines`]: what `_cgets_s` and `_cgetws_s` keep of a cooked read, and
//!   the lone line feed a line read leaves for the next one;
//! - [`line_count`]: how many units a `_cgets_s` of a given size reads.

/// `EOF`.
pub const EOF: i32 = -1;
/// `WEOF`.
pub const WEOF: u16 = 0xFFFF;

/// `_ungetch`'s depth (r2 `ungetch-depth-ungetch-push first-eof=4`).
pub const NARROW_DEPTH: usize = 3;
/// `_ungetwch`'s depth (r2 `ungetch-depth-ungetwch-push first-eof=2`).
pub const WIDE_DEPTH: usize = 1;

/// `KEY_EVENT_RECORD.dwControlKeyState` bits.
pub const RIGHT_ALT_PRESSED: u32 = 0x1;
pub const LEFT_ALT_PRESSED: u32 = 0x2;
pub const RIGHT_CTRL_PRESSED: u32 = 0x4;
pub const LEFT_CTRL_PRESSED: u32 = 0x8;
pub const SHIFT_PRESSED: u32 = 0x10;
pub const ENHANCED_KEY: u32 = 0x100;

/// One key's codes: unshifted, Shift, Ctrl, Alt (0: none).
struct Codes {
    scan: u16,
    codes: [u8; 4],
}

const fn k(scan: u16, normal: u8, shift: u8, ctrl: u8, alt: u8) -> Codes {
    Codes { scan, codes: [normal, shift, ctrl, alt] }
}

/// Keys without the enhanced flag whose key-down carries no character:
/// the IBM PC extended codes (lead byte 0x00). F11 and F12 have the lead
/// 0xE0 ([`E0_PLAIN`]).
const PLAIN: &[Codes] = &[
    k(0x01, 0, 0, 0, 0x01), // Esc
    k(0x02, 0, 0, 0, 0x78), // 1
    k(0x03, 0, 0, 0x03, 0x79),
    k(0x04, 0, 0, 0, 0x7A),
    k(0x05, 0, 0, 0, 0x7B),
    k(0x06, 0, 0, 0, 0x7C),
    k(0x07, 0, 0, 0, 0x7D),
    k(0x08, 0, 0, 0, 0x7E),
    k(0x09, 0, 0, 0, 0x7F),
    k(0x0A, 0, 0, 0, 0x80),
    k(0x0B, 0, 0, 0, 0x81),       // 0
    k(0x0C, 0, 0, 0, 0x82),       // -
    k(0x0D, 0, 0, 0, 0x83),       // =
    k(0x0E, 0, 0, 0, 0x0E),       // Backspace
    k(0x0F, 0, 0x0F, 0x94, 0xA5), // Tab
    k(0x10, 0, 0, 0, 0x10),       // Q
    k(0x11, 0, 0, 0, 0x11),
    k(0x12, 0, 0, 0, 0x12),
    k(0x13, 0, 0, 0, 0x13),
    k(0x14, 0, 0, 0, 0x14),
    k(0x15, 0, 0, 0, 0x15),
    k(0x16, 0, 0, 0, 0x16),
    k(0x17, 0, 0, 0, 0x17),
    k(0x18, 0, 0, 0, 0x18),
    k(0x19, 0, 0, 0, 0x19), // P
    k(0x1A, 0, 0, 0, 0x1A), // [
    k(0x1B, 0, 0, 0, 0x1B), // ]
    k(0x1C, 0, 0, 0, 0x1C), // Enter
    k(0x1E, 0, 0, 0, 0x1E), // A
    k(0x1F, 0, 0, 0, 0x1F),
    k(0x20, 0, 0, 0, 0x20),
    k(0x21, 0, 0, 0, 0x21),
    k(0x22, 0, 0, 0, 0x22),
    k(0x23, 0, 0, 0, 0x23),
    k(0x24, 0, 0, 0, 0x24),
    k(0x25, 0, 0, 0, 0x25),
    k(0x26, 0, 0, 0, 0x26), // L
    k(0x27, 0, 0, 0, 0x27), // ;
    k(0x28, 0, 0, 0, 0x28), // '
    k(0x29, 0, 0, 0, 0x29), // `
    k(0x2B, 0, 0, 0, 0x2B), // backslash
    k(0x2C, 0, 0, 0, 0x2C), // Z
    k(0x2D, 0, 0, 0, 0x2D),
    k(0x2E, 0, 0, 0, 0x2E),
    k(0x2F, 0, 0, 0, 0x2F),
    k(0x30, 0, 0, 0, 0x30),
    k(0x31, 0, 0, 0, 0x31),
    k(0x32, 0, 0, 0, 0x32),          // M
    k(0x33, 0, 0, 0, 0x33),          // ,
    k(0x34, 0, 0, 0, 0x34),          // .
    k(0x35, 0, 0, 0, 0x35),          // /
    k(0x37, 0, 0, 0x96, 0x37),       // keypad *
    k(0x3B, 0x3B, 0x54, 0x5E, 0x68), // F1
    k(0x3C, 0x3C, 0x55, 0x5F, 0x69),
    k(0x3D, 0x3D, 0x56, 0x60, 0x6A),
    k(0x3E, 0x3E, 0x57, 0x61, 0x6B),
    k(0x3F, 0x3F, 0x58, 0x62, 0x6C),
    k(0x40, 0x40, 0x59, 0x63, 0x6D),
    k(0x41, 0x41, 0x5A, 0x64, 0x6E),
    k(0x42, 0x42, 0x5B, 0x65, 0x6F),
    k(0x43, 0x43, 0x5C, 0x66, 0x70),
    k(0x44, 0x44, 0x5D, 0x67, 0x71), // F10
    // The keypad without Num Lock.
    k(0x47, 0x47, 0x47, 0x77, 0), // Home
    k(0x48, 0x48, 0x48, 0x8D, 0), // Up
    k(0x49, 0x49, 0x49, 0x84, 0), // PgUp
    k(0x4A, 0, 0, 0x8E, 0x4A),    // keypad -
    k(0x4B, 0x4B, 0x4B, 0x73, 0), // Left
    k(0x4C, 0, 0, 0x8F, 0),       // keypad 5
    k(0x4D, 0x4D, 0x4D, 0x74, 0), // Right
    k(0x4E, 0, 0, 0x90, 0x4E),    // keypad +
    k(0x4F, 0x4F, 0x4F, 0x75, 0), // End
    k(0x50, 0x50, 0x50, 0x91, 0), // Down
    k(0x51, 0x51, 0x51, 0x76, 0), // PgDn
    k(0x52, 0x52, 0x52, 0x92, 0), // Ins
    k(0x53, 0x53, 0x53, 0x93, 0), // Del
];

/// F11 and F12: lead 0xE0 in every column.
const E0_PLAIN: &[Codes] = &[k(0x57, 0x85, 0x87, 0x89, 0x8B), k(0x58, 0x86, 0x88, 0x8A, 0x8C)];

/// Enhanced keys (the gray cursor and editing keys, keypad `/` and
/// Enter): lead 0xE0 unshifted, with Shift and with Ctrl; lead 0x00 with
/// Alt. Keypad `/` and Enter carry a character except with Ctrl `/` and
/// with Alt; those columns have lead 0x00.
const ENHANCED: &[Codes] = &[
    k(0x47, 0x47, 0x47, 0x77, 0x97), // Home
    k(0x48, 0x48, 0x48, 0x8D, 0x98), // Up
    k(0x49, 0x49, 0x49, 0x84, 0x99), // PgUp
    k(0x4B, 0x4B, 0x4B, 0x73, 0x9B), // Left
    k(0x4D, 0x4D, 0x4D, 0x74, 0x9D), // Right
    k(0x4F, 0x4F, 0x4F, 0x75, 0x9F), // End
    k(0x50, 0x50, 0x50, 0x91, 0xA0), // Down
    k(0x51, 0x51, 0x51, 0x76, 0xA1), // PgDn
    k(0x52, 0x52, 0x52, 0x92, 0xA2), // Ins
    k(0x53, 0x53, 0x53, 0x93, 0xA3), // Del
];
const ENHANCED_ZERO_LEAD: &[Codes] = &[k(0x35, 0, 0, 0x95, 0xA4), k(0x1C, 0, 0, 0, 0xA6)];

fn column(state: u32) -> usize {
    if state & (LEFT_ALT_PRESSED | RIGHT_ALT_PRESSED) != 0 {
        3
    } else if state & (LEFT_CTRL_PRESSED | RIGHT_CTRL_PRESSED) != 0 {
        2
    } else if state & SHIFT_PRESSED != 0 {
        1
    } else {
        0
    }
}

fn find(table: &[Codes], scan: u16, col: usize) -> Option<u8> {
    let c = table.iter().find(|c| c.scan == scan)?.codes[col];
    (c != 0).then_some(c)
}

/// The two codes `_getch` returns for a key-down record that has no
/// character: the prefix (0x00 or 0xE0) and the code the next call
/// returns. `None` for a key that gives nothing (a modifier, an unknown
/// key), which conio skips. Alt takes precedence over Ctrl, Ctrl over
/// Shift (r1 `conio-getch-arrow` 0xE0 0x48, `-f1` 0x00 0x3B).
pub fn extended_key(scan: u16, state: u32) -> Option<(u8, u8)> {
    let col = column(state);
    if state & ENHANCED_KEY != 0 {
        if let Some(c) = find(ENHANCED, scan, col) {
            return Some((if col == 3 { 0x00 } else { 0xE0 }, c));
        }
        return find(ENHANCED_ZERO_LEAD, scan, col).map(|c| (0x00, c));
    }
    if let Some(c) = find(E0_PLAIN, scan, col) {
        return Some((0xE0, c));
    }
    find(PLAIN, scan, col).map(|c| (0x00, c))
}

/// A first-in, first-out pushback of up to `N` (at most 3) units, packed
/// into a `u64` so a DLL can keep it in an atomic.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Fifo<const N: usize> {
    slots: [u16; N],
    len: usize,
}

impl<const N: usize> Default for Fifo<N> {
    fn default() -> Self {
        Self::new()
    }
}

impl<const N: usize> Fifo<N> {
    const FITS: () = assert!(N <= 3);

    pub const fn new() -> Self {
        let () = Self::FITS;
        Fifo { slots: [0; N], len: 0 }
    }
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }
    pub fn len(&self) -> usize {
        self.len
    }
    /// False when full.
    pub fn push(&mut self, v: u16) -> bool {
        if self.len == N {
            return false;
        }
        self.slots[self.len] = v;
        self.len += 1;
        true
    }
    pub fn pop(&mut self) -> Option<u16> {
        if self.len == 0 {
            return None;
        }
        let v = self.slots[0];
        self.slots.copy_within(1.., 0);
        self.len -= 1;
        Some(v)
    }
    /// The length in bits 0..8, slot `i` in bits `16 + 16 i`.
    pub fn to_bits(&self) -> u64 {
        let mut b = self.len as u64;
        for (i, &s) in self.slots.iter().enumerate() {
            b |= u64::from(s) << (16 + 16 * i);
        }
        b
    }
    pub fn from_bits(b: u64) -> Self {
        let mut f = Self::new();
        f.len = ((b & 0xFF) as usize).min(N);
        for (i, s) in f.slots.iter_mut().enumerate() {
            *s = (b >> (16 + 16 * i)) as u16;
        }
        f
    }
}

/// `_ungetch(c)` on `fifo`: `c`, or `EOF` when `c` is `EOF` or the
/// pushback is full (D658 item 6).
pub fn ungetch(fifo: &mut Fifo<NARROW_DEPTH>, c: i32) -> i32 {
    if c == EOF || !fifo.push(c as u16) { EOF } else { c }
}

/// `_ungetwch(c)` on `fifo`: `c`, or `WEOF`.
pub fn ungetwch(fifo: &mut Fifo<WIDE_DEPTH>, c: u16) -> u16 {
    if c == WEOF || !fifo.push(c) { WEOF } else { c }
}

/// What a `_cgets_s`/`_cgetws_s` of `size` elements does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineCall {
    /// Size 0: an invalid parameter.
    Invalid,
    /// Size 1, wide: an empty string, count 0, nothing read
    /// (r3 `cgetws-s-1-call records=16`).
    Nothing,
    /// Size 1, narrow: the line is consumed, the invalid-parameter
    /// handler runs once, and the call returns 0 with an empty string
    /// (r3 `cgets-s-1-call iph=1 records=1`).
    ConsumeAndReport,
    /// A cooked read of this many units (size − 1).
    Read(usize),
}

/// The size rule of D660 item 2.
pub fn line_count(size: usize, wide: bool) -> LineCall {
    match size {
        0 => LineCall::Invalid,
        1 if wide => LineCall::Nothing,
        1 => LineCall::ConsumeAndReport,
        n => LineCall::Read(n - 1),
    }
}

const CR: u32 = 0x0D;
const LF: u32 = 0x0A;

/// UCRT's line state between `_cgets_s`/`_cgetws_s` calls: after a read
/// that returned a whole line, a lone line feed stays behind, and the next
/// line read returns it as an empty line (r1 `conio-cgets-s-left-1`, r3
/// `cgets-s-8-left-0` and `-left-1`: a line end gives one more empty
/// line).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Lines {
    lf: bool,
}

impl Lines {
    pub const fn new() -> Self {
        Lines { lf: false }
    }
    pub fn from_bits(b: bool) -> Self {
        Lines { lf: b }
    }
    pub fn bits(&self) -> bool {
        self.lf
    }
    /// Before a read: true when the lone line feed ends this read as an
    /// empty line, with nothing read.
    pub fn take_pending(&mut self) -> bool {
        core::mem::take(&mut self.lf)
    }
    /// After a cooked read returned `len` units (`unit(i)` is unit `i`):
    /// how many the caller gets. A `\r\n` ending is cut and leaves the
    /// lone line feed; a `\r` at the end of a short read is cut, and the
    /// `\n` the console keeps is the lone line feed; a read of just that
    /// `\n` is an empty line.
    pub fn finish(&mut self, len: usize, unit: impl Fn(usize) -> u32) -> usize {
        let last = if len >= 1 { unit(len - 1) } else { 0 };
        if len >= 2 && last == LF && unit(len - 2) == CR {
            self.lf = true;
            len - 2
        } else if len >= 1 && last == CR {
            len - 1
        } else if len == 1 && last == LF {
            0
        } else {
            len
        }
    }
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;
    use std::string::String;
    use std::vec::Vec;

    #[test]
    fn arrows_and_function_keys_have_r1s_codes() {
        // r1 conio-getch-arrow: Up (VK 0x26, scan 0x48, enhanced).
        assert_eq!(extended_key(0x48, ENHANCED_KEY), Some((0xE0, 0x48)));
        // r1 conio-getch-f1.
        assert_eq!(extended_key(0x3B, 0), Some((0x00, 0x3B)));
    }

    #[test]
    fn the_modifier_columns() {
        assert_eq!(extended_key(0x3B, SHIFT_PRESSED), Some((0, 0x54)));
        assert_eq!(extended_key(0x3B, LEFT_CTRL_PRESSED), Some((0, 0x5E)));
        assert_eq!(extended_key(0x3B, RIGHT_ALT_PRESSED), Some((0, 0x68)));
        assert_eq!(extended_key(0x44, 0), Some((0, 0x44)));
        assert_eq!(extended_key(0x44, LEFT_ALT_PRESSED), Some((0, 0x71)));
        // Alt over Ctrl over Shift.
        assert_eq!(extended_key(0x3B, LEFT_ALT_PRESSED | LEFT_CTRL_PRESSED | SHIFT_PRESSED), Some((0, 0x68)));
        assert_eq!(extended_key(0x3B, RIGHT_CTRL_PRESSED | SHIFT_PRESSED), Some((0, 0x5E)));
        // Enhanced keys: 0xE0 except with Alt.
        assert_eq!(extended_key(0x47, ENHANCED_KEY | LEFT_CTRL_PRESSED), Some((0xE0, 0x77)));
        assert_eq!(extended_key(0x53, ENHANCED_KEY | LEFT_ALT_PRESSED), Some((0x00, 0xA3)));
        assert_eq!(extended_key(0x49, ENHANCED_KEY | LEFT_CTRL_PRESSED), Some((0xE0, 0x84)));
        // F11, F12.
        assert_eq!(extended_key(0x57, 0), Some((0xE0, 0x85)));
        assert_eq!(extended_key(0x58, LEFT_ALT_PRESSED), Some((0xE0, 0x8C)));
        // The keypad without Num Lock is not enhanced: lead 0.
        assert_eq!(extended_key(0x48, 0), Some((0, 0x48)));
        // Alt + letter, Shift + Tab, Ctrl + 2.
        assert_eq!(extended_key(0x1E, LEFT_ALT_PRESSED), Some((0, 0x1E)));
        assert_eq!(extended_key(0x0F, SHIFT_PRESSED), Some((0, 0x0F)));
        assert_eq!(extended_key(0x03, LEFT_CTRL_PRESSED), Some((0, 0x03)));
        assert_eq!(extended_key(0x35, ENHANCED_KEY | LEFT_CTRL_PRESSED), Some((0, 0x95)));
    }

    #[test]
    fn keys_that_give_nothing() {
        // Shift (0x2A), Ctrl (0x1D), right Ctrl (enhanced 0x1D), a letter
        // without Alt, Caps Lock.
        assert_eq!(extended_key(0x2A, SHIFT_PRESSED), None);
        assert_eq!(extended_key(0x1D, LEFT_CTRL_PRESSED), None);
        assert_eq!(extended_key(0x1D, ENHANCED_KEY | RIGHT_CTRL_PRESSED), None);
        assert_eq!(extended_key(0x1E, 0), None);
        assert_eq!(extended_key(0x3A, 0), None);
        assert_eq!(extended_key(0x35, ENHANCED_KEY), None);
    }

    #[test]
    fn ungetch_holds_three_in_order() {
        // r2 ungetch-depth-ungetch-push first-eof=4, -order A B C.
        let mut f = Fifo::<NARROW_DEPTH>::new();
        let rets: Vec<i32> = (0..20).map(|i| ungetch(&mut f, 0x41 + i)).collect();
        assert_eq!(&rets[..4], &[0x41, 0x42, 0x43, EOF]);
        assert!(rets[3..].iter().all(|&r| r == EOF));
        assert_eq!(f.pop(), Some(0x41));
        assert_eq!(f.pop(), Some(0x42));
        assert_eq!(f.pop(), Some(0x43));
        assert_eq!(f.pop(), None);
        // EOF is never pushed.
        assert_eq!(ungetch(&mut f, EOF), EOF);
        assert!(f.is_empty());
        // r1 conio-ungetch-v, -w then getch-after-two.
        assert_eq!(ungetch(&mut f, 'v' as i32), 118);
        assert_eq!(ungetch(&mut f, 'w' as i32), 119);
        assert_eq!((f.pop(), f.pop()), (Some(0x76), Some(0x77)));
    }

    #[test]
    fn ungetwch_holds_one() {
        let mut f = Fifo::<WIDE_DEPTH>::new();
        assert_eq!(ungetwch(&mut f, 0x41), 0x41);
        assert_eq!(ungetwch(&mut f, 0x42), WEOF);
        assert_eq!(f.pop(), Some(0x41));
        assert_eq!(ungetwch(&mut f, WEOF), WEOF);
        assert!(f.is_empty());
    }

    #[test]
    fn the_fifo_packs_into_bits() {
        let mut f = Fifo::<NARROW_DEPTH>::new();
        assert_eq!(Fifo::<NARROW_DEPTH>::from_bits(f.to_bits()), f);
        f.push(0xC3);
        f.push(0xFFFE);
        let g = Fifo::<NARROW_DEPTH>::from_bits(f.to_bits());
        assert_eq!(g, f);
        assert_eq!(g.len(), 2);
        assert_eq!(Fifo::<NARROW_DEPTH>::from_bits(0).len(), 0);
    }

    #[test]
    fn line_sizes() {
        assert_eq!(line_count(0, false), LineCall::Invalid);
        assert_eq!(line_count(0, true), LineCall::Invalid);
        assert_eq!(line_count(1, true), LineCall::Nothing);
        assert_eq!(line_count(1, false), LineCall::ConsumeAndReport);
        for k in 2..=8 {
            assert_eq!(line_count(k, false), LineCall::Read(k - 1));
            assert_eq!(line_count(k, true), LineCall::Read(k - 1));
        }
    }

    /// A console input handle in line mode: typed lines, and the rest of
    /// the line a short read left (D652 item 3, D660 item 1).
    struct Cooked {
        typed: Vec<String>,
        rest: Vec<u32>,
    }

    impl Cooked {
        fn read(&mut self, count: usize) -> Vec<u32> {
            if self.rest.is_empty() {
                let line = self.typed.remove(0);
                self.rest = line.chars().map(|c| c as u32).chain([CR, LF]).collect();
            }
            let n = count.min(self.rest.len());
            self.rest.drain(..n).collect()
        }
    }

    /// `_cgets_s(size)` over `c` with `lines`: the text returned.
    fn cgets(c: &mut Cooked, lines: &mut Lines, size: usize) -> String {
        let LineCall::Read(count) = line_count(size, false) else { panic!("size {size}") };
        if lines.take_pending() {
            return String::new();
        }
        let text = c.read(count);
        let keep = lines.finish(text.len(), |i| text[i]);
        text[..keep].iter().map(|&u| char::from_u32(u).unwrap()).collect()
    }

    #[test]
    fn r3s_sizes_two_to_eight() {
        // r3 cgets-sizes-grand-cgets-s-<k>: "abcdefg\r", then "#\r".
        for k in 2..=8usize {
            let mut c = Cooked { typed: ["abcdefg", "#"].map(String::from).to_vec(), rest: Vec::new() };
            let mut l = Lines::new();
            let first = cgets(&mut c, &mut l, k);
            assert_eq!(first, "abcdefg"[..k - 1]);
            let mut after = Vec::new();
            for _ in 0..3 {
                let t = cgets(&mut c, &mut l, 64);
                let hash = t == "#";
                after.push(t);
                if hash {
                    break;
                }
            }
            let rest = &"abcdefg"[k - 1..];
            if k < 8 {
                assert_eq!(after, [rest, "", "#"], "size {k}");
            } else {
                assert_eq!(after, ["", "", "#"], "size {k}");
            }
        }
    }

    #[test]
    fn r1s_cgets_then_cgetws() {
        // r1: cgets-s (4) "abcdefg" -> "abc", then "defg", "", "#"; then
        // cgetws-s (4) gets the lone line feed: n=0; then "uvwxyz", "", "#".
        let mut c = Cooked { typed: ["abcdefg", "#", "uvwxyz", "#"].map(String::from).to_vec(), rest: Vec::new() };
        let mut l = Lines::new();
        assert_eq!(cgets(&mut c, &mut l, 4), "abc");
        assert_eq!(cgets(&mut c, &mut l, 64), "defg");
        assert_eq!(cgets(&mut c, &mut l, 64), "");
        assert_eq!(cgets(&mut c, &mut l, 64), "#");
        assert_eq!(cgets(&mut c, &mut l, 4), "");
        assert_eq!(cgets(&mut c, &mut l, 64), "uvwxyz");
        assert_eq!(cgets(&mut c, &mut l, 64), "");
        assert_eq!(cgets(&mut c, &mut l, 64), "#");
    }

    #[test]
    fn a_cr_at_the_end_of_a_short_read() {
        // "ab\r" read 3 at a time: "ab\r", then the console's "\n".
        let mut c = Cooked { typed: ["ab", "x"].map(String::from).to_vec(), rest: Vec::new() };
        let mut l = Lines::new();
        assert_eq!(cgets(&mut c, &mut l, 4), "ab");
        assert_eq!(cgets(&mut c, &mut l, 64), "");
        assert_eq!(cgets(&mut c, &mut l, 64), "x");
    }
}
