//! A top-level window as xdg-shell sees it: what to ask of the compositor when
//! the program shows, hides or sizes the window, and what to make of the
//! compositor's answers. It holds no Wayland object. It answers with
//! [`Step`]s, which the owner carries out in their order, so the tests replay
//! what compositors sent.
//!
//! The rules it keeps:
//!
//! - *No picture before the first configure.* From [`Toplevel::show`] until the
//!   compositor's first configure is acknowledged nobody may commit a buffer,
//!   the graphics driver neither (D1089). [`Toplevel::drawable`] says when.
//! - *Apply, then acknowledge.* The size goes to the surface before the
//!   acknowledgement, so a commit another thread makes in between shows the
//!   new size too early and never acknowledges a size it does not have. Into
//!   and out of a maximized or fullscreen state no commit may come in between
//!   at all: either size would be wrong ([`Step::Hold`]).
//! - *A show starts afresh.* Hiding ends the window's tile, maximized state and
//!   the compositor's last size, so the next show takes the size it is given
//!   (D1105), and what the compositor sent for an earlier show counts for
//!   nothing. What the program asked for or the user made of it, maximized or
//!   minimized, is asked for again.
//! - *Nobody tells of a minimized window* (xdg-shell has no such state): it
//!   counts as minimized from the request until it has the focus again.
//! - *Every size of the compositor's is told*, and at a show even one that did
//!   not change (D1101).

use std::time::{Duration, Instant};

/// Logical width and height.
pub(super) type Size = (i32, i32);

/// How long a resize by hand waits for the last frame to be drawn before it
/// goes on: D1034's limit.
const FRAME_LIMIT: Duration = Duration::from_millis(50);

/// The states of a toplevel's configure that minwine looks at.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct States {
    pub maximized: bool,
    pub fullscreen: bool,
    /// The user drags an edge.
    pub resizing: bool,
    pub activated: bool,
    /// Tiled at any edge.
    pub tiled: bool,
    /// The compositor does not draw the window for now.
    pub suspended: bool,
}

impl States {
    /// From the protocol's array of 32-bit values; unknown ones are left out.
    pub(super) fn read(array: &[u8]) -> States {
        let mut s = States::default();
        for v in array.as_chunks().0 {
            // xdg_toplevel's `state`.
            match u32::from_ne_bytes(*v) {
                1 => s.maximized = true,
                2 => s.fullscreen = true,
                3 => s.resizing = true,
                4 => s.activated = true,
                5..=8 => s.tiled = true,
                9 => s.suspended = true,
                _ => {}
            }
        }
        s
    }

    /// The size is the window's own to choose.
    pub(super) fn floating(self) -> bool {
        !(self.maximized || self.fullscreen || self.tiled)
    }

    /// The compositor's size is an order, not a suggestion (xdg-shell).
    fn bound(self) -> bool {
        self.maximized || self.fullscreen
    }

    /// The same arrangement: neither the focus nor the resizing counts.
    fn same_place(self, o: States) -> bool {
        (self.maximized, self.fullscreen, self.tiled) == (o.maximized, o.fullscreen, o.tiled)
    }
}

/// What the owner does next.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Step {
    /// Detach the buffer and commit; make the `xdg_surface` and the
    /// `xdg_toplevel` of show `.0` with all that is set on it; commit without
    /// a buffer.
    Map(u32),
    /// Destroy both, detach the buffer and commit.
    Unmap,
    /// The driver commits nothing from here to the end of these steps, as it
    /// commits nothing while the window is mapped and unmapped (D1089).
    Hold,
    /// The surface has this size from its next commit on.
    Resize(Size),
    /// Acknowledge the configure of this serial.
    Ack(u32),
    /// Commit what the surface has, then ask for the window to be maximized or
    /// to be so no more: the compositor returns it to the size it has now.
    Maximize(bool),
    /// The same for a fullscreen window: on output `.0`, 0 for one the
    /// compositor chooses, or on none.
    Fullscreen(Option<u32>),
    /// Ask for the window to be minimized.
    Minimize,
    /// Tell the program its size.
    TellSize(Size),
    /// Tell the program that the window is restored (0), minimized (1) or
    /// maximized (2).
    TellState(u32),
    /// The window's picture is needed again.
    Expose,
    /// Ask the compositor to say when it has read all of this, and call
    /// [`Toplevel::settled`] with the show `.0` and the serial `.1` then.
    Settle(u32, u32),
}

/// A configure whose `xdg_surface.configure` came.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Configure {
    serial: u32,
    /// 0 for a side the window chooses.
    size: Size,
    states: States,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    Hidden,
    /// Mapped without a picture: the first configure is awaited.
    Asked,
    Shown,
}

#[derive(Debug)]
pub(super) struct Toplevel {
    phase: Phase,
    /// The number of the last show.
    show: u32,
    size: Size,
    /// The size the window has when the choice is its own.
    floating: Size,
    states: States,
    /// The window is to be maximized, by the last word of the program's or the
    /// user's.
    maximize: bool,
    /// The size of its own it had when the program asked for that.
    normal: Option<Size>,
    /// The output the program wants the window fullscreen on, 0 for any.
    full: Option<u32>,
    /// It leaves another output's fullscreen state first.
    moves: bool,
    /// The sizes smaller than the output's that the window showed since it is
    /// fullscreen.
    pictures: Vec<Size>,
    /// The size the program set after it asked for the window's own size back,
    /// and the serial of the compositor's answer. COSMIC answers twice: with the
    /// size the window had while it was bound, and at once with a smaller one
    /// it thinks of, though it shows the window at the size it has. So the
    /// program's size stands until the compositor has read what the first
    /// answer got ([`Step::Settle`]); what comes after that is news.
    after: Option<Size>,
    answered: Option<u32>,
    minimized: bool,
    /// The compositor can minimize windows.
    minimizes: bool,
    /// The state the program was told last.
    told: u32,
    /// The size of the last configure that was applied in this show.
    last: Option<Size>,
    /// The largest size the compositor recommends; it comes before the first
    /// configure.
    bounds: Option<Size>,
    /// `xdg_toplevel.configure`, until its `xdg_surface.configure` comes.
    latched: Option<(Size, States)>,
    /// The newest configure of a resize by hand, kept until the last frame is
    /// drawn.
    held: Option<Configure>,
    /// When the frame was committed that the compositor has not drawn yet.
    frame: Option<Instant>,
    /// The height of minwine's own title bar (D1652), which is a part of the
    /// window for the compositor and none for the program.
    bar: i32,
    /// The outputs the window is on, in the order it entered them.
    outputs: Vec<u32>,
}

impl Toplevel {
    /// A hidden window of `size`.
    pub(super) fn new(size: Size) -> Toplevel {
        let size = at_least_one(size);
        Toplevel {
            phase: Phase::Hidden,
            show: 0,
            size,
            floating: size,
            states: States::default(),
            maximize: false,
            normal: None,
            full: None,
            moves: false,
            pictures: Vec::new(),
            after: None,
            answered: None,
            minimized: false,
            minimizes: true,
            told: 0,
            last: None,
            bounds: None,
            latched: None,
            held: None,
            frame: None,
            bar: 0,
            outputs: Vec::new(),
        }
    }

    /// The height of the title bar it has now: none while it is fullscreen.
    pub(super) fn bar(&self) -> i32 {
        if self.states.fullscreen { 0 } else { self.bar }
    }

    /// Its title bar is `height` high from now on. The program's part keeps its
    /// size, but for one whose whole size is the compositor's.
    pub(super) fn set_bar(&mut self, height: i32, out: &mut Vec<Step>) {
        let less = height - std::mem::replace(&mut self.bar, height);
        if less == 0 || self.phase != Phase::Shown || self.states.fullscreen || self.states.floating() {
            return;
        }
        let size = at_least_one((self.size.0, self.size.1 - less));
        self.last = Some(size);
        self.set_size(size, false, out);
    }

    /// The program's part of a window of `size` in `states`; a side of 0 stays
    /// the window's to choose.
    fn within(&self, size: Size, states: States) -> Size {
        let bar = if states.fullscreen || size.1 <= 0 { 0 } else { self.bar };
        (size.0, if bar > 0 { (size.1 - bar).max(1) } else { size.1 })
    }

    pub(super) fn size(&self) -> Size {
        self.size
    }

    pub(super) fn states(&self) -> States {
        self.states
    }

    /// To be asked for before the first commit of a show.
    pub(super) fn maximize(&self) -> bool {
        self.maximize
    }

    /// As [`Toplevel::maximize`].
    pub(super) fn fullscreen(&self) -> Option<u32> {
        self.full
    }

    /// It leaves one output to be fullscreen on another.
    pub(super) fn moves(&self) -> bool {
        self.moves
    }

    /// The window's geometry is `size`, which is the picture of a smaller mode
    /// when a fullscreen window has another size.
    pub(super) fn shows(&mut self, size: Size) {
        if self.states.fullscreen && size != self.size && !self.pictures.contains(&size) {
            self.pictures.push(size);
        }
    }

    pub(super) fn minimized(&self) -> bool {
        self.minimized
    }

    /// A buffer may be committed: the first configure is acknowledged.
    pub(super) fn drawable(&self) -> bool {
        self.phase == Phase::Shown
    }

    /// The first configure is awaited: the owner reads events until it is there.
    pub(super) fn waiting(&self) -> bool {
        self.phase == Phase::Asked
    }

    /// The program shows the window.
    pub(super) fn show(&mut self, out: &mut Vec<Step>) {
        if self.phase != Phase::Hidden {
            return;
        }
        self.phase = Phase::Asked;
        self.show = self.show.wrapping_add(1);
        out.push(Step::Map(self.show));
    }

    /// The program hides the window, or is about to destroy it.
    pub(super) fn hide(&mut self, out: &mut Vec<Step>) {
        if self.phase == Phase::Hidden {
            return;
        }
        *self = Toplevel {
            show: self.show,
            size: self.size,
            maximize: self.maximize,
            full: self.full,
            minimized: self.minimized,
            told: self.told,
            bar: self.bar,
            ..Toplevel::new(self.floating)
        };
        out.push(Step::Unmap);
    }

    /// The program sizes the window. One that is maximized or fullscreen keeps
    /// the size it has.
    pub(super) fn resize(&mut self, size: Size, out: &mut Vec<Step>) {
        let size = at_least_one(size);
        if self.states.bound() {
            let asked = if self.states.fullscreen { self.full.is_none() } else { !self.maximize };
            if asked {
                (self.after, self.answered) = (Some(size), None);
            }
            return;
        }
        if self.answered.is_some() {
            self.after = Some(size);
        }
        if !self.states.tiled {
            self.floating = size;
        }
        // Before the first configure the size waits for the compositor's.
        if self.phase != Phase::Asked {
            self.set_size(size, false, out);
        }
    }

    /// The program restores (0), minimizes (1) or maximizes (2) the window. A
    /// hidden one waits for its show.
    pub(super) fn ask(&mut self, state: u32, out: &mut Vec<Step>) {
        let shown = self.phase == Phase::Shown;
        match state {
            1 if shown && !self.minimizes => {}
            1 => {
                self.minimized = true;
                if shown {
                    self.minimize(out);
                }
            }
            2 => {
                let is = self.states.maximized && !self.states.fullscreen;
                if shown && !(is && self.maximize) {
                    out.push(Step::Maximize(true));
                }
                if !self.maximize && !is {
                    self.normal = Some(self.floating);
                }
                (self.maximize, self.after, self.answered) = (true, None, None);
                self.minimized &= shown;
            }
            _ => {
                if shown && (self.maximize || self.states.maximized) {
                    out.push(Step::Maximize(false));
                }
                (self.maximize, self.normal) = (false, None);
                self.minimized &= shown;
            }
        }
    }

    /// The program makes the window fullscreen on output `on`, 0 for one the
    /// compositor chooses, or no more. A hidden one waits for its show.
    pub(super) fn ask_fullscreen(&mut self, on: Option<u32>, out: &mut Vec<Step>) {
        let was = std::mem::replace(&mut self.full, on);
        if on.is_some() {
            (self.after, self.answered) = (None, None);
        }
        if self.phase != Phase::Shown {
            return;
        }
        let is = self.states.fullscreen;
        if on.is_none() {
            if is || was.is_some() {
                out.push(Step::Fullscreen(None));
            }
        } else if is && was != on {
            // Compositors do not move a window that is fullscreen already: it
            // leaves the one output first, and asks for the other when that is
            // answered. sway takes the two at once for one of no size (D1020).
            out.push(Step::Fullscreen(None));
        } else if !is {
            out.push(Step::Fullscreen(on));
        }
        self.moves = on.is_some() && is && (self.moves || was != on);
    }

    /// Ask for the shown window to be minimized. The program is told now, as
    /// the compositor does not say.
    fn minimize(&mut self, out: &mut Vec<Step>) {
        out.push(Step::Minimize);
        self.tell_state(1, out);
    }

    fn tell_state(&mut self, state: u32, out: &mut Vec<Step>) {
        if std::mem::replace(&mut self.told, state) != state {
            out.push(Step::TellState(state));
        }
    }

    /// `xdg_toplevel.wm_capabilities` for show `show`: an array as that of the
    /// states.
    pub(super) fn capabilities(&mut self, show: u32, array: &[u8]) {
        if self.current(show) {
            self.minimizes = array.as_chunks().0.iter().any(|v| u32::from_ne_bytes(*v) == 4);
        }
    }

    /// `xdg_toplevel.configure_bounds` for show `show`; 0 is no bound.
    pub(super) fn bounds(&mut self, show: u32, size: Size) {
        if self.current(show) {
            self.bounds = (size.0 > 0 && size.1 > 0).then_some(size);
        }
    }

    /// `xdg_toplevel.configure` for show `show`: it counts from the
    /// `xdg_surface.configure` that follows.
    pub(super) fn configure(&mut self, show: u32, size: Size, states: States) {
        if self.current(show) {
            self.latched = Some((size, states));
        }
    }

    /// `xdg_surface.configure` for show `show`.
    pub(super) fn configured(&mut self, show: u32, serial: u32, now: Instant, out: &mut Vec<Step>) {
        if !self.current(show) {
            return;
        }
        // One without a toplevel's configure changes nothing but the serial.
        let before = self.held.map_or((self.last.unwrap_or((0, 0)), self.states), |c| (c.size, c.states));
        let latched = self.latched.take().map(|(size, states)| (self.within(size, states), states));
        let (size, states) = latched.unwrap_or(before);
        let c = Configure { serial, size, states };
        // While the user drags an edge a size comes with each motion. Only the
        // newest is taken, once per frame drawn, or the window lags behind.
        let undrawn = self.frame.is_some_and(|at| now.saturating_duration_since(at) < FRAME_LIMIT);
        if states.resizing && self.phase == Phase::Shown && undrawn {
            self.held = Some(c);
        } else {
            let answer = self.after.is_some() && !states.bound() && self.answered.is_none();
            if states.resizing || self.answered.is_some() && states.bound() {
                (self.after, self.answered) = (None, None);
            } else if answer {
                // A tile is the compositor's.
                if states.tiled { self.after = None } else { self.answered = Some(serial) }
            }
            self.apply(c, out);
            if answer && self.answered.is_some() {
                out.push(Step::Settle(show, serial));
            }
        }
    }

    /// The compositor has read what the configure `serial` of show `show` got:
    /// its sizes count again.
    pub(super) fn settled(&mut self, show: u32, serial: u32) {
        if self.current(show) && self.answered == Some(serial) {
            (self.after, self.answered) = (None, None);
        }
    }

    /// A frame was committed, and its callback asked for.
    pub(super) fn committed(&mut self, now: Instant) {
        if self.phase == Phase::Shown {
            self.frame = Some(now);
        }
    }

    /// The compositor drew the last frame.
    pub(super) fn drawn(&mut self, out: &mut Vec<Step>) {
        self.frame = None;
        if let Some(c) = self.held {
            self.apply(c, out);
        }
    }

    /// Time went by: a resize does not wait for a frame that is not drawn.
    pub(super) fn tick(&mut self, now: Instant, out: &mut Vec<Step>) {
        if self.held.is_some() && self.frame.is_none_or(|at| now.saturating_duration_since(at) >= FRAME_LIMIT) {
            self.drawn(out);
        }
    }

    /// When [`Toplevel::tick`] has something to do.
    pub(super) fn due(&self) -> Option<Instant> {
        self.held.and(self.frame).map(|at| at + FRAME_LIMIT)
    }

    /// `wl_surface.enter`. `None` is an output released before the event was
    /// read (D1100).
    pub(super) fn entered(&mut self, output: Option<u32>) {
        if let Some(o) = output {
            self.outputs.retain(|&x| x != o);
            self.outputs.push(o);
        }
    }

    /// `wl_surface.leave`, `None` as for [`Toplevel::entered`], or an output
    /// that was unplugged, which nothing else tells.
    pub(super) fn left(&mut self, output: Option<u32>) {
        self.outputs.retain(|&x| Some(x) != output);
    }

    /// The output the window is on: the one it entered last. `None` before the
    /// first and while it is on none.
    pub(super) fn output(&self) -> Option<u32> {
        self.outputs.last().copied()
    }

    /// All it is on.
    pub(super) fn outputs(&self) -> &[u32] {
        &self.outputs
    }

    /// Events of show `show` count: the window is not hidden since.
    pub(super) fn current(&self, show: u32) -> bool {
        self.phase != Phase::Hidden && show == self.show
    }

    fn apply(&mut self, c: Configure, out: &mut Vec<Step>) {
        self.held = None;
        let first = self.phase == Phase::Asked;
        let (states, was) = (c.states, std::mem::replace(&mut self.states, c.states));
        if self.minimized && states.activated && !first {
            self.minimized = false;
            self.tell_state(0, out);
        }
        if !self.minimized {
            self.tell_state(if states.maximized && !states.fullscreen { 2 } else { 0 }, out);
        }
        if states.maximized != was.maximized && !states.fullscreen {
            self.maximize = states.maximized;
            if let Some(size) = self.normal.take() {
                self.floating = size;
            }
        }
        if !states.fullscreen {
            self.pictures.clear();
        }
        let size = if let Some(size) = self.after.filter(|_| !states.bound()) {
            size
        } else if self.pictures.contains(&c.size) {
            // sway repeats the size of a smaller mode's picture: the output's
            // did not change (D1205).
            self.size
        } else if c.size.0 > 0 && c.size.1 > 0 {
            // A size that is only repeated is older than one the program set
            // since; one that comes with a new place is not repeated.
            if self.last == Some(c.size) && states.same_place(was) && !states.bound() { self.size } else { c.size }
        } else if states.floating() {
            match self.bounds {
                Some(b) if first => {
                    let (w, h) = self.within(b, states);
                    (self.floating.0.min(w), self.floating.1.min(h))
                }
                _ => self.floating,
            }
        } else {
            self.size
        };
        self.last = Some(if c.size.0 > 0 && c.size.1 > 0 { c.size } else { size });
        if states.floating() {
            self.floating = size;
        }
        self.phase = Phase::Shown;
        let at = out.len();
        self.set_size(size, first, out);
        // The size is the surface's before it is acknowledged, and the program
        // hears of it after.
        let resized = out.get(at) == Some(&Step::Resize(size));
        out.insert(at + usize::from(resized), Step::Ack(c.serial));
        if resized && (was.bound() || states.bound()) {
            out.insert(at, Step::Hold);
        }
        if was.suspended && !states.suspended && out.last() != Some(&Step::Expose) {
            out.push(Step::Expose);
        }
        if self.moves && !states.fullscreen {
            self.moves = false;
            out.push(Step::Fullscreen(self.full));
        }
        if first && self.minimized {
            self.minimized = self.minimizes;
            if self.minimized {
                self.minimize(out);
            }
        }
    }

    /// The window has `size` now; with `always` the program is told even when
    /// it had it.
    fn set_size(&mut self, size: Size, always: bool, out: &mut Vec<Step>) {
        if self.size == size && !always {
            return;
        }
        self.size = size;
        if self.phase == Phase::Shown {
            out.push(Step::Resize(size));
        }
        out.push(Step::TellSize(size));
        if self.phase == Phase::Shown {
            out.push(Step::Expose);
        }
    }
}

/// A side of 0 closes the window on some compositors.
fn at_least_one(size: Size) -> Size {
    (size.0.max(1), size.1.max(1))
}

#[cfg(test)]
mod tests;
