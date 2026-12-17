//! Monitors and the coordinate views of the virtual desktop (D340, D342).
//!
//! The compositor reports outputs in its logical space (Wayland's
//! xdg-output positions and sizes, one logical unit being a 96-dpi pixel)
//! with a scale and a physical pixel size. Windows programs see a virtual
//! desktop whose coordinates depend on their DPI awareness:
//!
//! - **physical** (per-monitor aware): each monitor at its pixel size;
//! - **DPI `d`** (unaware: 96, system aware: the system DPI): each monitor
//!   at its pixel size scaled from its own DPI to `d`.
//!
//! In every view the primary monitor's top-left is (0, 0) and monitors
//! that touch in the compositor's layout touch here, with the offset along
//! the shared edge scaled by the neighbour's ratio. A monitor that touches
//! none is placed to the right of the others. The layout is synthetic but
//! self-consistent: a point maps between views through the monitor that
//! holds it, so a round trip through a view at a higher DPI is exact.
//!
//! A monitor keeps its HMONITOR while its output exists (an output list
//! reorder changes nothing) and its `\\.\DISPLAYn` number by output name
//! across a disconnect and reconnect.

use crate::Rect;
use crate::dpi::{self, BASE};

/// An output as the compositor (SDL) reports it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Output {
    /// SDL's display id: the identity while connected.
    pub key: u32,
    /// The output's name, the identity across a reconnect.
    pub name: String,
    /// The logical rectangle (position and size in 96-dpi units).
    pub logical: Rect,
    /// The usable part of `logical` (panels excluded).
    pub usable: Rect,
    /// The pixel size.
    pub pixels: (i32, i32),
    /// The scale in thousandths (1250 for 125%).
    pub scale_milli: u32,
    /// The refresh rate in millihertz (0 when unknown).
    pub refresh_mhz: u32,
    /// SDL's primary flag: a guess on Wayland.
    pub primary: bool,
    /// The compositor announces the output as the user's primary (KDE's
    /// output order, D947, else XWayland's RandR primary, D950).
    pub compositor_primary: bool,
    /// The connector the host's DRM device names it by (`DP-1`), when the
    /// output could be matched to one (D825).
    pub connector: Option<String>,
    /// The monitor's EDID from the host, when it has one (D825).
    pub edid: Option<crate::edid::Edid>,
}

/// A display mode, as EnumDisplaySettings lists it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Mode {
    pub bpp: u32,
    pub width: i32,
    pub height: i32,
    pub hz: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Monitor {
    /// The HMONITOR.
    pub handle: u64,
    /// n of `\\.\DISPLAYn`.
    pub device: u32,
    pub output: Output,
    /// The effective DPI (`GetDpiForMonitor(MDT_EFFECTIVE_DPI)`).
    pub dpi: u32,
    /// A mode this process set with ChangeDisplaySettings: the monitor
    /// looks this size in every view (D342); the output never changes.
    pub emulated: Option<Mode>,
}

impl Monitor {
    /// The monitor's size in a view: its pixels at its DPI, or the
    /// emulated mode's size.
    pub fn size(&self, view: View) -> (i32, i32) {
        if let Some(m) = self.emulated {
            return (m.width, m.height);
        }
        let (w, h) = self.output.pixels;
        match view {
            View::Physical => (w, h),
            View::Dpi(d) => (dpi::scale(w, self.dpi, d), dpi::scale(h, self.dpi, d)),
        }
    }

    /// The current mode (native or emulated).
    pub fn mode(&self) -> Mode {
        self.emulated.unwrap_or_else(|| self.native())
    }

    /// The output's own mode: its pixels at 32 bpp.
    pub fn native(&self) -> Mode {
        Mode {
            bpp: 32,
            width: self.output.pixels.0,
            height: self.output.pixels.1,
            hz: (self.output.refresh_mhz + 500) / 1000,
        }
    }

    /// EnumDisplaySettings' list: the usual sizes up to the native one and
    /// the native one, 32 bpp at the output's refresh, ordered as Windows
    /// orders them (width, then height; run r2 lists 13 modes, all 32 bpp).
    ///
    /// With an EDID (D825) the native size is listed at every refresh rate
    /// the monitor lists for it as well, and so is every usual size (the
    /// GPU scales them to the native timing, inferred from Windows' AMD and
    /// NVIDIA drivers' lists); the EDID's other timings no larger than the
    /// native size are added at their own rates.
    pub fn modes(&self) -> Vec<Mode> {
        const SIZES: &[(i32, i32)] = &[
            (640, 480),
            (800, 600),
            (1024, 768),
            (1152, 864),
            (1176, 664),
            (1280, 720),
            (1280, 768),
            (1280, 800),
            (1280, 960),
            (1280, 1024),
            (1360, 768),
            (1366, 768),
            (1440, 900),
            (1600, 900),
            (1600, 1024),
            (1600, 1200),
            (1680, 1050),
            (1920, 1080),
            (1920, 1200),
            (2048, 1152),
            (2560, 1080),
            (2560, 1440),
            (2560, 1600),
            (3440, 1440),
            (3840, 2160),
        ];
        let n = self.native();
        let hz = |mhz: u32| (mhz + 500) / 1000;
        let mut rates = vec![n.hz];
        let mut own: Vec<Mode> = Vec::new();
        for t in self.output.edid.iter().flat_map(|e| e.timings.iter()) {
            if t.width > n.width || t.height > n.height {
                continue;
            }
            if (t.width, t.height) == (n.width, n.height) {
                rates.push(hz(t.refresh_mhz));
            } else {
                own.push(Mode { bpp: 32, width: t.width, height: t.height, hz: hz(t.refresh_mhz) });
            }
        }
        rates.sort_unstable();
        rates.dedup();
        let mut v: Vec<Mode> = SIZES
            .iter()
            .copied()
            .chain(std::iter::once((n.width, n.height)))
            .filter(|(w, h)| *w <= n.width && *h <= n.height)
            .flat_map(|(width, height)| rates.iter().map(move |&hz| Mode { bpp: 32, width, height, hz }))
            .chain(own)
            .collect();
        v.sort_by_key(|m| (m.bpp, m.width, m.height, m.hz));
        v.dedup();
        v
    }
}

/// A coordinate view (D340).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum View {
    /// Per-monitor aware: monitor pixels.
    Physical,
    /// Unaware (96) or system aware (the system DPI).
    Dpi(u32),
}

/// `MONITOR_DEFAULTTO*`.
pub const DEFAULTTONULL: u32 = 0;
pub const DEFAULTTOPRIMARY: u32 = 1;
pub const DEFAULTTONEAREST: u32 = 2;

#[derive(Clone, Debug, Default)]
pub struct Topology {
    /// Primary first, then by logical position.
    monitors: Vec<Monitor>,
    /// Output names by device number - 1: a reconnected output gets its
    /// number back.
    names: Vec<String>,
    next_handle: u64,
    /// Bumped by every change of the list or a monitor.
    pub generation: u64,
}

/// What changed in [`Topology::update`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Changes {
    pub added: Vec<u64>,
    pub removed: Vec<u64>,
    /// Monitors whose DPI changed: (handle, old, new).
    pub dpi: Vec<(u64, u32, u32)>,
    /// Anything at all changed.
    pub any: bool,
}

impl Topology {
    pub fn monitors(&self) -> &[Monitor] {
        &self.monitors
    }

    pub fn is_empty(&self) -> bool {
        self.monitors.is_empty()
    }

    pub fn get(&self, handle: u64) -> Option<&Monitor> {
        self.monitors.iter().find(|m| m.handle == handle)
    }

    pub fn by_key(&self, key: u32) -> Option<&Monitor> {
        self.monitors.iter().find(|m| m.output.key == key)
    }

    pub fn by_device(&self, device: u32) -> Option<&Monitor> {
        self.monitors.iter().find(|m| m.device == device)
    }

    pub fn primary(&self) -> Option<&Monitor> {
        self.monitors.first()
    }

    /// Replace the outputs. Handles stay with their output keys; device
    /// numbers stay with names; emulated modes stay with their monitor.
    pub fn update(&mut self, outputs: &[Output]) -> Changes {
        let mut changes = Changes::default();
        let old = std::mem::take(&mut self.monitors);
        let mut next: Vec<Monitor> = Vec::new();
        for o in outputs {
            if next.iter().any(|m| m.output.key == o.key) {
                continue;
            }
            let dpi = dpi::dpi_of_scale(o.scale_milli.max(1));
            let prev = old.iter().find(|m| m.output.key == o.key);
            let (handle, device, emulated) = match prev {
                Some(p) => {
                    if p.dpi != dpi {
                        changes.dpi.push((p.handle, p.dpi, dpi));
                    }
                    if p.output != *o || p.dpi != dpi {
                        changes.any = true;
                    }
                    (p.handle, p.device, p.emulated)
                }
                None => {
                    self.next_handle += 1;
                    let handle = 0x1_0000 | self.next_handle;
                    let device = match self.names.iter().position(|n| *n == o.name) {
                        Some(i) if !next.iter().any(|m| m.device == i as u32 + 1) => i as u32 + 1,
                        _ => {
                            self.names.push(o.name.clone());
                            self.names.len() as u32
                        }
                    };
                    changes.added.push(handle);
                    changes.any = true;
                    (handle, device, None)
                }
            };
            next.push(Monitor { handle, device, output: o.clone(), dpi, emulated });
        }
        for m in &old {
            if !next.iter().any(|n| n.handle == m.handle) {
                changes.removed.push(m.handle);
                changes.any = true;
            }
        }
        // Primary first, then by position. Windows' primary monitor holds
        // the virtual screen's origin (Learn, "The Virtual Screen"); the
        // rectangles are placed around it. The primary is the one the
        // compositor announces (KDE's output order, D947, else XWayland's
        // RandR primary, D950), else the output at the compositor's
        // logical origin (D824), else the one SDL calls primary, else the
        // first.
        let primary = next
            .iter()
            .position(|m| m.output.compositor_primary)
            .or_else(|| next.iter().position(|m| (m.output.logical.left, m.output.logical.top) == (0, 0)))
            .or_else(|| next.iter().position(|m| m.output.primary))
            .unwrap_or(0);
        if !next.is_empty() {
            let p = next.remove(primary);
            next.sort_by_key(|m| (m.output.logical.left, m.output.logical.top, m.output.key));
            next.insert(0, p);
        }
        self.monitors = next;
        if changes.any {
            self.generation += 1;
        }
        changes
    }

    /// The system DPI a process gets (the primary monitor's at its start).
    pub fn primary_dpi(&self) -> u32 {
        self.primary().map_or(BASE, |m| m.dpi)
    }

    /// Set or clear (`None`) monitor `handle`'s emulated mode.
    pub fn emulate(&mut self, handle: u64, mode: Option<Mode>) -> bool {
        let Some(m) = self.monitors.iter_mut().find(|m| m.handle == handle) else { return false };
        let mode = mode.filter(|x| *x != m.native());
        if m.emulated == mode {
            return false;
        }
        m.emulated = mode;
        self.generation += 1;
        true
    }

    /// Every monitor's rectangle in `view`, in [`Topology::monitors`] order.
    pub fn rects(&self, view: View) -> Vec<Rect> {
        let n = self.monitors.len();
        let mut placed: Vec<Option<Rect>> = vec![None; n];
        if n == 0 {
            return Vec::new();
        }
        let size = |i: usize| self.monitors[i].size(view);
        let (w0, h0) = size(0);
        placed[0] = Some(Rect::sized(0, 0, w0, h0));
        loop {
            let mut progress = false;
            for i in 0..n {
                if placed[i].is_some() {
                    continue;
                }
                let l = self.monitors[i].output.logical;
                let (w, h) = size(i);
                for j in 0..n {
                    let Some(p) = placed[j] else { continue };
                    let pl = self.monitors[j].output.logical;
                    // Offsets along the shared edge scale by the neighbour's
                    // view size over its logical size.
                    let sx =
                        |d: i32| if pl.width() > 0 { dpi::scale(d, pl.width() as u32, p.width() as u32) } else { d };
                    let sy =
                        |d: i32| if pl.height() > 0 { dpi::scale(d, pl.height() as u32, p.height() as u32) } else { d };
                    let at = if l.left == pl.right && l.top < pl.bottom && l.bottom > pl.top {
                        Some((p.right, p.top + sy(l.top - pl.top)))
                    } else if l.right == pl.left && l.top < pl.bottom && l.bottom > pl.top {
                        Some((p.left - w, p.top + sy(l.top - pl.top)))
                    } else if l.top == pl.bottom && l.left < pl.right && l.right > pl.left {
                        Some((p.left + sx(l.left - pl.left), p.bottom))
                    } else if l.bottom == pl.top && l.left < pl.right && l.right > pl.left {
                        Some((p.left + sx(l.left - pl.left), p.top - h))
                    } else {
                        None
                    };
                    if let Some((x, y)) = at {
                        placed[i] = Some(Rect::sized(x, y, w, h));
                        progress = true;
                        break;
                    }
                }
            }
            if !progress {
                // An output that touches nothing placed: right of the others.
                let Some(i) = placed.iter().position(|p| p.is_none()) else { break };
                let right = placed.iter().flatten().map(|r| r.right).max().unwrap_or(0);
                let (w, h) = size(i);
                placed[i] = Some(Rect::sized(right, 0, w, h));
            }
        }
        placed.into_iter().map(|p| p.unwrap_or_default()).collect()
    }

    /// Monitor `i`'s work area in `view`: its usable logical part, with
    /// the reserved edges scaled like the monitor.
    pub fn work(&self, view: View) -> Vec<Rect> {
        self.rects(view)
            .into_iter()
            .zip(&self.monitors)
            .map(|(r, m)| {
                let l = m.output.logical;
                let u = m.output.usable.intersect(&l);
                if u.is_empty() || l.is_empty() || m.emulated.is_some() {
                    // An emulated mode keeps the reserved edges' sizes.
                    if let (Some(_), false) = (m.emulated, u.is_empty()) {
                        let (lw, lh) = (l.width() as u32, l.height() as u32);
                        let top = dpi::scale(u.top - l.top, lh, m.output.pixels.1 as u32);
                        let bottom = dpi::scale(l.bottom - u.bottom, lh, m.output.pixels.1 as u32);
                        let left = dpi::scale(u.left - l.left, lw, m.output.pixels.0 as u32);
                        let right = dpi::scale(l.right - u.right, lw, m.output.pixels.0 as u32);
                        return Rect::new(r.left + left, r.top + top, r.right - right, r.bottom - bottom);
                    }
                    return r;
                }
                let (lw, lh) = (l.width() as u32, l.height() as u32);
                let (vw, vh) = (r.width() as u32, r.height() as u32);
                Rect::new(
                    r.left + dpi::scale(u.left - l.left, lw, vw),
                    r.top + dpi::scale(u.top - l.top, lh, vh),
                    r.right - dpi::scale(l.right - u.right, lw, vw),
                    r.bottom - dpi::scale(l.bottom - u.bottom, lh, vh),
                )
            })
            .collect()
    }

    /// The virtual screen in `view`: the bounding box of every monitor.
    pub fn virtual_screen(&self, view: View) -> Rect {
        let r = self.rects(view);
        if r.is_empty() {
            return Rect::default();
        }
        r.iter().fold(r[0], |a, b| {
            Rect::new(a.left.min(b.left), a.top.min(b.top), a.right.max(b.right), a.bottom.max(b.bottom))
        })
    }

    /// The monitor holding `(x, y)` in `view`, or by `flags` (D342, run r3).
    pub fn from_point(&self, view: View, x: i32, y: i32, flags: u32) -> Option<u64> {
        let rects = self.rects(view);
        if let Some(i) = rects.iter().position(|r| r.contains(x, y)) {
            return Some(self.monitors[i].handle);
        }
        self.fallback(&rects, flags, |r| distance(r, x, y))
    }

    /// The monitor sharing the most area with `r` in `view`, or by `flags`.
    pub fn from_rect(&self, view: View, r: &Rect, flags: u32) -> Option<u64> {
        let rects = self.rects(view);
        let best = rects.iter().enumerate().map(|(i, m)| (m.overlap(r), i)).filter(|(a, _)| *a > 0).max_by_key(|x| x.0);
        if let Some((_, i)) = best {
            return Some(self.monitors[i].handle);
        }
        let (cx, cy) = (r.left + r.width() / 2, r.top + r.height() / 2);
        self.fallback(&rects, flags, |m| rect_distance(m, r).min(distance(m, cx, cy)))
    }

    fn fallback(&self, rects: &[Rect], flags: u32, dist: impl Fn(&Rect) -> i64) -> Option<u64> {
        match flags {
            DEFAULTTOPRIMARY => self.primary().map(|m| m.handle),
            DEFAULTTONEAREST => {
                rects.iter().enumerate().min_by_key(|(_, r)| dist(r)).map(|(i, _)| self.monitors[i].handle)
            }
            _ => None,
        }
    }

    /// Monitor `handle`'s rectangle and work area in `view`.
    pub fn rect_of(&self, handle: u64, view: View) -> Option<(Rect, Rect)> {
        let i = self.monitors.iter().position(|m| m.handle == handle)?;
        Some((self.rects(view)[i], self.work(view)[i]))
    }

    /// `(x, y)` of `from` in `to`, through the monitor holding it (the
    /// nearest when none does).
    pub fn point(&self, from: View, to: View, x: i32, y: i32) -> (i32, i32) {
        if from == to || self.monitors.is_empty() {
            return (x, y);
        }
        let a = self.rects(from);
        let b = self.rects(to);
        match a.iter().position(|r| r.contains(x, y)) {
            // A point inside a monitor stays inside it.
            Some(i) => {
                let (px, py) = map(&a[i], &b[i], x, y);
                (
                    px.clamp(b[i].left, (b[i].right - 1).max(b[i].left)),
                    py.clamp(b[i].top, (b[i].bottom - 1).max(b[i].top)),
                )
            }
            None => {
                let i = a.iter().enumerate().min_by_key(|(_, r)| distance(r, x, y)).map_or(0, |(i, _)| i);
                map(&a[i], &b[i], x, y)
            }
        }
    }

    /// `r` of `from` in `to`, both corners through the monitor sharing the
    /// most area with `r` (so its size scales by that monitor's ratio).
    pub fn rect(&self, from: View, to: View, r: &Rect) -> Rect {
        if from == to || self.monitors.is_empty() {
            return *r;
        }
        let a = self.rects(from);
        let b = self.rects(to);
        let i = self.index_for_rect(&a, r);
        let (l, t) = map(&a[i], &b[i], r.left, r.top);
        let (rr, bb) = map(&a[i], &b[i], r.right, r.bottom);
        Rect::new(l, t, rr, bb)
    }

    /// A size (`w` by `h`) on monitor `handle`, from `from` to `to`.
    pub fn size(&self, handle: u64, from: View, to: View, w: i32, h: i32) -> (i32, i32) {
        let Some(i) = self.monitors.iter().position(|m| m.handle == handle) else { return (w, h) };
        let (fw, fh) = self.monitors[i].size(from);
        let (tw, th) = self.monitors[i].size(to);
        (scale_len(w, fw, tw), scale_len(h, fh, th))
    }

    fn index_for_rect(&self, rects: &[Rect], r: &Rect) -> usize {
        rects.iter().enumerate().map(|(i, m)| (m.overlap(r), -rect_distance(m, r), i)).max().map_or(0, |(_, _, i)| i)
    }

    /// The monitor index for `r` in `view` (as [`Topology::rect`] picks it).
    pub fn monitor_for_rect(&self, view: View, r: &Rect) -> Option<&Monitor> {
        if self.monitors.is_empty() {
            return None;
        }
        let rects = self.rects(view);
        Some(&self.monitors[self.index_for_rect(&rects, r)])
    }
}

fn scale_len(v: i32, from: i32, to: i32) -> i32 {
    if from <= 0 || from == to { v } else { dpi::scale(v, from as u32, to as u32) }
}

fn map(a: &Rect, b: &Rect, x: i32, y: i32) -> (i32, i32) {
    (b.left + scale_len(x - a.left, a.width(), b.width()), b.top + scale_len(y - a.top, a.height(), b.height()))
}

/// The squared distance from `(x, y)` to `r` (0 inside).
fn distance(r: &Rect, x: i32, y: i32) -> i64 {
    let dx = if x < r.left {
        r.left - x
    } else if x >= r.right {
        x - r.right + 1
    } else {
        0
    };
    let dy = if y < r.top {
        r.top - y
    } else if y >= r.bottom {
        y - r.bottom + 1
    } else {
        0
    };
    i64::from(dx) * i64::from(dx) + i64::from(dy) * i64::from(dy)
}

/// The squared distance between two rectangles (0 when they touch).
fn rect_distance(a: &Rect, b: &Rect) -> i64 {
    let dx = (b.left - a.right).max(a.left - b.right).max(0);
    let dy = (b.top - a.bottom).max(a.top - b.bottom).max(0);
    i64::from(dx) * i64::from(dx) + i64::from(dy) * i64::from(dy)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[allow(clippy::too_many_arguments)]
    fn out(key: u32, name: &str, x: i32, y: i32, pw: i32, ph: i32, scale: u32, primary: bool) -> Output {
        let (lw, lh) = (pw * 1000 / scale as i32, ph * 1000 / scale as i32);
        Output {
            key,
            name: name.into(),
            logical: Rect::sized(x, y, lw, lh),
            usable: Rect::sized(x, y + 32, lw, lh - 32),
            pixels: (pw, ph),
            scale_milli: scale,
            refresh_mhz: 60_000,
            primary,
            compositor_primary: false,
            connector: None,
            edid: None,
        }
    }

    /// The D824 desktop: a 4K output at the origin and a 3440x1440 one to
    /// its right, 336 lower, with SDL naming the second primary.
    #[test]
    fn the_output_at_the_origin_is_primary_and_the_layout_is_kept() {
        let mut t = Topology::default();
        let dp2 = Output {
            refresh_mhz: 59_973,
            usable: Rect::sized(3840, 336, 3440, 1440),
            ..out(9, "Fabrikam - UW34 - DP-2", 3840, 336, 3440, 1440, 1000, true)
        };
        let dp1 = Output {
            refresh_mhz: 59_997,
            usable: Rect::sized(0, 0, 3840, 2160),
            ..out(4, "Contoso - Contoso 4K - DP-1", 0, 0, 3840, 2160, 1000, false)
        };
        t.update(&[dp2, dp1]);
        let p = t.primary().unwrap();
        assert_eq!((p.output.key, p.native().hz), (4, 60));
        for view in [View::Physical, View::Dpi(96)] {
            assert_eq!(t.rects(view), [Rect::sized(0, 0, 3840, 2160), Rect::sized(3840, 336, 3440, 1440)]);
            assert_eq!(t.work(view), t.rects(view));
            assert_eq!(t.virtual_screen(view), Rect::new(0, 0, 7280, 2160));
        }
        assert_eq!(t.monitors()[1].native().hz, 60);
        // A window on the primary's rectangle is on the primary.
        let r = Rect::sized(0, 0, 3840, 2160);
        assert_eq!(t.from_rect(View::Physical, &r, DEFAULTTONULL), Some(p.handle));
    }

    /// The tester's KDE desktop (D947): a portrait 2160x3840 output at the
    /// origin and KDE's primary, a 2560x1440 one, to its right and 1020
    /// lower. The primary moves to (0, 0) and the portrait one to its left.
    #[test]
    fn the_compositor_s_primary_holds_the_origin() {
        let mut t = Topology::default();
        let portrait = out(1, "Dell (HDMI-A-1)", 0, 0, 2160, 3840, 1000, true);
        let landscape =
            Output { compositor_primary: true, ..out(2, "Gigabyte GBT274E", 2160, 1020, 2560, 1440, 1000, false) };
        t.update(&[portrait, landscape]);
        let p = t.primary().unwrap();
        assert_eq!(p.output.key, 2);
        assert_eq!(t.monitors()[0].handle, p.handle);
        assert_eq!(t.rects(View::Physical), [Rect::new(0, 0, 2560, 1440), Rect::new(-2160, -1020, 0, 2820)]);
        assert_eq!(t.virtual_screen(View::Physical), Rect::new(-2160, -1020, 2560, 2820));
        assert_eq!(t.from_point(View::Physical, 0, 0, DEFAULTTONULL), Some(p.handle));
        assert_eq!(t.from_point(View::Physical, -1, 0, DEFAULTTONULL), Some(t.monitors()[1].handle));
    }

    /// With an EDID, the native size and the usual sizes are listed at
    /// each rate the monitor lists for its native size, and its other
    /// timings at their own (D825).
    #[test]
    fn modes_take_the_edid_refresh_rates() {
        let mut t = Topology::default();
        let edid = crate::edid::Edid::parse(&crate::edid::tests::sample()).unwrap();
        let o = Output { refresh_mhz: 59_973, edid: Some(edid), ..out(1, "DP-2", 0, 0, 3440, 1440, 1000, true) };
        t.update(&[o]);
        let modes = t.primary().unwrap().modes();
        let has = |w, h, hz| modes.iter().any(|m| (m.width, m.height, m.hz) == (w, h, hz));
        assert!(has(3440, 1440, 60) && has(3440, 1440, 280), "{modes:?}");
        assert!(has(1920, 1080, 280), "a usual size at the native timing's rate");
        assert!(has(1920, 1080, 240), "the EDID's own timing");
        assert!(!modes.iter().any(|m| m.width > 3440 || m.height > 1440));
    }

    #[test]
    fn mixed_outputs_touch_in_every_view() {
        let mut t = Topology::default();
        // A 4K panel at 200% left of a 1080p one at 100%.
        let c = t
            .update(&[out(7, "DP-2", 1920, 0, 1920, 1080, 1000, false), out(3, "eDP-1", 0, 0, 3840, 2160, 2000, true)]);
        assert_eq!(c.added.len(), 2);
        assert_eq!(t.primary().unwrap().output.name, "eDP-1");
        assert_eq!(t.primary_dpi(), 192);
        assert_eq!(t.rects(View::Physical), vec![Rect::new(0, 0, 3840, 2160), Rect::new(3840, 0, 5760, 1080)]);
        assert_eq!(t.rects(View::Dpi(96)), vec![Rect::new(0, 0, 1920, 1080), Rect::new(1920, 0, 3840, 1080)]);
        assert_eq!(t.rects(View::Dpi(192)), vec![Rect::new(0, 0, 3840, 2160), Rect::new(3840, 0, 7680, 2160)]);
        assert_eq!(t.work(View::Physical)[0], Rect::new(0, 64, 3840, 2160));
        assert_eq!(t.work(View::Physical)[1], Rect::new(3840, 32, 5760, 1080));
        // Points and rectangles round trip through the monitor holding them.
        for (x, y) in [(0, 0), (1000, 2000), (3839, 2159), (4000, 500), (5759, 1079)] {
            let (lx, ly) = t.point(View::Physical, View::Dpi(96), x, y);
            let (px, py) = t.point(View::Dpi(96), View::Physical, lx, ly);
            assert!((px - x).abs() <= 1 && (py - y).abs() <= 1, "{x},{y} -> {lx},{ly} -> {px},{py}");
        }
        let r = Rect::new(100, 80, 740, 560);
        let p = t.rect(View::Dpi(96), View::Physical, &r);
        assert_eq!(p, Rect::new(200, 160, 1480, 1120));
        assert_eq!(t.rect(View::Physical, View::Dpi(96), &p), r);
        let h2 = t.monitors()[1].handle;
        assert_eq!(t.from_point(View::Physical, 4000, 10, DEFAULTTONULL), Some(h2));
        assert_eq!(t.from_point(View::Physical, -10, 10, DEFAULTTONULL), None);
        assert_eq!(t.from_point(View::Physical, 9000, 10, DEFAULTTONEAREST), Some(h2));
        assert_eq!(t.from_point(View::Physical, 9000, 10, DEFAULTTOPRIMARY), Some(t.monitors()[0].handle));
        assert_eq!(t.from_rect(View::Physical, &Rect::new(3800, 0, 4400, 100), DEFAULTTONULL), Some(h2));
        assert_eq!(t.virtual_screen(View::Physical), Rect::new(0, 0, 5760, 2160));
    }

    #[test]
    fn identity_survives_reorder_and_reconnect() {
        let mut t = Topology::default();
        let a = out(1, "A", 0, 0, 1920, 1080, 1000, true);
        let b = out(2, "B", 1920, 0, 2560, 1440, 1250, false);
        t.update(&[a.clone(), b.clone()]);
        let (ha, hb) = (t.by_key(1).unwrap().handle, t.by_key(2).unwrap().handle);
        let c = t.update(&[b.clone(), a.clone()]);
        assert!(!c.any);
        assert_eq!((t.by_key(1).unwrap().handle, t.by_key(2).unwrap().handle), (ha, hb));
        let c = t.update(std::slice::from_ref(&a));
        assert_eq!(c.removed, vec![hb]);
        let b2 = Output { key: 9, ..b.clone() };
        let c = t.update(&[a.clone(), b2]);
        assert_eq!(c.added.len(), 1);
        let m = t.by_key(9).unwrap();
        assert_eq!(m.device, 2, "the reconnected output keeps \\\\.\\DISPLAY2");
        assert_ne!(m.handle, hb, "but is a new monitor object");
        // A scale change is a DPI change.
        let b3 = Output { key: 9, scale_milli: 1500, ..b.clone() };
        let c = t.update(&[a, b3]);
        assert_eq!(c.dpi, vec![(t.by_key(9).unwrap().handle, 120, 144)]);
    }

    #[test]
    fn modes_and_emulation() {
        let mut t = Topology::default();
        t.update(&[out(1, "A", 0, 0, 1920, 1080, 1000, true)]);
        let m = t.primary().unwrap().clone();
        let modes = m.modes();
        assert_eq!(modes.first().unwrap().width, 640);
        assert_eq!(*modes.last().unwrap(), Mode { bpp: 32, width: 1920, height: 1080, hz: 60 });
        assert!(modes.iter().all(|m| m.bpp == 32 && m.width <= 1920));
        let mode = Mode { bpp: 32, width: 800, height: 600, hz: 60 };
        assert!(t.emulate(m.handle, Some(mode)));
        assert_eq!(t.rects(View::Physical)[0], Rect::new(0, 0, 800, 600));
        assert_eq!(t.rects(View::Dpi(96))[0], Rect::new(0, 0, 800, 600));
        assert_eq!(t.work(View::Physical)[0], Rect::new(0, 32, 800, 600), "the panel keeps its pixels");
        assert!(t.emulate(m.handle, None));
        assert!(!t.emulate(m.handle, Some(m.native())));
        assert_eq!(t.rects(View::Physical)[0], Rect::new(0, 0, 1920, 1080));
    }
}
