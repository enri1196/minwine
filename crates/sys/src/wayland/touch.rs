//! Fingers and pens do what a mouse does, as on Windows for a program that
//! does not ask for more (D429): the first finger is the left button, and a
//! pen moves the pointer before it touches. Nothing here speaks Wayland.

use super::pointer::{LEFT, Pointer};
use crate::window::{SOURCE_PEN, SOURCE_TOUCH, WindowEvent};

/// The fingers on a seat's screen.
#[derive(Debug)]
pub(super) struct Touch {
    /// The one that counts, while it is down.
    finger: Option<i32>,
    mouse: Pointer,
}

impl Default for Touch {
    fn default() -> Touch {
        Touch { finger: None, mouse: Pointer::new(SOURCE_TOUCH) }
    }
}

impl Touch {
    pub(super) fn focus(&self) -> Option<u64> {
        self.mouse.focus()
    }

    /// `finger` came down in window `id`.
    pub(super) fn down(&mut self, finger: i32, id: u64, at: (f64, f64), out: &mut Vec<WindowEvent>) {
        if self.finger.is_none() {
            self.finger = Some(finger);
            self.mouse.enter(id, at, out);
            self.mouse.button(LEFT, true, out);
        }
    }

    pub(super) fn motion(&mut self, finger: i32, to: (f64, f64)) {
        if self.finger == Some(finger) {
            self.mouse.motion(to);
        }
    }

    pub(super) fn frame(&mut self, out: &mut Vec<WindowEvent>) {
        self.mouse.frame(out);
    }

    /// `finger` went up; `None` when the compositor takes them all for a
    /// gesture of its own.
    pub(super) fn up(&mut self, finger: Option<i32>, out: &mut Vec<WindowEvent>) {
        if finger.is_none() || self.finger == finger {
            self.finger = None;
            self.mouse.drop_focus(out);
        }
    }

    /// Window `id` is destroyed.
    pub(super) fn forget(&mut self, id: u64, out: &mut Vec<WindowEvent>) {
        self.mouse.forget(id, out);
    }
}

/// A pen, as its frame leaves it.
#[derive(Debug)]
pub(super) struct Pen {
    mouse: Pointer,
    /// What this frame told.
    came: Option<u64>,
    went: bool,
    at: Option<(f64, f64)>,
    tip: Option<bool>,
    buttons: Vec<(u32, bool)>,
}

impl Default for Pen {
    fn default() -> Pen {
        Pen { mouse: Pointer::new(SOURCE_PEN), came: None, went: false, at: None, tip: None, buttons: Vec::new() }
    }
}

impl Pen {
    pub(super) fn focus(&self) -> Option<u64> {
        self.mouse.focus()
    }

    /// It is over window `id`.
    pub(super) fn near(&mut self, id: u64) {
        self.came = Some(id);
    }

    pub(super) fn away(&mut self) {
        self.went = true;
    }

    pub(super) fn motion(&mut self, to: (f64, f64)) {
        self.at = Some(to);
    }

    /// Its tip touches the tablet, or no more.
    pub(super) fn tip(&mut self, down: bool) {
        self.tip = Some(down);
    }

    /// The button with evdev code `code` went `down` or up.
    pub(super) fn button(&mut self, code: u32, down: bool) {
        // The one by the tip is the right button, the next the middle one.
        let code = match code {
            0x14B => LEFT + 1,
            0x14C => LEFT + 2,
            0x149 => LEFT + 3,
            _ => code,
        };
        self.buttons.push((code, down));
    }

    pub(super) fn frame(&mut self, out: &mut Vec<WindowEvent>) {
        let at = self.at.take();
        if let Some(id) = self.came.take() {
            self.mouse.enter(id, at.unwrap_or_default(), out);
        }
        // Nothing is drawn on the way down or up: the way comes before a
        // touch and after its end.
        if self.tip == Some(false) {
            self.mouse.button(LEFT, false, out);
        }
        if let Some(to) = at {
            self.mouse.motion(to);
        }
        if self.tip.take() == Some(true) {
            self.mouse.button(LEFT, true, out);
        }
        self.mouse.frame(out);
        for (code, down) in std::mem::take(&mut self.buttons) {
            self.mouse.button(code, down, out);
        }
        if std::mem::take(&mut self.went) {
            self.mouse.drop_focus(out);
        }
    }

    /// Window `id` is destroyed.
    pub(super) fn forget(&mut self, id: u64, out: &mut Vec<WindowEvent>) {
        self.mouse.forget(id, out);
        self.came = self.came.filter(|&c| c != id);
    }

    /// The pen is unplugged.
    pub(super) fn gone(&mut self, out: &mut Vec<WindowEvent>) {
        self.mouse.drop_focus(out);
    }
}

#[cfg(test)]
mod tests {
    use super::super::pointer::short;
    use super::*;

    #[test]
    fn the_first_finger_is_the_left_button() {
        let (mut t, mut out) = (Touch::default(), Vec::new());
        t.down(3, 1, (10.0, 20.0), &mut out);
        t.frame(&mut out);
        assert_eq!(short(&mut out), "in1 touch:10,20(0,0) touch:+0@10,20");
        t.down(4, 1, (50.0, 50.0), &mut out);
        t.motion(4, (60.0, 60.0));
        t.motion(3, (12.0, 21.0));
        t.frame(&mut out);
        assert_eq!(short(&mut out), "touch:12,21(2,1)");
        t.up(Some(4), &mut out);
        assert_eq!((short(&mut out), t.focus()), (String::new(), Some(1)));
        t.up(Some(3), &mut out);
        assert_eq!((short(&mut out), t.focus()), ("touch:-0@12,21".into(), None));
        t.down(4, 2, (1.0, 1.0), &mut out);
        t.up(None, &mut out);
        assert_eq!(short(&mut out), "in2 touch:1,1(0,0) touch:+0@1,1 touch:-0@1,1");
    }

    #[test]
    fn a_finger_still_down_on_a_destroyed_window_does_nothing_more() {
        let (mut t, mut out) = (Touch::default(), Vec::new());
        t.down(1, 1, (1.0, 1.0), &mut out);
        t.forget(1, &mut out);
        short(&mut out);
        t.motion(1, (5.0, 5.0));
        t.frame(&mut out);
        t.up(Some(1), &mut out);
        assert_eq!(short(&mut out), "");
        t.down(1, 2, (1.0, 1.0), &mut out);
        assert_eq!(t.focus(), Some(2));
    }

    #[test]
    fn a_pen_moves_then_draws() {
        let (mut p, mut out) = (Pen::default(), Vec::new());
        p.near(1);
        p.motion((10.0, 20.0));
        assert_eq!(short(&mut out), "");
        p.frame(&mut out);
        assert_eq!(short(&mut out), "in1 pen:10,20(0,0)");
        // The way comes before the touch, whatever order they are told in.
        p.tip(true);
        p.motion((11.0, 20.0));
        p.frame(&mut out);
        assert_eq!(short(&mut out), "pen:11,20(1,0) pen:+0@11,20");
        p.motion((15.0, 20.0));
        p.tip(false);
        p.frame(&mut out);
        assert_eq!(short(&mut out), "pen:-0@11,20 pen:15,20(4,0)");
        p.button(0x14B, true);
        p.frame(&mut out);
        p.button(0x14B, false);
        p.button(0x14C, true);
        p.away();
        p.frame(&mut out);
        assert_eq!(short(&mut out), "pen:+1@15,20 pen:-1@15,20 pen:+2@15,20 pen:-2@15,20");
        assert_eq!(p.focus(), None);
    }
}
