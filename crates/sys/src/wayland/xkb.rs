//! A keyboard's keymap and its modifiers, from the system's libxkbcommon
//! (D1649): what a key is, and which modifiers and locks are on.

use std::ffi::CStr;
use std::fs::File;
use std::os::fd::OwnedFd;
use std::os::unix::fs::FileExt;
use std::ptr::NonNull;

use xkbcommon_dl as ffi;
use xkbcommon_dl::{XkbCommon, keysyms, xkb_state_component};

use super::keyboard::{Kind, Modifier};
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

/// A keymap with the state the compositor gives it.
pub(super) struct Keymap {
    lib: &'static XkbCommon,
    map: NonNull<ffi::xkb_keymap>,
    state: NonNull<ffi::xkb_state>,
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
        Ok(Keymap { lib, map, state })
    }

    /// The compositor's modifiers and layout from now on.
    pub(super) fn update(&mut self, depressed: u32, latched: u32, locked: u32, group: u32) {
        // SAFETY: a live state, and masks of any value.
        unsafe { (self.lib.xkb_state_update_mask)(self.state.as_ptr(), depressed, latched, locked, 0, 0, group) };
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

    /// What key `raw`, an evdev code, is with the modifiers of now.
    pub(super) fn kind(&self, raw: u16) -> Kind {
        let code = u32::from(raw) + EVDEV;
        // SAFETY: a live state and any keycode; 0 for a key without a sym.
        let sym = unsafe { (self.lib.xkb_state_key_get_one_sym)(self.state.as_ptr(), code) };
        let modifier = match sym {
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

    /// Shift, Caps Lock, Num Lock, Control and the letter A.
    const MAP: &str = r#"xkb_keymap {
        xkb_keycodes { minimum = 8; maximum = 255;
            <LCTL> = 37; <AC01> = 38; <LFSH> = 50; <CAPS> = 66; <NMLK> = 77; };
        xkb_types {
            virtual_modifiers NumLock;
            type "ONE_LEVEL" { modifiers = none; level_name[Level1] = "Any"; };
            type "ALPHABETIC" { modifiers = Shift+Lock; map[Shift] = Level2; map[Lock] = Level2;
                level_name[Level1] = "Base"; level_name[Level2] = "Caps"; }; };
        xkb_compatibility { interpret.repeat = False; };
        xkb_symbols {
            key <LCTL> { type = "ONE_LEVEL", repeat = No, [ Control_L ] };
            key <AC01> { type = "ALPHABETIC", repeat = Yes, [ a, A ] };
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
    }
}
