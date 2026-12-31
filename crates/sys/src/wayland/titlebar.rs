//! minwine's own title bar, where the compositor draws none (D1652): GNOME's
//! Mutter. It is a subsurface above the window's surface, so the window's own
//! picture has the program's part only, as with a compositor's title bar.
//!
//! A subsurface's picture shows with the next commit of the window's surface:
//! the bar and the window change their size together.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use wayland_client::protocol::{
    wl_buffer, wl_compositor, wl_registry, wl_shm, wl_subcompositor, wl_subsurface, wl_surface,
};
use wayland_client::{Connection, Dispatch, Proxy, QueueHandle};
use wayland_protocols::wp::viewporter::client::{wp_viewport, wp_viewporter};

use super::cursor::pixels;
use super::{Global, State};
use crate::window::Titler;

/// The bar's height in logical units.
pub(super) const HEIGHT: i32 = 32;
/// The width of each button.
const BUTTON: i32 = 46;
/// The free space before the title, and between it and the buttons.
const MARGIN: i32 = 12;
/// The title's em.
const EM: i32 = 12;
/// The side of a button's sign.
const SIGN: i32 = 10;

/// 0xAARRGGBB.
const ACTIVE: u32 = 0xFFE4_E6EA;
const INACTIVE: u32 = 0xFFF3_F3F3;
const INK: u32 = 0xFF1A_1A1A;
const INACTIVE_INK: u32 = 0xFF8A_8A8A;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Button {
    Close,
    Maximize,
    Minimize,
}

/// The buttons of a bar `width` wide and where each begins, from the right:
/// those there is room for.
pub(super) fn buttons(width: i32) -> impl Iterator<Item = (Button, i32)> {
    let all = [Button::Close, Button::Maximize, Button::Minimize];
    all.into_iter().zip(1..).map(move |(b, n)| (b, width - n * BUTTON)).filter(|(_, x)| *x >= 0)
}

/// What a bar shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Look {
    /// In logical units.
    pub width: i32,
    /// The screen's scale in thousandths.
    pub milli: u32,
    pub title: String,
    pub active: bool,
    pub maximized: bool,
}

/// A picture under way, in pixels.
struct Canvas {
    width: i32,
    height: i32,
    pixels: Vec<u32>,
}

impl Canvas {
    /// Mix `ink` into the pixel at (`x`, `y`), `cover` of 255.
    fn mix(&mut self, x: i32, y: i32, ink: u32, cover: u8) {
        if x < 0 || y < 0 || x >= self.width || y >= self.height {
            return;
        }
        let p = &mut self.pixels[(y * self.width + x) as usize];
        let channel = |shift: u32| {
            let (a, b, c) = (*p >> shift & 0xFF, ink >> shift & 0xFF, u32::from(cover));
            ((a * (255 - c) + b * c + 127) / 255) << shift
        };
        *p = channel(24) | channel(16) | channel(8) | channel(0);
    }

    fn fill(&mut self, r: [i32; 4], ink: u32) {
        for y in r[1]..r[3] {
            for x in r[0]..r[2] {
                self.mix(x, y, ink, 255);
            }
        }
    }

    /// The outline of `r`, `line` thick.
    fn outline(&mut self, r: [i32; 4], line: i32, ink: u32) {
        let [l, t, right, b] = r;
        self.fill([l, t, right, t + line], ink);
        self.fill([l, b - line, right, b], ink);
        self.fill([l, t + line, l + line, b - line], ink);
        self.fill([right - line, t + line, right, b - line], ink);
    }

    /// Both diagonals of the square `r`, `line` thick.
    fn cross(&mut self, r: [i32; 4], line: i32, ink: u32) {
        let (cx, cy) = (f64::from(r[0] + r[2]) / 2.0, f64::from(r[1] + r[3]) / 2.0);
        let half = f64::from(r[2] - r[0]) / 2.0;
        for y in r[1]..r[3] {
            for x in r[0]..r[2] {
                let (dx, dy) = (f64::from(x) + 0.5 - cx, f64::from(y) + 0.5 - cy);
                let away = (dx - dy).abs().min((dx + dy).abs()) / std::f64::consts::SQRT_2;
                let cover = (f64::from(line) / 2.0 + 0.5 - away).clamp(0.0, 1.0);
                if dx.abs() <= half {
                    self.mix(x, y, ink, (cover * 255.0) as u8);
                }
            }
        }
    }
}

/// The bar's picture in pixels, and its size.
fn paint(look: &Look, titler: Option<&Titler>) -> (i32, i32, Vec<u8>) {
    let px = |v: i32| ((i64::from(v) * i64::from(look.milli) + 500) / 1000).max(1) as i32;
    let (width, height) = (px(look.width), px(HEIGHT));
    let (ground, ink) = if look.active { (ACTIVE, INK) } else { (INACTIVE, INACTIVE_INK) };
    let mut c = Canvas { width, height, pixels: vec![ground; width as usize * height as usize] };
    let (line, side) = ((look.milli as i32 / 1000).max(1), px(SIGN));
    let mut end = look.width;
    for (button, x) in buttons(look.width) {
        end = x;
        let (l, t) = (px(x) + (px(BUTTON) - side) / 2, (height - side) / 2);
        let r = [l, t, l + side, t + side];
        match button {
            Button::Close => c.cross(r, line, ink),
            Button::Minimize => c.fill([r[0], (height - line) / 2, r[2], (height - line) / 2 + line], ink),
            Button::Maximize if look.maximized => {
                let by = (side / 5).max(line + 1);
                c.outline([r[0] + by, r[1], r[2], r[3] - by], line, ink);
                c.fill([r[0], r[1] + by, r[2] - by, r[3]], ground);
                c.outline([r[0], r[1] + by, r[2] - by, r[3]], line, ink);
            }
            Button::Maximize => c.outline(r, line, ink),
        }
    }
    let room = px(end - MARGIN) - px(MARGIN);
    let text = titler.filter(|_| room > 0 && !look.title.is_empty());
    if let Some(t) = text.and_then(|t| (t.0)(&look.title, px(EM) as u32, room as u32))
        && t.width > 0
    {
        let (left, top) = (px(MARGIN), (height - t.height as i32) / 2);
        for (row, y) in t.alpha.chunks(t.width as usize).zip(top..) {
            for (&cover, x) in row.iter().zip(left..left + room) {
                c.mix(x, y, ink, cover);
            }
        }
    }
    (width, height, c.pixels.iter().flat_map(|p| p.to_le_bytes()).collect())
}

/// What a bar is made with.
#[derive(Debug)]
struct Wire {
    compositor: wl_compositor::WlCompositor,
    subcompositor: wl_subcompositor::WlSubcompositor,
    viewporter: Option<wp_viewporter::WpViewporter>,
    shm: wl_shm::WlShm,
    qh: QueueHandle<State>,
}

/// The maker of the process's title bars.
#[derive(Debug, Default)]
pub(super) struct Bars {
    wire: Option<Wire>,
    /// Draws the titles.
    pub titler: Option<Titler>,
}

impl Bars {
    /// Once the windows have their `compositor` and `viewporter`. Without what
    /// a bar needs, and under gamescope, which shows one window alone, there
    /// is none.
    pub(super) fn bind(
        &mut self,
        registry: &wl_registry::WlRegistry,
        globals: &[Global],
        compositor: Option<&wl_compositor::WlCompositor>,
        viewporter: Option<&wp_viewporter::WpViewporter>,
        qh: &QueueHandle<State>,
    ) {
        let global = |interface: &str| globals.iter().find(|g| g.interface == interface).map(|g| g.name);
        if globals.iter().any(|g| g.interface.starts_with("gamescope_")) {
            return;
        }
        self.wire = compositor.and_then(|compositor| {
            Some(Wire {
                compositor: compositor.clone(),
                subcompositor: registry.bind(global(wl_subcompositor::WlSubcompositor::interface().name)?, 1, qh, ()),
                viewporter: viewporter.cloned(),
                shm: registry.bind(global(wl_shm::WlShm::interface().name)?, 1, qh, ()),
                qh: qh.clone(),
            })
        });
    }

    /// Whether there can be a bar.
    pub(super) fn possible(&self) -> bool {
        self.wire.is_some()
    }
}

/// A picture of the bar's, and whether the compositor is done with it.
#[derive(Debug)]
struct Shown {
    buffer: wl_buffer::WlBuffer,
    released: Arc<AtomicBool>,
}

impl Drop for Shown {
    fn drop(&mut self) {
        self.buffer.destroy();
    }
}

/// How many pictures a bar keeps for a compositor that does not give them back.
const KEPT: usize = 8;

/// A window's bar, for as long as the window shows.
#[derive(Debug)]
pub(super) struct TitleBar {
    surface: wl_surface::WlSurface,
    role: wl_subsurface::WlSubsurface,
    viewport: Option<wp_viewport::WpViewport>,
    /// The newest last.
    pictures: Vec<Shown>,
    look: Option<Look>,
}

impl TitleBar {
    pub(super) fn new(by: &Bars, parent: &wl_surface::WlSurface) -> Option<TitleBar> {
        let w = by.wire.as_ref()?;
        let surface = w.compositor.create_surface(&w.qh, ());
        let role = w.subcompositor.get_subsurface(&surface, parent, &w.qh, ());
        role.set_position(0, -HEIGHT);
        let nothing = w.compositor.create_region(&w.qh, ());
        surface.set_input_region(Some(&nothing));
        nothing.destroy();
        let viewport = w.viewporter.as_ref().map(|v| v.get_viewport(&surface, &w.qh, ()));
        Some(TitleBar { surface, role, viewport, pictures: Vec::new(), look: None })
    }

    /// The bar has `look`, or is not to be seen, from its parent's next commit
    /// on. Whether that is new.
    pub(super) fn set(&mut self, by: &Bars, look: Option<Look>) -> Result<bool, String> {
        let Some(w) = by.wire.as_ref().filter(|_| self.look != look) else { return Ok(false) };
        self.look = look;
        self.pictures.retain(|p| !p.released.load(Ordering::Relaxed));
        if self.pictures.len() >= KEPT {
            self.pictures.remove(0);
        }
        if let Some(look) = &self.look {
            let (width, height, argb) = paint(look, by.titler.as_ref());
            let released = Arc::new(AtomicBool::new(false));
            let buffer = pixels(&w.shm, (width, height), &argb, &w.qh, released.clone())?;
            self.surface.attach(Some(&buffer), 0, 0);
            if let Some(v) = &self.viewport {
                v.set_destination(look.width, HEIGHT);
            }
            self.surface.damage(0, 0, i32::MAX, i32::MAX);
            self.pictures.push(Shown { buffer, released });
        } else {
            self.surface.attach(None, 0, 0);
        }
        self.surface.commit();
        Ok(true)
    }

    pub(super) fn destroy(self) {
        if let Some(v) = &self.viewport {
            v.destroy();
        }
        self.role.destroy();
        self.surface.destroy();
    }
}

impl Dispatch<wl_buffer::WlBuffer, Arc<AtomicBool>> for State {
    fn event(
        _: &mut Self,
        _: &wl_buffer::WlBuffer,
        event: wl_buffer::Event,
        released: &Arc<AtomicBool>,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wl_buffer::Event::Release = event {
            released.store(true, Ordering::Relaxed);
        }
    }
}

wayland_client::delegate_noop!(State: wl_subcompositor::WlSubcompositor);
wayland_client::delegate_noop!(State: wl_subsurface::WlSubsurface);

#[cfg(test)]
mod tests {
    use super::*;
    use crate::window::TitleText;

    fn look(width: i32, milli: u32) -> Look {
        Look { width, milli, title: "Title".into(), active: true, maximized: false }
    }

    /// The columns of a picture that are not of the ground alone.
    fn drawn(look: &Look, titler: Option<&Titler>) -> (i32, i32, Vec<i32>) {
        let (w, h, bytes) = paint(look, titler);
        assert_eq!(bytes.len() as i32, w * h * 4);
        let ink = |x: i32| (0..h).any(|y| bytes[((y * w + x) * 4) as usize..][..4] != ACTIVE.to_le_bytes());
        (w, h, (0..w).filter(|&x| ink(x)).collect())
    }

    #[test]
    fn buttons_begin_at_the_right_while_there_is_room() {
        let at = |w| buttons(w).collect::<Vec<_>>();
        assert_eq!(at(300), [(Button::Close, 254), (Button::Maximize, 208), (Button::Minimize, 162)]);
        assert_eq!(at(100), [(Button::Close, 54), (Button::Maximize, 8)]);
        assert_eq!(at(20), []);
    }

    #[test]
    fn a_bar_has_the_screens_pixels() {
        let (w, h, columns) = drawn(&look(300, 1000), None);
        assert_eq!((w, h, columns.len()), (300, 32, 30), "three signs of ten pixels");
        assert_eq!((columns[0], columns[29]), (180, 281));
        let (w, h, columns) = drawn(&look(301, 1500), None);
        assert_eq!((w, h, columns.len()), (452, 48, 45));
    }

    #[test]
    fn the_title_keeps_to_its_room() {
        let t = Titler(Arc::new(|title, em, room| {
            assert_eq!((title, em), ("Title", 12));
            // One that is wider than it may be.
            Some(TitleText { width: room + 50, height: 4, alpha: vec![255; (room as usize + 50) * 4] })
        }));
        let (_, _, columns) = drawn(&look(300, 1000), Some(&t));
        assert_eq!(columns[..138], (12..150).collect::<Vec<_>>());
        assert_eq!(columns[138], 180);
        assert_eq!(drawn(&look(60, 1000), Some(&t)).2.len(), 10, "no room for one");
    }
}
