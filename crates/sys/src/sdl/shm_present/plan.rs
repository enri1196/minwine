//! The wl_shm presenter's pure decisions (D1031): where a frame goes in
//! the window's buffer and which buffer pixel shows which frame pixel, the
//! destination of a dirty rectangle, each buffer's stale region, which
//! buffer a present writes or whether it waits, and whether the window's
//! last commit was drawn yet (its frame callback, [`Pace`]).

/// A rectangle of whole pixels, `[x0, x1) x [y0, y1)`; empty when either
/// side has no pixel.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Rect {
    pub x0: i32,
    pub y0: i32,
    pub x1: i32,
    pub y1: i32,
}

impl Rect {
    pub(crate) const EMPTY: Rect = Rect { x0: 0, y0: 0, x1: 0, y1: 0 };

    /// The whole of a `width` x `height` buffer.
    pub(crate) fn full(width: i32, height: i32) -> Rect {
        Rect { x0: 0, y0: 0, x1: width, y1: height }
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.x1 <= self.x0 || self.y1 <= self.y0
    }

    /// The smallest rectangle holding both.
    pub(crate) fn union(&self, other: &Rect) -> Rect {
        if self.is_empty() {
            return *other;
        }
        if other.is_empty() {
            return *self;
        }
        Rect {
            x0: self.x0.min(other.x0),
            y0: self.y0.min(other.y0),
            x1: self.x1.max(other.x1),
            y1: self.y1.max(other.y1),
        }
    }

    /// The pixels in both; [`Rect::EMPTY`] when none.
    pub(crate) fn intersect(&self, other: &Rect) -> Rect {
        let r = Rect {
            x0: self.x0.max(other.x0),
            y0: self.y0.max(other.y0),
            x1: self.x1.min(other.x1),
            y1: self.y1.min(other.y1),
        };
        if r.is_empty() { Rect::EMPTY } else { r }
    }

    /// The number of pixels.
    pub(crate) fn area(&self) -> u64 {
        if self.is_empty() { 0 } else { (self.x1 - self.x0) as u64 * (self.y1 - self.y0) as u64 }
    }
}

/// The bytes of a `width` x `height` buffer of 32-bit pixels, rows
/// `width * 4` bytes apart, when `wl_shm` can describe it (every size an
/// `i32`). `None` for an empty or overflowing size.
pub(crate) fn buffer_bytes(width: i32, height: i32) -> Option<usize> {
    if width <= 0 || height <= 0 {
        return None;
    }
    let bytes = width.checked_mul(4)?.checked_mul(height)?;
    usize::try_from(bytes).ok()
}

/// A new pool's size for a buffer of `bytes`: half as much again, so a
/// window that grows a little reuses it, within an `i32`.
pub(crate) fn capacity_for(bytes: usize) -> usize {
    bytes.saturating_add(bytes / 2).min(i32::MAX as usize).max(bytes)
}

/// Where a `fw` x `fh` frame goes in a `dw` x `dh` buffer, and how buffer
/// pixels map to frame pixels.
///
/// The image rectangle is the whole buffer, or, with `fit` (D342) and a
/// size that differs, the largest centred rectangle of the frame's aspect,
/// on black borders. Inside it each buffer pixel shows the frame pixel SDL's
/// nearest scaling picks for a whole-frame blit (`SDL_stretch.c`: a 16.16
/// step of `(src << 16) / dst` from half a step), so a partial present
/// shows the pixels a whole-frame present would.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Mapping {
    pub fw: i32,
    pub fh: i32,
    pub dw: i32,
    pub dh: i32,
    /// The image rectangle's origin and size.
    pub ox: i32,
    pub oy: i32,
    pub ww: i32,
    pub wh: i32,
    incx: u64,
    incy: u64,
}

impl Mapping {
    /// The mapping of a `fw` x `fh` frame onto a `dw` x `dh` buffer; every
    /// size at least 1.
    pub(crate) fn new(fw: u32, fh: u32, dw: i32, dh: i32, fit: bool) -> Mapping {
        let (fw, fh) = (fw as i32, fh as i32);
        let (ox, oy, ww, wh) = if fit && (dw, dh) != (fw, fh) {
            // Today's integer formula (D342): the side that limits decides.
            let (f_w, f_h) = (i64::from(fw), i64::from(fh));
            let (sw, sh) = (i64::from(dw), i64::from(dh));
            let (tw, th) =
                if sw * f_h <= sh * f_w { (sw, (sw * f_h / f_w).max(1)) } else { ((sh * f_w / f_h).max(1), sh) };
            (((sw - tw) / 2) as i32, ((sh - th) / 2) as i32, tw as i32, th as i32)
        } else {
            (0, 0, dw, dh)
        };
        let incx = (u64::from(fw as u32) << 16) / u64::from(ww as u32);
        let incy = (u64::from(fh as u32) << 16) / u64::from(wh as u32);
        Mapping { fw, fh, dw, dh, ox, oy, ww, wh, incx, incy }
    }

    /// The image rectangle in the buffer.
    pub(crate) fn image(&self) -> Rect {
        Rect { x0: self.ox, y0: self.oy, x1: self.ox + self.ww, y1: self.oy + self.wh }
    }

    /// The image fills less than the buffer: black borders.
    pub(crate) fn borders(&self) -> bool {
        self.image() != Rect::full(self.dw, self.dh)
    }

    /// Frame pixels map to buffer pixels one to one.
    pub(crate) fn one_to_one(&self) -> bool {
        (self.ww, self.wh) == (self.fw, self.fh)
    }

    /// The frame column buffer column `x` (inside the image) shows.
    pub(crate) fn source_x(&self, x: i32) -> i32 {
        let i = (x - self.ox) as u64;
        (((self.incx / 2) + i * self.incx) >> 16).min(self.fw as u64 - 1) as i32
    }

    /// The frame row buffer row `y` (inside the image) shows.
    pub(crate) fn source_y(&self, y: i32) -> i32 {
        let i = (y - self.oy) as u64;
        (((self.incy / 2) + i * self.incy) >> 16).min(self.fh as u64 - 1) as i32
    }

    /// The buffer rectangle a present of the frame's dirty rectangle `r`
    /// (`[x0, y0, x1, y1]`) changes: the whole buffer when there are
    /// borders, else `r` scaled outward (`floor` of its start, `ceil` of its
    /// end, today's formula) and clipped to the buffer.
    pub(crate) fn destination(&self, r: [i32; 4]) -> Rect {
        if self.borders() {
            return Rect::full(self.dw, self.dh);
        }
        let sx = f64::from(self.ww) / f64::from(self.fw.max(1));
        let sy = f64::from(self.wh) / f64::from(self.fh.max(1));
        let d = Rect {
            x0: self.ox + (f64::from(r[0]) * sx).floor() as i32,
            y0: self.oy + (f64::from(r[1]) * sy).floor() as i32,
            x1: self.ox + (f64::from(r[2]) * sx).ceil() as i32,
            y1: self.oy + (f64::from(r[3]) * sy).ceil() as i32,
        };
        d.intersect(&Rect::full(self.dw, self.dh))
    }
}

/// One buffer of a window as the choice sees it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Slot {
    /// Attached and committed, its `wl_buffer.release` not yet seen.
    pub busy: bool,
    /// Never written again; destroyed once not busy.
    pub retired: bool,
    /// Its `wl_buffer`'s size.
    pub width: i32,
    pub height: i32,
    /// Its pool's bytes.
    pub capacity: usize,
    /// What it lacks of the current frame.
    pub stale: Rect,
}

/// The most buffers a window has, retired ones awaiting release included.
pub(crate) const MAX_SLOTS: usize = 3;

/// Which buffer a present writes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Pick {
    /// This free slot, at the right size.
    Reuse(usize),
    /// This free slot's pool holds the new size: a new `wl_buffer` on it.
    Rebuffer(usize),
    /// A new slot (after retiring the free slots too small for the size).
    Make,
    /// Every slot is busy: the present waits for a release (D1031).
    Defer,
}

/// The buffer a present of a `width` x `height` image writes: a free slot
/// of that size lacking the least of the frame, else a free slot whose pool
/// holds that size, else a new slot while the window has fewer than
/// [`MAX_SLOTS`] (free slots too small count as gone, the caller retires
/// them), else none.
pub(crate) fn pick(slots: &[Slot], width: i32, height: i32) -> Pick {
    let Some(bytes) = buffer_bytes(width, height) else { return Pick::Make };
    let free = || slots.iter().enumerate().filter(|(_, s)| !s.busy && !s.retired);
    if let Some((i, _)) =
        free().filter(|(_, s)| (s.width, s.height) == (width, height)).min_by_key(|(_, s)| s.stale.area())
    {
        return Pick::Reuse(i);
    }
    if let Some((i, _)) = free().filter(|(_, s)| s.capacity >= bytes).min_by_key(|(_, s)| s.capacity) {
        return Pick::Rebuffer(i);
    }
    let too_small = free().count();
    if slots.len() - too_small < MAX_SLOTS { Pick::Make } else { Pick::Defer }
}

/// The bookkeeping after slot `written` received the region it lacked and
/// `damage`: it lacks nothing; every other slot now lacks `damage` too.
pub(crate) fn written(slots: &mut [Slot], written: usize, damage: Rect) {
    for (i, s) in slots.iter_mut().enumerate() {
        if i == written {
            s.stale = Rect::EMPTY;
        } else {
            s.stale = s.stale.union(&damage);
        }
    }
}

/// The region slot `s` must receive for a present changing `damage` of a
/// `width` x `height` buffer: what it lacks and the damage, within the
/// buffer.
pub(crate) fn region(s: &Slot, damage: Rect, width: i32, height: i32) -> Rect {
    s.stale.union(&damage).intersect(&Rect::full(width, height))
}

/// How long a commit waits for the window's frame callback before it goes
/// anyway: SDL 3.4.20's own wait for a GLES swap (`Wayland_GLES_SwapWindow`,
/// `src/video/wayland/SDL_waylandopengles.c`: `SDL_NS_PER_SECOND / 20`,
/// "20hz, so we'll progress even if throttled to zero"). A window the
/// compositor does not draw (occluded, minimized, on another workspace)
/// gets no callback; its presents then go at 20 a second at most.
pub(crate) const FRAME_TIMEOUT: std::time::Duration = std::time::Duration::from_millis(50);

/// A window's frame pacing: at most one commit per compositor frame
/// (`wl_surface.frame`), never waiting longer than [`FRAME_TIMEOUT`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Pace {
    /// The callback the last commit asked for, not yet done, and when.
    pending: Option<(u64, std::time::Instant)>,
}

/// What a present may do now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Gate {
    /// Commit, with a new frame callback; the callback that timed out, if
    /// any, is dropped first.
    Go { dropped: Option<u64> },
    /// The compositor has not drawn the last commit yet: defer, so the
    /// frame drawn meanwhile goes with the next callback.
    Wait,
}

impl Pace {
    /// Whether a present at `now` commits or waits.
    pub(crate) fn gate(&self, now: std::time::Instant) -> Gate {
        match self.pending {
            None => Gate::Go { dropped: None },
            Some((key, at)) if now.saturating_duration_since(at) >= FRAME_TIMEOUT => Gate::Go { dropped: Some(key) },
            Some(_) => Gate::Wait,
        }
    }

    /// How long a present at `now` still waits at most, when it does.
    pub(crate) fn left(&self, now: std::time::Instant) -> Option<std::time::Duration> {
        let (_, at) = self.pending.filter(|_| self.gate(now) == Gate::Wait)?;
        Some(FRAME_TIMEOUT.saturating_sub(now.saturating_duration_since(at)))
    }

    /// A commit at `now` asked for callback `key`.
    pub(crate) fn requested(&mut self, key: u64, now: std::time::Instant) {
        self.pending = Some((key, now));
    }

    /// Callback `key` is done; whether it was this window's.
    pub(crate) fn done(&mut self, key: u64) -> bool {
        if self.pending.is_some_and(|(k, _)| k == key) {
            self.pending = None;
            true
        } else {
            false
        }
    }

    /// The window was hidden, reset, given to Vulkan or destroyed: the
    /// callback still pending may never come, so the next present does not
    /// wait for it. Its key, for the caller to drop it.
    pub(crate) fn cancel(&mut self) -> Option<u64> {
        self.pending.take().map(|(k, _)| k)
    }
}
