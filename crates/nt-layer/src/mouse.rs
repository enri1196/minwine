//! The mouse (M9 Task 28, D429, D430): the cursor, the asynchronous button
//! state, pointer records waiting in a thread's input list for completion,
//! double clicks and the wheel's residuals. Pure state, like the queues: no
//! guest memory, no clock (the caller passes `now`, milliseconds), no
//! window procedure. Windows' rules are native runs r1 to r3 of
//! `m9_mouse_probe` (`docs/m9-evidence/task28-mouse-probe-r*-windows`).
use std::collections::HashMap;

pub const WM_MOUSEMOVE: u32 = 0x200;
pub const WM_LBUTTONDOWN: u32 = 0x201;
pub const WM_LBUTTONUP: u32 = 0x202;
pub const WM_RBUTTONDOWN: u32 = 0x204;
pub const WM_RBUTTONUP: u32 = 0x205;
pub const WM_MBUTTONDOWN: u32 = 0x207;
pub const WM_MBUTTONUP: u32 = 0x208;
pub const WM_MOUSEWHEEL: u32 = 0x20A;
pub const WM_XBUTTONDOWN: u32 = 0x20B;
pub const WM_XBUTTONUP: u32 = 0x20C;
pub const WM_MOUSEHWHEEL: u32 = 0x20E;
pub const WM_NCMOUSEMOVE: u32 = 0xA0;

pub const MK_LBUTTON: u64 = 0x1;
pub const MK_RBUTTON: u64 = 0x2;
pub const MK_SHIFT: u64 = 0x4;
pub const MK_CONTROL: u64 = 0x8;
pub const MK_MBUTTON: u64 = 0x10;
pub const MK_XBUTTON1: u64 = 0x20;
pub const MK_XBUTTON2: u64 = 0x40;

pub const HTCLIENT: i64 = 1;

/// WHEEL_DELTA.
pub const WHEEL_DELTA: i32 = 120;

/// The buttons in Windows' order (left, right, middle, X1, X2): their
/// virtual keys, MK_* flags and down and up messages.
pub const BUTTONS: [(u8, u64, u32, u32); 5] = [
    (0x01, MK_LBUTTON, WM_LBUTTONDOWN, WM_LBUTTONUP),
    (0x02, MK_RBUTTON, WM_RBUTTONDOWN, WM_RBUTTONUP),
    (0x04, MK_MBUTTON, WM_MBUTTONDOWN, WM_MBUTTONUP),
    (0x05, MK_XBUTTON1, WM_XBUTTONDOWN, WM_XBUTTONUP),
    (0x06, MK_XBUTTON2, WM_XBUTTONDOWN, WM_XBUTTONUP),
];

/// GetMessageExtraInfo's pen and touch signatures (D429).
pub const EXTRA_PEN: u64 = 0xFF51_5700;
pub const EXTRA_TOUCH: u64 = 0xFF51_5780;

/// Is `m` a mouse message, client (WM_MOUSEFIRST to WM_MOUSELAST) or
/// non-client (WM_NCMOUSEMOVE to WM_NCXBUTTONDBLCLK)?
pub fn is_mouse(m: u32) -> bool {
    (0x200..=0x20E).contains(&m) || (0xA0..=0xAD).contains(&m)
}

/// Is `m` a mouse move (QS_MOUSEMOVE) rather than a button or the wheel
/// (QS_MOUSEBUTTON)?
pub fn is_move(m: u32) -> bool {
    m == WM_MOUSEMOVE || m == WM_NCMOUSEMOVE
}

/// The button a mouse message is about (Windows' order) and whether it
/// goes down (a press or a double click), from the message and, for the X
/// buttons, wParam's high word.
pub fn button_of(message: u32, wparam: u64) -> Option<(usize, bool)> {
    let m = if (0xA0..=0xAD).contains(&message) { message - 0xA0 + 0x200 } else { message };
    let x = (wparam >> 16) as u16;
    match m {
        0x201 | 0x203 => Some((0, true)),
        0x202 => Some((0, false)),
        0x204 | 0x206 => Some((1, true)),
        0x205 => Some((1, false)),
        0x207 | 0x209 => Some((2, true)),
        0x208 => Some((2, false)),
        0x20B | 0x20D => Some((if x == 2 { 4 } else { 3 }, true)),
        0x20C => Some((if x == 2 { 4 } else { 3 }, false)),
        _ => None,
    }
}

/// A pointer record's kind before completion (D429).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Move,
    /// A button (Windows' order) went down or up.
    Button(u8, bool),
    /// A wheel turn: horizontal or not, in WHEEL_DELTA units.
    Wheel(bool, i32),
}

/// A pointer record waiting in an input list for the retrieving thread to
/// complete it (D430): where SDL saw it and how.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pointer {
    pub kind: Kind,
    /// The top-level window (or popup) SDL gave the event to, or the
    /// capture window.
    pub root: u64,
    /// Routed to the capture window: no hit test, no WM_SETCURSOR.
    pub captured: bool,
    /// The cursor in the physical view (D429's canonical point).
    pub x: i32,
    pub y: i32,
    /// The MK_* button flags after the event (Shift and Ctrl are added at
    /// completion, from the receiving state's keys).
    pub buttons: u64,
    /// A press a menu loop gave back (D446, window-bridge MOUSE REPLAY):
    /// completing it leaves the double-click state alone.
    pub replay: bool,
}

impl Pointer {
    /// The message completion starts from: a move, a button's client
    /// message, or the wheel's.
    pub fn base(&self) -> u32 {
        match self.kind {
            Kind::Move => WM_MOUSEMOVE,
            Kind::Button(b, down) => {
                let (_, _, d, u) = BUTTONS[usize::from(b.min(4))];
                if down { d } else { u }
            }
            Kind::Wheel(false, _) => WM_MOUSEWHEEL,
            Kind::Wheel(true, _) => WM_MOUSEHWHEEL,
        }
    }

    /// wParam before Shift and Ctrl: the buttons, an X button's number in
    /// the high word, the wheel's delta in the high word.
    pub fn wparam(&self) -> u64 {
        match self.kind {
            Kind::Move => self.buttons,
            Kind::Button(b, _) if b >= 3 => self.buttons | (u64::from(b - 2) << 16),
            Kind::Button(..) => self.buttons,
            Kind::Wheel(_, d) => self.buttons | (u64::from(d as i16 as u16) << 16),
        }
    }
}

pub const WM_MOUSELEAVE: u32 = 0x2A3;
pub const WM_NCMOUSELEAVE: u32 = 0x2A2;
pub const WM_MOUSEHOVER: u32 = 0x2A1;
pub const WM_NCMOUSEHOVER: u32 = 0x2A0;
pub const TME_HOVER: u32 = 0x1;
pub const TME_LEAVE: u32 = 0x2;
pub const TME_NONCLIENT: u32 = 0x10;
pub const TME_QUERY: u32 = 0x4000_0000;
pub const TME_CANCEL: u32 = 0x8000_0000;
/// SPI_GETMOUSEHOVERTIME, WIDTH and HEIGHT (r1 `spi-mousehover*`).
pub const HOVER_TIME: u32 = 400;
pub const HOVER_SIZE: i32 = 4;

/// A thread's TrackMouseEvent request (D430).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Track {
    pub hwnd: u64,
    pub leave: bool,
    pub nonclient: bool,
    /// The hover time, while hover is asked.
    pub hover: Option<u32>,
    /// Where and when the pointer came to rest (the thread's view, ms).
    pub anchor: (i32, i32, u64),
}

impl Track {
    /// TME_QUERY's flags.
    pub fn flags(&self) -> u32 {
        let mut f = 0;
        if self.leave {
            f |= TME_LEAVE;
        }
        if self.hover.is_some() {
            f |= TME_HOVER;
        }
        if self.nonclient && f != 0 {
            f |= TME_NONCLIENT;
        }
        f
    }
}

/// The previous press, for double clicks (D429).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Click {
    button: u8,
    hwnd: u64,
    time: u64,
    x: i32,
    y: i32,
    /// The press was itself a double click: the next press starts again.
    doubled: bool,
}

/// The process's mouse.
#[derive(Debug)]
pub struct Mouse {
    /// The cursor in the physical view; `known` once SDL reported it.
    pub x: i32,
    pub y: i32,
    pub known: bool,
    /// The top-level window (or popup) the pointer is over; 0 when it is
    /// over another client.
    pub over: u64,
    /// The buttons down now (bits in Windows' order): the asynchronous
    /// state (D429).
    pub down: u8,
    /// The buttons that went down since GetAsyncKeyState last asked for them
    /// (D1263).
    pressed: u8,
    /// SwapMouseButton: the left and right buttons change places in the
    /// messages; [`Mouse::down`] stays the hand's (Learn on GetAsyncKeyState,
    /// D1314).
    pub swapped: bool,
    /// A mouse is present.
    pub present: bool,
    /// GetDoubleClickTime (D429: 500 at the start).
    pub double_time: u32,
    last: Option<Click>,
    /// Wheel residuals per window and axis, in thousandths of a unit.
    residual: HashMap<(u64, bool), i64>,
    /// TrackMouseEvent's requests by thread (D430).
    pub tracks: HashMap<u32, Track>,
    /// The window the last completed message of the pointer went to, and
    /// whether it was a client message.
    pub target: (u64, bool),
    /// ClipCursor's rectangle in the physical view (D432).
    pub clip: Option<(i32, i32, i32, i32)>,
    /// The confinement last given to SDL: the toplevel and its rectangle
    /// in logical units (x, y, width, height).
    pub rect_sent: Option<(u64, (i32, i32, i32, i32))>,
    /// The toplevel last put in SDL relative mode (D432); `None` outside
    /// it.
    pub relative_sent: Option<u64>,
    /// The virtual cursor's fractions in relative mode (fixed point of the
    /// physical view), carried to the next move so the sum is exact.
    moved: (i64, i64),
    /// An injected move's warp, for SDL once the lock is released (D1208):
    /// the toplevel and the point in its logical units.
    pub warp: Option<(u64, i32, i32)>,
    /// The points injected moves warped to, each with the time until which
    /// the compositor's own motion there is their echo (D1208).
    echoes: Vec<((i32, i32), u64)>,
    /// Where it was, for GetMouseMovePointsEx (D1317).
    pub trail: crate::mouse_trail::Trail,
}

/// How long after an injected move the compositor's motion to the same
/// point counts as its echo, in milliseconds (D1208).
const ECHO_TIME: u64 = 100;

impl Default for Mouse {
    fn default() -> Self {
        Mouse {
            x: 0,
            y: 0,
            known: false,
            over: 0,
            down: 0,
            pressed: 0,
            swapped: false,
            present: true,
            double_time: 500,
            last: None,
            residual: HashMap::new(),
            tracks: HashMap::new(),
            target: (0, false),
            clip: None,
            rect_sent: None,
            relative_sent: None,
            moved: (0, 0),
            warp: None,
            echoes: Vec::new(),
            trail: Default::default(),
        }
    }
}

impl Mouse {
    /// The mouse moved to where it is now (D1317).
    pub fn stepped(&mut self, time: u32, extra: u64) {
        self.trail.push(crate::mouse_trail::Step { x: self.x, y: self.y, time, extra });
    }

    /// The MK_* flags of the buttons down now.
    pub fn mk(&self) -> u64 {
        let down = |i: usize| self.down & (1 << self.meant(i as u8)) != 0;
        BUTTONS.iter().enumerate().filter(|(i, _)| down(*i)).fold(0, |a, (_, b)| a | b.1)
    }

    /// The button that messages name for `button`, and the other way round.
    fn meant(&self, button: u8) -> u8 {
        if self.swapped && button < 2 { 1 - button } else { button }
    }

    /// `kind` as messages tell it, with the buttons swapped or not.
    pub fn told(&self, kind: Kind) -> Kind {
        match kind {
            Kind::Button(b, down) => Kind::Button(self.meant(b), down),
            other => other,
        }
    }

    /// SDL's button event: the asynchronous state follows at once (r1
    /// `click-async-before-get 1`).
    pub fn button(&mut self, button: u8, down: bool) {
        let bit = 1u8 << button.min(4);
        if down {
            self.down |= bit;
            self.pressed |= bit;
        } else {
            self.down &= !bit;
        }
    }

    /// GetAsyncKeyState's answer for a button's virtual key, if `vk` is one:
    /// is it down, and did it go down since the last question (D1263)?
    pub fn async_key(&mut self, vk: u8) -> Option<(bool, bool)> {
        let bit = 1 << BUTTONS.iter().position(|b| b.0 == vk)?;
        let pressed = self.pressed & bit != 0;
        self.pressed &= !bit;
        Some((self.down & bit != 0, pressed))
    }

    /// The process lost the pointer: no button is down for it any more.
    pub fn released(&mut self) {
        self.down = 0;
    }

    /// SDL's wheel turn of `milli` thousandths of a notch on `hwnd`'s
    /// `horizontal` axis, in WHEEL_DELTA units; what is below one unit is
    /// kept for the next turn (D429).
    pub fn wheel(&mut self, hwnd: u64, horizontal: bool, milli: i32) -> i32 {
        let r = self.residual.entry((hwnd, horizontal)).or_insert(0);
        let total = *r + i64::from(milli) * i64::from(WHEEL_DELTA);
        let units = total / 1000;
        *r = total % 1000;
        units.clamp(i64::from(i16::MIN), i64::from(i16::MAX)) as i32
    }

    /// A window went: its residuals and a press on it go.
    pub fn forget(&mut self, hwnd: u64) {
        self.residual.retain(|(h, _), _| *h != hwnd);
        self.tracks.retain(|_, t| t.hwnd != hwnd);
        if self.target.0 == hwnd {
            self.target = (0, false);
        }
        if self.last.is_some_and(|c| c.hwnd == hwnd) {
            self.last = None;
        }
        if self.over == hwnd {
            self.over = 0;
        }
    }

    /// A press of `button` on `hwnd` at `time` and point `at` (the
    /// receiving thread's view): is it a double click? `dblclks` is the
    /// class's CS_DBLCLKS; `size` SM_CXDOUBLECLK and SM_CYDOUBLECLK.
    /// The rectangle is half open around the previous press (r2
    /// `dbl-moved-*`); a double click is followed by a fresh press (r1
    /// `t-triple-a`); another button or window starts again.
    pub fn press(&mut self, button: u8, hwnd: u64, time: u64, at: (i32, i32), dblclks: bool, size: (i32, i32)) -> bool {
        let ((x, y), (cx, cy)) = (at, size);
        let double = dblclks
            && self.last.is_some_and(|c| {
                let (l, t) = (c.x - cx / 2, c.y - cy / 2);
                !c.doubled
                    && c.button == button
                    && c.hwnd == hwnd
                    && time.saturating_sub(c.time) < u64::from(self.double_time)
                    && x >= l
                    && x < l + cx
                    && y >= t
                    && y < t + cy
            });
        self.last = Some(Click { button, hwnd, time, x, y, doubled: double });
        double
    }

    /// A point clamped to the clip, as SetCursorPos and ClipCursor leave
    /// the cursor (r1 `cursor-clipped-*`, `cursor-after-empty 149,119`).
    pub fn clipped(&self, x: i32, y: i32) -> (i32, i32) {
        match self.clip {
            Some((l, t, r, b)) => (x.max(l).min(r - 1), y.max(t).min(b - 1)),
            None => (x, y),
        }
    }

    /// A point clamped to the clip, then to the virtual screen `screen`
    /// (left, top, right, bottom), as SetCursorPos leaves the cursor (r1
    /// `cursor-after-outside`) and relative mode moves it (D432).
    pub fn bounded(&self, x: i32, y: i32, screen: (i32, i32, i32, i32)) -> (i32, i32) {
        let (x, y) = self.clipped(x, y);
        let (l, t, r, b) = screen;
        (x.max(l).min(r - 1), y.max(t).min(b - 1))
    }

    /// Where relative motion of (`dx`, `dy`) takes the virtual cursor
    /// (D432), fixed point with `one` per pixel of the physical view, with
    /// the fractions it leaves; nothing changes.
    pub fn virtual_step(&self, dx: i64, dy: i64, one: i64, screen: (i32, i32, i32, i32)) -> ((i32, i32), (i64, i64)) {
        let (rx, ry) = (self.moved.0 + dx, self.moved.1 + dy);
        let whole = |at: i32, d: i64| (i64::from(at) + d / one).clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32;
        (self.bounded(whole(self.x, rx), whole(self.y, ry), screen), (rx % one, ry % one))
    }

    /// Relative motion moves the virtual cursor (D432): whole pixels now,
    /// the fractions carried; clamped to the clip, then the virtual screen.
    pub fn virtual_move(&mut self, dx: i64, dy: i64, one: i64, screen: (i32, i32, i32, i32)) -> (i32, i32) {
        let (p, moved) = self.virtual_step(dx, dy, one, screen);
        (self.x, self.y) = p;
        self.moved = moved;
        self.known = true;
        p
    }

    /// An injected move put the cursor at `at` (D1208): toplevel `id` is to
    /// be warped to `logical`, and the motion the compositor answers with
    /// is no input of its own.
    pub fn injected_warp(&mut self, id: u64, logical: (i32, i32), at: (i32, i32), now: u64) {
        self.warp = Some((id, logical.0, logical.1));
        self.echoes.retain(|e| e.1 >= now);
        self.echoes.push((at, now + ECHO_TIME));
    }

    /// Is a compositor's motion to `at` an injected move's echo (D1208)?
    /// The moves before it have had theirs.
    pub fn echo(&mut self, at: (i32, i32), now: u64) -> bool {
        self.echoes.retain(|e| e.1 >= now);
        match self.echoes.iter().position(|e| e.0 == at) {
            Some(i) => {
                self.echoes.drain(..=i);
                true
            }
            None => false,
        }
    }

    /// The virtual cursor was placed (relative mode entered, SetCursorPos):
    /// no fraction carries over.
    pub fn virtual_reset(&mut self) {
        self.moved = (0, 0);
    }

    /// The pointer's messages now go to `hwnd` (`client` or not): the
    /// tracked windows it left, each with its thread, its window and
    /// whether the leave is a non-client one (D430; r1
    /// `t-tmeleave-a-to-child`). Their tracking ends.
    pub fn moved_to(&mut self, hwnd: u64, client: bool) -> Vec<(u32, u64, bool)> {
        self.target = (hwnd, client);
        let mut left = Vec::new();
        self.tracks.retain(|tid, t| {
            let still = t.hwnd == hwnd && t.nonclient != client;
            if !still && t.leave {
                left.push((*tid, t.hwnd, t.nonclient));
            }
            still || (!t.leave && t.hover.is_some() && t.hwnd == hwnd)
        });
        left
    }

    /// The pointer left the process's surfaces: every leave is due.
    pub fn left_process(&mut self) -> Vec<(u32, u64, bool)> {
        self.target = (0, false);
        self.over = 0;
        let left = self.tracks.iter().filter(|(_, t)| t.leave).map(|(tid, t)| (*tid, t.hwnd, t.nonclient)).collect();
        self.tracks.clear();
        left
    }

    /// TrackMouseEvent for thread `tid` (D430): the request as Windows
    /// keeps it, and whether a leave is due at once (the pointer is not
    /// over that part of the window: r1 `t-tmeleave-outside`).
    pub fn track(&mut self, tid: u32, hwnd: u64, flags: u32, hover: u32, at: (i32, i32), now: u64) -> bool {
        let nonclient = flags & TME_NONCLIENT != 0;
        if flags & TME_CANCEL != 0 {
            if let Some(t) = self.tracks.get_mut(&tid)
                && t.hwnd == hwnd
            {
                if flags & TME_LEAVE != 0 {
                    t.leave = false;
                }
                if flags & TME_HOVER != 0 {
                    t.hover = None;
                }
                if !t.leave && t.hover.is_none() {
                    self.tracks.remove(&tid);
                }
            }
            return false;
        }
        if flags & (TME_LEAVE | TME_HOVER) == 0 {
            return false;
        }
        let mut t = match self.tracks.get(&tid) {
            Some(t) if t.hwnd == hwnd && t.nonclient == nonclient => *t,
            _ => Track { hwnd, leave: false, nonclient, hover: None, anchor: (at.0, at.1, now) },
        };
        if flags & TME_LEAVE != 0 {
            t.leave = true;
        }
        if flags & TME_HOVER != 0 {
            // HOVER_DEFAULT and 0 are the system's time (r1, r2 `t-tmehover-*`).
            t.hover = Some(if hover == 0 || hover == u32::MAX { HOVER_TIME } else { hover });
            t.anchor = (at.0, at.1, now);
        }
        let over = self.over != 0 && self.target == (hwnd, !nonclient);
        if t.leave && !over {
            t.leave = false;
            if t.hover.is_none() {
                self.tracks.remove(&tid);
                return true;
            }
            self.tracks.insert(tid, t);
            return true;
        }
        self.tracks.insert(tid, t);
        false
    }

    /// A move of the pointer to `at` on `hwnd`: a hover's resting point
    /// starts again when it leaves the hover rectangle.
    pub fn rest(&mut self, hwnd: u64, at: (i32, i32), now: u64) {
        for t in self.tracks.values_mut() {
            if t.hwnd == hwnd && t.hover.is_some() {
                let (dx, dy) = ((at.0 - t.anchor.0).abs(), (at.1 - t.anchor.1).abs());
                if dx > HOVER_SIZE / 2 || dy > HOVER_SIZE / 2 {
                    t.anchor = (at.0, at.1, now);
                }
            }
        }
    }

    /// Thread `tid`'s hover timer on `hwnd` fired at `now`: the point the
    /// pointer rested at when the hover time has passed (the hover request
    /// then ends), else `None`.
    pub fn hover_due(&mut self, tid: u32, hwnd: u64, now: u64) -> Option<(i32, i32)> {
        let t = self.tracks.get_mut(&tid)?;
        let ms = t.hover?;
        if t.hwnd != hwnd || self.target.0 != hwnd || now.saturating_sub(t.anchor.2) < u64::from(ms) {
            return None;
        }
        t.hover = None;
        let at = (t.anchor.0, t.anchor.1);
        if !t.leave {
            self.tracks.remove(&tid);
        }
        Some(at)
    }

    /// SetDoubleClickTime (r1 `dblclk-*`): 0 is 500, more than 5000 is
    /// 5000, anything else as given.
    pub fn set_double_time(&mut self, ms: u32) {
        self.double_time = match ms {
            0 => 500,
            m if m > 5000 => 5000,
            m => m,
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn double_clicks_follow_runs_r1_and_r2() {
        let mut m = Mouse::default();
        // Same point, in time: a double click; the third press starts again.
        assert!(!m.press(0, 1, 0, (250, 150), true, (4, 4)));
        assert!(m.press(0, 1, 100, (250, 150), true, (4, 4)));
        assert!(!m.press(0, 1, 200, (250, 150), true, (4, 4)));
        // The half-open rectangle (r2): +-1 and -2 are in, +2 is out.
        for (dx, dy, dbl) in [(1, 0, true), (-1, 0, true), (2, 0, false), (-2, 0, true), (0, 2, false), (0, -2, true)] {
            let mut m = Mouse::default();
            m.press(0, 1, 0, (250, 150), true, (4, 4));
            assert_eq!(m.press(0, 1, 10, (250 + dx, 150 + dy), true, (4, 4)), dbl, "moved {dx},{dy}");
        }
        // Late, another button between, another window, no CS_DBLCLKS.
        let mut m = Mouse::default();
        m.press(0, 1, 0, (0, 0), true, (4, 4));
        assert!(!m.press(0, 1, 500, (0, 0), true, (4, 4)));
        let mut m = Mouse::default();
        m.press(0, 1, 0, (0, 0), true, (4, 4));
        m.press(1, 1, 10, (0, 0), true, (4, 4));
        assert!(!m.press(0, 1, 20, (0, 0), true, (4, 4)));
        let mut m = Mouse::default();
        m.press(0, 1, 0, (0, 0), true, (4, 4));
        assert!(!m.press(0, 2, 10, (0, 0), true, (4, 4)));
        let mut m = Mouse::default();
        m.press(0, 1, 0, (0, 0), false, (4, 4));
        assert!(!m.press(0, 1, 10, (0, 0), false, (4, 4)));
    }

    #[test]
    fn the_double_click_time_follows_run_r1() {
        let mut m = Mouse::default();
        assert_eq!(m.double_time, 500);
        for (set, got) in [(600, 600), (0, 500), (6000, 5000), (50, 50), (u32::MAX, 5000)] {
            m.set_double_time(set);
            assert_eq!(m.double_time, got);
        }
    }

    #[test]
    fn swapped_buttons_change_places_in_messages_only() {
        let mut m = Mouse { swapped: true, ..Mouse::default() };
        m.button(0, true);
        assert_eq!((m.mk(), m.async_key(BUTTONS[0].0)), (MK_RBUTTON, Some((true, true))));
        assert_eq!(m.told(Kind::Button(0, true)), Kind::Button(1, true));
        assert_eq!(m.told(Kind::Button(1, false)), Kind::Button(0, false));
        assert_eq!([m.told(Kind::Button(2, true)), m.told(Kind::Move)], [Kind::Button(2, true), Kind::Move]);
        m.swapped = false;
        assert_eq!((m.mk(), m.told(Kind::Button(0, true))), (MK_LBUTTON, Kind::Button(0, true)));
    }

    #[test]
    fn wheel_fractions_add_up() {
        let mut m = Mouse::default();
        assert_eq!(m.wheel(1, false, 1000), 120);
        assert_eq!(m.wheel(1, false, -1000), -120);
        // A touchpad's tenth of a notch is 12; thirds carry their residue.
        assert_eq!(m.wheel(1, false, 100), 12);
        let sum: i32 = (0..3).map(|_| m.wheel(2, true, 333)).sum::<i32>() + m.wheel(2, true, 1);
        assert_eq!(sum, 120);
    }

    #[test]
    fn records_give_windows_parameters() {
        let p = Pointer {
            kind: Kind::Button(3, true),
            root: 1,
            captured: false,
            x: 0,
            y: 0,
            buttons: MK_XBUTTON1,
            replay: false,
        };
        assert_eq!((p.base(), p.wparam()), (WM_XBUTTONDOWN, 0x10020));
        let p = Pointer { kind: Kind::Wheel(false, -120), buttons: 0, ..p };
        assert_eq!((p.base(), p.wparam()), (WM_MOUSEWHEEL, 0xFF88_0000));
        assert_eq!(button_of(0xA3, 0), Some((0, true)));
        assert_eq!(button_of(WM_XBUTTONUP, 0x20000), Some((4, false)));
    }

    #[test]
    fn tracking_follows_run_r1() {
        let mut m = Mouse::default();
        // Not over A: the leave is due at once (r1 `t-tmeleave-outside`).
        assert!(m.track(2, 10, TME_LEAVE, 0, (0, 0), 0));
        assert!(m.tracks.is_empty());
        // Over A's client: kept; entering child C leaves A (r1
        // `t-tmeleave-a-to-child`); the tracking ends.
        m.over = 1;
        m.moved_to(10, true);
        assert!(!m.track(2, 10, TME_LEAVE, 0, (0, 0), 0));
        assert_eq!(m.tracks[&2].flags(), TME_LEAVE);
        assert!(m.moved_to(10, true).is_empty());
        assert_eq!(m.moved_to(11, true), [(2, 10, false)]);
        assert!(m.tracks.is_empty());
        // Hover: HOVER_DEFAULT and 0 are 400 ms; a cancel keeps the leave
        // (r1 `tme-query-after-cancel` flags 0x2).
        m.moved_to(10, true);
        m.track(2, 10, TME_HOVER | TME_LEAVE, 0, (5, 5), 0);
        assert_eq!(m.tracks[&2].hover, Some(HOVER_TIME));
        m.rest(10, (6, 6), 100);
        assert_eq!(m.hover_due(2, 10, 399), None);
        assert_eq!(m.hover_due(2, 10, 400), Some((5, 5)));
        assert_eq!(m.tracks[&2].flags(), TME_LEAVE);
        m.track(2, 10, TME_HOVER, u32::MAX, (5, 5), 500);
        m.rest(10, (20, 5), 600);
        assert_eq!(m.hover_due(2, 10, 900), None);
        assert_eq!(m.hover_due(2, 10, 1000), Some((20, 5)));
        m.track(2, 10, TME_LEAVE | TME_CANCEL, 0, (0, 0), 0);
        assert!(m.tracks.is_empty());
        // Leaving the process ends every leave request.
        m.moved_to(10, false);
        m.track(3, 10, TME_LEAVE | TME_NONCLIENT, 0, (0, 0), 0);
        assert_eq!(m.left_process(), [(3, 10, true)]);
    }

    #[test]
    fn the_virtual_cursor_carries_fractions_and_stays_in_the_clip_then_the_screen() {
        // D432: deltas move it, clamped to the clip, then the virtual screen.
        let screen = (0, 0, 1024, 768);
        let mut m = Mouse { x: 100, y: 100, ..Mouse::default() };
        // Thirds of a pixel add up to whole pixels; nothing is lost.
        for _ in 0..3 {
            m.virtual_move(256 / 3 + 1, -(256 / 3 + 1), 256, screen);
        }
        assert_eq!((m.x, m.y), (101, 99));
        assert!(m.known);
        // A step answers without moving.
        assert_eq!(m.virtual_step(512, 0, 256, screen).0, (103, 99));
        assert_eq!((m.x, m.y), (101, 99));
        // The virtual screen's edge: right - 1 and the top.
        m.virtual_move(256 * 5000, -256 * 5000, 256, screen);
        assert_eq!((m.x, m.y), (1023, 0));
        // The clip first: an empty one pins at (left - 1 .. right - 1) as
        // SetCursorPos does (r1 `cursor-after-empty 149,119`).
        m.clip = Some((200, 150, 400, 300));
        m.virtual_move(0, 0, 256, screen);
        assert_eq!((m.x, m.y), (399, 150));
        m.virtual_move(-256 * 1000, 256 * 1000, 256, screen);
        assert_eq!((m.x, m.y), (200, 299));
        m.clip = Some((150, 120, 150, 120));
        m.virtual_move(256, 256, 256, screen);
        assert_eq!((m.x, m.y), (149, 119));
        // A reset drops the fractions.
        m.clip = None;
        m.virtual_move(200, 0, 256, screen);
        m.virtual_reset();
        m.virtual_move(200, 0, 256, screen);
        assert_eq!(m.x, 149);
        assert_eq!(m.bounded(-5, 900, screen), (0, 767));
    }
}
