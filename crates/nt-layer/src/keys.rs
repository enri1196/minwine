//! The key path (M9 Task 27, D406): a physical key, as the platform
//! reports it, becomes Windows' key messages for the logical focus.
//!
//! The scan codes, virtual keys and lParam bits come from the `keyboard`
//! crate; this module keeps the process-wide part of the keyboard: the
//! layout the compositor's keymap matched (D407, D413), the virtual key each
//! held key went down with, and the asynchronous key state.

use crate::focus::Input;
use crate::messages::{Message, WM_KEYDOWN, WM_KEYUP, WM_SYSKEYDOWN, WM_SYSKEYUP};
use crate::windows::Windows;
use keyboard::keymap::Keymap;
use keyboard::keystate::{VK_CONTROL, VK_MENU, apply};
use keyboard::lparam::make;
use keyboard::scan::{E0, from_evdev, lparam_scan};

const VK_F10: u8 = 0x79;
const VK_LWIN: u8 = 0x5B;
const VK_RWIN: u8 = 0x5C;
const VK_SHIFT: u8 = 0x10;

/// SDL's modifier bits the key path reads: either Shift, Num Lock.
pub const MOD_SHIFT: u16 = 0x0003;
pub const MOD_NUM: u16 = 0x1000;

/// The process's keyboard.
#[derive(Debug)]
pub struct Keyboard {
    /// The layout of the compositor's keymap; US until it is reported.
    pub keymap: Keymap,
    /// The held keys: scan code and the virtual key it went down with (a
    /// key goes up with it, even across a layout change).
    held: Vec<(u16, u8)>,
    /// Alt went down and no other key since: its release is WM_SYSKEYUP
    /// (r1 `si-alt-tap`), else WM_KEYUP (r1 `si-alt-f`).
    alt_alone: bool,
    /// The keyboard focus was just gained: the modifier key-downs SDL
    /// reports for `wl_keyboard.enter` come before any other key event.
    entering: bool,
}

impl Default for Keyboard {
    fn default() -> Self {
        Keyboard { keymap: Keymap::us(), held: Vec::new(), alt_alone: false, entering: false }
    }
}

/// A key event as the platform reports it: evdev code `raw`, SDL's
/// modifier bits, down or up, and `repeat` for the compositor's repeats.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Press {
    pub raw: u16,
    pub mods: u16,
    pub down: bool,
    pub repeat: bool,
}

/// An evdev key code without a set-1 scan code (D406: not delivered).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Unmapped(pub u16);

/// The virtual key a key message carries: the layout's left and right
/// Shift, Ctrl and Alt (VSC_TO_VK_EX's answers) are their combined keys
/// (r1 `si-*`: VK_SHIFT, VK_CONTROL, VK_MENU).
fn generic(vk: u8) -> u8 {
    match vk {
        0xA0 | 0xA1 => VK_SHIFT,
        0xA2 | 0xA3 => VK_CONTROL,
        0xA4 | 0xA5 => VK_MENU,
        v => v,
    }
}

fn modifier(vk: u8) -> bool {
    matches!(vk, VK_SHIFT | VK_CONTROL | VK_MENU | VK_LWIN | VK_RWIN)
}

impl Keyboard {
    /// One of the process's surfaces gained the keyboard focus.
    pub fn focus_gained(&mut self) {
        self.entering = true;
    }

    /// The process lost the keyboard focus, or the last keyboard went
    /// (D406): the asynchronous state is cleared; the threads' key states
    /// stay as their last removed messages left them.
    pub fn focus_lost(&mut self, input: &mut Input) {
        self.held.clear();
        self.alt_alone = false;
        self.entering = false;
        input.async_keys = Default::default();
    }

    /// A key went down or up: the key messages to queue, each with its
    /// thread. The asynchronous state follows at once.
    pub fn key(
        &mut self,
        input: &mut Input,
        windows: &Windows,
        press: Press,
        now: u64,
    ) -> Result<Vec<(u32, Message)>, Unmapped> {
        let Press { raw, mods, down, repeat } = press;
        let sc = from_evdev(raw).ok_or(Unmapped(raw))?;
        let held = self.held.iter().position(|(s, _)| *s == sc);
        let vk = match held {
            Some(i) => self.held[i].1,
            None => generic(self.keymap.vk_of_scan(sc, mods & MOD_NUM != 0, mods & MOD_SHIFT != 0)),
        };
        if vk == 0 {
            return Ok(Vec::new());
        }
        let previous = held.is_some();
        match (down, held) {
            (true, None) => self.held.push((sc, vk)),
            (false, Some(i)) => {
                self.held.remove(i);
            }
            _ => {}
        }
        let (byte, ext) = lparam_scan(sc);
        let entering = std::mem::replace(&mut self.entering, false);
        if entering && down && !repeat && modifier(vk) {
            // SDL's report of a modifier already down at the focus entry:
            // the asynchronous state only, and the next one may be another.
            apply(&mut input.async_keys.0, vk, make(1, byte, ext, false, false, false), true);
            self.entering = true;
            return Ok(Vec::new());
        }
        let altgr = sc == E0 | 0x38 && self.keymap.layout.altgr();
        // The asynchronous state with this key: Alt's own release is not
        // "Alt down" any more.
        let before = input.async_keys;
        if altgr {
            apply(&mut input.async_keys.0, VK_CONTROL, make(1, 0x1D, false, false, false, !down), down);
        }
        apply(&mut input.async_keys.0, vk, make(1, byte, ext, false, false, !down), down);
        let alt = input.async_keys.down(VK_MENU);
        let ctrl = input.async_keys.down(VK_CONTROL);
        if down && !repeat {
            self.alt_alone = vk == VK_MENU && !before.down(VK_CONTROL);
        } else if down && vk != VK_MENU {
            self.alt_alone = false;
        }
        let alt_alone = self.alt_alone;
        if !down && vk == VK_MENU {
            self.alt_alone = false;
        }
        // The logical focus of the foreground state; with no focus window,
        // its active window gets SYS messages; with neither, nothing.
        let focus = input.foreground_focus();
        let (hwnd, no_focus) = match (focus, input.foreground_window()) {
            (0, 0) => return Ok(Vec::new()),
            (0, active) => (active, true),
            (f, _) => (f, false),
        };
        let Ok(tid) = windows.get(hwnd).map(|w| w.owner.tid) else { return Ok(Vec::new()) };
        let msg = |message: u32, vk: u8, lparam: u32| {
            (
                tid,
                Message {
                    hwnd,
                    message,
                    wparam: u64::from(vk),
                    lparam: u64::from(lparam),
                    time: now as u32,
                    x: 0,
                    y: 0,
                },
            )
        };
        let previous = previous || repeat;
        if altgr {
            // AltGr's fake left Ctrl (r2 `si-it-altgr-oem1`).
            return Ok(if down {
                vec![
                    msg(WM_KEYDOWN, VK_CONTROL, make(1, 0x1D, false, false, previous, false)),
                    msg(WM_KEYDOWN, VK_MENU, make(1, byte, ext, true, previous, false)),
                ]
            } else {
                vec![
                    msg(WM_SYSKEYUP, VK_CONTROL, make(1, 0x1D, false, true, true, true)),
                    msg(WM_KEYUP, VK_MENU, make(1, byte, ext, false, true, true)),
                ]
            });
        }
        let (sys, context) = if no_focus {
            (true, false)
        } else if vk == VK_MENU {
            if down { (!ctrl, true) } else { (alt_alone && !ctrl, false) }
        } else {
            ((alt && !ctrl) || vk == VK_F10, alt)
        };
        let message = match (down, sys) {
            (true, false) => WM_KEYDOWN,
            (true, true) => WM_SYSKEYDOWN,
            (false, false) => WM_KEYUP,
            (false, true) => WM_SYSKEYUP,
        };
        Ok(vec![msg(message, vk, make(1, byte, ext, context, previous && down, !down))])
    }
}

#[cfg(test)]
#[path = "keys_tests.rs"]
mod tests;
