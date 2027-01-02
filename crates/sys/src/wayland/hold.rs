//! Holding a seat's mouse in a part of a window (ClipCursor), moving it there
//! (SetCursorPos), and the relative mode of games, in which it stands still
//! and only its motion counts, D432.

use std::collections::{BTreeMap, BTreeSet};

use wayland_client::protocol::{wl_pointer, wl_registry};
use wayland_client::{Connection, Dispatch, Proxy, QueueHandle};
use wayland_protocols::wp::pointer_constraints::zv1::client::{
    zwp_confined_pointer_v1::{self, ZwpConfinedPointerV1},
    zwp_locked_pointer_v1::{self, ZwpLockedPointerV1},
    zwp_pointer_constraints_v1::{Lifetime, ZwpPointerConstraintsV1},
};
use wayland_protocols::wp::pointer_warp::v1::client::wp_pointer_warp_v1::WpPointerWarpV1;
use wayland_protocols::wp::relative_pointer::zv1::client::{
    zwp_relative_pointer_manager_v1::ZwpRelativePointerManagerV1,
    zwp_relative_pointer_v1::{self, ZwpRelativePointerV1},
};

use super::windows::Windows;
use super::{Global, State};
use crate::window::FIXED_ONE;

/// The corner, the width and the height.
pub(super) type Rect = (i32, i32, i32, i32);

/// The point of `r` that is nearest to `at`, both in a window's logical units
/// and `at` in fixed point.
fn nearest((x, y, w, h): Rect, at: (i32, i32)) -> (i32, i32) {
    let near = |v: i32, from: i32, size: i32| {
        let (from, end) = (from.saturating_mul(FIXED_ONE), from.saturating_add(size).saturating_mul(FIXED_ONE));
        // At the far side it is at the start of the last unit, as compositors
        // round it to a pixel, which may be further on.
        if (from..end).contains(&v) { v } else { v.clamp(from, (end - FIXED_ONE).max(from)) }
    };
    (near(at.0, x, w), near(at.1, y, h))
}

/// The compositor's means, and what the program asked for.
#[derive(Debug, Default)]
pub(super) struct Holder {
    constraints: Option<ZwpPointerConstraintsV1>,
    warps: Option<WpPointerWarpV1>,
    motions: Option<ZwpRelativePointerManagerV1>,
    /// Where the mouse is to stay, by window and in its logical units.
    rects: BTreeMap<u64, Rect>,
    /// The windows in relative mode.
    relative: BTreeSet<u64>,
}

#[derive(Debug)]
enum By {
    Confined(ZwpConfinedPointerV1),
    /// For a single unit, in which the mouse would still move a little.
    Locked(ZwpLockedPointerV1),
    /// Relative mode.
    Relative(ZwpLockedPointerV1, ZwpRelativePointerV1),
}

/// A seat's mouse that is held, or is to be as soon as the compositor likes.
#[derive(Debug)]
pub(super) struct Hold {
    id: u64,
    /// In the surface's units; none in relative mode.
    rect: Option<Rect>,
    by: By,
    /// The compositor holds it.
    on: bool,
}

impl Hold {
    pub(super) fn release(self) {
        match self.by {
            By::Confined(c) => c.destroy(),
            By::Locked(l) => l.destroy(),
            By::Relative(l, r) => {
                r.destroy();
                l.destroy();
            }
        }
    }

    /// In relative mode.
    pub(super) fn relative(&self) -> bool {
        matches!(self.by, By::Relative(..))
    }
}

/// A seat's mouse: its `wl_pointer`, the serial of its enter, and its point in
/// window `id` as the program knows it.
#[derive(Clone, Copy, Debug)]
pub(super) struct Mouse<'a> {
    pub pointer: &'a wl_pointer::WlPointer,
    pub serial: u32,
    /// The seat's name in the registry.
    pub seat: u32,
    pub id: u64,
    pub at: (i32, i32),
    /// The compositor was asked to move it there and has not told that it did.
    pub moving: bool,
}

/// How far a move of the mouse is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Warp {
    /// The compositor tells of it by a motion, sooner or later.
    Asked,
    /// It is in order with the other requests.
    Done,
}

impl Holder {
    pub(super) fn bind(&mut self, registry: &wl_registry::WlRegistry, globals: &[Global], qh: &QueueHandle<State>) {
        for g in globals {
            if g.interface == ZwpPointerConstraintsV1::interface().name {
                self.constraints = Some(registry.bind(g.name, 1, qh, ()));
            } else if g.interface == WpPointerWarpV1::interface().name {
                self.warps = Some(registry.bind(g.name, 1, qh, ()));
            } else if g.interface == ZwpRelativePointerManagerV1::interface().name {
                self.motions = Some(registry.bind(g.name, 1, qh, ()));
            }
        }
    }

    /// The mouse is to stay in `rect` of window `id`, or is free there.
    pub(super) fn set(&mut self, id: u64, rect: Option<Rect>) -> Result<(), String> {
        match rect {
            Some(r) => self.rects.insert(id, r),
            None => self.rects.remove(&id),
        };
        let missing = "own windows: the mouse cannot be held: the compositor lacks zwp_pointer_constraints_v1";
        if rect.is_some() && self.constraints.is_none() { Err(missing.into()) } else { Ok(()) }
    }

    /// Relative mode in window `id`, or no more.
    pub(super) fn set_relative(&mut self, id: u64, on: bool) -> Result<(), String> {
        let missing = "own windows: no relative mouse: the compositor lacks a protocol for it";
        if !on {
            self.relative.remove(&id);
        } else if self.motions.is_some() && self.constraints.is_some() {
            self.relative.insert(id);
        } else {
            return Err(missing.into());
        }
        Ok(())
    }

    pub(super) fn forget(&mut self, id: u64) {
        self.relative.remove(&id);
        self.rects.remove(&id);
    }

    /// Ask the compositor to put mouse `m` at `to` of its window, in fixed
    /// point. A `held` one is let go where only a lock can move it.
    pub(super) fn warp(
        &self,
        m: Mouse<'_>,
        to: (i32, i32),
        held: &mut Option<Hold>,
        windows: &Windows,
        qh: &QueueHandle<State>,
    ) -> Result<Warp, String> {
        let unit = |v: i32| f64::from(v) / f64::from(FIXED_ONE);
        let (x, y) = windows.point_on(m.id, (unit(to.0), unit(to.1)));
        let surface = windows.surface(m.id)?;
        if let Some(w) = &self.warps {
            w.warp_pointer(surface, m.pointer, x, y, m.serial);
            return Ok(Warp::Asked);
        }
        let c = self.constraints.as_ref().ok_or("own windows: the compositor has no way to move the mouse")?;
        // One surface has one constraint at a time.
        if let Some(h) = held.take() {
            h.release();
        }
        // The compositor puts it there when the lock ends.
        let lock = c.lock_pointer(surface, m.pointer, None, Lifetime::Oneshot, qh, m.seat);
        lock.set_cursor_position_hint(x, y);
        windows.commit(m.id);
        lock.destroy();
        Ok(Warp::Done)
    }

    /// Hold or free a seat's mouse, `m` when it is in a window that has the
    /// keyboard. Where it was moved to for that.
    pub(super) fn settle(
        &self,
        m: Option<Mouse<'_>>,
        held: &mut Option<Hold>,
        windows: &Windows,
        qh: &QueueHandle<State>,
    ) -> Option<((i32, i32), Warp)> {
        let c = self.constraints.as_ref()?;
        if let (Some(m), Some(motions)) = (m.filter(|m| self.relative.contains(&m.id)), &self.motions) {
            if held.as_ref().is_some_and(|h| h.id == m.id && h.relative()) {
                return None;
            }
            if let Some(h) = held.take() {
                h.release();
            }
            let lock = c.lock_pointer(windows.surface(m.id).ok()?, m.pointer, None, Lifetime::Persistent, qh, m.seat);
            let by = By::Relative(lock, motions.get_relative_pointer(m.pointer, qh, m.seat));
            *held = Some(Hold { id: m.id, rect: None, by, on: false });
            return None;
        }
        let asked = m.and_then(|m| {
            let rect = *self.rects.get(&m.id)?;
            Some((m, rect, windows.part_on(m.id, rect)?))
        });
        let outside = |m: Mouse<'_>, rect| Some(nearest(rect, m.at)).filter(|&to| to != m.at);
        let keep = held.as_ref().is_some_and(|h| {
            asked
                .is_some_and(|(m, rect, on)| (h.id, h.rect) == (m.id, Some(on)) && (h.on || outside(m, rect).is_none()))
        });
        if keep {
            return None;
        }
        if let Some(h) = held.take() {
            h.release();
        }
        let (m, rect, shown) = asked?;
        // Some compositors hold only a mouse that is there already, and one
        // that they are still moving where it was before.
        let moved = outside(m, rect).and_then(|to| Some((to, self.warp(m, to, held, windows, qh).ok()?)));
        if moved.map_or(m.moving, |(_, done)| done == Warp::Asked) {
            return moved;
        }
        let surface = windows.surface(m.id).ok()?;
        let by = if (rect.2, rect.3) == (1, 1) {
            By::Locked(c.lock_pointer(surface, m.pointer, None, Lifetime::Persistent, qh, m.seat))
        } else {
            let region = windows.region(shown, qh)?;
            let c = c.confine_pointer(surface, m.pointer, Some(&region), Lifetime::Persistent, qh, m.seat);
            region.destroy();
            By::Confined(c)
        };
        *held = Some(Hold { id: m.id, rect: Some(shown), by, on: false });
        moved
    }
}

impl Dispatch<ZwpConfinedPointerV1, u32> for State {
    fn event(
        s: &mut Self,
        of: &ZwpConfinedPointerV1,
        event: zwp_confined_pointer_v1::Event,
        &seat: &u32,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let Some(h) = s.seats.held(seat)
            && matches!(&h.by, By::Confined(c) if c == of)
        {
            h.on = matches!(event, zwp_confined_pointer_v1::Event::Confined);
        }
    }
}

impl Dispatch<ZwpLockedPointerV1, u32> for State {
    fn event(
        s: &mut Self,
        of: &ZwpLockedPointerV1,
        event: zwp_locked_pointer_v1::Event,
        &seat: &u32,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let Some(h) = s.seats.held(seat)
            && matches!(&h.by, By::Locked(l) | By::Relative(l, _) if l == of)
        {
            h.on = matches!(event, zwp_locked_pointer_v1::Event::Locked);
        }
    }
}

impl Dispatch<ZwpRelativePointerV1, u32> for State {
    fn event(
        s: &mut Self,
        _: &ZwpRelativePointerV1,
        event: zwp_relative_pointer_v1::Event,
        &seat: &u32,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        // Without the desktop's acceleration, which a game has its own for
        // (D429).
        if let zwp_relative_pointer_v1::Event::RelativeMotion { dx_unaccel, dy_unaccel, .. } = event {
            s.seats.turned(seat, (dx_unaccel, dy_unaccel), &mut s.windows.events);
        }
    }
}

wayland_client::delegate_noop!(State: ZwpPointerConstraintsV1);
wayland_client::delegate_noop!(State: ZwpRelativePointerManagerV1);
wayland_client::delegate_noop!(State: WpPointerWarpV1);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_mouse_outside_comes_to_the_nearest_unit() {
        let r = (10, 20, 100, 1);
        let at = |x, y| nearest(r, (x, y));
        let one = FIXED_ONE;
        assert_eq!(at(50 * one + 7, 20 * one + 200), (50 * one + 7, 20 * one + 200), "it is inside");
        assert_eq!(at(0, 0), (10 * one, 20 * one));
        assert_eq!(at(110 * one, 21 * one), (109 * one, 20 * one));
        assert_eq!(at(110 * one - 1, 20 * one), (110 * one - 1, 20 * one), "the last of it");
    }
}
