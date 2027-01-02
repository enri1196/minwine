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
        let l = keyboard::tables::LAYOUTS.iter().find(|l| l.name == layout).unwrap();
        kb.keymap_matched(keyboard::keymap::Keymap { layout: l, letters: None, level3: false });
        World { w, input, kb, a }
    }

    fn key(&mut self, raw: u16, down: bool) -> Vec<(u32, u32, u32)> {
        self.press(raw, Mods::default(), down, false)
    }

    fn press(&mut self, raw: u16, mods: Mods, down: bool, repeat: bool) -> Vec<(u32, u32, u32)> {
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
    assert_eq!(x.press(A, Mods::default(), true, true), [(WM_KEYDOWN, 0x41, 0x401E_0001)]);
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
    let out =
        x.kb.key(&mut x.input, &x.w, Press { raw: 32, mods: Mods::default(), down: true, repeat: false }, 5).unwrap();
    assert_eq!(out.len(), 1);
    assert_eq!(out[0].1.hwnd, x.a);
    assert_eq!((out[0].1.message, out[0].1.lparam), (WM_SYSKEYDOWN, 0x0020_0001));
}

#[test]
fn async_state_enter_modifiers_and_focus_loss() {
    let mut x = World::new("us", false);
    // The modifiers SDL reports at the focus entry: state only.
    x.kb.focus_gained(&mut x.input);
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
        x.kb.key(&mut x.input, &x.w, Press { raw: 240, mods: Mods::default(), down: true, repeat: false }, 5),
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
    // Attach thread 8 to 7: one array, thread 8's (r2 ks-other-attached:
    // thread 7's Shift is not seen); detach: both keep it (r2
    // ks-other-after-detach-ctrl, ks-own-ctrl-after-detach).
    x.input.attach(8, 7, true, |_| true).unwrap();
    assert_eq!(x.input.state(7).keys, KeyState::initial());
    k.0[0x11] = 0x80;
    x.input.set_keys(8, k);
    assert_eq!(x.input.state(7).keys.0[0x11], 0x80);
    x.input.attach(8, 7, false, |_| true).unwrap();
    assert_eq!(x.input.state(8).keys.0[0x11], 0x80);
    assert_eq!(x.input.state(7).keys.0[0x11], 0x80);
}

const US: u64 = 0x0409_0409;
const USX: u64 = 0xFFFF_FFFF_F001_0409;
const IT: u64 = 0x0410_0410;

fn table(name: &str) -> keyboard::keymap::Keymap {
    let layout = keyboard::tables::LAYOUTS.iter().find(|l| l.name == name).unwrap();
    keyboard::keymap::Keymap { layout, letters: None, level3: false }
}

#[test]
fn layouts_per_thread_load_activate_unload() {
    let mut kb = Keyboard::default();
    // Before any keymap: US (r1 kl-initial), and the list holds it.
    assert_eq!(kb.layout_of(1), US);
    assert_eq!(kb.list(), [US]);
    // The first keymap gives every thread that has not chosen one its
    // layout (D414); a group change later asks for a request.
    assert_eq!(kb.keymap_matched(table("usx")), None);
    assert_eq!(kb.layout_of(1), USX);
    assert_eq!(kb.keymap_matched(table("usx")), None);
    assert_eq!(kb.keymap_matched(table("it")), Some(IT));
    assert_eq!(kb.list(), [US, USX, IT]);
    // A new thread takes the current layout and keeps it (r2
    // kl-other-thread).
    assert_eq!(kb.layout_of(2), IT);
    // LoadKeyboardLayout (r1 and r2 kl-load-*).
    assert_eq!(kb.load("00000409", 0x80), Ok(Loaded::Table(US)));
    assert_eq!(kb.load("zzzzzzzz", 0x80), Ok(Loaded::Default { hkl: IT, real: false }));
    assert_eq!(kb.load("00000407", 0x80), Ok(Loaded::Default { hkl: IT, real: true }));
    assert_eq!(kb.load("00000000", 0x80), Ok(Loaded::Default { hkl: IT, real: false }));
    assert_eq!(kb.load("00000409", 0xFFFF_0000), Err(INVALID_FLAGS));
    // ActivateKeyboardLayout: the previous layout; leaving AltGr says so.
    let r = kb.activate(1, IT, 0).unwrap();
    assert_eq!((r.previous, r.changed, r.left_altgr), (USX, true, true));
    assert_eq!(kb.layout_of(1), IT);
    assert_eq!(kb.layout_of(2), IT);
    let r = kb.activate(1, HKL_NEXT, 0).unwrap();
    assert_eq!((r.previous, kb.layout_of(1)), (IT, US));
    let r = kb.activate(1, HKL_PREV, 0).unwrap();
    assert_eq!((r.previous, kb.layout_of(1)), (US, IT));
    assert_eq!(kb.activate(1, 0x1234_5678, 0), None);
    let r = kb.activate(1, IT, 0).unwrap();
    assert!(!r.changed);
    // KLF_SETFORPROCESS: every thread.
    kb.activate(1, US, KLF_SETFORPROCESS).unwrap();
    assert_eq!(kb.layout_of(2), US);
    // UnloadKeyboardLayout (r2 kl-unload-*).
    assert!(kb.unload(USX));
    assert!(!kb.unload(USX));
    assert!(!kb.unload(0x1234));
    assert!(kb.unload(0));
    assert_eq!(kb.list(), [US]);
}

#[test]
fn the_dead_key_state_is_the_threads_under_the_layout_that_armed_it() {
    let mut kb = Keyboard::default();
    kb.keymap_matched(table("us"));
    let usx = table("usx").layout;
    let keys = [0u8; 256];
    // Armed by a ToUnicodeEx with US-International while the thread has US
    // (r2 dead-*: D414).
    let before = kb.dead_state(1, USX);
    let mut dead = before;
    assert_eq!(usx.to_unicode(0xDE, 0x28, &keys, 4, 0, &mut dead).rc, -1);
    kb.set_dead_state(1, USX, before, dead);
    assert!(kb.dead_state(1, USX).is_some());
    assert!(kb.dead_state(1, US).is_none());
    // A query that neither reads nor stores it leaves it.
    let before = kb.dead_state(1, USX);
    let mut d = None;
    kb.set_dead_state(1, USX, None, d);
    assert_eq!(kb.dead_state(1, USX), before);
    // Consumed by the next character.
    let mut dead = kb.dead_state(1, USX);
    let c = usx.to_unicode(b'E', 0x12, &keys, 4, 0, &mut dead);
    assert_eq!(c.as_slice(), [0xE9]);
    kb.set_dead_state(1, USX, before, dead);
    assert!(kb.dead_state(1, USX).is_none());
    // Activation clears it.
    d = before;
    kb.set_dead_state(1, USX, None, d);
    kb.activate(1, USX, 0).unwrap();
    assert!(kb.dead_state(1, USX).is_none());
}

#[test]
fn keys_take_the_receiving_threads_layout() {
    // Italian's 0x1A is VK_OEM_1; US's is VK_OEM_4.
    let mut x = World::new("us", false);
    assert_eq!(x.key(OEM1_IT, true), [(WM_KEYDOWN, 0xDB, 0x001A_0001)]);
    x.key(OEM1_IT, false);
    x.kb.activate(7, IT, 0).unwrap();
    assert_eq!(x.key(OEM1_IT, true), [(WM_KEYDOWN, 0xBA, 0x001A_0001)]);
    // It goes up as the key it went down as, across a change.
    x.kb.activate(7, US, 0).unwrap();
    assert_eq!(x.key(OEM1_IT, false), [(WM_KEYUP, 0xBA, 0xC01A_0001)]);
}

/// An unknown layout (D419): US's virtual keys, `level3` for AltGr.
fn unknown(level3: bool) -> keyboard::keymap::Keymap {
    let layout = &keyboard::tables::LAYOUTS[0];
    keyboard::keymap::Keymap { layout, letters: Some([0; 0x59]), level3 }
}

#[test]
fn an_unknown_layouts_altgr_and_key_text() {
    let mut x = World::new("us", false);
    x.kb.keymap_matched(unknown(true));
    assert!(x.kb.unknown_for(7));
    // Its right Alt is AltGr: the fake left Ctrl first (D406, D419).
    assert_eq!(x.key(RALT, true), [(WM_KEYDOWN, 0x11, 0x001D_0001), (WM_KEYDOWN, 0x12, 0x2138_0001)]);
    x.key(RALT, false);
    // SDL's text right after a key-down is that key's, per thread and scan
    // code, until the key's next key-down.
    x.key(Q, true);
    x.kb.key_text("@");
    assert_eq!(x.kb.text_of(7, 0x10), Some(&[u16::from(b'@')][..]));
    x.key(Q, false);
    x.kb.key_text("late");
    assert_eq!(x.kb.text_of(7, 0x10), Some(&[u16::from(b'@')][..]));
    x.key(Q, true);
    assert_eq!(x.kb.text_of(7, 0x10), None);
    // A dead key: no text, nothing kept.
    x.key(A, true);
    assert_eq!(x.kb.text_of(7, 0x1E), None);
    // Two units for a supplementary character.
    x.kb.key_text("\u{1F600}");
    assert_eq!(x.kb.text_of(7, 0x1E), Some(&[0xD83D, 0xDE00][..]));
    x.kb.end_thread(7);
    assert_eq!(x.kb.text_of(7, 0x1E), None);
    // Without level 3 the right Alt stays Alt, and a table keeps no text.
    let mut y = World::new("us", false);
    y.kb.keymap_matched(unknown(false));
    assert_eq!(y.key(RALT, true), [(WM_SYSKEYDOWN, 0x12, 0x2138_0001)]);
    let mut z = World::new("it", false);
    z.key(Q, true);
    z.kb.key_text("q");
    assert_eq!(z.kb.text_of(7, 0x10), None);
    assert!(!z.kb.unknown_for(7));
}

/// The lock toggles (D419, run r4's `toggles` family).
#[test]
fn lock_toggles_follow_the_compositor_and_reach_every_thread() {
    let caps_on = Mods { caps: true, ..Mods::default() };
    let mut x = World::new("us", false);
    let locks = |x: &World, tid: u32| {
        let k = x.input.state(tid).keys.0;
        (k[0x14] & 1, k[0x90] & 1, k[0x91] & 1)
    };
    // Thread 8 exists before the locks change (r4 tg-b-initial).
    x.input.set_keys(8, KeyState::initial());
    assert_eq!(locks(&x, 8), (0, 0, 0));
    // Caps Lock goes down: the event already carries the lock. Queued,
    // nothing changes (tg-a-before-get 0 0 0).
    x.input.report_locks(caps_on, false);
    let out = x.press(58, caps_on, true, false);
    assert_eq!(out, [(WM_KEYDOWN, 0x14, 0x003A_0001)]);
    assert_eq!(locks(&x, 7), (0, 0, 0));
    // Removed by thread 7: thread 7 and the older thread 8 read it
    // (tg-a-after-get, tg-b-stale); a new thread starts with it
    // (tg-new-thread).
    let caps = |message| Message { message, wparam: 0x14, lparam: 0x003A_0001, ..Message::default() };
    x.input.key_removed(7, &caps(WM_KEYDOWN));
    x.input.key_removed(7, &caps(WM_KEYUP));
    assert_eq!(locks(&x, 7), (1, 0, 0));
    assert_eq!(locks(&x, 8), (1, 0, 0));
    assert_eq!(locks(&x, 9), (1, 0, 0));
    // The other way: thread 8 removes the key that turns it off; thread
    // 7 reads it too (tg-a-end).
    x.input.report_locks(Mods::default(), false);
    x.input.key_removed(8, &caps(WM_KEYDOWN));
    assert_eq!(locks(&x, 7), (0, 0, 0));
    // A focus gain reports what changed elsewhere: every state follows.
    x.input.report_locks(Mods { num: true, scroll: true, ..Mods::default() }, true);
    assert_eq!(locks(&x, 7), (0, 1, 1));
    assert_eq!(locks(&x, 8), (0, 1, 1));
    // Other bits stay as they were.
    assert_eq!(x.input.state(7).keys.0[0xF0], 1);
}

/// D427: at the focus entry the input states drop the modifiers released
/// elsewhere and take the ones held now, with no message.
#[test]
fn modifiers_follow_the_focus_entry() {
    let mut x = World::new("us", false);
    // Alt went down here and its key-up went to another program.
    x.input
        .key_removed(7, &Message { message: WM_SYSKEYDOWN, wparam: 0x12, lparam: 0x2038_0001, ..Message::default() });
    x.input.set_keys(8, KeyState::initial());
    assert!(x.input.state(7).keys.down(0x12));
    x.kb.focus_lost(&mut x.input);
    // Back, with the left Ctrl held.
    x.kb.focus_gained(&mut x.input);
    assert!(!x.input.state(7).keys.down(0x12) && !x.input.state(7).keys.down(0xA4), "Alt went up");
    assert!(x.key(LCTRL, true).is_empty(), "no message for a held modifier");
    for tid in [7, 8] {
        let k = x.input.state(tid).keys;
        assert!(k.down(0x11) && k.down(0xA2), "Ctrl down in thread {tid}'s state");
    }
    // The next key goes with Ctrl held, and Ctrl's release is a message.
    assert_eq!(x.key(Q, true), [(WM_KEYDOWN, 0x51, 0x0010_0001)]);
    assert_eq!(x.key(LCTRL, false), [(WM_KEYUP, 0x11, 0xC01D_0001)]);
}

#[test]
fn mouse_buttons_follow_removal_and_toggle_on_each_press() {
    // M9 Task 28, D429: run r1 `click-keystate-before-get 0`,
    // `-after-remove -127`, `-after-up 1`.
    let mut input = crate::focus::Input::default();
    let down = Message { message: 0x201, wparam: 1, ..Message::default() };
    let up = Message { message: 0x202, ..Message::default() };
    assert_eq!(input.state(1).keys.0[1], 0);
    input.key_removed(1, &down);
    assert_eq!(input.state(1).keys.0[1], 0x81);
    input.key_removed(1, &up);
    assert_eq!(input.state(1).keys.0[1], 0x01);
    // A double click is a press too; an X button's number picks its key.
    input.key_removed(1, &Message { message: 0x203, wparam: 1, ..Message::default() });
    assert_eq!(input.state(1).keys.0[1], 0x80);
    input.key_removed(1, &Message { message: 0x20B, wparam: 0x20040, ..Message::default() });
    assert_eq!(input.state(1).keys.0[6], 0x81);
    input.key_removed(1, &Message { message: 0xA4, wparam: 0x12, ..Message::default() });
    assert_eq!(input.state(1).keys.0[2], 0x81);
}

/// WH_KEYBOARD_LL's view (D442): left and right keys apart, the set-1
/// byte with LLKHF_EXTENDED, LLKHF_ALTDOWN and LLKHF_UP, AltGr's fake left
/// Ctrl as scan code 0x21D, and nothing changed by looking.
#[test]
fn low_level_events_before_the_key_path() {
    let mut x = World::new("us", false);
    let ll = |x: &World, raw: u16, down: bool| {
        x.kb.low_level(&x.input, &x.w, Press { raw, mods: Mods::default(), down, repeat: false })
            .into_iter()
            .map(|k| (k.message, k.vk, k.scan, k.flags))
            .collect::<Vec<_>>()
    };
    assert_eq!(ll(&x, A, true), [(WM_KEYDOWN, 0x41, 0x1E, 0)]);
    assert_eq!(ll(&x, LSHIFT, true), [(WM_KEYDOWN, 0xA0, 0x2A, 0)]);
    assert_eq!(ll(&x, LALT, true), [(WM_SYSKEYDOWN, 0xA4, 0x38, LLKHF_ALTDOWN)]);
    // Looking changed nothing: the key path still sees the first press.
    assert_eq!(x.key(LALT, true), [(WM_SYSKEYDOWN, 0x12, 0x2038_0001)]);
    assert_eq!(ll(&x, F, true), [(WM_SYSKEYDOWN, 0x46, 0x21, LLKHF_ALTDOWN)]);
    x.key(F, true);
    x.key(F, false);
    assert_eq!(ll(&x, LALT, false), [(WM_KEYUP, 0xA4, 0x38, LLKHF_UP)]);
    x.key(LALT, false);
    assert_eq!(ll(&x, 105, false), [(WM_KEYUP, 0x25, 0x4B, LLKHF_UP | LLKHF_EXTENDED)]);
    let x = World::new("it", false);
    assert_eq!(
        ll(&x, RALT, true),
        [(WM_KEYDOWN, 0xA2, 0x21D, 0), (WM_KEYDOWN, 0xA5, 0x38, LLKHF_EXTENDED | LLKHF_ALTDOWN)]
    );
}

impl World {
    fn inject(&mut self, key: InjectedCode, down: bool) -> Vec<(u32, u32, u32)> {
        let out = self.kb.inject(&mut self.input, &self.w, Injected { key, down }, 5);
        out.into_iter()
            .map(|(tid, m)| {
                assert_eq!((tid, m.time), (7, 5));
                assert!(m.injected.is_some());
                self.input.key_removed(tid, &m);
                self.kb.removed(tid, &m);
                (m.message, m.wparam as u32, m.lparam as u32)
            })
            .collect()
    }
}

/// SendInput's keys (D1208) against the same `si-*` lines, now with what
/// the probe gave SendInput: a virtual key and a scan code of its choice.
#[test]
fn injected_virtual_keys_carry_the_scan_code_given() {
    let vk = |vk, scan, ext| InjectedCode::Vk { vk, scan, ext };
    let mut x = World::new("us", false);
    // si-a; si-repeat-b: the key was down, which the message says.
    assert_eq!(x.inject(vk(0x41, 0x1E, false), true), [(WM_KEYDOWN, 0x41, 0x001E_0001)]);
    assert_eq!(x.inject(vk(0x41, 0x1E, false), true), [(WM_KEYDOWN, 0x41, 0x401E_0001)]);
    assert_eq!(x.inject(vk(0x41, 0x1E, false), false), [(WM_KEYUP, 0x41, 0xC01E_0001)]);
    // si-right-ext, si-right-noext, si-right-noscan.
    assert_eq!(x.inject(vk(0x27, 0x4D, true), true), [(WM_KEYDOWN, 0x27, 0x014D_0001)]);
    x.inject(vk(0x27, 0x4D, true), false);
    assert_eq!(x.inject(vk(0x27, 0x4D, false), true), [(WM_KEYDOWN, 0x27, 0x004D_0001)]);
    x.inject(vk(0x27, 0x4D, false), false);
    assert_eq!(x.inject(vk(0x27, 0, false), true), [(WM_KEYDOWN, 0x27, 0x0000_0001)]);
    x.inject(vk(0x27, 0, false), false);
    // The right Ctrl by its own key: the combined key in the message, the
    // right one in both states.
    assert_eq!(x.inject(vk(0xA3, 0, false), true), [(WM_KEYDOWN, 0x11, 0x0000_0001)]);
    assert!(x.input.async_keys.down(0xA3) && !x.input.async_keys.down(0xA2) && x.input.async_keys.down(0x11));
    let k = x.input.state(7).keys;
    assert!(k.down(0xA3) && !k.down(0xA2) && k.down(0x11));
    x.inject(vk(0xA3, 0, false), false);
    assert!(!x.input.async_keys.down(0x11) && !x.input.state(7).keys.down(0xA3));
    // Alt with a key, and F10: SYS messages as a real key's.
    assert_eq!(x.inject(vk(0x12, 0x38, false), true), [(WM_SYSKEYDOWN, 0x12, 0x2038_0001)]);
    assert_eq!(x.inject(vk(0x46, 0x21, false), true), [(WM_SYSKEYDOWN, 0x46, 0x2021_0001)]);
    x.inject(vk(0x46, 0x21, false), false);
    assert_eq!(x.inject(vk(0x12, 0x38, false), false), [(WM_KEYUP, 0x12, 0xC038_0001)]);
    // No virtual key: nothing.
    assert!(x.inject(vk(0, 0x1E, false), true).is_empty());
}

#[test]
fn injected_scan_codes_follow_the_layout() {
    let scan = |scan, ext| InjectedCode::Scan { scan, ext };
    let mut x = World::new("us", false);
    assert_eq!(x.inject(scan(0x1A, false), true), [(WM_KEYDOWN, 0xDB, 0x001A_0001)]);
    x.inject(scan(0x1A, false), false);
    assert_eq!(x.inject(scan(0x4D, true), true), [(WM_KEYDOWN, 0x27, 0x014D_0001)]);
    // si-it-altgr-oem1: the fake left Ctrl, by scan code or virtual key.
    for right_alt in [scan(0x38, true), InjectedCode::Vk { vk: VK_RMENU, scan: 0x38, ext: true }] {
        let mut x = World::new("it", false);
        assert_eq!(x.inject(right_alt, true), [(WM_KEYDOWN, 0x11, 0x001D_0001), (WM_KEYDOWN, 0x12, 0x2138_0001)]);
        assert!(x.input.async_keys.down(VK_LCONTROL) && x.input.async_keys.down(VK_RMENU));
        assert_eq!(x.inject(scan(0x1A, false), true), [(WM_KEYDOWN, 0xBA, 0x201A_0001)]);
        x.inject(scan(0x1A, false), false);
        assert_eq!(x.inject(right_alt, false), [(WM_SYSKEYUP, 0x11, 0xE01D_0001), (WM_KEYUP, 0x12, 0xC138_0001)]);
        assert!(!x.input.async_keys.down(0x11) && !x.input.async_keys.down(0x12));
    }
}

#[test]
fn injected_units_are_packets_and_keep_their_character() {
    let mut x = World::new("us", false);
    // si-unicode.
    assert_eq!(x.inject(InjectedCode::Unicode(0xE9), true), [(WM_KEYDOWN, 0xE7, 0x1)]);
    assert_eq!(x.kb.packet(7), Some(0xE9));
    assert_eq!(x.inject(InjectedCode::Unicode(0xE9), false), [(WM_KEYUP, 0xE7, 0xC000_0001)]);
    // si-unicode-surrogates: down, down, up, up.
    let mut s = |u, down| x.inject(InjectedCode::Unicode(u), down)[0].2;
    let got = [s(0xD83D, true), s(0xDE00, true), s(0xD83D, false), s(0xDE00, false)];
    assert_eq!(got, [0x1, 0x4000_0001, 0xC000_0001, 0x8000_0001]);
    assert_eq!(x.kb.packet(7), Some(0xDE00));
    // Another key ends it.
    x.inject(InjectedCode::Vk { vk: 0x41, scan: 0, ext: false }, true);
    assert_eq!(x.kb.packet(7), None);
}

#[test]
fn low_level_events_of_injected_keys_say_so() {
    let x = World::new("it", false);
    let ll = |key, down| {
        x.kb.low_level_injected(&x.input, &x.w, Injected { key, down })
            .into_iter()
            .map(|k| (k.message, k.vk, k.scan, k.flags))
            .collect::<Vec<_>>()
    };
    let shift = InjectedCode::Vk { vk: 0x10, scan: 0x2A, ext: false };
    assert_eq!(ll(shift, true), [(WM_KEYDOWN, 0xA0, 0x2A, LLKHF_INJECTED)]);
    assert_eq!(ll(InjectedCode::Unicode(0xE9), false), [(WM_KEYUP, 0xE7, 0xE9, LLKHF_INJECTED | LLKHF_UP)]);
    let altgr = InjectedCode::Scan { scan: 0x38, ext: true };
    assert_eq!(
        ll(altgr, true),
        [
            (WM_KEYDOWN, 0xA2, 0x21D, LLKHF_INJECTED),
            (WM_KEYDOWN, 0xA5, 0x38, LLKHF_INJECTED | LLKHF_EXTENDED | LLKHF_ALTDOWN)
        ]
    );
}
