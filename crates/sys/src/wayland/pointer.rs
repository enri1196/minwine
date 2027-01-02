//! What a seat's pointer does to the program: its window, its point, the
//! buttons and the wheel, a frame of the compositor's at a time (D429).
//! Nothing here speaks Wayland.

use std::time::{Duration, Instant};

use super::hold::Warp;
use crate::window::{FIXED_ONE, WindowEvent};

/// The left button's evdev code; the other four follow it.
pub(super) const LEFT: u32 = 0x110;

/// A point in a window's logical units, fixed point with [`FIXED_ONE`].
type Point = (i32, i32);

/// How the compositor told of a turn of the wheel, the best way last. It may
/// tell one turn in several ways.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Turn {
    /// The way a finger went, in logical units.
    Way,
    /// Whole notches.
    Notches,
    /// 120ths of a notch.
    Fine,
}

impl Turn {
    /// `value` in thousandths of a notch. Compositors move 10 units for one.
    fn milli(self, value: f64) -> i32 {
        let one = match self {
            Turn::Way => 10.0,
            Turn::Notches => 1.0,
            Turn::Fine => 120.0,
        };
        (value / one * 1000.0).round() as i32
    }
}

/// How long a compositor may take to tell of a move that it was asked for. It
/// tells nothing when the mouse was there already.
const MOVE_LIMIT: Duration = Duration::from_millis(50);

/// By default a mouse.
#[derive(Debug, Default)]
pub(super) struct Pointer {
    /// What moves it, for the program: `SOURCE_MOUSE` and its like.
    source: u8,
    /// The window it is in.
    focus: Option<u64>,
    /// Where the program knows it.
    at: Point,
    /// The compositor was asked to put it there.
    asked: Option<Instant>,
    /// Where it went in this frame.
    moved: Option<Point>,
    /// In relative mode the program hears how far it went, and not where it is.
    relative: bool,
    /// How far it went in this frame, in relative mode.
    way: Point,
    /// The turns of this frame: down, then right.
    turns: [Option<(Turn, f64)>; 2],
    /// The program's buttons that are down, a bit each.
    down: u8,
}

fn fixed((x, y): (f64, f64)) -> Point {
    let one = f64::from(FIXED_ONE);
    ((x * one).round() as i32, (y * one).round() as i32)
}

impl Pointer {
    pub(super) fn new(source: u8) -> Pointer {
        Pointer { source, ..Pointer::default() }
    }

    pub(super) fn focus(&self) -> Option<u64> {
        self.focus
    }

    /// Where the program knows it, in fixed point.
    pub(super) fn at(&self) -> Point {
        self.at
    }

    /// The compositor was asked `now` to put it at `to`.
    pub(super) fn warped(&mut self, to: Point, warp: Warp, now: Instant, out: &mut Vec<WindowEvent>) {
        self.moved = Some(to);
        self.step(out);
        self.asked = (warp == Warp::Asked).then_some(now);
    }

    /// Relative mode begins or ends.
    pub(super) fn set_relative(&mut self, on: bool, out: &mut Vec<WindowEvent>) {
        if on != self.relative {
            self.step(out);
            self.relative = on;
        }
    }

    /// It went `by` in relative mode.
    pub(super) fn relative(&mut self, by: (f64, f64)) {
        let (dx, dy) = fixed(by);
        self.way = (self.way.0 + dx, self.way.1 + dy);
    }

    /// The compositor may still be moving it.
    pub(super) fn moving(&self, now: Instant) -> bool {
        self.asked.is_some_and(|at| now.saturating_duration_since(at) < MOVE_LIMIT)
    }

    /// When it counts as moved without a word from the compositor.
    pub(super) fn due(&self, now: Instant) -> Option<Instant> {
        self.asked.filter(|_| self.moving(now)).map(|at| at + MOVE_LIMIT)
    }

    /// It came into window `id`.
    pub(super) fn enter(&mut self, id: u64, to: (f64, f64), out: &mut Vec<WindowEvent>) {
        self.leave(out);
        self.focus = Some(id);
        self.at = fixed(to);
        out.push(WindowEvent::PointerFocus { id, inside: true });
        // The program hears where it is, wherever it was before.
        let (x, y) = self.at;
        out.push(WindowEvent::PointerMotion { id, x, y, dx: 0, dy: 0, relative: false, source: self.source });
    }

    /// It left its window. No button is down any more for the program, which
    /// does not hear of their going up elsewhere.
    pub(super) fn leave(&mut self, out: &mut Vec<WindowEvent>) {
        if let Some(id) = self.focus {
            self.drop_focus(out);
            out.push(WindowEvent::PointerFocus { id, inside: false });
        }
    }

    /// It is in no window now, and lets go of its buttons, but the program is
    /// not told that it left.
    pub(super) fn drop_focus(&mut self, out: &mut Vec<WindowEvent>) {
        let Some(id) = self.focus else { return };
        self.step(out);
        for button in 0..5 {
            if self.down & 1 << button != 0 {
                self.press(id, button, false, out);
            }
        }
        *self = Pointer::new(self.source);
    }

    /// Window `id` is destroyed.
    pub(super) fn forget(&mut self, id: u64, out: &mut Vec<WindowEvent>) {
        if self.focus == Some(id) {
            self.drop_focus(out);
        }
    }

    pub(super) fn motion(&mut self, to: (f64, f64)) {
        self.moved = Some(fixed(to));
        self.asked = None;
    }

    fn step(&mut self, out: &mut Vec<WindowEvent>) {
        let Some(id) = self.focus else { return };
        let moved = self.moved.take();
        if self.relative {
            self.at = moved.unwrap_or(self.at);
            let ((x, y), (dx, dy)) = (self.at, std::mem::take(&mut self.way));
            if (dx, dy) != (0, 0) {
                out.push(WindowEvent::PointerMotion { id, x, y, dx, dy, relative: true, source: self.source });
            }
            return;
        }
        let Some((x, y)) = moved else { return };
        let (dx, dy) = (x - self.at.0, y - self.at.1);
        if (dx, dy) != (0, 0) {
            self.at = (x, y);
            out.push(WindowEvent::PointerMotion { id, x, y, dx, dy, relative: false, source: self.source });
        }
    }

    /// The button with evdev code `code` went `down` or up.
    pub(super) fn button(&mut self, code: u32, down: bool, out: &mut Vec<WindowEvent>) {
        let Some(id) = self.focus else { return };
        // Windows' order: left, right, middle, and the two at the side.
        let button = match code {
            LEFT..=0x114 => (code - LEFT) as u8,
            _ => return out.push(WindowEvent::PointerIgnored),
        };
        // It is pressed where the pointer went in the same frame.
        self.step(out);
        if (self.down & 1 << button != 0) != down {
            self.press(id, button, down, out);
        }
    }

    fn press(&mut self, id: u64, button: u8, down: bool, out: &mut Vec<WindowEvent>) {
        self.down ^= 1 << button;
        let (x, y) = self.at;
        out.push(WindowEvent::PointerButton { id, button, down, x, y, source: self.source });
    }

    /// The wheel turned by `value`, down or right positive.
    pub(super) fn turn(&mut self, turn: Turn, horizontal: bool, value: f64) {
        let t = &mut self.turns[usize::from(horizontal)];
        *t = match *t {
            Some((had, _)) if had > turn => return,
            Some((had, v)) if had == turn => Some((turn, v + value)),
            _ => Some((turn, value)),
        };
    }

    /// The compositor's frame ends: what was told belongs together.
    pub(super) fn frame(&mut self, out: &mut Vec<WindowEvent>) {
        self.step(out);
        let [down, right] = std::mem::take(&mut self.turns).map(|t| t.map_or(0, |(turn, v)| turn.milli(v)));
        if let Some(id) = self.focus
            && (down, right) != (0, 0)
        {
            let (x, y) = self.at;
            // Away from the user is positive.
            out.push(WindowEvent::PointerWheel { id, x, y, wheel_x: right, wheel_y: -down });
        }
    }
}

/// The events in short, for the tests; points in whole units.
#[cfg(test)]
pub(super) fn short(out: &mut Vec<WindowEvent>) -> String {
    let by = |source| ["", "touch:", "pen:"][usize::from(source)];
    let one = |e| match e {
        WindowEvent::PointerFocus { id, inside } => format!("{}{id}", if inside { "in" } else { "out" }),
        WindowEvent::PointerMotion { x, y, dx, dy, relative: false, source, .. } => {
            format!("{}{},{}({},{})", by(source), x / 256, y / 256, dx / 256, dy / 256)
        }
        WindowEvent::PointerMotion { dx, dy, relative: true, .. } => format!("by{},{}", dx / 256, dy / 256),
        WindowEvent::PointerButton { button, down, x, y, source, .. } => {
            format!("{}{}{button}@{},{}", by(source), if down { '+' } else { '-' }, x / 256, y / 256)
        }
        WindowEvent::PointerWheel { wheel_x, wheel_y, .. } => format!("wheel{wheel_x},{wheel_y}"),
        e => format!("{e:?}"),
    };
    std::mem::take(out).into_iter().map(one).collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn inside() -> (Pointer, Vec<WindowEvent>) {
        let (mut p, mut out) = (Pointer::default(), Vec::new());
        p.enter(1, (10.0, 20.0), &mut out);
        p.frame(&mut out);
        assert_eq!(short(&mut out), "in1 10,20(0,0)");
        (p, out)
    }

    #[test]
    fn a_frame_has_one_motion_and_the_click_is_where_it_went() {
        let (mut p, mut out) = inside();
        p.motion((11.0, 20.0));
        p.motion((15.0, 25.0));
        p.frame(&mut out);
        assert_eq!(short(&mut out), "15,25(5,5)");
        p.motion((16.0, 25.0));
        p.button(0x111, true, &mut out);
        p.frame(&mut out);
        assert_eq!(short(&mut out), "16,25(1,0) +1@16,25");
        p.motion((16.0, 25.0));
        p.frame(&mut out);
        assert_eq!(short(&mut out), "", "it did not move");
        p.motion((-3.0, 25.0));
        p.frame(&mut out);
        assert_eq!(short(&mut out), "-3,25(-19,0)", "outside while a button is held");
    }

    #[test]
    fn a_move_that_was_asked_for_is_told_once() {
        let (mut p, mut out) = inside();
        let now = Instant::now();
        p.warped((30 * 256, 40 * 256), Warp::Asked, now, &mut out);
        assert_eq!(short(&mut out), "30,40(20,20)");
        assert!(p.moving(now) && !p.moving(now + MOVE_LIMIT));
        p.motion((30.0, 40.0));
        p.frame(&mut out);
        assert_eq!(short(&mut out), "");
        assert!(!p.moving(now), "the compositor told");
        p.warped((30 * 256, 40 * 256), Warp::Done, now, &mut out);
        assert!(!p.moving(now) && out.is_empty());
    }

    #[test]
    fn relative_mode_tells_the_way_and_no_place() {
        let (mut p, mut out) = inside();
        p.motion((12.0, 20.0));
        p.set_relative(true, &mut out);
        assert_eq!(short(&mut out), "12,20(2,0)", "it went there before");
        // One motion in both ways, while the lock is not on yet.
        p.motion((15.0, 20.0));
        p.relative((3.5, 0.0));
        p.relative((0.5, -1.0));
        p.button(0x110, true, &mut out);
        p.frame(&mut out);
        assert_eq!(short(&mut out), "by4,-1 +0@15,20");
        p.set_relative(false, &mut out);
        p.motion((16.0, 20.0));
        p.frame(&mut out);
        assert_eq!(short(&mut out), "16,20(1,0)");
    }

    #[test]
    fn the_buttons_are_in_windows_order() {
        let (mut p, mut out) = inside();
        for code in 0x110..=0x115 {
            p.button(code, true, &mut out);
        }
        assert_eq!(short(&mut out), "+0@10,20 +1@10,20 +2@10,20 +3@10,20 +4@10,20 PointerIgnored");
        p.button(0x110, true, &mut out);
        assert_eq!(short(&mut out), "", "it is down already");
    }

    #[test]
    fn a_leave_lets_go_of_the_buttons() {
        let (mut p, mut out) = inside();
        p.button(0x110, true, &mut out);
        p.button(0x112, true, &mut out);
        short(&mut out);
        p.leave(&mut out);
        assert_eq!(short(&mut out), "-0@10,20 -2@10,20 out1");
        p.button(0x110, false, &mut out);
        p.motion((1.0, 1.0));
        p.turn(Turn::Fine, false, 120.0);
        p.frame(&mut out);
        assert_eq!(short(&mut out), "", "none of its business");
        p.enter(2, (1.0, 1.0), &mut out);
        p.button(0x110, true, &mut out);
        p.forget(1, &mut out);
        assert_eq!(p.focus(), Some(2));
        p.forget(2, &mut out);
        assert_eq!(short(&mut out), "in2 1,1(0,0) +0@1,1 -0@1,1");
        assert_eq!(p.focus(), None);
    }

    #[test]
    fn the_best_description_of_a_turn_counts() {
        let (mut p, mut out) = inside();
        // As sway sends one notch down.
        p.turn(Turn::Fine, false, 120.0);
        p.turn(Turn::Way, false, 15.0);
        p.frame(&mut out);
        assert_eq!(short(&mut out), "wheel0,-1000");
        p.turn(Turn::Way, false, -15.0);
        p.turn(Turn::Notches, false, -1.0);
        p.turn(Turn::Way, true, 2.5);
        p.frame(&mut out);
        assert_eq!(short(&mut out), "wheel250,1000");
        p.turn(Turn::Fine, true, 15.0);
        p.turn(Turn::Fine, true, 15.0);
        p.frame(&mut out);
        assert_eq!(short(&mut out), "wheel250,0");
        p.turn(Turn::Way, false, 0.0);
        p.frame(&mut out);
        assert_eq!(short(&mut out), "", "no turn");
    }
}
