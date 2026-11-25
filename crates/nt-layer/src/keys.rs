//! The key path (M9 Task 27, D406): a physical key, as the platform
//! reports it, becomes Windows' key messages for the logical focus.
//!
//! The scan codes, virtual keys and lParam bits come from the `keyboard`
//! crate; this module keeps the process-wide part of the keyboard: the
//! layout the compositor's keymap matched (D407, D413), each thread's
//! active layout and dead-key state, the loaded layouts, the virtual key
//! each held key went down with, and the asynchronous key state.

use crate::focus::Input;
use crate::messages::{Message, WM_KEYDOWN, WM_KEYUP, WM_SYSKEYDOWN, WM_SYSKEYUP};
use crate::windows::Windows;
use keyboard::keymap::Keymap;
use keyboard::keystate::{VK_CONTROL, VK_MENU, apply};
use keyboard::layout::{DeadState, Layout, by_hkl, by_klid};
use keyboard::lparam::make;
use keyboard::scan::{E0, from_evdev, lparam_scan};
use std::collections::HashMap;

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
    /// A keymap was reported once.
    matched: bool,
    /// The layout a thread gets at its first need: the last one activated
    /// or matched (r2 `kl-other-thread`: a new thread has the layout its
    /// creator activated).
    current: u64,
    threads: HashMap<u32, Thread>,
    /// GetKeyboardLayoutList's layouts, in load order (D407).
    loaded: Vec<u64>,
    /// The thread and scan code of the key-down just queued: SDL's text
    /// right after it is that key's (D406, D419).
    last_down: Option<(u32, u16)>,
    /// An unknown layout's key text (D419), per thread and scan code, kept
    /// until that key's next key-down.
    texts: HashMap<(u32, u16), Vec<u16>>,
}

/// A thread's keyboard: its active layout, whether the thread chose it,
/// and its dead-key state (D407: shared by TranslateMessage, ToUnicode and
/// ToAscii).
#[derive(Clone, Copy, Debug)]
struct Thread {
    hkl: u64,
    chosen: bool,
    /// The pending dead key and the layout it was armed under: ToUnicodeEx
    /// keeps it for any HKL it is asked about (r2 `dead-*`, asked with an
    /// HKL other than the thread's).
    dead: Option<(u64, usize)>,
}

impl Default for Keyboard {
    fn default() -> Self {
        Keyboard {
            keymap: Keymap::us(),
            held: Vec::new(),
            alt_alone: false,
            entering: false,
            matched: false,
            current: HKL_US,
            threads: HashMap::new(),
            loaded: Vec::new(),
            last_down: None,
            texts: HashMap::new(),
        }
    }
}

/// US's HKL, also an unknown layout's (D407).
pub const HKL_US: u64 = 0x0409_0409;
/// ActivateKeyboardLayout's HKL_PREV and HKL_NEXT.
pub const HKL_PREV: u64 = 0;
pub const HKL_NEXT: u64 = 1;
/// KLF_ACTIVATE and KLF_SETFORPROCESS; the KLF_* bits LoadKeyboardLayout
/// accepts.
pub const KLF_ACTIVATE: u32 = 0x1;
pub const KLF_SETFORPROCESS: u32 = 0x100;
pub const KLF_VALID: u32 = 0x4001_019B;
/// ERROR_INVALID_FLAGS.
pub const INVALID_FLAGS: u32 = 1004;

/// What LoadKeyboardLayout did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Loaded {
    /// One of the three tables: its HKL.
    Table(u64),
    /// A string minwine has no table for: the default layout; `real` when
    /// it looks like a KLID (eight hex digits other than zero), for
    /// `restriction layout-table-missing`.
    Default { hkl: u64, real: bool },
}

/// What ActivateKeyboardLayout did: the previous layout, and whether the
/// thread left a layout with AltGr (its fake Ctrl goes up, D407).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Activated {
    pub previous: u64,
    pub changed: bool,
    pub left_altgr: bool,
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
    /// The compositor's keymap matched `m` (D407, D413). The first report
    /// gives every thread that has not chosen a layout the matched one; a
    /// later change answers the HKL to request for the foreground state's
    /// focus window (WM_INPUTLANGCHANGEREQUEST), `None` when it is the same.
    pub fn keymap_matched(&mut self, m: Keymap) -> Option<u64> {
        let old = self.keymap.layout.hkl;
        let first = !self.matched;
        self.matched = true;
        self.keymap = m;
        let hkl = m.layout.hkl;
        if !self.loaded.contains(&hkl) {
            self.loaded.push(hkl);
        }
        self.current = hkl;
        if first {
            for t in self.threads.values_mut().filter(|t| !t.chosen) {
                t.hkl = hkl;
                t.dead = None;
            }
            return None;
        }
        (hkl != old).then_some(hkl)
    }

    fn thread(&mut self, tid: u32) -> &mut Thread {
        let current = self.current;
        self.threads.entry(tid).or_insert(Thread { hkl: current, chosen: false, dead: None })
    }

    /// GetKeyboardLayout: thread `tid`'s active layout.
    pub fn layout_of(&mut self, tid: u32) -> u64 {
        self.thread(tid).hkl
    }

    /// The layout data of thread `tid`, and its keymap (an unknown layout's
    /// moved letters when the thread has the matched layout).
    pub fn keymap_of(&mut self, tid: u32) -> Keymap {
        let hkl = self.layout_of(tid);
        self.keymap_for(hkl)
    }

    /// Does thread `tid` type through an unknown layout (D407, D419)?
    pub fn unknown_for(&self, tid: u32) -> bool {
        let hkl = self.threads.get(&tid).map_or(self.current, |t| t.hkl);
        self.keymap.unknown() && hkl == self.keymap.layout.hkl
    }

    fn keymap_for(&self, hkl: u64) -> Keymap {
        if hkl == self.keymap.layout.hkl {
            return self.keymap;
        }
        Keymap { layout: by_hkl(hkl).unwrap_or(self.keymap.layout), letters: None, level3: false }
    }

    /// The layout of `hkl` for a query: 0 is the calling thread's; an HKL
    /// minwine has no table for is `None` (the Ex functions' bad HKL).
    pub fn query_layout(&mut self, tid: u32, hkl: u64) -> Option<&'static Layout> {
        let hkl = if hkl == 0 { self.layout_of(tid) } else { hkl };
        by_hkl(hkl)
    }

    /// Thread `tid`'s dead-key state for layout `hkl` (a dead key armed
    /// under another layout is not pending for it).
    pub fn dead_state(&mut self, tid: u32, hkl: u64) -> DeadState {
        self.thread(tid).dead.and_then(|(h, d)| (h == hkl).then_some(d))
    }

    /// The dead-key state a query under `hkl` left: armed, consumed, or as
    /// it was (`before`, a query that neither read nor stored it).
    pub fn set_dead_state(&mut self, tid: u32, hkl: u64, before: DeadState, dead: DeadState) {
        let t = self.thread(tid);
        if dead != before {
            t.dead = dead.map(|d| (hkl, d));
        }
    }

    /// GetKeyboardLayoutList: the loaded layouts, the current one at least.
    pub fn list(&mut self) -> Vec<u64> {
        if self.loaded.is_empty() {
            self.loaded.push(self.current);
        }
        self.loaded.clone()
    }

    /// LoadKeyboardLayout(`klid`, `flags`) (D407; r1 and r2 `kl-load-*`):
    /// flags outside KLF_* are ERROR_INVALID_FLAGS.
    pub fn load(&mut self, klid: &str, flags: u32) -> Result<Loaded, u32> {
        if flags & !KLF_VALID != 0 {
            return Err(INVALID_FLAGS);
        }
        let Some(l) = by_klid(klid) else {
            let real = klid.len() == 8 && klid.bytes().all(|b| b.is_ascii_hexdigit()) && klid != "00000000";
            return Ok(Loaded::Default { hkl: self.keymap.layout.hkl, real });
        };
        self.list();
        if !self.loaded.contains(&l.hkl) {
            self.loaded.push(l.hkl);
        }
        // KLF_ACTIVATE is user32's ActivateKeyboardLayout after the load,
        // with its notifications.
        Ok(Loaded::Table(l.hkl))
    }

    /// ActivateKeyboardLayout(`hkl`, `flags`) for thread `tid` (D407; r1
    /// and r2 `kl-activate-*`): HKL_NEXT and HKL_PREV cycle the list; a bad
    /// HKL is `None` (0, error 0); KLF_SETFORPROCESS sets every thread.
    pub fn activate(&mut self, tid: u32, hkl: u64, flags: u32) -> Option<Activated> {
        let previous = self.layout_of(tid);
        let list = self.list();
        let target = match hkl {
            HKL_NEXT | HKL_PREV => {
                let i = list.iter().position(|h| *h == previous).unwrap_or(0);
                let n = list.len();
                if hkl == HKL_NEXT { list[(i + 1) % n] } else { list[(i + n - 1) % n] }
            }
            h => by_hkl(h)?.hkl,
        };
        if !self.loaded.contains(&target) {
            self.loaded.push(target);
        }
        self.current = target;
        let changed = target != previous;
        if flags & KLF_SETFORPROCESS != 0 {
            for t in self.threads.values_mut() {
                if t.hkl != target {
                    *t = Thread { hkl: target, chosen: true, dead: None };
                }
            }
        }
        if changed {
            *self.thread(tid) = Thread { hkl: target, chosen: true, dead: None };
        } else {
            self.thread(tid).chosen = true;
        }
        let left_altgr = changed && by_hkl(previous).is_some_and(|l| l.altgr());
        Some(Activated { previous, changed, left_altgr })
    }

    /// UnloadKeyboardLayout (r2 `kl-unload-*`): TRUE when `hkl` was loaded;
    /// NULL removes the last layout of the list.
    pub fn unload(&mut self, hkl: u64) -> bool {
        self.list();
        if hkl == 0 {
            return self.loaded.pop().is_some();
        }
        match self.loaded.iter().position(|h| *h == hkl) {
            Some(i) => {
                self.loaded.remove(i);
                true
            }
            None => false,
        }
    }

    /// A thread ended: its keyboard goes.
    pub fn end_thread(&mut self, tid: u32) {
        self.threads.remove(&tid);
        self.texts.retain(|(t, _), _| *t != tid);
    }

    /// SDL's text that the key-down just queued made (D406): kept for
    /// TranslateMessage when the layout is unknown (D419).
    pub fn key_text(&mut self, text: &str) {
        if let Some(k) = self.last_down.take() {
            self.texts.insert(k, text.encode_utf16().collect());
        }
    }

    /// The text SDL gave thread `tid`'s key with scan code `sc` (with
    /// [`E0`] for an extended key) at its newest key-down, if any.
    pub fn text_of(&self, tid: u32, sc: u16) -> Option<&[u16]> {
        self.texts.get(&(tid, sc)).map(Vec::as_slice)
    }

    /// One of the process's surfaces gained the keyboard focus: the
    /// modifiers held now are reported next (D406), and the ones released
    /// while another program had the keyboard go up (D427).
    pub fn focus_gained(&mut self, input: &mut Input) {
        self.entering = true;
        input.release_modifiers();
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
        self.last_down = None;
        let sc = from_evdev(raw).ok_or(Unmapped(raw))?;
        // The logical focus of the foreground state; with no focus window,
        // its active window gets SYS messages; with neither, nothing. The
        // virtual key is the receiving thread's layout's (D406).
        let target = match (input.foreground_focus(), input.foreground_window()) {
            (0, 0) => None,
            (0, active) => Some((active, true)),
            (f, _) => Some((f, false)),
        }
        .and_then(|(h, no_focus)| windows.get(h).ok().map(|w| (h, no_focus, w.owner.tid)));
        let keymap = match target {
            Some((_, _, tid)) => self.keymap_of(tid),
            None => self.keymap_for(self.current),
        };
        let held = self.held.iter().position(|(s, _)| *s == sc);
        let vk = match held {
            Some(i) => self.held[i].1,
            None => generic(keymap.vk_of_scan(sc, mods & MOD_NUM != 0, mods & MOD_SHIFT != 0)),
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
            // the asynchronous state and every input state, no message
            // (D406, D427); the next one may be another.
            let lp = make(1, byte, ext, false, false, false);
            apply(&mut input.async_keys.0, vk, lp, true);
            input.modifier_held(vk, lp);
            self.entering = true;
            return Ok(Vec::new());
        }
        let altgr = sc == E0 | 0x38 && keymap.altgr();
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
        let Some((hwnd, no_focus, tid)) = target else { return Ok(Vec::new()) };
        if down && keymap.unknown() {
            self.texts.remove(&(tid, sc));
            self.last_down = Some((tid, sc));
        }
        let msg = |message: u32, vk: u8, lparam: u32| {
            (
                tid,
                Message {
                    hwnd,
                    message,
                    wparam: u64::from(vk),
                    lparam: u64::from(lparam),
                    time: now as u32,
                    // The cursor's point is the runtime's to stamp (D429).
                    ..Message::default()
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

    /// What WH_KEYBOARD_LL sees of a key event before [`Keyboard::key`]
    /// takes it (D442; Learn, LowLevelKeyboardProc: the hook runs "before
    /// the asynchronous state of the key is updated"): one event, or two
    /// for AltGr's fake left Ctrl and right Alt. Nothing changes here. The
    /// message follows [`Keyboard::key`]'s rules without the focus (the
    /// hook comes before routing); the virtual key keeps left and right
    /// apart (KBDLLHOOKSTRUCT's vkCode); the scan code is the set-1 byte
    /// with LLKHF_EXTENDED for an E0 key, and AltGr's fake Ctrl is 0x21D.
    pub fn low_level(&self, input: &Input, windows: &Windows, press: Press) -> Vec<LowKey> {
        let Press { raw, mods, down, .. } = press;
        let Some(sc) = from_evdev(raw) else { return Vec::new() };
        let tid = match (input.foreground_focus(), input.foreground_window()) {
            (0, 0) => None,
            (0, h) | (h, _) => windows.get(h).ok().map(|w| w.owner.tid),
        };
        let hkl = tid.and_then(|t| self.threads.get(&t)).map_or(self.current, |t| t.hkl);
        let keymap = self.keymap_for(hkl);
        let vk = match self.held.iter().find(|(s, _)| *s == sc) {
            // A held key goes up with its key; its left or right form
            // from the layout.
            Some(&(_, held)) => match keymap.vk_of_scan(sc, mods & MOD_NUM != 0, mods & MOD_SHIFT != 0) {
                v if generic(v) == held => v,
                _ => held,
            },
            None => keymap.vk_of_scan(sc, mods & MOD_NUM != 0, mods & MOD_SHIFT != 0),
        };
        if vk == 0 {
            return Vec::new();
        }
        let (byte, ext) = lparam_scan(sc);
        let up = if down { 0 } else { LLKHF_UP };
        let alt = input.async_keys.down(VK_MENU);
        let ctrl = input.async_keys.down(VK_CONTROL);
        if sc == E0 | 0x38 && keymap.altgr() {
            let (m1, m2) = if down { (WM_KEYDOWN, WM_KEYDOWN) } else { (WM_KEYUP, WM_KEYUP) };
            let alt_flag = if down { LLKHF_ALTDOWN } else { 0 };
            return vec![
                LowKey { message: m1, vk: 0xA2, scan: 0x21D, flags: up },
                LowKey { message: m2, vk: 0xA5, scan: u32::from(byte), flags: up | LLKHF_EXTENDED | alt_flag },
            ];
        }
        let g = generic(vk);
        let (sys, alt_down) = if g == VK_MENU {
            if down { (!ctrl, true) } else { (self.alt_alone && !ctrl, false) }
        } else {
            ((alt && !ctrl) || g == VK_F10, alt)
        };
        let message = match (down, sys) {
            (true, false) => WM_KEYDOWN,
            (true, true) => WM_SYSKEYDOWN,
            (false, false) => WM_KEYUP,
            (false, true) => WM_SYSKEYUP,
        };
        let flags = up | if ext { LLKHF_EXTENDED } else { 0 } | if alt_down { LLKHF_ALTDOWN } else { 0 };
        vec![LowKey { message, vk, scan: u32::from(byte), flags }]
    }
}

/// KBDLLHOOKSTRUCT's flags.
pub const LLKHF_EXTENDED: u32 = 0x01;
pub const LLKHF_ALTDOWN: u32 = 0x20;
pub const LLKHF_UP: u32 = 0x80;

/// A key event as WH_KEYBOARD_LL sees it (D442): wParam, and
/// KBDLLHOOKSTRUCT's vkCode, scanCode and flags.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LowKey {
    pub message: u32,
    pub vk: u8,
    pub scan: u32,
    pub flags: u32,
}

#[cfg(test)]
#[path = "keys_tests.rs"]
mod tests;
