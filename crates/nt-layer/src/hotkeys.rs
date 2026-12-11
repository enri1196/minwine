//! Hot keys (D798): what `RegisterHotKey` and `UnregisterHotKey` record.
//!
//! A hot key is kept for the thread that registered it, with its window
//! (or none), id, modifiers and virtual key, and a keystroke can be held by
//! one hot key only (Learn: `ERROR_HOTKEY_ALREADY_REGISTERED`). On Windows
//! the keystroke is then the system's: pressed anywhere it posts
//! `WM_HOTKEY`. minwine takes no keystroke from the desktop: the user
//! decided (D803) that a hot key fires only while a window of the process
//! has the keyboard focus, from the key events the compositor gives that
//! window, and that the keyboard is never grabbed (`limit
//! hotkey-delivery`). Registrations are the process's own, so another
//! process's hot key does not collide (`limit hotkey-system-wide`).

/// `MOD_ALT`, `MOD_CONTROL`, `MOD_SHIFT`, `MOD_WIN`, `MOD_NOREPEAT`.
pub const MOD_ALT: u32 = 0x0001;
pub const MOD_CONTROL: u32 = 0x0002;
pub const MOD_SHIFT: u32 = 0x0004;
pub const MOD_WIN: u32 = 0x0008;
pub const MOD_NOREPEAT: u32 = 0x4000;
const MOD_KEYS: u32 = MOD_ALT | MOD_CONTROL | MOD_SHIFT | MOD_WIN;

/// `ERROR_INVALID_FLAGS`, `ERROR_HOTKEY_ALREADY_REGISTERED`,
/// `ERROR_HOTKEY_NOT_REGISTERED`.
pub const ERROR_INVALID_FLAGS: u32 = 1004;
pub const ERROR_HOTKEY_ALREADY_REGISTERED: u32 = 1409;
pub const ERROR_HOTKEY_NOT_REGISTERED: u32 = 1419;

/// One registration.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HotKey {
    pub tid: u32,
    pub hwnd: u64,
    pub id: i32,
    pub modifiers: u32,
    pub vk: u32,
}

/// The process's hot keys, oldest first.
#[derive(Debug, Default)]
pub struct HotKeys {
    list: Vec<HotKey>,
}

impl HotKeys {
    /// `RegisterHotKey` for thread `tid`. A modifier outside `MOD_ALT`,
    /// `MOD_CONTROL`, `MOD_SHIFT`, `MOD_WIN` and `MOD_NOREPEAT` is
    /// `ERROR_INVALID_FLAGS` (inferred). The keystroke (the four modifier
    /// keys and the virtual key; `MOD_NOREPEAT` is not part of it) held by
    /// another registration is `ERROR_HOTKEY_ALREADY_REGISTERED` (Learn).
    /// A registration of the same window and id is kept along with the new
    /// one (Learn). `alive` says whether a window still exists: one
    /// destroyed lost its hot keys (inferred: Windows drops a window's hot
    /// keys with it).
    pub fn register(
        &mut self,
        tid: u32,
        hwnd: u64,
        id: i32,
        modifiers: u32,
        vk: u32,
        alive: impl Fn(u64) -> bool,
    ) -> Result<(), u32> {
        if modifiers & !(MOD_KEYS | MOD_NOREPEAT) != 0 {
            return Err(ERROR_INVALID_FLAGS);
        }
        self.list.retain(|h| h.hwnd == 0 || alive(h.hwnd));
        if self.list.iter().any(|h| h.modifiers & MOD_KEYS == modifiers & MOD_KEYS && h.vk == vk) {
            return Err(ERROR_HOTKEY_ALREADY_REGISTERED);
        }
        self.list.push(HotKey { tid, hwnd, id, modifiers, vk });
        Ok(())
    }

    /// `UnregisterHotKey` for thread `tid`: the newest registration of the
    /// window and id (with no window, the thread's own), else
    /// `ERROR_HOTKEY_NOT_REGISTERED` (inferred).
    pub fn unregister(&mut self, tid: u32, hwnd: u64, id: i32) -> Result<(), u32> {
        let i = self
            .list
            .iter()
            .rposition(|h| h.hwnd == hwnd && h.id == id && (hwnd != 0 || h.tid == tid))
            .ok_or(ERROR_HOTKEY_NOT_REGISTERED)?;
        self.list.remove(i);
        Ok(())
    }

    /// A thread has ended: its hot keys go (inferred, as its windows do).
    pub fn end_thread(&mut self, tid: u32) {
        self.list.retain(|h| h.tid != tid);
    }

    /// The hot key a key-down of `vk` fires, with `down` telling which
    /// virtual keys are down now (D803): the one whose modifiers are
    /// exactly the Alt, Ctrl, Shift and Windows keys down (either Windows
    /// key for `MOD_WIN`). A repeat (`repeat`) fires a hot key registered
    /// without `MOD_NOREPEAT` only (Learn, `MOD_NOREPEAT`).
    pub fn fired(&self, vk: u8, repeat: bool, down: impl Fn(u8) -> bool) -> Option<HotKey> {
        const VK_SHIFT: u8 = 0x10;
        const VK_CONTROL: u8 = 0x11;
        const VK_MENU: u8 = 0x12;
        const VK_LWIN: u8 = 0x5B;
        const VK_RWIN: u8 = 0x5C;
        let mut modifiers = 0;
        for (key, bit) in [(VK_MENU, MOD_ALT), (VK_CONTROL, MOD_CONTROL), (VK_SHIFT, MOD_SHIFT)] {
            if down(key) {
                modifiers |= bit;
            }
        }
        if down(VK_LWIN) || down(VK_RWIN) {
            modifiers |= MOD_WIN;
        }
        self.list
            .iter()
            .find(|h| {
                h.vk == u32::from(vk)
                    && h.modifiers & MOD_KEYS == modifiers
                    && !(repeat && h.modifiers & MOD_NOREPEAT != 0)
            })
            .copied()
    }

    /// The registrations, oldest first.
    pub fn list(&self) -> &[HotKey] {
        &self.list
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const VK_F10: u32 = 0x79;

    #[test]
    fn keystrokes_are_held_once() {
        let mut k = HotKeys::default();
        let alive = |_| true;
        assert_eq!(k.register(1, 0x10, 7, MOD_CONTROL | MOD_NOREPEAT, VK_F10, alive), Ok(()));
        // The same keystroke, MOD_NOREPEAT or not, any window or thread.
        assert_eq!(k.register(2, 0, 1, MOD_CONTROL, VK_F10, alive), Err(ERROR_HOTKEY_ALREADY_REGISTERED));
        // Other modifiers: another keystroke; the same window and id kept.
        assert_eq!(k.register(1, 0x10, 7, MOD_CONTROL | MOD_SHIFT, VK_F10, alive), Ok(()));
        assert_eq!(k.list().len(), 2);
        assert_eq!(k.register(1, 0, 1, 0x10, VK_F10, alive), Err(ERROR_INVALID_FLAGS));
        // Unregistering takes the newest of the window and id.
        assert_eq!(k.unregister(1, 0x10, 7), Ok(()));
        assert_eq!(k.list()[0].modifiers, MOD_CONTROL | MOD_NOREPEAT);
        assert_eq!(k.unregister(1, 0x10, 7), Ok(()));
        assert_eq!(k.unregister(1, 0x10, 7), Err(ERROR_HOTKEY_NOT_REGISTERED));
        // A thread's own (no window) are its alone.
        assert_eq!(k.register(1, 0, 3, MOD_ALT, VK_F10, alive), Ok(()));
        assert_eq!(k.unregister(2, 0, 3), Err(ERROR_HOTKEY_NOT_REGISTERED));
        // A destroyed window's and an ended thread's go.
        assert_eq!(k.register(1, 0x20, 4, MOD_WIN, VK_F10, alive), Ok(()));
        assert_eq!(k.register(2, 0, 5, MOD_WIN, VK_F10, |h| h != 0x20), Ok(()));
        k.end_thread(1);
        assert_eq!(k.list(), &[HotKey { tid: 2, hwnd: 0, id: 5, modifiers: MOD_WIN, vk: VK_F10 }]);
    }

    #[test]
    fn a_keystroke_fires_the_hot_key_of_its_exact_modifiers() {
        let mut k = HotKeys::default();
        let alive = |_| true;
        k.register(1, 0x10, 7, MOD_CONTROL | MOD_NOREPEAT, VK_F10, alive).unwrap();
        k.register(1, 0, 8, MOD_ALT | MOD_SHIFT, VK_F10, alive).unwrap();
        let ctrl = |vk: u8| vk == 0x11;
        assert_eq!(k.fired(VK_F10 as u8, false, ctrl).map(|h| h.id), Some(7));
        assert_eq!(k.fired(VK_F10 as u8, true, ctrl), None, "MOD_NOREPEAT");
        assert_eq!(k.fired(VK_F10 as u8, false, |vk| vk == 0x11 || vk == 0x10), None, "Ctrl+Shift is another");
        assert_eq!(k.fired(VK_F10 as u8, true, |vk| vk == 0x12 || vk == 0x10).map(|h| h.id), Some(8));
        assert_eq!(k.fired(VK_F10 as u8, false, |_| false), None);
        k.register(1, 0, 9, MOD_WIN, VK_F10, alive).unwrap();
        assert_eq!(k.fired(VK_F10 as u8, false, |vk| vk == 0x5C).map(|h| h.id), Some(9));
    }
}
