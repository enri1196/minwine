//! What a seat's keyboard does to the program: the focus, the keys that are
//! down, and the repeat, which Wayland leaves to the client. Nothing here
//! speaks Wayland.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use crate::window::{Mods, WindowEvent};

/// A modifier that works while it is held.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Modifier {
    Shift,
    Other,
}

/// What the keymap says of a key.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Kind {
    pub modifier: Option<Modifier>,
    pub repeats: bool,
}

/// The key that repeats.
#[derive(Debug)]
struct Repeat {
    raw: u16,
    /// When it went down: the compositor's time in milliseconds, and ours.
    time: u32,
    at: Instant,
    /// The next repeat, from then on.
    next: Duration,
}

#[derive(Debug, Default)]
pub(super) struct Keyboard {
    /// The window that has the focus.
    focus: Option<u64>,
    /// The keys down when the focus came, until its modifiers come too.
    entered: Option<Vec<u16>>,
    /// The keys the program knows as down, and what they are.
    down: BTreeMap<u16, Option<Modifier>>,
    mods: Mods,
    /// The delay before the first repeat and the time between two.
    rate: Option<(Duration, Duration)>,
    repeat: Option<Repeat>,
}

impl Keyboard {
    /// The compositor's repeat: `rate` in a second, 0 for none, after `delay`
    /// milliseconds.
    pub(super) fn set_rate(&mut self, rate: i32, delay: i32) {
        let rate = rate.clamp(0, 1000) as u32;
        self.rate = (rate > 0)
            .then(|| (Duration::from_millis(delay.max(0).unsigned_abs().into()), Duration::from_secs(1) / rate));
        if self.rate.is_none() {
            self.repeat = None;
        }
    }

    /// Window `id` has the focus now, while `keys` are down.
    pub(super) fn enter(&mut self, id: u64, keys: Vec<u16>, out: &mut Vec<WindowEvent>) {
        self.leave(out);
        self.focus = Some(id);
        self.entered = Some(keys);
        out.push(WindowEvent::Focus(id, true));
    }

    /// The focus is gone. The keys that are down are up for the program,
    /// which hears no more of them.
    pub(super) fn leave(&mut self, out: &mut Vec<WindowEvent>) {
        if let Some(id) = self.focus {
            out.push(WindowEvent::Focus(id, false));
            self.forget(id);
        }
    }

    /// Window `id` is destroyed: what it had goes without a word.
    pub(super) fn forget(&mut self, id: u64) {
        if self.focus == Some(id) {
            self.focus = None;
            self.entered = None;
            self.down.clear();
            self.repeat = None;
        }
    }

    pub(super) fn focus(&self) -> Option<u64> {
        self.focus
    }

    /// The modifiers and locks are `mods` now. Those that come with the focus
    /// tell the program what is locked and which modifiers are held.
    pub(super) fn modifiers(&mut self, mods: Mods, kind: impl Fn(u16) -> Kind, out: &mut Vec<WindowEvent>) {
        self.mods = mods;
        self.settle(kind, out);
    }

    /// The keys that were down when the focus came: the program gets the
    /// modifiers among them, since they work on its keys, and no other key.
    fn settle(&mut self, kind: impl Fn(u16) -> Kind, out: &mut Vec<WindowEvent>) {
        let (Some(id), Some(keys)) = (self.focus, self.entered.take()) else { return };
        out.push(WindowEvent::Locks(self.mods));
        for raw in keys {
            let modifier = kind(raw).modifier;
            if modifier.is_some() {
                self.press(id, raw, modifier, out);
            }
        }
    }

    fn press(&mut self, id: u64, raw: u16, modifier: Option<Modifier>, out: &mut Vec<WindowEvent>) {
        // The compositor's modifiers come after the key.
        self.mods.shift |= modifier == Some(Modifier::Shift);
        let repeat = self.down.insert(raw, modifier).is_some();
        out.push(WindowEvent::Key { id, raw, mods: self.mods, down: true, repeat, reset: false });
    }

    /// Key `raw` went `down` or up at the compositor's `time`, in
    /// milliseconds, and `now`.
    pub(super) fn key(
        &mut self,
        raw: u16,
        down: bool,
        time: u32,
        now: Instant,
        kind: impl Fn(u16) -> Kind,
        out: &mut Vec<WindowEvent>,
    ) {
        self.settle(&kind, out);
        let Some(id) = self.focus else { return };
        if down {
            let Kind { modifier, repeats } = kind(raw);
            self.press(id, raw, modifier, out);
            // One that does not repeat leaves the other to it.
            if let (true, Some((delay, _))) = (repeats, self.rate) {
                self.repeat = Some(Repeat { raw, time, at: now, next: delay });
            }
            return;
        }
        if self.repeat.as_ref().is_some_and(|r| r.raw == raw) {
            // Those that were due before it went up.
            let held = self.repeat.as_ref().map_or(0, |r| time.wrapping_sub(r.time));
            self.repeat_until(Duration::from_millis(held.into()), out);
            self.repeat = None;
        }
        if let Some(modifier) = self.down.remove(&raw) {
            if modifier == Some(Modifier::Shift) {
                self.mods.shift = self.down.values().any(|m| *m == Some(Modifier::Shift));
            }
            out.push(WindowEvent::Key { id, raw, mods: self.mods, down: false, repeat: false, reset: false });
        }
    }

    /// The repeats that are due `now`.
    pub(super) fn tick(&mut self, now: Instant, out: &mut Vec<WindowEvent>) {
        if let Some(r) = &self.repeat {
            self.repeat_until(now.saturating_duration_since(r.at), out);
        }
    }

    fn repeat_until(&mut self, held: Duration, out: &mut Vec<WindowEvent>) {
        let (Some(id), Some(r), Some((_, every))) = (self.focus, &mut self.repeat, self.rate) else { return };
        while r.next <= held {
            r.next += every;
            out.push(WindowEvent::Key { id, raw: r.raw, mods: self.mods, down: true, repeat: true, reset: false });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: u16 = 30;
    const B: u16 = 48;
    const SHIFT: u16 = 42;
    const RIGHT_SHIFT: u16 = 54;
    const CONTROL: u16 = 29;

    fn kind(raw: u16) -> Kind {
        let modifier = match raw {
            SHIFT | RIGHT_SHIFT => Some(Modifier::Shift),
            CONTROL => Some(Modifier::Other),
            _ => None,
        };
        Kind { modifier, repeats: modifier.is_none() }
    }

    /// The events in short: `+30` down, `=30` a repeat, `-30` up, each with
    /// `s` when Shift is held.
    fn short(out: &mut Vec<WindowEvent>) -> String {
        let one = |e| match e {
            WindowEvent::Focus(id, on) => format!("{}{id}", if on { "in" } else { "out" }),
            WindowEvent::Locks(m) => format!("locks{}", if m.caps { "c" } else { "" }),
            WindowEvent::Key { raw, mods, down, repeat, reset: false, .. } => {
                let sign = if repeat { '=' } else { ['-', '+'][usize::from(down)] };
                format!("{sign}{raw}{}", if mods.shift { "s" } else { "" })
            }
            e => format!("{e:?}"),
        };
        std::mem::take(out).into_iter().map(one).collect::<Vec<_>>().join(" ")
    }

    struct Test {
        k: Keyboard,
        start: Instant,
        out: Vec<WindowEvent>,
    }

    impl Test {
        /// A keyboard whose window 1 has the focus; it repeats 25 times a
        /// second after 600 ms.
        fn new() -> Test {
            let mut t = Test { k: Keyboard::default(), start: Instant::now(), out: Vec::new() };
            t.k.set_rate(25, 600);
            t.k.enter(1, Vec::new(), &mut t.out);
            t.k.modifiers(Mods::default(), kind, &mut t.out);
            assert_eq!(short(&mut t.out), "in1 locks");
            t
        }

        /// Key `raw` at `ms`; the compositor's clock is near its end.
        fn key(&mut self, raw: u16, down: bool, ms: u32) -> String {
            let now = self.start + Duration::from_millis(ms.into());
            self.k.key(raw, down, (u32::MAX - 100).wrapping_add(ms), now, kind, &mut self.out);
            short(&mut self.out)
        }

        fn tick(&mut self, ms: u64) -> String {
            self.k.tick(self.start + Duration::from_millis(ms), &mut self.out);
            short(&mut self.out)
        }
    }

    #[test]
    fn a_held_key_repeats_until_it_goes_up() {
        let mut t = Test::new();
        assert_eq!(t.key(A, true, 0), "+30");
        assert_eq!(t.tick(599), "");
        assert_eq!(t.tick(600), "=30");
        assert_eq!(t.tick(639), "");
        assert_eq!(t.tick(721), "=30 =30 =30");
        assert_eq!(t.key(A, false, 765), "=30 -30", "the one due at 760, before the key went up");
        assert_eq!(t.tick(2000), "");
    }

    #[test]
    fn the_key_pressed_last_repeats() {
        let mut t = Test::new();
        t.key(A, true, 0);
        assert_eq!(t.key(B, true, 100), "+48");
        assert_eq!(t.tick(700), "=48");
        assert_eq!(t.key(A, false, 710), "-30");
        assert_eq!(t.tick(740), "=48", "another key's release changes nothing");
        assert_eq!(t.key(SHIFT, true, 750), "+42s");
        assert_eq!(t.tick(780), "=48s", "and a modifier only shifts it");
    }

    #[test]
    fn no_rate_no_repeat() {
        let mut t = Test::new();
        t.key(A, true, 0);
        t.k.set_rate(0, 600);
        assert_eq!(t.tick(5000), "");
        t.k.set_rate(-1, -1);
        assert_eq!(t.key(B, true, 5000), "+48");
        assert_eq!(t.tick(9000), "");
        t.k.set_rate(i32::MAX, -5);
        t.key(A, true, 9000);
        assert_eq!(t.tick(9001), "=30 =30", "a thousand in a second at most");
    }

    #[test]
    fn shift_is_held_from_its_key_to_the_last_one_up() {
        let mut t = Test::new();
        assert_eq!(t.key(SHIFT, true, 0), "+42s");
        assert_eq!(t.key(RIGHT_SHIFT, true, 1), "+54s");
        assert_eq!(t.key(SHIFT, false, 2), "-42s");
        assert_eq!(t.key(RIGHT_SHIFT, false, 3), "-54");
        // What the compositor says is what counts.
        t.k.modifiers(Mods { shift: true, ..Mods::default() }, kind, &mut t.out);
        assert_eq!(t.key(A, true, 4), "+30s");
    }

    #[test]
    fn the_focus_brings_the_modifiers_and_takes_the_keys() {
        let mut t = Test::new();
        t.key(A, true, 0);
        t.k.leave(&mut t.out);
        assert_eq!(short(&mut t.out), "out1");
        assert_eq!(t.tick(5000), "", "nothing repeats");
        assert_eq!(t.key(A, false, 5000), "");
        t.k.enter(2, vec![SHIFT, A, CONTROL], &mut t.out);
        assert_eq!(short(&mut t.out), "in2");
        t.k.modifiers(Mods { shift: true, caps: true, ..Mods::default() }, kind, &mut t.out);
        assert_eq!(short(&mut t.out), "locksc +42s +29s");
        assert_eq!(t.key(A, false, 5001), "", "the program did not get it down");
        assert_eq!(t.key(SHIFT, false, 5002), "-42");
        // A key before the modifiers.
        t.k.enter(1, vec![SHIFT], &mut t.out);
        assert_eq!(t.key(B, true, 5003), "out2 in1 locksc +42s +48s");
    }

    #[test]
    fn a_destroyed_window_loses_the_focus_silently() {
        let mut t = Test::new();
        t.key(A, true, 0);
        t.k.forget(2);
        assert_eq!(t.k.focus(), Some(1));
        t.k.forget(1);
        assert_eq!((t.tick(5000), t.key(A, false, 5000)), (String::new(), String::new()));
        t.k.leave(&mut t.out);
        assert_eq!(short(&mut t.out), "");
    }

    #[test]
    fn a_key_down_twice_repeats() {
        let mut t = Test::new();
        t.key(A, true, 0);
        assert_eq!(t.key(A, true, 1), "=30");
    }
}
