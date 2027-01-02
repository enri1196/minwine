//! A keyboard's keymap and its modifiers, from the system's libxkbcommon
//! (D1649): what a key is and types, which modifiers and locks are on, and
//! the characters that name its layout.

use std::ffi::{CStr, CString};
use std::fs::File;
use std::os::fd::OwnedFd;
use std::os::unix::fs::FileExt;
use std::ptr::NonNull;

use xkbcommon_dl as ffi;
use xkbcommon_dl::{XkbCommon, XkbCommonCompose, keysyms, xkb_state_component};

use super::keyboard::{Keys, Kind, Modifier, Typed};
use crate::window::Mods;

/// XKB's keycodes are evdev's and this.
const EVDEV: u32 = 8;

fn library() -> Result<&'static XkbCommon, String> {
    ffi::xkbcommon_option().ok_or_else(|| "own windows: libxkbcommon could not be loaded".into())
}

/// Whether there is a libxkbcommon.
pub(super) fn available() -> Result<(), String> {
    library().map(|_| ())
}

/// The character keys: their USB HID usages and evdev codes, in the order of
/// the usages (`keyboard::scan::HID_CHARACTER_KEYS`; `sys` stays independent
/// of it).
const CHARACTER_KEYS: [(u16, u16); 48] = {
    const LETTERS: [u16; 26] =
        [30, 48, 46, 32, 18, 33, 34, 35, 23, 36, 37, 38, 50, 49, 24, 25, 16, 19, 31, 20, 22, 47, 17, 45, 21, 44];
    // Minus, equals, the brackets and the backslash; the semicolon, the
    // apostrophe, the grave accent, the comma, the period and the slash; the
    // ISO key.
    const REST: [(u16, u16); 12] = [
        (45, 12),
        (46, 13),
        (47, 26),
        (48, 27),
        (49, 43),
        (51, 39),
        (52, 40),
        (53, 41),
        (54, 51),
        (55, 52),
        (56, 53),
        (100, 86),
    ];
    let mut keys = [(0, 0); 48];
    let mut i = 0;
    while i < 48 {
        keys[i] = match i {
            0..26 => (4 + i as u16, LETTERS[i]),
            // 1 to 9, then 0.
            26..36 => (4 + i as u16, i as u16 - 24),
            _ => REST[i - 36],
        };
        i += 1;
    }
    keys
};

/// Each character key's HID usage and its characters at no modifier, Shift
/// and AltGr: [`crate::window::WindowEvent::Keymap`].
pub(super) type Characters = Vec<(u16, [Option<char>; 3])>;

/// The compose sequences of the session's locale.
struct Compose {
    lib: &'static XkbCommonCompose,
    state: NonNull<ffi::xkb_compose_state>,
}

impl Compose {
    fn open() -> Result<Compose, String> {
        let base = library()?;
        let lib = ffi::xkbcommon_compose_option().ok_or("own windows: this libxkbcommon has no compose")?;
        let set = |name| std::env::var(name).ok().filter(|v| !v.is_empty());
        let locale = set("LC_ALL").or_else(|| set("LC_CTYPE")).or_else(|| set("LANG")).unwrap_or_else(|| "C".into());
        let none = || format!("own windows: no compose table for the locale {locale}: dead keys type nothing");
        let name = CString::new(locale.clone()).map_err(|_| none())?;
        // SAFETY: no pointers; it may answer null.
        let context = unsafe { (base.xkb_context_new)(ffi::xkb_context_flags::XKB_CONTEXT_NO_FLAGS) };
        let context = NonNull::new(context).ok_or_else(none)?;
        let flags = ffi::xkb_compose_compile_flags::XKB_COMPOSE_COMPILE_NO_FLAGS;
        // SAFETY: a live context and a string that ends with NUL.
        let table = unsafe { (lib.xkb_compose_table_new_from_locale)(context.as_ptr(), name.as_ptr(), flags) };
        // SAFETY: the reference made above; the table has its own.
        unsafe { (base.xkb_context_unref)(context.as_ptr()) };
        let table = NonNull::new(table).ok_or_else(none)?;
        let flags = ffi::xkb_compose_state_flags::XKB_COMPOSE_STATE_NO_FLAGS;
        // SAFETY: a live table.
        let state = unsafe { (lib.xkb_compose_state_new)(table.as_ptr(), flags) };
        // SAFETY: the reference made above; the state has its own.
        unsafe { (lib.xkb_compose_table_unref)(table.as_ptr()) };
        Ok(Compose { lib, state: NonNull::new(state).ok_or_else(none)? })
    }

    fn feed(&mut self, sym: u32) -> Typed {
        // SAFETY: a live state and any keysym.
        let fed = unsafe { (self.lib.xkb_compose_state_feed)(self.state.as_ptr(), sym) };
        if fed == ffi::xkb_compose_feed_result::XKB_COMPOSE_FEED_IGNORED {
            // A modifier.
            return Typed::Own;
        }
        // SAFETY: a live state.
        match unsafe { (self.lib.xkb_compose_state_get_status)(self.state.as_ptr()) } {
            ffi::xkb_compose_status::XKB_COMPOSE_NOTHING => Typed::Own,
            ffi::xkb_compose_status::XKB_COMPOSE_COMPOSED => {
                let mut b = [0u8; 256];
                // SAFETY: a live state and a buffer with its length; the
                // library ends the text with NUL and answers its length.
                let n = unsafe {
                    (self.lib.xkb_compose_state_get_utf8)(self.state.as_ptr(), b.as_mut_ptr().cast(), b.len())
                };
                let text = usize::try_from(n).ok().and_then(|n| b.get(..n)).and_then(|b| str::from_utf8(b).ok());
                text.filter(|t| !t.is_empty()).map_or(Typed::Nothing, |t| Typed::Composed(t.into()))
            }
            _ => Typed::Nothing,
        }
    }

    fn reset(&mut self) {
        // SAFETY: a live state.
        unsafe { (self.lib.xkb_compose_state_reset)(self.state.as_ptr()) };
    }
}

impl Drop for Compose {
    fn drop(&mut self) {
        // SAFETY: this value's own reference, used no more.
        unsafe { (self.lib.xkb_compose_state_unref)(self.state.as_ptr()) };
    }
}

/// A keymap with the state the compositor gives it.
pub(super) struct Keymap {
    lib: &'static XkbCommon,
    map: NonNull<ffi::xkb_keymap>,
    state: NonNull<ffi::xkb_state>,
    group: u32,
    /// Read when the first key comes that can begin a sequence: the tables
    /// are large.
    compose: Option<Result<Compose, String>>,
}

impl std::fmt::Debug for Keymap {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Keymap")
    }
}

impl Keymap {
    /// The keymap in the first `size` bytes of `fd`, as text with a NUL at
    /// its end.
    pub(super) fn read(fd: OwnedFd, size: u32) -> Result<Keymap, String> {
        let mut text = vec![0; size as usize];
        File::from(fd).read_exact_at(&mut text, 0).map_err(|e| format!("own windows: the keymap: {e}"))?;
        text.truncate(text.iter().position(|b| *b == 0).unwrap_or(text.len()));
        Keymap::new(&text)
    }

    pub(super) fn new(text: &[u8]) -> Result<Keymap, String> {
        let lib = library()?;
        // SAFETY: no pointers; it may answer null.
        let context = unsafe { (lib.xkb_context_new)(ffi::xkb_context_flags::XKB_CONTEXT_NO_DEFAULT_INCLUDES) };
        let context = NonNull::new(context).ok_or("own windows: no xkb context")?;
        // SAFETY: a live context, and `text` with its length; the library
        // keeps no reference to it.
        let map = unsafe {
            (lib.xkb_keymap_new_from_buffer)(
                context.as_ptr(),
                text.as_ptr().cast(),
                text.len(),
                ffi::xkb_keymap_format::XKB_KEYMAP_FORMAT_TEXT_V1,
                ffi::xkb_keymap_compile_flags::XKB_KEYMAP_COMPILE_NO_FLAGS,
            )
        };
        // SAFETY: the reference made above; a keymap has its own.
        unsafe { (lib.xkb_context_unref)(context.as_ptr()) };
        let map = NonNull::new(map).ok_or("own windows: libxkbcommon cannot read the compositor's keymap")?;
        // SAFETY: a live keymap; the state has its own reference to it.
        let state = unsafe { (lib.xkb_state_new)(map.as_ptr()) };
        let Some(state) = NonNull::new(state) else {
            // SAFETY: the reference made above.
            unsafe { (lib.xkb_keymap_unref)(map.as_ptr()) };
            return Err("own windows: no xkb state".into());
        };
        Ok(Keymap { lib, map, state, group: 0, compose: None })
    }

    /// The compositor's modifiers and layout from now on. A sequence does not
    /// go on in another layout.
    pub(super) fn update(&mut self, depressed: u32, latched: u32, locked: u32, group: u32) {
        // SAFETY: a live state, and masks of any value.
        unsafe { (self.lib.xkb_state_update_mask)(self.state.as_ptr(), depressed, latched, locked, 0, 0, group) };
        if std::mem::replace(&mut self.group, group) != group {
            self.reset();
        }
    }

    /// A sequence that was begun is forgotten.
    pub(super) fn reset(&mut self) {
        if let Some(Ok(c)) = &mut self.compose {
            c.reset();
        }
    }

    /// Why there are no compose sequences, once after it was found.
    pub(super) fn compose_error(&mut self) -> Option<String> {
        self.compose.as_mut()?.as_mut().err().map(std::mem::take).filter(|e| !e.is_empty())
    }

    /// The keysym of key `raw` at `level` of the current layout; the plain
    /// one when it has no such level.
    fn sym_at(&self, raw: u16, level: u32) -> u32 {
        let code = u32::from(raw) + EVDEV;
        // SAFETY: a live state and any keycode.
        let layout = unsafe { (self.lib.xkb_state_key_get_layout)(self.state.as_ptr(), code) };
        // SAFETY: a live keymap, any keycode and any layout.
        let levels = unsafe { (self.lib.xkb_keymap_num_levels_for_key)(self.map.as_ptr(), code, layout) };
        let level = if level < levels { level } else { 0 };
        let mut syms = std::ptr::null();
        // SAFETY: as above, and a pointer for the answer.
        let n =
            unsafe { (self.lib.xkb_keymap_key_get_syms_by_level)(self.map.as_ptr(), code, layout, level, &mut syms) };
        if n != 1 {
            return keysyms::NoSymbol;
        }
        // SAFETY: the answer has `n` keysyms, which live with the keymap.
        unsafe { *syms }
    }

    /// The character of `sym`, if it is one; a dead key has none.
    fn character(&self, sym: u32) -> Option<char> {
        // SAFETY: any keysym.
        char::from_u32(unsafe { (self.lib.xkb_keysym_to_utf32)(sym) }).filter(|c| *c != '\0')
    }

    /// What the character keys type in the current layout.
    pub(super) fn characters(&self) -> Characters {
        let at = |raw| [0, 1, 2].map(|level| self.character(self.sym_at(raw, level)));
        CHARACTER_KEYS.iter().map(|&(usage, raw)| (usage, at(raw))).collect()
    }

    /// The keysym of key `raw` with the modifiers of now; 0 for none.
    fn sym(&self, raw: u16) -> u32 {
        // SAFETY: a live state and any keycode.
        unsafe { (self.lib.xkb_state_key_get_one_sym)(self.state.as_ptr(), u32::from(raw) + EVDEV) }
    }

    /// Modifier `name` is locked, or else held; latched is both.
    fn active(&self, name: &CStr, locked: bool) -> bool {
        let of = if locked {
            xkb_state_component::XKB_STATE_MODS_LOCKED
        } else {
            xkb_state_component::XKB_STATE_MODS_DEPRESSED
        } | xkb_state_component::XKB_STATE_MODS_LATCHED;
        // SAFETY: a live state and a string that ends with NUL; -1 for a
        // modifier the keymap does not have.
        unsafe { (self.lib.xkb_state_mod_name_is_active)(self.state.as_ptr(), name.as_ptr(), of) == 1 }
    }

    /// Shift as it is held, and the locks. Wayland tells of no scroll lock.
    pub(super) fn mods(&self) -> Mods {
        Mods {
            shift: self.active(c"Shift", false),
            caps: self.active(c"Lock", true),
            // The real modifier that every keymap gives Num Lock.
            num: self.active(c"Mod2", true),
            scroll: false,
        }
    }
}

/// The keys by their evdev codes.
impl Keys for Keymap {
    fn kind(&self, raw: u16) -> Kind {
        let code = u32::from(raw) + EVDEV;
        let modifier = match self.sym(raw) {
            keysyms::Shift_L | keysyms::Shift_R => Some(Modifier::Shift),
            keysyms::Control_L..=keysyms::Control_R
            | keysyms::Meta_L..=keysyms::Hyper_R
            | keysyms::ISO_Level3_Shift
            | keysyms::ISO_Level5_Shift
            | keysyms::Mode_switch => Some(Modifier::Other),
            _ => None,
        };
        // SAFETY: a live keymap and any keycode.
        let repeats = unsafe { (self.lib.xkb_keymap_key_repeats)(self.map.as_ptr(), code) } != 0;
        Kind { modifier, repeats }
    }

    fn typed(&mut self, raw: u16) -> Typed {
        let sym = self.sym(raw);
        // A sequence begins with a dead key or Compose, or is one key that
        // types more than one character, which has a Unicode keysym.
        let begins = matches!(sym, 0xFE50..=0xFE93 | keysyms::Multi_key | 0x0100_0000..);
        if self.compose.is_none() && begins {
            self.compose = Some(Compose::open());
        }
        match &mut self.compose {
            Some(Ok(c)) => c.feed(sym),
            _ => Typed::Own,
        }
    }

    fn text(&self, raw: u16) -> Option<String> {
        if self.active(c"Control", false) || self.active(c"Mod1", false) {
            return None;
        }
        self.character(self.sym(raw)).filter(|c| !c.is_control()).map(String::from)
    }
}

/// Without a keymap a key types nothing and does not repeat.
impl Keys for Option<Keymap> {
    fn kind(&self, raw: u16) -> Kind {
        self.as_ref().map(|m| m.kind(raw)).unwrap_or_default()
    }

    fn typed(&mut self, raw: u16) -> Typed {
        self.as_mut().map_or(Typed::Nothing, |m| m.typed(raw))
    }

    fn text(&self, raw: u16) -> Option<String> {
        self.as_ref()?.text(raw)
    }
}

impl Drop for Keymap {
    fn drop(&mut self) {
        // SAFETY: this value's own reference, used no more.
        unsafe { (self.lib.xkb_state_unref)(self.state.as_ptr()) };
        // SAFETY: as above.
        unsafe { (self.lib.xkb_keymap_unref)(self.map.as_ptr()) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// As `scan::HID_CHARACTER_KEYS` of the keyboard crate has them: their
    /// set-1 scan codes are their evdev codes.
    #[test]
    fn the_character_keys_are_all_there() {
        let usages: Vec<u16> = CHARACTER_KEYS.iter().map(|k| k.0).collect();
        assert_eq!(usages, (4..=39).chain(45..=49).chain(51..=56).chain([100]).collect::<Vec<u16>>());
        let mut codes: Vec<u16> = CHARACTER_KEYS.iter().map(|k| k.1).collect();
        codes.sort();
        assert_eq!(codes, (2..=13).chain(16..=27).chain(30..=41).chain(43..=53).chain([86]).collect::<Vec<u16>>());
    }

    /// Shift, Caps Lock, Num Lock, Control, the letter A, and an E with a
    /// euro sign and a dead key in a second layout.
    const MAP: &str = r#"xkb_keymap {
        xkb_keycodes { minimum = 8; maximum = 255;
            <AD03> = 26; <LCTL> = 37; <AC01> = 38; <LFSH> = 50; <CAPS> = 66; <NMLK> = 77; };
        xkb_types {
            type "ONE_LEVEL" { modifiers = none; level_name[Level1] = "Any"; };
            type "ALPHABETIC" { modifiers = Shift+Lock; map[Shift] = Level2; map[Lock] = Level2;
                level_name[Level1] = "Base"; level_name[Level2] = "Caps"; };
            type "THREE_LEVEL" { modifiers = Shift+Mod5; map[Shift] = Level2; map[Mod5] = Level3;
                level_name[Level1] = "Base"; level_name[Level2] = "Shift"; level_name[Level3] = "AltGr"; }; };
        xkb_compatibility { interpret.repeat = False; };
        xkb_symbols {
            key <LCTL> { type = "ONE_LEVEL", repeat = No, [ Control_L ] };
            key <AC01> { type = "ALPHABETIC", repeat = Yes, [ a, A ] };
            key <AD03> { type[Group1] = "THREE_LEVEL", repeat = Yes, symbols[Group1] = [ e, E, EuroSign ],
                type[Group2] = "ALPHABETIC", symbols[Group2] = [ dead_acute, dead_grave ] };
            key <LFSH> { type = "ONE_LEVEL", repeat = No, [ Shift_L ] };
            key <CAPS> { type = "ONE_LEVEL", repeat = No, [ Caps_Lock ] };
            key <NMLK> { type = "ONE_LEVEL", repeat = No, [ Num_Lock ] };
            modifier_map Shift { <LFSH> }; modifier_map Lock { <CAPS> };
            modifier_map Control { <LCTL> }; modifier_map Mod2 { <NMLK> }; };
    };"#;

    #[test]
    fn a_keymap_names_its_keys_and_locks() {
        // As with libwayland: a machine without the library has no windows.
        if available().is_err() {
            return;
        }
        let mut m = Keymap::new(MAP.as_bytes()).unwrap();
        assert_eq!(m.kind(30), Kind { modifier: None, repeats: true }, "A");
        assert_eq!(m.kind(42), Kind { modifier: Some(Modifier::Shift), repeats: false });
        assert_eq!(m.kind(29), Kind { modifier: Some(Modifier::Other), repeats: false }, "Control");
        assert_eq!(m.kind(58), Kind { modifier: None, repeats: false }, "a lock is no modifier that is held");
        assert_eq!(m.kind(u16::MAX), Kind::default());
        assert_eq!(m.mods(), Mods::default());
        // Shift, Lock and Mod2 are the bits 0, 1 and 4.
        m.update(1, 0, 0x12, 0);
        assert_eq!(m.mods(), Mods { shift: true, caps: true, num: true, scroll: false });
        m.update(0x12, 0, 1, 0);
        assert_eq!(m.mods(), Mods::default(), "a lock key that is only held, and a locked Shift");
        assert!(Keymap::new(b"no keymap").is_err());

        let of = |m: &Keymap, usage: u16| m.characters().iter().find(|c| c.0 == usage).unwrap().1;
        assert_eq!(of(&m, 4), [Some('a'), Some('A'), Some('a')], "no third level: the plain one");
        assert_eq!(of(&m, 8), [Some('e'), Some('E'), Some('€')]);
        assert_eq!(of(&m, 5), [None; 3], "no B");
        assert_eq!((m.text(18).as_deref(), m.text(29)), (Some("E"), None));
        m.update(0x80, 0, 0, 0);
        assert_eq!(m.text(18).as_deref(), Some("€"));
        m.update(4, 0, 0, 0);
        assert_eq!(m.text(18), None, "with Ctrl");
        m.update(0, 0, 0, 1);
        assert_eq!(of(&m, 8), [None; 3], "a dead key");
        assert_eq!(of(&m, 4), [Some('a'), Some('A'), Some('a')], "its only layout");
        assert_eq!(m.text(18), None);
    }
}
