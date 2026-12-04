//! The console's VT input parser (M9 Task 40 slice 3, D652 item 2): the
//! bytes a terminal sends become `INPUT_RECORD`s, as conhost makes them
//! from a pseudoconsole's input.
//!
//! The parser's state is a few bytes (an unfinished escape sequence or
//! UTF-8 character) and the time its first byte came; the console record
//! keeps it, so whichever attached process reads the terminal goes on where
//! another stopped. Everything here is pure: the caller supplies the time.
//!
//! - A printable character is a key-down and a key-up record, repeat 1, with
//!   the virtual key and scan code of `VkKeyScanW` in the layout (Shift and
//!   AltGr in the control-key state); one the layout cannot type has VK 0
//!   and scan 0.
//! - `CR` is `VK_RETURN`; `LF` is Ctrl+Enter, four records: `VK_CONTROL`
//!   down, `VK_RETURN` down and up with character `0x0A`, `VK_CONTROL` up
//!   (D662 item 4, r4 `lf-line-rec-4..7`); `DEL` and `BS` are `VK_BACK`
//!   with character 8;
//!   `TAB` is `VK_TAB`; the other C0 bytes are Ctrl and the letter's key
//!   (`LEFT_CTRL_PRESSED`, the control character).
//! - Cursor and editing keys (`CSI A..D H F`, `SS3 A..D H F`, `CSI n ~`)
//!   are enhanced keys with character 0; F1 to F12 are plain keys. CSI
//!   modifier parameters set Shift, Alt and Ctrl; `ESC` before a character
//!   is Alt.
//! - A lone `ESC` is the Escape key once [`ESC_TIMEOUT`] passed with no
//!   byte after it.
//! - Focus reports are dropped, cursor position reports are handed out
//!   ([`Parsed::CursorReport`]), any other sequence is dropped.
//! - With `ENABLE_VIRTUAL_TERMINAL_INPUT` an escape sequence's bytes are
//!   key-down records with VK 0, scan 0 and the byte as the character, and
//!   no key-up (r1 `read-vt-rec-*`).

use keyboard::layout::Layout;
use nt_types::abi::InputRecord;
use nt_types::console::{KeyEvent, key_state as ks};

/// How long a lone `ESC` waits for a byte after it (D652 item 2).
pub const ESC_TIMEOUT_NS: u64 = 50_000_000;
/// The longest unfinished sequence kept; a longer one is dropped.
pub const MAX_PENDING: usize = 32;

/// The parser's state.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct State {
    /// The bytes of an unfinished sequence or character.
    pub pending: Vec<u8>,
    /// When its first byte was parsed (monotonic nanoseconds).
    pub since: u64,
}

/// What the parser makes of the bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Parsed {
    Record(InputRecord),
    /// `ESC [ row ; col R`, for D653's cursor query.
    CursorReport {
        row: u16,
        col: u16,
    },
}

const VK_BACK: u16 = 0x08;
const VK_TAB: u16 = 0x09;
const VK_RETURN: u16 = 0x0D;
const VK_ESCAPE: u16 = 0x1B;
const VK_SPACE: u16 = 0x20;
const VK_CONTROL: u16 = 0x11;

/// A key's virtual key and scan code.
#[derive(Clone, Copy)]
struct Key {
    vk: u16,
    scan: u16,
    enhanced: bool,
}

const fn key(vk: u16, scan: u16, enhanced: bool) -> Key {
    Key { vk, scan, enhanced }
}

/// The cursor and editing keys by final byte (`CSI x`, `SS3 x`).
fn cursor_key(f: u8) -> Option<Key> {
    Some(match f {
        b'A' => key(0x26, 0x48, true),
        b'B' => key(0x28, 0x50, true),
        b'C' => key(0x27, 0x4D, true),
        b'D' => key(0x25, 0x4B, true),
        b'H' => key(0x24, 0x47, true),
        b'F' => key(0x23, 0x4F, true),
        _ => return None,
    })
}

/// F1 to F4 by final byte (`SS3 P..S`, `CSI 1 ; m P..S`).
fn pf_key(f: u8) -> Option<Key> {
    Some(match f {
        b'P' => key(0x70, 0x3B, false),
        b'Q' => key(0x71, 0x3C, false),
        b'R' => key(0x72, 0x3D, false),
        b'S' => key(0x73, 0x3E, false),
        _ => return None,
    })
}

/// The keys of `CSI n ~`.
fn tilde_key(n: u32) -> Option<Key> {
    Some(match n {
        1 | 7 => key(0x24, 0x47, true),
        2 => key(0x2D, 0x52, true),
        3 => key(0x2E, 0x53, true),
        4 | 8 => key(0x23, 0x4F, true),
        5 => key(0x21, 0x49, true),
        6 => key(0x22, 0x51, true),
        11 => key(0x70, 0x3B, false),
        12 => key(0x71, 0x3C, false),
        13 => key(0x72, 0x3D, false),
        14 => key(0x73, 0x3E, false),
        15 => key(0x74, 0x3F, false),
        17 => key(0x75, 0x40, false),
        18 => key(0x76, 0x41, false),
        19 => key(0x77, 0x42, false),
        20 => key(0x78, 0x43, false),
        21 => key(0x79, 0x44, false),
        23 => key(0x7A, 0x57, false),
        24 => key(0x7B, 0x58, false),
        _ => return None,
    })
}

/// A CSI modifier parameter (`1 + bits`: 1 Shift, 2 Alt, 4 Ctrl) as a
/// control-key state.
fn modifiers(m: u32) -> u32 {
    let bits = m.saturating_sub(1);
    let mut s = 0;
    if bits & 1 != 0 {
        s |= ks::SHIFT_PRESSED;
    }
    if bits & 2 != 0 {
        s |= ks::LEFT_ALT_PRESSED;
    }
    if bits & 4 != 0 {
        s |= ks::LEFT_CTRL_PRESSED;
    }
    s
}

/// Down and up records of one key.
fn press(out: &mut Vec<Parsed>, k: Key, ch: u16, state: u32) {
    let state = state | if k.enhanced { ks::ENHANCED_KEY } else { 0 };
    let e = KeyEvent { down: true, repeat: 1, vk: k.vk, scan: k.scan, ch, state };
    out.push(Parsed::Record(InputRecord::key(e)));
    out.push(Parsed::Record(InputRecord::key(KeyEvent { down: false, ..e })));
}

/// The key `VkKeyScanW` gives for `ch` in `layout`, and the control-key
/// state its shift bits mean.
fn typed(layout: &Layout, ch: u16) -> (Key, u32) {
    let v = layout.vk_key_scan(ch);
    if v == 0xFFFF {
        return (key(0, 0, false), 0);
    }
    let vk = v & 0xFF;
    let scan = layout.map_virtual_key(u32::from(vk), 0).unwrap_or(0) as u16;
    let shift = v >> 8;
    let mut state = 0;
    if shift & 1 != 0 {
        state |= ks::SHIFT_PRESSED;
    }
    // Ctrl and Alt together are AltGr: Windows reports the left Ctrl and
    // the right Alt.
    match shift & 6 {
        6 => state |= ks::LEFT_CTRL_PRESSED | ks::RIGHT_ALT_PRESSED,
        2 => state |= ks::LEFT_CTRL_PRESSED,
        4 => state |= ks::LEFT_ALT_PRESSED,
        _ => {}
    }
    (key(vk, scan, false), state)
}

/// One character (a UTF-16 unit, or a C0 control) as key records, with
/// `extra` control-key state (Alt from an `ESC` prefix).
fn character(out: &mut Vec<Parsed>, layout: &Layout, c: u32, extra: u32) {
    let scan_of = |vk: u16| layout.map_virtual_key(u32::from(vk), 0).unwrap_or(0) as u16;
    match c {
        0x0D => press(out, key(VK_RETURN, scan_of(VK_RETURN), false), 0x0D, extra),
        0x0A => {
            // Ctrl+Enter (D662 item 4): Ctrl's own records around Return's.
            let ctrl = KeyEvent { down: true, repeat: 1, vk: VK_CONTROL, scan: scan_of(VK_CONTROL), ch: 0, state: 0 };
            let with = extra | ks::LEFT_CTRL_PRESSED;
            out.push(Parsed::Record(InputRecord::key(KeyEvent { state: with, ..ctrl })));
            press(out, key(VK_RETURN, scan_of(VK_RETURN), false), 0x0A, with);
            out.push(Parsed::Record(InputRecord::key(KeyEvent { down: false, state: extra, ..ctrl })));
        }
        0x09 => press(out, key(VK_TAB, scan_of(VK_TAB), false), 0x09, extra),
        0x08 | 0x7F => press(out, key(VK_BACK, scan_of(VK_BACK), false), 0x08, extra),
        0x00 => press(out, key(VK_SPACE, scan_of(VK_SPACE), false), 0, extra | ks::LEFT_CTRL_PRESSED),
        0x01..=0x1A => {
            let vk = 0x40 + c as u16;
            press(out, key(vk, scan_of(vk), false), c as u16, extra | ks::LEFT_CTRL_PRESSED);
        }
        0x1B => press(out, key(VK_ESCAPE, scan_of(VK_ESCAPE), false), 0x1B, extra),
        0x1C..=0x1F => {
            // Ctrl and `\`, `]`, `^`, `_`: the key that types that character.
            let (k, state) = typed(layout, (c + 0x40) as u16);
            press(out, k, c as u16, state | extra | ks::LEFT_CTRL_PRESSED);
        }
        0x10000.. => {
            // A character outside the BMP: a pair of records per unit, with
            // no key.
            let mut units = [0u16; 2];
            if let Some(ch) = char::from_u32(c) {
                for u in ch.encode_utf16(&mut units).iter() {
                    press(out, key(0, 0, false), *u, extra);
                }
            }
        }
        _ => {
            let (k, state) = typed(layout, c as u16);
            press(out, k, c as u16, state | extra);
        }
    }
}

/// The length of the UTF-8 sequence led by `b` (1 for an invalid lead).
fn utf8_len(b: u8) -> usize {
    match b {
        0xC2..=0xDF => 2,
        0xE0..=0xEF => 3,
        0xF0..=0xF4 => 4,
        _ => 1,
    }
}

/// How the front of `p` parses.
enum Step {
    /// Not yet complete: wait for more bytes (or the timeout).
    More,
    /// The first `n` bytes made these.
    Took(usize),
}

/// Parse the escape sequence at the front of `p` (`p[0]` is `ESC`).
fn sequence(p: &[u8], vt: bool, layout: &Layout, out: &mut Vec<Parsed>) -> Step {
    let Some(&second) = p.get(1) else { return Step::More };
    let raw = |out: &mut Vec<Parsed>, bytes: &[u8]| {
        for &b in bytes {
            let e = KeyEvent { down: true, repeat: 1, vk: 0, scan: 0, ch: u16::from(b), state: 0 };
            out.push(Parsed::Record(InputRecord::key(e)));
        }
    };
    match second {
        b'[' => {
            // CSI: parameters 0x30-0x3F, intermediates 0x20-0x2F, a final
            // 0x40-0x7E.
            let mut i = 2;
            while i < p.len() && (0x20..=0x3F).contains(&p[i]) {
                i += 1;
            }
            let Some(&f) = p.get(i) else { return Step::More };
            let n = i + 1;
            if !(0x40..=0x7E).contains(&f) {
                // Not a sequence after all: dropped up to the bad byte.
                return Step::Took(i);
            }
            let params: Vec<u32> = p[2..i]
                .split(|&b| b == b';')
                .map(|s| std::str::from_utf8(s).ok().and_then(|s| s.parse().ok()).unwrap_or(0))
                .collect();
            let plain = p[2..i].iter().all(|&b| b.is_ascii_digit() || b == b';');
            if f == b'R' && plain && params.len() == 2 {
                // A cursor position report, for slice 4's query (D653).
                out.push(Parsed::CursorReport { row: params[0] as u16, col: params[1] as u16 });
                return Step::Took(n);
            }
            if vt {
                raw(out, &p[..n]);
                return Step::Took(n);
            }
            let m = if params.len() >= 2 { modifiers(params[1]) } else { 0 };
            match f {
                b'I' | b'O' if i == 2 => {} // focus reports: dropped
                b'Z' if i == 2 => {
                    let scan = layout.map_virtual_key(u32::from(VK_TAB), 0).unwrap_or(0) as u16;
                    press(out, key(VK_TAB, scan, false), 0x09, ks::SHIFT_PRESSED);
                }
                b'~' if plain => {
                    if let Some(k) = tilde_key(params[0]) {
                        press(out, k, 0, m);
                    }
                }
                _ if plain => {
                    if let Some(k) = cursor_key(f).or_else(|| pf_key(f)) {
                        press(out, k, 0, m);
                    }
                }
                _ => {}
            }
            Step::Took(n)
        }
        b'O' => {
            let Some(&f) = p.get(2) else { return Step::More };
            if vt {
                raw(out, &p[..3]);
                return Step::Took(3);
            }
            if let Some(k) = cursor_key(f).or_else(|| pf_key(f)) {
                press(out, k, 0, 0);
                return Step::Took(3);
            }
            // Alt and `O`, then whatever follows.
            character(out, layout, u32::from(b'O'), ks::LEFT_ALT_PRESSED);
            Step::Took(2)
        }
        0x1B => {
            // Two escapes: the first is the Escape key.
            character(out, layout, 0x1B, 0);
            Step::Took(1)
        }
        _ => {
            // Alt and a character (or a control).
            let len = if second >= 0x80 { utf8_len(second) } else { 1 };
            if p.len() < 1 + len {
                return Step::More;
            }
            let c =
                std::str::from_utf8(&p[1..1 + len]).ok().and_then(|s| s.chars().next()).map_or(0xFFFD, |c| c as u32);
            if vt {
                raw(out, &p[..1 + len]);
            } else {
                character(out, layout, c, ks::LEFT_ALT_PRESSED);
            }
            Step::Took(1 + len)
        }
    }
}

/// Parse the front of `p`.
fn front(p: &[u8], vt: bool, layout: &Layout, out: &mut Vec<Parsed>) -> Step {
    let b = p[0];
    if b == 0x1B {
        return sequence(p, vt, layout, out);
    }
    if b < 0x80 {
        character(out, layout, u32::from(b), 0);
        return Step::Took(1);
    }
    let len = utf8_len(b);
    if len == 1 {
        character(out, layout, 0xFFFD, 0);
        return Step::Took(1);
    }
    if p.len() < len {
        // A continuation byte that is not one ends the character early.
        if p[1..].iter().any(|&c| c & 0xC0 != 0x80) {
            character(out, layout, 0xFFFD, 0);
            return Step::Took(1);
        }
        return Step::More;
    }
    match std::str::from_utf8(&p[..len]) {
        Ok(s) => {
            let c = s.chars().next().expect("one character") as u32;
            character(out, layout, c, 0);
            Step::Took(len)
        }
        Err(_) => {
            character(out, layout, 0xFFFD, 0);
            Step::Took(1)
        }
    }
}

impl State {
    /// Parse `bytes` (after what is pending) at time `now`; then, if what
    /// is still pending has waited [`ESC_TIMEOUT_NS`], end it as it is (a
    /// lone `ESC` is the Escape key).
    pub fn feed(&mut self, bytes: &[u8], now: u64, vt: bool, layout: &Layout, out: &mut Vec<Parsed>) {
        if self.pending.is_empty() && !bytes.is_empty() {
            self.since = now;
        }
        self.pending.extend_from_slice(bytes);
        let mut at = 0;
        while at < self.pending.len() {
            match front(&self.pending[at..], vt, layout, out) {
                Step::Took(n) => at += n.max(1),
                Step::More => break,
            }
        }
        self.pending.drain(..at);
        if at > 0 && !self.pending.is_empty() {
            self.since = now;
        }
        if self.pending.len() > MAX_PENDING {
            self.pending.clear();
        }
        if !self.pending.is_empty() && now.saturating_sub(self.since) >= ESC_TIMEOUT_NS {
            self.expire(vt, layout, out);
        }
    }

    /// End what is pending as it is: `ESC` alone is the Escape key, `ESC`
    /// and `[` or `O` are Alt and that character; an unfinished sequence
    /// with parameters, or a partial character, is dropped (a partial
    /// character as U+FFFD).
    fn expire(&mut self, vt: bool, layout: &Layout, out: &mut Vec<Parsed>) {
        let p = std::mem::take(&mut self.pending);
        match p.as_slice() {
            [0x1B] => character(out, layout, 0x1B, 0),
            [0x1B, c @ (b'[' | b'O')] => {
                if vt {
                    for &b in &p {
                        let e = KeyEvent { down: true, repeat: 1, vk: 0, scan: 0, ch: u16::from(b), state: 0 };
                        out.push(Parsed::Record(InputRecord::key(e)));
                    }
                } else {
                    character(out, layout, u32::from(*c), ks::LEFT_ALT_PRESSED);
                }
            }
            [0x1B, ..] => {}
            _ => character(out, layout, 0xFFFD, 0),
        }
    }

    /// Is something pending, and when will it expire?
    pub fn deadline(&self) -> Option<u64> {
        (!self.pending.is_empty()).then(|| self.since + ESC_TIMEOUT_NS)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nt_types::console::event;

    fn us() -> &'static Layout {
        keyboard::keymap::Keymap::us().layout
    }

    fn parse(bytes: &[u8], vt: bool) -> Vec<Parsed> {
        let mut s = State::default();
        let mut out = Vec::new();
        s.feed(bytes, 0, vt, us(), &mut out);
        out
    }

    fn keys(bytes: &[u8], vt: bool) -> Vec<KeyEvent> {
        parse(bytes, vt)
            .into_iter()
            .map(|p| match p {
                Parsed::Record(r) => r.as_key().unwrap(),
                other => panic!("{other:?}"),
            })
            .collect()
    }

    fn k(down: bool, vk: u16, scan: u16, ch: u16, state: u32) -> KeyEvent {
        KeyEvent { down, repeat: 1, vk, scan, ch, state }
    }

    #[test]
    fn a_line_feed_is_ctrl_enter() {
        // D662 item 4, r4 `lf-line-rec-0..13` for "ab\ncd\r".
        assert_eq!(
            keys(b"ab\ncd\r", false),
            [
                k(true, 0x41, 0x1E, 0x61, 0),
                k(false, 0x41, 0x1E, 0x61, 0),
                k(true, 0x42, 0x30, 0x62, 0),
                k(false, 0x42, 0x30, 0x62, 0),
                k(true, 0x11, 0x1D, 0, 0x8),
                k(true, 0xD, 0x1C, 0xA, 0x8),
                k(false, 0xD, 0x1C, 0xA, 0x8),
                k(false, 0x11, 0x1D, 0, 0),
                k(true, 0x43, 0x2E, 0x63, 0),
                k(false, 0x43, 0x2E, 0x63, 0),
                k(true, 0x44, 0x20, 0x64, 0),
                k(false, 0x44, 0x20, 0x64, 0),
                k(true, 0xD, 0x1C, 0xD, 0),
                k(false, 0xD, 0x1C, 0xD, 0),
            ]
        );
    }

    #[test]
    fn typeahead_records_are_r1s() {
        // r1 `read-typeahead-rec-0..5` for "t1\r".
        assert_eq!(
            keys(b"t1\r", false),
            [
                k(true, 0x54, 0x14, 0x74, 0),
                k(false, 0x54, 0x14, 0x74, 0),
                k(true, 0x31, 0x2, 0x31, 0),
                k(false, 0x31, 0x2, 0x31, 0),
                k(true, 0xD, 0x1C, 0xD, 0),
                k(false, 0xD, 0x1C, 0xD, 0),
            ]
        );
    }

    #[test]
    fn an_arrow_is_an_enhanced_key() {
        // r1 `read-arrow-rec-0/1`.
        assert_eq!(keys(b"\x1b[A", false), [k(true, 0x26, 0x48, 0, 0x100), k(false, 0x26, 0x48, 0, 0x100)]);
        assert_eq!(keys(b"\x1bOD", false), [k(true, 0x25, 0x4B, 0, 0x100), k(false, 0x25, 0x4B, 0, 0x100)]);
        assert_eq!(keys(b"\x1b[3~", false)[0], k(true, 0x2E, 0x53, 0, 0x100));
        assert_eq!(keys(b"\x1b[5~", false)[0], k(true, 0x21, 0x49, 0, 0x100));
    }

    #[test]
    fn vt_input_passes_a_sequence_as_key_downs() {
        // r1 `read-vt-rec-0..2`.
        assert_eq!(keys(b"\x1b[A", true), [k(true, 0, 0, 0x1B, 0), k(true, 0, 0, 0x5B, 0), k(true, 0, 0, 0x41, 0)]);
        assert_eq!(keys(b"\x1bOP", true).len(), 3);
        // A plain character stays a key pair.
        assert_eq!(keys(b"a", true), [k(true, 0x41, 0x1E, 0x61, 0), k(false, 0x41, 0x1E, 0x61, 0)]);
    }

    #[test]
    fn function_keys_and_modifiers() {
        assert_eq!(keys(b"\x1bOP", false)[0], k(true, 0x70, 0x3B, 0, 0));
        assert_eq!(keys(b"\x1bOS", false)[0], k(true, 0x73, 0x3E, 0, 0));
        assert_eq!(keys(b"\x1b[15~", false)[0], k(true, 0x74, 0x3F, 0, 0));
        assert_eq!(keys(b"\x1b[24~", false)[0], k(true, 0x7B, 0x58, 0, 0));
        // `;2` Shift, `;3` Alt, `;5` Ctrl.
        assert_eq!(keys(b"\x1b[1;2A", false)[0], k(true, 0x26, 0x48, 0, 0x110));
        assert_eq!(keys(b"\x1b[1;3B", false)[0], k(true, 0x28, 0x50, 0, 0x102));
        assert_eq!(keys(b"\x1b[1;5C", false)[0], k(true, 0x27, 0x4D, 0, 0x108));
        assert_eq!(keys(b"\x1b[3;5~", false)[0], k(true, 0x2E, 0x53, 0, 0x108));
        assert_eq!(keys(b"\x1b[1;2P", false)[0], k(true, 0x70, 0x3B, 0, 0x10));
        assert_eq!(keys(b"\x1b[Z", false)[0], k(true, 0x09, 0x0F, 0x09, 0x10));
    }

    #[test]
    fn control_bytes() {
        // CR is Return; DEL and BS are Backspace with character 8.
        assert_eq!(keys(b"\x7f", false)[0], k(true, 0x08, 0x0E, 0x08, 0));
        assert_eq!(keys(b"\x08", false)[0], k(true, 0x08, 0x0E, 0x08, 0));
        assert_eq!(keys(b"\t", false)[0], k(true, 0x09, 0x0F, 0x09, 0));
        // Ctrl-letters: the letter's key, LEFT_CTRL_PRESSED, the control.
        assert_eq!(keys(b"\x03", false)[0], k(true, 0x43, 0x2E, 0x03, 0x8));
        assert_eq!(keys(b"\x1a", false)[0], k(true, 0x5A, 0x2C, 0x1A, 0x8));
        assert_eq!(keys(b"\x01", false)[0], k(true, 0x41, 0x1E, 0x01, 0x8));
        assert_eq!(keys(b"\x00", false)[0], k(true, 0x20, 0x39, 0, 0x8));
    }

    #[test]
    fn characters_through_the_layout() {
        // Shift from VkKeyScanW's high byte.
        assert_eq!(keys(b"A", false)[0], k(true, 0x41, 0x1E, 0x41, 0x10));
        assert_eq!(keys(b"!", false)[0], k(true, 0x31, 0x02, 0x21, 0x10));
        // UTF-8 first; a character the US layout cannot type has no key.
        assert_eq!(keys("\u{e9}".as_bytes(), false), [k(true, 0, 0, 0xE9, 0), k(false, 0, 0, 0xE9, 0)]);
        assert_eq!(keys("\u{1F600}".as_bytes(), false).len(), 4, "a surrogate pair");
        // An invalid byte is U+FFFD.
        assert_eq!(keys(b"\xff", false)[0].ch, 0xFFFD);
        // Alt from an ESC prefix.
        assert_eq!(keys(b"\x1bx", false)[0], k(true, 0x58, 0x2D, 0x78, 0x2));
    }

    #[test]
    fn dropped_and_reported_sequences() {
        assert!(parse(b"\x1b[I\x1b[O", false).is_empty(), "focus reports");
        assert!(parse(b"\x1b[?1;2c", false).is_empty(), "an unknown sequence");
        assert_eq!(parse(b"\x1b[12;40R", false), [Parsed::CursorReport { row: 12, col: 40 }]);
        assert_eq!(parse(b"\x1b[12;40R", true), [Parsed::CursorReport { row: 12, col: 40 }]);
    }

    #[test]
    fn a_lone_escape_waits_50_ms() {
        let mut s = State::default();
        let mut out = Vec::new();
        s.feed(b"\x1b", 1_000, false, us(), &mut out);
        assert!(out.is_empty());
        assert_eq!(s.deadline(), Some(1_000 + ESC_TIMEOUT_NS));
        s.feed(b"", 1_000 + ESC_TIMEOUT_NS - 1, false, us(), &mut out);
        assert!(out.is_empty());
        s.feed(b"", 1_000 + ESC_TIMEOUT_NS, false, us(), &mut out);
        let ks: Vec<_> =
            out.iter().map(|p| if let Parsed::Record(r) = p { r.as_key().unwrap() } else { panic!() }).collect();
        assert_eq!(ks, [k(true, 0x1B, 0x01, 0x1B, 0), k(false, 0x1B, 0x01, 0x1B, 0)]);
        assert_eq!(s.deadline(), None);
        // A sequence split across reads joins.
        let mut out = Vec::new();
        s.feed(b"\x1b[", 0, false, us(), &mut out);
        s.feed(b"B", 10, false, us(), &mut out);
        assert_eq!(out.len(), 2);
        // A partial UTF-8 character waits too.
        let mut out = Vec::new();
        s.feed(b"\xc3", 0, false, us(), &mut out);
        assert!(out.is_empty());
        s.feed(b"\xa9", 1, false, us(), &mut out);
        assert!(matches!(out[0], Parsed::Record(r) if r.as_key().unwrap().ch == 0xE9));
    }

    #[test]
    fn records_are_key_events() {
        for p in parse(b"ab\r\x1b[A", false) {
            let Parsed::Record(r) = p else { panic!() };
            assert_eq!(r.event_type, event::KEY);
            assert_eq!(r.as_key().unwrap().repeat, 1);
        }
    }
}
