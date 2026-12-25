//! `msctls_hotkey32`'s rules (D1223): which modifiers a key gets, what a key
//! does and the text shown.

pub const HOTKEYF_SHIFT: u8 = 0x1;
pub const HOTKEYF_CONTROL: u8 = 0x2;
pub const HOTKEYF_ALT: u8 = 0x4;
pub const HOTKEYF_EXT: u8 = 0x8;

/// The modifiers a rule is about.
const KEYS: u8 = HOTKEYF_SHIFT | HOTKEYF_CONTROL | HOTKEYF_ALT;

/// The `HKCOMB_*` bit of a combination of modifiers.
fn combination(mods: u8) -> u32 {
    match mods & KEYS {
        0 => 0x1,
        HOTKEYF_SHIFT => 0x2,
        HOTKEYF_CONTROL => 0x4,
        HOTKEYF_ALT => 0x8,
        0x3 => 0x10,
        0x5 => 0x20,
        0x6 => 0x40,
        _ => 0x80,
    }
}

/// The modifiers that come of `mods` under HKM_SETRULES' `invalid`
/// combinations: an invalid one gets `default` as well (Learn), and the
/// result counts as valid.
pub fn ruled(mods: u8, invalid: u32, default: u8) -> u8 {
    if invalid & combination(mods) != 0 { mods | default } else { mods }
}

/// What a key does in the control.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Press {
    /// Shift, Control or Alt: its `HOTKEYF_*`.
    Modifier(u8),
    /// ENTER, TAB, SPACE, DEL, ESC and BACKSPACE are DefWindowProc's
    /// (Learn).
    Passed,
    /// Any other key is the hot key.
    Key,
}

pub fn press(vk: u8) -> Press {
    match vk {
        0x10 | 0xA0 | 0xA1 => Press::Modifier(HOTKEYF_SHIFT),
        0x11 | 0xA2 | 0xA3 => Press::Modifier(HOTKEYF_CONTROL),
        0x12 | 0xA4 | 0xA5 => Press::Modifier(HOTKEYF_ALT),
        0x0D | 0x09 | 0x20 | 0x2E | 0x1B | 0x08 => Press::Passed,
        _ => Press::Key,
    }
}

/// The hot key (HKM_GETHOTKEY's value) once a modifier went up with `held`
/// left: one that has its key stays; without one the modifiers still held
/// show, under the rules, and none leaves no hot key.
pub fn released(key: u16, held: u8, invalid: u32, default: u8) -> u16 {
    if key & 0xFF != 0 {
        key
    } else if held == 0 {
        0
    } else {
        u16::from(ruled(held, invalid, default)) << 8
    }
}

/// The text's longest length, for a key's name of at most [`NAME`] units.
pub const TEXT: usize = NAME + 21;
pub const NAME: usize = 40;

/// The text for `mods` and the key named `name` (empty while there is only
/// a modifier) into `out`; its length. "None" without either. The words and
/// their order are inferred.
pub fn text(mods: u8, name: &[u16], out: &mut [u16; TEXT]) -> usize {
    let mut n = 0;
    let mut put = |u: u16| {
        out[n] = u;
        n += 1;
    };
    for (bit, word) in [(HOTKEYF_CONTROL, "Ctrl + "), (HOTKEYF_SHIFT, "Shift + "), (HOTKEYF_ALT, "Alt + ")] {
        if mods & bit != 0 {
            word.bytes().for_each(|b| put(b.into()));
        }
    }
    if mods & KEYS == 0 && name.is_empty() {
        "None".bytes().for_each(|b| put(b.into()));
    }
    name.iter().take(NAME).for_each(|&u| put(u));
    n
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;
    use std::{string::String, vec::Vec};

    #[test]
    fn an_invalid_combination_gets_the_default_keys() {
        // HKCOMB_NONE | HKCOMB_S with HOTKEYF_ALT.
        let ruled = |mods| ruled(mods, 0x3, HOTKEYF_ALT);
        assert_eq!((ruled(0), ruled(1), ruled(2), ruled(3)), (4, 5, 2, 3));
        // The extended-key flag is no modifier.
        assert_eq!(ruled(HOTKEYF_EXT), HOTKEYF_EXT | HOTKEYF_ALT);
        let bits: Vec<u32> = (0..8).map(combination).collect();
        assert_eq!(bits, [0x1, 0x2, 0x4, 0x10, 0x8, 0x20, 0x40, 0x80]);
    }

    #[test]
    fn a_modifier_alone_goes_with_its_key() {
        assert_eq!(released(0x0241, 0, 0, 0), 0x0241);
        assert_eq!((released(0x0600, 4, 0, 0), released(0x0400, 0, 0, 0)), (0x0400, 0));
        assert_eq!(released(0x0600, 4, 0x8, 2), 0x0600);
    }

    #[test]
    fn keys_do_what_learn_says() {
        assert_eq!((press(0xA3), press(0x12)), (Press::Modifier(2), Press::Modifier(4)));
        assert!([0x0D, 0x09, 0x20, 0x2E, 0x1B, 0x08].iter().all(|&vk| press(vk) == Press::Passed));
        assert_eq!((press(0x41), press(0x70), press(0x25)), (Press::Key, Press::Key, Press::Key));
    }

    #[test]
    fn the_text_names_the_modifiers_first() {
        let shown = |mods, name: &str| {
            let mut out = [0; TEXT];
            let n = text(mods, &name.encode_utf16().collect::<Vec<_>>(), &mut out);
            String::from_utf16(&out[..n]).unwrap()
        };
        assert_eq!(shown(7, "F5"), "Ctrl + Shift + Alt + F5");
        assert_eq!((shown(0, ""), shown(HOTKEYF_EXT, "")), ("None".into(), "None".into()));
        assert_eq!((shown(4, ""), shown(HOTKEYF_EXT, "Home")), ("Alt + ".into(), "Home".into()));
        assert_eq!(shown(7, &"x".repeat(200)).len(), 21 + NAME);
    }
}
