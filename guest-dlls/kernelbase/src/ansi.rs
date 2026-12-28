//! The process's ANSI code page (D314): 1252 (D48), or UTF-8 when the
//! process manifest's `activeCodePage` selects it. Conversions take
//! callbacks, so callers keep their own buffers and sizing.

use core::sync::atomic::{AtomicU32, Ordering};

use guest_common::ptr;
use rtl::cp1252;

static ACP: AtomicU32 = AtomicU32::new(0);

/// The ANSI code page: 1252 or 65001.
pub fn acp() -> u32 {
    let v = ACP.load(Ordering::Relaxed);
    if v != 0 {
        return v;
    }
    let cp = manifest::policy::ansi_code_page(crate::actctx::process_blob().as_ref());
    ACP.store(cp, Ordering::Relaxed);
    cp
}

pub fn utf8() -> bool {
    acp() == 65001
}

/// The code page of a text in bytes: the two that the ANSI forms can have.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    /// 1252, the page of every locale minwine has (D435).
    Latin1,
    Utf8,
}

impl Page {
    /// The process's ANSI code page.
    pub fn process() -> Page {
        if utf8() { Page::Utf8 } else { Page::Latin1 }
    }

    /// `bytes` as UTF-16, one unit per call of `f`. In UTF-8 an invalid sequence is U+FFFD.
    pub fn widen(self, bytes: &[u8], mut f: impl FnMut(u16)) {
        if self == Page::Latin1 {
            bytes.iter().for_each(|&b| f(cp1252::to_unicode(b)));
            return;
        }
        for chunk in bytes.utf8_chunks() {
            for c in chunk.valid().chars() {
                let mut w = [0u16; 2];
                c.encode_utf16(&mut w).iter().for_each(|&u| f(u));
            }
            if !chunk.invalid().is_empty() {
                f(0xFFFD);
            }
        }
    }

    /// UTF-16 units in this page, one byte per call of `f`: 1252 with its default character,
    /// or UTF-8 (a lone surrogate is U+FFFD).
    pub fn encode(self, units: impl Iterator<Item = u16>, mut f: impl FnMut(u8)) {
        if self == Page::Latin1 {
            units.for_each(|u| f(cp1252::from_unicode(u).unwrap_or(cp1252::DEFAULT_CHAR)));
            return;
        }
        for c in char::decode_utf16(units) {
            let mut b = [0u8; 4];
            c.unwrap_or(char::REPLACEMENT_CHARACTER).encode_utf8(&mut b).bytes().for_each(&mut f);
        }
    }

    /// How many bytes [`Page::encode`] makes of `units`.
    pub fn count(self, units: &[u16]) -> usize {
        let mut n = 0;
        self.encode(units.iter().copied(), |_| n += 1);
        n
    }

    /// The start of `units` that has at most `most` bytes, no character of it cut in two.
    pub fn start_of(self, units: &[u16], most: usize) -> &[u16] {
        if self == Page::Latin1 {
            return &units[..units.len().min(most)];
        }
        let (mut bytes, mut kept) = (0, 0);
        for c in char::decode_utf16(units.iter().copied()) {
            let c = c.unwrap_or(char::REPLACEMENT_CHARACTER);
            bytes += c.len_utf8();
            if bytes > most {
                break;
            }
            kept += c.len_utf16();
        }
        &units[..kept]
    }
}

/// Decode `n` ANSI bytes at `src`, one UTF-16 unit per call of `f`.
pub fn decode(src: u64, n: usize, f: impl FnMut(u16)) {
    widen(ptr::bytes(src, n), f)
}

/// [`Page::widen`] in the process's page.
pub fn widen(bytes: &[u8], f: impl FnMut(u16)) {
    Page::process().widen(bytes, f)
}

/// The UTF-16 units [`decode`] produces.
pub fn decode_len(src: u64, n: usize) -> usize {
    let mut k = 0;
    decode(src, n, |_| k += 1);
    k
}

/// [`Page::encode`] in the process's page.
pub fn encode(units: impl Iterator<Item = u16>, f: impl FnMut(u8)) {
    Page::process().encode(units, f)
}

/// How many of `units` there are in `room` bytes, no character cut in two.
pub fn fitting(units: &[u16], room: usize) -> usize {
    Page::process().start_of(units, room).len()
}

/// The bytes [`encode`] produces.
pub fn encode_len(units: impl Iterator<Item = u16>) -> usize {
    let mut k = 0;
    encode(units, |_| k += 1);
    k
}
