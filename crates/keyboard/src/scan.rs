//! Set-1 scan codes from evdev key codes (D406).
//!
//! The table is minwine's own, from two public specifications: the Linux
//! input event codes (`linux/input-event-codes.h`), whose codes 1 to 88
//! were laid out after the PC/AT set-1 scan codes, and Microsoft's
//! "Keyboard Scan Code Specification" for the `e0`-prefixed keys. A scan
//! code here is the set-1 byte with `0xE000` added for an `e0` key and
//! `0xE100` for Pause's `e1` prefix.

/// The extended (`e0`) prefix.
pub const E0: u16 = 0xE000;
/// Pause's `e1 1d` prefix.
pub const E1: u16 = 0xE100;

/// The set-1 scan code of evdev key `code`, or `None` for a key that has
/// none (D406: not delivered, `restriction key-unmapped`).
pub fn from_evdev(code: u16) -> Option<u16> {
    Some(match code {
        // KEY_ESC (1) to KEY_KPDOT (83), KEY_102ND (86, the ISO key 0x56),
        // KEY_F11 (87) and KEY_F12 (88): the set-1 codes themselves. 84 is
        // unused and 85 (KEY_ZENKAKUHANKAKU) is not 0x55 in set 1.
        1..=83 | 86..=88 => code,
        89 => 0x73,       // KEY_RO
        92 => 0x79,       // KEY_HENKAN
        93 => 0x70,       // KEY_KATAKANAHIRAGANA
        94 => 0x7B,       // KEY_MUHENKAN
        96 => E0 | 0x1C,  // KEY_KPENTER
        97 => E0 | 0x1D,  // KEY_RIGHTCTRL
        98 => E0 | 0x35,  // KEY_KPSLASH
        99 => E0 | 0x37,  // KEY_SYSRQ (Print Screen)
        100 => E0 | 0x38, // KEY_RIGHTALT
        102 => E0 | 0x47, // KEY_HOME
        103 => E0 | 0x48, // KEY_UP
        104 => E0 | 0x49, // KEY_PAGEUP
        105 => E0 | 0x4B, // KEY_LEFT
        106 => E0 | 0x4D, // KEY_RIGHT
        107 => E0 | 0x4F, // KEY_END
        108 => E0 | 0x50, // KEY_DOWN
        109 => E0 | 0x51, // KEY_PAGEDOWN
        110 => E0 | 0x52, // KEY_INSERT
        111 => E0 | 0x53, // KEY_DELETE
        113 => E0 | 0x20, // KEY_MUTE
        114 => E0 | 0x2E, // KEY_VOLUMEDOWN
        115 => E0 | 0x30, // KEY_VOLUMEUP
        116 => E0 | 0x5E, // KEY_POWER
        117 => 0x59,      // KEY_KPEQUAL
        119 => E1 | 0x1D, // KEY_PAUSE
        121 => 0x7E,      // KEY_KPCOMMA
        124 => 0x7D,      // KEY_YEN
        125 => E0 | 0x5B, // KEY_LEFTMETA
        126 => E0 | 0x5C, // KEY_RIGHTMETA
        127 => E0 | 0x5D, // KEY_COMPOSE (the Menu key)
        128 => E0 | 0x68, // KEY_STOP (browser stop)
        140 => E0 | 0x21, // KEY_CALC
        142 => E0 | 0x5F, // KEY_SLEEP
        143 => E0 | 0x63, // KEY_WAKEUP
        150 => E0 | 0x32, // KEY_WWW
        155 => E0 | 0x6C, // KEY_MAIL
        156 => E0 | 0x66, // KEY_BOOKMARKS
        157 => E0 | 0x6B, // KEY_COMPUTER
        158 => E0 | 0x6A, // KEY_BACK
        159 => E0 | 0x69, // KEY_FORWARD
        163 => E0 | 0x19, // KEY_NEXTSONG
        164 => E0 | 0x22, // KEY_PLAYPAUSE
        165 => E0 | 0x10, // KEY_PREVIOUSSONG
        166 => E0 | 0x24, // KEY_STOPCD
        172 => E0 | 0x32, // KEY_HOMEPAGE
        173 => E0 | 0x67, // KEY_REFRESH
        // KEY_F13 (183) to KEY_F23 (193), KEY_F24 (194).
        183..=193 => 0x64 + (code - 183),
        194 => 0x76,
        217 => E0 | 0x65, // KEY_SEARCH
        226 => E0 | 0x6D, // KEY_MEDIA
        _ => return None,
    })
}

/// The scan code and extended bit a key message carries in its lParam for
/// scan code `sc` (D406): the low byte, and bit 24 for an `e0` key.
/// Windows reports Num Lock (plain 0x45) as extended and Pause (`e1 1d`)
/// as plain 0x45 (run r2 `kn-us 0x45`: "Pause | Num Lock").
pub fn lparam_scan(sc: u16) -> (u8, bool) {
    match sc {
        0x45 => (0x45, true),
        s if s == E1 | 0x1D => (0x45, false),
        s => (s as u8, s & 0xFF00 == E0),
    }
}

/// The set-1 scan code of the character key with USB HID usage `usage`
/// (SDL's scancode), for comparing SDL's keymap with the layout tables
/// (D407). Only the keys of the main block that type characters are here:
/// the letters, the digits, the punctuation keys and the ISO key, from the
/// USB HID usage tables and Microsoft's keyboard scan code specification.
pub fn from_hid(usage: u16) -> Option<u16> {
    // The letters A to Z (usages 4 to 29) in alphabetical order.
    const LETTERS: [u16; 26] = [
        0x1E, 0x30, 0x2E, 0x20, 0x12, 0x21, 0x22, 0x23, 0x17, 0x24, 0x25, 0x26, 0x32, 0x31, 0x18, 0x19, 0x10, 0x13,
        0x1F, 0x14, 0x16, 0x2F, 0x11, 0x2D, 0x15, 0x2C,
    ];
    Some(match usage {
        4..=29 => LETTERS[usize::from(usage - 4)],
        // 1 to 9, then 0 (usages 30 to 39).
        30..=39 => 0x02 + (usage - 30),
        45 => 0x0C,      // - and _
        46 => 0x0D,      // = and +
        47 => 0x1A,      // [ and {
        48 => 0x1B,      // ] and }
        49 | 50 => 0x2B, // \ and |, and the ISO keyboards' # key
        51 => 0x27,      // ; and :
        52 => 0x28,      // ' and "
        53 => 0x29,      // ` and ~
        54 => 0x33,      // , and <
        55 => 0x34,      // . and >
        56 => 0x35,      // / and ?
        100 => 0x56,     // the ISO key
        _ => return None,
    })
}

/// The USB HID usages [`from_hid`] knows, for asking SDL's keymap (the
/// ISO keyboards' # key, usage 50, is the same key as usage 49).
pub const HID_CHARACTER_KEYS: [u16; 48] = [
    4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24, 25, 26, 27, 28, 29, 30, 31, 32, 33,
    34, 35, 36, 37, 38, 39, 45, 46, 47, 48, 49, 51, 52, 53, 54, 55, 56, 100,
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn main_block_is_identity_and_extended_keys_are_prefixed() {
        assert_eq!(from_evdev(1), Some(0x01)); // Escape
        assert_eq!(from_evdev(30), Some(0x1E)); // A
        assert_eq!(from_evdev(86), Some(0x56)); // the ISO key
        assert_eq!(from_evdev(88), Some(0x58)); // F12
        assert_eq!(from_evdev(100), Some(0xE038)); // right Alt
        assert_eq!(from_evdev(105), Some(0xE04B)); // Left
        assert_eq!(from_evdev(119), Some(0xE11D)); // Pause
        assert_eq!(from_evdev(183), Some(0x64)); // F13
        assert_eq!(from_evdev(193), Some(0x6E)); // F23
        assert_eq!(from_evdev(194), Some(0x76)); // F24
        assert_eq!(from_evdev(0), None);
        assert_eq!(from_evdev(84), None);
        assert_eq!(from_evdev(240), None);
    }

    #[test]
    fn lparam_scan_codes() {
        assert_eq!(lparam_scan(0x1E), (0x1E, false));
        assert_eq!(lparam_scan(0xE04D), (0x4D, true));
        assert_eq!(lparam_scan(0x45), (0x45, true));
        assert_eq!(lparam_scan(0xE11D), (0x45, false));
    }
}
