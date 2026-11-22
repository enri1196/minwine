//! The key path against native runs r1 and r2 of `m9_keyboard_probe`
//! (`docs/m9-evidence/task27-keyboard-probe-r1-windows`, run 45009438854;
//! `-r2-windows`, run 45009912990): the `si-*` lines, SendInput's real
//! keys, written here as (message, wParam, lParam).

use super::*;
use crate::CallCtx;
use crate::focus::KeyState;
use crate::windows::{Class, Phase, WS_VISIBLE};

// Evdev codes.
const A: u16 = 30;
const B: u16 = 48;
const F: u16 = 33;
const Q: u16 = 16;
const OEM1_IT: u16 = 26; // set-1 0x1A: VK_OEM_1 under Italian
const LSHIFT: u16 = 42;
const LALT: u16 = 56;
const RALT: u16 = 100;
const LCTRL: u16 = 29;
const KEY_F10: u16 = 68;

struct World {
    w: Windows,
    input: Input,
    kb: Keyboard,
    a: u64,
}

fn class() -> Class {
    Class {
        pid: 1,
        instance: 1,
        name: "M9Kb".into(),
        proc: 0x1000,
        style: 0,
        class_extra: Vec::new(),
        window_extra: 0,
        icon: 0,
        cursor: 0,
        brush: 0,
        menu: 0,
        small_icon: 0,
        live: 0,
        unicode: true,
        system: false,
    }
}

impl World {
    /// Window A of thread 7, foreground, with the focus unless `no_focus`.
    fn new(layout: &str, no_focus: bool) -> World {
        let mut w = Windows::default();
        w.register(class()).unwrap();
        let a = w.reserve(0xC000, CallCtx { pid: 1, tid: 7 }, 0x00CF_0000, 0, 0, 100, 100).unwrap();
        let x = w.get_mut(a).unwrap();
        x.phase = Phase::Live;
        x.visible = true;
        x.style |= WS_VISIBLE;
        let mut input = Input::default();
        let (_, p) = input.set_foreground(&mut w, a, true).unwrap();
        while input.next(p).is_some() {}
        if !no_focus {
            let (_, p) = input.set_focus(&mut w, 7, a).unwrap();
            while input.next(p).is_some() {}
        } else {
            let (_, p) = input.set_focus(&mut w, 7, 0).unwrap();
            while input.next(p).is_some() {}
        }
        let mut kb = Keyboard::default();
        kb.keymap.layout = keyboard::tables::LAYOUTS.iter().find(|l| l.name == layout).unwrap();
        World { w, input, kb, a }
    }

    fn key(&mut self, raw: u16, down: bool) -> Vec<(u32, u32, u32)> {
        self.press(raw, 0, down, false)
    }

    fn press(&mut self, raw: u16, mods: u16, down: bool, repeat: bool) -> Vec<(u32, u32, u32)> {
        let out = self.kb.key(&mut self.input, &self.w, Press { raw, mods, down, repeat }, 5).unwrap();
        out.into_iter()
            .map(|(tid, m)| {
                assert_eq!(tid, 7);
                assert_eq!(m.time, 5);
                (m.message, m.wparam as u32, m.lparam as u32)
            })
            .collect()
    }
}

#[test]
fn plain_keys_and_their_lparams() {
    let mut x = World::new("us", false);
    assert_eq!(x.key(A, true), [(WM_KEYDOWN, 0x41, 0x001E_0001)]);
    // r1 si-repeat-b: a repeat has the previous-state bit.
    assert_eq!(x.press(A, 0, true, true), [(WM_KEYDOWN, 0x41, 0x401E_0001)]);
    assert_eq!(x.key(A, false), [(WM_KEYUP, 0x41, 0xC01E_0001)]);
    // r1 si-f10: F10 is a SYS key without Alt.
    assert_eq!(x.key(KEY_F10, true), [(WM_SYSKEYDOWN, 0x79, 0x0044_0001)]);
    assert_eq!(x.key(KEY_F10, false), [(WM_SYSKEYUP, 0x79, 0xC044_0001)]);
    // Extended keys: the arrows.
    assert_eq!(x.key(105, true), [(WM_KEYDOWN, 0x25, 0x014B_0001)]);
}

#[test]
fn alt_tap_and_alt_with_a_key() {
    let mut x = World::new("us", false);
    // r1 si-alt-tap.
    assert_eq!(x.key(LALT, true), [(WM_SYSKEYDOWN, 0x12, 0x2038_0001)]);
    assert_eq!(x.key(LALT, false), [(WM_SYSKEYUP, 0x12, 0xC038_0001)]);
    // r1 si-alt-f: the release after another key is WM_KEYUP.
    assert_eq!(x.key(LALT, true), [(WM_SYSKEYDOWN, 0x12, 0x2038_0001)]);
    assert_eq!(x.key(F, true), [(WM_SYSKEYDOWN, 0x46, 0x2021_0001)]);
    assert_eq!(x.key(F, false), [(WM_SYSKEYUP, 0x46, 0xE021_0001)]);
    assert_eq!(x.key(LALT, false), [(WM_KEYUP, 0x12, 0xC038_0001)]);
    // Ctrl+Alt is not SYS.
    assert_eq!(x.key(LCTRL, true), [(WM_KEYDOWN, 0x11, 0x001D_0001)]);
    assert_eq!(x.key(LALT, true), [(WM_KEYDOWN, 0x12, 0x2038_0001)]);
    assert_eq!(x.key(Q, true), [(WM_KEYDOWN, 0x51, 0x2010_0001)]);
}

#[test]
fn right_alt_under_us_and_altgr_under_italian() {
    // r1 si-ralt-us.
    let mut x = World::new("us", false);
    assert_eq!(x.key(RALT, true), [(WM_SYSKEYDOWN, 0x12, 0x2138_0001)]);
    // r2 si-it-altgr-oem1: the fake left Ctrl, then the key with bit 29.
    let mut x = World::new("it", false);
    assert_eq!(x.key(RALT, true), [(WM_KEYDOWN, 0x11, 0x001D_0001), (WM_KEYDOWN, 0x12, 0x2138_0001)]);
    assert_eq!(x.key(OEM1_IT, true), [(WM_KEYDOWN, 0xBA, 0x201A_0001)]);
    assert_eq!(x.key(OEM1_IT, false), [(WM_KEYUP, 0xBA, 0xE01A_0001)]);
    assert_eq!(x.key(RALT, false), [(WM_SYSKEYUP, 0x11, 0xE01D_0001), (WM_KEYUP, 0x12, 0xC138_0001)]);
    assert!(!x.input.async_keys.down(0x11));
    assert!(!x.input.async_keys.down(0x12));
}

#[test]
fn no_focus_window_gets_sys_messages_to_the_active_window() {
    // r1 si-nofocus-d.
    let mut x = World::new("us", true);
    assert_eq!(x.input.foreground_focus(), 0);
    let out = x.kb.key(&mut x.input, &x.w, Press { raw: 32, mods: 0, down: true, repeat: false }, 5).unwrap();
    assert_eq!(out.len(), 1);
    assert_eq!(out[0].1.hwnd, x.a);
    assert_eq!((out[0].1.message, out[0].1.lparam), (WM_SYSKEYDOWN, 0x0020_0001));
}

#[test]
fn async_state_enter_modifiers_and_focus_loss() {
    let mut x = World::new("us", false);
    // The modifiers SDL reports at the focus entry: state only.
    x.kb.focus_gained();
    assert!(x.key(LSHIFT, true).is_empty());
    assert!(x.input.async_keys.down(0x10) && x.input.async_keys.down(0xA0));
    // The next key is delivered, under that Shift.
    assert_eq!(x.key(B, true), [(WM_KEYDOWN, 0x42, 0x0030_0001)]);
    assert!(x.input.async_keys.down(0x42));
    // The Shift's release is delivered (it went down while the process
    // held the keyboard).
    assert_eq!(x.key(LSHIFT, false), [(WM_KEYUP, 0x10, 0xC02A_0001)]);
    // Focus loss: the asynchronous state clears; the thread's stays.
    x.input.key_removed(7, &Message { message: WM_KEYDOWN, wparam: 0x42, lparam: 0x0030_0001, ..Message::default() });
    x.kb.focus_lost(&mut x.input);
    assert!(!x.input.async_keys.down(0x42));
    assert_eq!(x.input.state(7).keys.0[0x42], 0x81);
    // An unmapped key.
    assert_eq!(
        x.kb.key(&mut x.input, &x.w, Press { raw: 240, mods: 0, down: true, repeat: false }, 5),
        Err(Unmapped(240))
    );
}

#[test]
fn key_state_follows_removal_and_attachment() {
    let mut x = World::new("us", false);
    let down = Message { message: WM_KEYDOWN, wparam: 0x41, lparam: 0x001E_0001, ..Message::default() };
    // Posted or sent messages never reach key_removed; a key message does.
    x.input.key_removed(7, &down);
    assert_eq!(x.input.state(7).keys.0[0x41] as i8, -127);
    // Not a key message: nothing.
    x.input.key_removed(7, &Message { message: 0x102, wparam: 0x42, ..Message::default() });
    assert_eq!(x.input.state(7).keys.0[0x42], 0);
    // SetKeyboardState replaces the array (r2 ks-set-*).
    let mut k = KeyState::default();
    k.0[0x11] = 0x80;
    x.input.set_keys(7, k);
    assert_eq!(x.input.state(7).keys, k);
    // Attach thread 8 to 7: one array; detach: both keep it (r2
    // ks-other-after-detach-ctrl, ks-own-ctrl-after-detach).
    x.input.attach(8, 7, true, |_| true).unwrap();
    assert_eq!(x.input.state(8).keys.0[0x11], 0x80);
    x.input.attach(8, 7, false, |_| true).unwrap();
    assert_eq!(x.input.state(8).keys.0[0x11], 0x80);
    assert_eq!(x.input.state(7).keys.0[0x11], 0x80);
}
