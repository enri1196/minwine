//! Which Windows layout the compositor's keymap is (D407, D413).
//!
//! SDL reports the compositor's xkb keymap per USB HID usage: the keycode a
//! key gives at no modifier, with Shift and with AltGr (SDL's
//! `SDL_KMOD_MODE`, xkb's level 3). A character keycode is its Unicode code
//! point; any other has bit 30 set. SDL reports a dead key with the US
//! character of its key (its keysym has no code point, so SDL falls back
//! to its default keymap), and a level the key lacks with a lower level's
//! keycode.

use crate::layout::{Layout, Out};
use crate::scan::from_hid;
use crate::tables::LAYOUTS;

/// One character key of SDL's keymap: its USB HID usage and its keycodes
/// at no modifier, Shift and AltGr.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Entry {
    pub hid: u16,
    pub keys: [u32; 3],
}

/// The ISO key, compared for the score only: xkb's `pc` symbols give it
/// `<` and `>` under every layout, US's Windows table `\` and `|` (D413).
const ISO: u16 = 0x56;

/// A keycode's character, or `None` for a key without one.
fn ch(k: u32) -> Option<u32> {
    (k != 0 && k & 0x4000_0000 == 0).then_some(k)
}

/// A table result's character, if it is one (not a dead key, not two).
fn table_ch(o: Out) -> Option<u32> {
    (o.rc == 1).then_some(u32::from(o.units[0]))
}

/// The layout's verdict on SDL's keymap: `None` when a plain or Shift
/// character disagrees, else its score (AltGr agreements and the ISO key's).
fn score(l: &Layout, entries: &[Entry]) -> Option<u32> {
    let mut score = 0;
    let mut seen = 0;
    for e in entries {
        let Some(sc) = from_hid(e.hid) else { continue };
        seen += 1;
        let vk = l.vk_of_scan(sc, false, false);
        let [plain, shift, altgr] = e.keys.map(ch);
        // AltGr on a key without level 3 is SDL's fallback to the plain key.
        let altgr = altgr.filter(|a| Some(*a) != plain);
        for (col, sdl) in [(0, plain), (1, shift)] {
            let o = l.out(vk, col);
            if o.rc == -1 {
                continue; // a dead key: SDL shows the US character
            }
            let Some(t) = table_ch(o) else { continue };
            if sc == ISO {
                score += u32::from(sdl == Some(t));
            } else if sdl != Some(t) {
                return None;
            }
        }
        let o = l.out(vk, 5);
        if o.rc != -1 && table_ch(o) == altgr {
            score += 1;
        }
    }
    (seen > 0).then_some(score)
}

/// The thread-independent layout the keymap selects: a table, or US's
/// virtual keys with the letters moved for an unknown layout.
#[derive(Clone, Copy, Debug)]
pub struct Keymap {
    pub layout: &'static Layout,
    /// For an unknown layout (D407): the letter virtual key of each plain
    /// scan code whose key types that letter, 0 to keep US's.
    pub letters: Option<[u8; 0x59]>,
    /// For an unknown layout (D419): a character key has a level-3 (AltGr)
    /// character other than its plain one.
    pub level3: bool,
}

impl Keymap {
    /// US, the layout before the compositor's keymap is known.
    pub fn us() -> Keymap {
        Keymap { layout: &LAYOUTS[0], letters: None, level3: false }
    }

    /// Is the layout one minwine has no table for?
    pub fn unknown(&self) -> bool {
        self.letters.is_some()
    }

    /// Does the right Alt act as AltGr (D406's fake Ctrl)? A table says so
    /// by its characters; an unknown layout by SDL's level 3 (D419).
    pub fn altgr(&self) -> bool {
        if self.unknown() { self.level3 } else { self.layout.altgr() }
    }

    /// The virtual key of scan code `sc` ([`Layout::vk_of_scan`]), with an
    /// unknown layout's letters.
    pub fn vk_of_scan(&self, sc: u16, num_lock: bool, shift: bool) -> u8 {
        if let Some(l) = &self.letters
            && let Some(&v) = l.get(usize::from(sc))
            && v != 0
        {
            return v;
        }
        self.layout.vk_of_scan(sc, num_lock, shift)
    }
}

/// The layout SDL's keymap `entries` is (D407, D413): the table whose
/// plain and Shift characters all agree, the highest score winning and
/// then the order US, US-International, Italian; else an unknown layout.
pub fn matching(entries: &[Entry]) -> Keymap {
    let mut best: Option<(&'static Layout, u32)> = None;
    for l in LAYOUTS.iter() {
        if let Some(s) = score(l, entries)
            && best.is_none_or(|(_, b)| s > b)
        {
            best = Some((l, s));
        }
    }
    if let Some((layout, _)) = best {
        return Keymap { layout, letters: None, level3: false };
    }
    let mut letters = [0u8; 0x59];
    let mut level3 = false;
    for e in entries {
        // AltGr equal to plain is SDL's fallback for a key without level 3.
        if let Some(a) = ch(e.keys[2])
            && Some(a) != ch(e.keys[0])
        {
            level3 = true;
        }
        let (Some(sc), Some(c)) = (from_hid(e.hid), ch(e.keys[0])) else { continue };
        if let Ok(c) = u8::try_from(c)
            && c.is_ascii_alphabetic()
        {
            letters[usize::from(sc)] = c.to_ascii_uppercase();
        }
    }
    Keymap { layout: &LAYOUTS[0], letters: Some(letters), level3 }
}
