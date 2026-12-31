//! minwine's own title bar, where the compositor draws none (D1652): GNOME's
//! Mutter. Around the window there is a border that is not to be seen, to
//! resize it by. It is a subsurface above the window's surface, so the window's own
//! picture has the program's part only, as with a compositor's title bar.
//!
//! A subsurface's picture shows with the next commit of the window's surface:
//! the bar and the window change their size together.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use wayland_client::protocol::{
    wl_buffer, wl_compositor, wl_registry, wl_shm, wl_subcompositor, wl_subsurface, wl_surface,
};
use wayland_client::{Connection, Dispatch, Proxy, QueueHandle};
use wayland_protocols::wp::viewporter::client::{wp_viewport, wp_viewporter};
use wayland_protocols::xdg::shell::client::xdg_toplevel::ResizeEdge;

use super::cursor::pixels;
use super::pointer::LEFT;
use super::{Global, State};
use crate::window::{CursorShape, Titler};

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

/// How far the border goes out from the window.
const BORDER: i32 = 8;
/// How far a corner goes along the sides.
const CORNER: f64 = 16.0;
/// How far the mouse goes with its button down before the window moves with it.
const DRAG: f64 = 4.0;
/// Windows' own time for a double click.
const DOUBLE: Duration = Duration::from_millis(500);

/// 0xAARRGGBB.
const ACTIVE: u32 = 0xFFE4_E6EA;
const INACTIVE: u32 = 0xFFF3_F3F3;
const INK: u32 = 0xFF1A_1A1A;
const INACTIVE_INK: u32 = 0xFF8A_8A8A;
/// Under the button with the mouse on it, and when it is down.
const HOT: [u32; 2] = [0xFFCF_D3D9, 0xFFBB_C0C8];
const HOT_CLOSE: [u32; 2] = [0xFFC4_2B1C, 0xFFB0_3A2E];
const HOT_CLOSE_INK: u32 = 0xFFFF_FFFF;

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

/// What of a window minwine draws around the program's part.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Surface {
    Bar,
    Border,
}

/// A part of it that does something.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Part {
    Title,
    Button(Button),
    Edge(ResizeEdge),
}

impl Part {
    /// The part at `at` of a `surface` of a window whose whole size, with the
    /// bar, is `size`.
    pub(super) fn at(surface: Surface, size: (i32, i32), at: (f64, f64)) -> Part {
        if surface == Surface::Bar {
            let over = |(_, x): &(Button, i32)| (f64::from(*x)..f64::from(x + BUTTON)).contains(&at.0);
            return buttons(size.0).find(over).map_or(Part::Title, |(b, _)| Part::Button(b));
        }
        let border = f64::from(BORDER);
        // -1 before the window, 1 after it, 0 beside it; and the corner.
        let side = |v: f64, size: i32| {
            let (v, size) = (v - border, f64::from(size));
            let near = CORNER.min(size / 3.0);
            (i32::from(v >= size) - i32::from(v < 0.0), i32::from(v >= size - near) - i32::from(v < near))
        };
        let ((x, near_x), (y, near_y)) = (side(at.0, size.0), side(at.1, size.1));
        use ResizeEdge::*;
        Part::Edge(match (if y != 0 { near_x } else { x }, if x != 0 { near_y } else { y }) {
            (-1, -1) => TopLeft,
            (-1, 1) => BottomLeft,
            (1, -1) => TopRight,
            (1, 1) => BottomRight,
            (-1, _) => Left,
            (1, _) => Right,
            (_, -1) => Top,
            (_, 1) => Bottom,
            _ => None,
        })
    }

    pub(super) fn cursor(self) -> CursorShape {
        use ResizeEdge::*;
        match self {
            Part::Edge(Top | Bottom) => CursorShape::ResizeNs,
            Part::Edge(Left | Right) => CursorShape::ResizeWe,
            Part::Edge(TopLeft | BottomRight) => CursorShape::ResizeNwse,
            Part::Edge(TopRight | BottomLeft) => CursorShape::ResizeNesw,
            _ => CursorShape::Arrow,
        }
    }
}

/// What the user wants done to the window. The serial is of the press.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Act {
    Press(Button),
    Move(u32),
    Resize(u32, ResizeEdge),
    /// The compositor's own menu, at this place of the window.
    Menu(u32, (i32, i32)),
}

/// What a mouse, a finger or a pen does on the frame of a window.
#[derive(Debug, Default)]
pub(super) struct Grip {
    on: Option<(u64, Surface)>,
    at: (f64, f64),
    part: Option<Part>,
    /// The left button is down since then: on what, where, and with what
    /// serial.
    held: Option<(Part, (f64, f64), u32)>,
    /// The last click on the title: the window, where, and when.
    last: Option<(u64, (f64, f64), Instant)>,
}

fn far(a: (f64, f64), b: (f64, f64)) -> bool {
    (a.0 - b.0).abs() > DRAG || (a.1 - b.1).abs() > DRAG
}

impl Grip {
    pub(super) fn on(&self) -> Option<(u64, Surface)> {
        self.on
    }

    /// It came onto `on`, or left with `None`.
    pub(super) fn enter(&mut self, on: Option<(u64, Surface)>) {
        *self = Grip { on, last: self.last, ..Grip::default() };
    }

    /// It is at `at` now, on `part`.
    pub(super) fn motion(&mut self, at: (f64, f64), part: Part) -> Option<Act> {
        (self.at, self.part) = (at, Some(part));
        match self.held {
            Some((Part::Title, from, serial)) if far(from, at) => {
                (self.held, self.last) = (None, None);
                Some(Act::Move(serial))
            }
            _ => None,
        }
    }

    /// The button with evdev code `code` went down.
    pub(super) fn press(&mut self, code: u32, serial: u32, now: Instant) -> Option<Act> {
        let ((id, _), part) = (self.on?, self.part?);
        if code == LEFT + 1 && part == Part::Title {
            return Some(Act::Menu(serial, (self.at.0 as i32, self.at.1 as i32)));
        }
        if code != LEFT {
            return None;
        }
        if let Part::Edge(edge) = part {
            return Some(Act::Resize(serial, edge));
        }
        let before = self.last.take().filter(|_| part == Part::Title);
        if before.is_some_and(|(w, at, when)| w == id && !far(at, self.at) && now.duration_since(when) <= DOUBLE) {
            return Some(Act::Press(Button::Maximize));
        }
        self.last = (part == Part::Title).then_some((id, self.at, now));
        self.held = Some((part, self.at, serial));
        None
    }

    /// And up: a button of the bar counts when it still is on it.
    pub(super) fn release(&mut self, code: u32) -> Option<Act> {
        match self.held.take_if(|_| code == LEFT)?.0 {
            Part::Button(b) if self.part == Some(Part::Button(b)) => Some(Act::Press(b)),
            _ => None,
        }
    }

    /// The button of the bar that it is on, and whether that is down.
    pub(super) fn hot(&self) -> Option<(Button, bool)> {
        let Some(Part::Button(b)) = self.part else { return None };
        match self.held {
            Some((held, ..)) => (held == Part::Button(b)).then_some((b, true)),
            None => Some((b, false)),
        }
    }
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
    /// The button that the mouse is on, and whether it is down.
    pub hot: Option<(Button, bool)>,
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
        let hot = look.hot.filter(|h| h.0 == button).map(|h| {
            let close = button == Button::Close;
            let under = if close { HOT_CLOSE } else { HOT };
            (under[usize::from(h.1)], if close { HOT_CLOSE_INK } else { ink })
        });
        let (ground, ink) = hot.unwrap_or((ground, ink));
        c.fill([px(x), 0, px(x) + px(BUTTON), height], ground);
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
    border: Option<Border>,
}

/// The surface below the window that has its border: one pixel of nothing, as
/// large as the window and the border.
#[derive(Debug)]
struct Border {
    surface: wl_surface::WlSurface,
    role: wl_subsurface::WlSubsurface,
    viewport: wp_viewport::WpViewport,
    buffer: wl_buffer::WlBuffer,
    /// The window's size, while it can be resized.
    size: Option<(i32, i32)>,
}

impl Border {
    /// `None` without viewports: such a window is resized by the compositor's
    /// own ways alone.
    fn new(w: &Wire, id: u64, parent: &wl_surface::WlSurface) -> Option<Border> {
        let viewporter = w.viewporter.as_ref()?;
        let buffer = pixels(&w.shm, (1, 1), &[0; 4], &w.qh, ()).ok()?;
        let surface = w.compositor.create_surface(&w.qh, (id, Surface::Border));
        let role = w.subcompositor.get_subsurface(&surface, parent, &w.qh, ());
        role.set_position(-BORDER, -HEIGHT - BORDER);
        role.place_below(parent);
        let viewport = viewporter.get_viewport(&surface, &w.qh, ());
        Some(Border { surface, role, viewport, buffer, size: None })
    }

    /// As [`TitleBar::set`].
    fn set(&mut self, size: Option<(i32, i32)>) -> bool {
        if std::mem::replace(&mut self.size, size) == size {
            return false;
        }
        if let Some((w, h)) = size {
            self.surface.attach(Some(&self.buffer), 0, 0);
            self.viewport.set_destination(w + 2 * BORDER, h + 2 * BORDER);
            self.surface.damage(0, 0, i32::MAX, i32::MAX);
        } else {
            self.surface.attach(None, 0, 0);
        }
        self.surface.commit();
        true
    }

    fn destroy(self) {
        self.viewport.destroy();
        self.role.destroy();
        self.surface.destroy();
        self.buffer.destroy();
    }
}

impl TitleBar {
    /// Of window `id` with the surface `parent`.
    pub(super) fn new(by: &Bars, id: u64, parent: &wl_surface::WlSurface) -> Option<TitleBar> {
        let w = by.wire.as_ref()?;
        let surface = w.compositor.create_surface(&w.qh, (id, Surface::Bar));
        let role = w.subcompositor.get_subsurface(&surface, parent, &w.qh, ());
        role.set_position(0, -HEIGHT);
        let viewport = w.viewporter.as_ref().map(|v| v.get_viewport(&surface, &w.qh, ()));
        Some(TitleBar { surface, role, viewport, pictures: Vec::new(), look: None, border: Border::new(w, id, parent) })
    }

    /// The window's whole size is `size` and the user may change it, or `None`
    /// when not. As [`TitleBar::set`].
    pub(super) fn set_border(&mut self, size: Option<(i32, i32)>) -> bool {
        self.border.as_mut().is_some_and(|b| b.set(size))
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
        if let Some(b) = self.border {
            b.destroy();
        }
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

/// The window of a frame's `surface`, and which of its surfaces it is.
pub(super) fn frame_of(surface: &wl_surface::WlSurface) -> Option<(u64, Surface)> {
    surface.data().copied()
}

impl Dispatch<wl_surface::WlSurface, (u64, Surface)> for State {
    // The outputs and scales are the window's.
    fn event(
        _: &mut Self,
        _: &wl_surface::WlSurface,
        _: wl_surface::Event,
        _: &(u64, Surface),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

wayland_client::delegate_noop!(State: wl_subcompositor::WlSubcompositor);
wayland_client::delegate_noop!(State: wl_subsurface::WlSubsurface);

#[cfg(test)]
mod tests {
    use super::*;
    use crate::window::TitleText;

    fn look(width: i32, milli: u32) -> Look {
        Look { width, milli, title: "Title".into(), active: true, maximized: false, hot: None }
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
    fn the_button_under_the_mouse_shows_it() {
        let hot = |hot| drawn(&Look { hot, ..look(300, 1000) }, None).2;
        assert_eq!(hot(Some((Button::Close, false)))[20..], (254..300).collect::<Vec<_>>());
        assert_eq!(hot(Some((Button::Minimize, true)))[..46], (162..208).collect::<Vec<_>>());
    }

    #[test]
    fn the_parts_of_a_frame() {
        use ResizeEdge::*;
        let bar = |x| Part::at(Surface::Bar, (300, 200), (x, 10.0));
        assert_eq!((bar(10.0), bar(299.0)), (Part::Title, Part::Button(Button::Close)));
        assert_eq!((bar(161.9), bar(162.0)), (Part::Title, Part::Button(Button::Minimize)));
        let border = |x, y| match Part::at(Surface::Border, (300, 200), (x, y)) {
            Part::Edge(e) => e,
            p => panic!("{p:?}"),
        };
        assert_eq!([border(0.0, 0.0), border(30.0, 3.0), border(20.0, 3.0)], [TopLeft, Top, TopLeft]);
        assert_eq!([border(3.0, 100.0), border(310.0, 100.0), border(310.0, 200.0)], [Left, Right, BottomRight]);
        assert_eq!([border(150.0, 212.0), border(3.0, 212.0), border(300.0, 3.0)], [Bottom, BottomLeft, TopRight]);
    }

    /// A grip on the title of window 1.
    fn grip() -> Grip {
        let mut g = Grip::default();
        g.enter(Some((1, Surface::Bar)));
        assert_eq!(g.motion((50.0, 10.0), Part::Title), None);
        g
    }

    #[test]
    fn the_title_moves_the_window_once_the_mouse_goes() {
        let (mut g, now) = (grip(), Instant::now());
        assert_eq!(g.press(LEFT, 7, now), None);
        assert_eq!(g.motion((52.0, 10.0), Part::Title), None, "a hand is never still");
        assert_eq!(g.motion((55.0, 10.0), Part::Title), Some(Act::Move(7)));
        assert_eq!(g.motion((60.0, 10.0), Part::Title), None);
        g.enter(None);
        g.enter(Some((1, Surface::Bar)));
        g.motion((55.0, 10.0), Part::Title);
        assert_eq!(g.press(LEFT, 8, now), None, "after a move no double click");
    }

    #[test]
    fn two_clicks_on_the_title_maximize() {
        let (mut g, now) = (grip(), Instant::now());
        let click = |g: &mut Grip, ms| {
            let act = g.press(LEFT, 7, now + Duration::from_millis(ms));
            assert_eq!(g.release(LEFT), None);
            act
        };
        assert_eq!(click(&mut g, 0), None);
        assert_eq!(click(&mut g, 200), Some(Act::Press(Button::Maximize)));
        assert_eq!(click(&mut g, 300), None, "the third is a first one");
        assert_eq!(click(&mut g, 900), None, "too late");
        // A compositor may send it out and in again between the two.
        g.enter(None);
        g.enter(Some((1, Surface::Bar)));
        g.motion((51.0, 10.0), Part::Title);
        assert_eq!(click(&mut g, 1000), Some(Act::Press(Button::Maximize)));
    }

    #[test]
    fn a_button_counts_when_it_is_let_go_on_it() {
        let (mut g, now) = (grip(), Instant::now());
        let (close, title) = (Part::Button(Button::Close), Part::Title);
        g.motion((290.0, 10.0), close);
        assert_eq!(g.hot(), Some((Button::Close, false)));
        g.press(LEFT, 1, now);
        assert_eq!(g.hot(), Some((Button::Close, true)));
        assert_eq!(g.motion((50.0, 10.0), title), None, "no move from there");
        assert_eq!((g.hot(), g.release(LEFT)), (None, None));
        g.motion((290.0, 10.0), close);
        g.press(LEFT, 1, now);
        assert_eq!(g.release(LEFT), Some(Act::Press(Button::Close)));
    }

    #[test]
    fn edges_resize_and_the_right_button_has_the_menu() {
        let (mut g, now) = (grip(), Instant::now());
        assert_eq!(g.press(LEFT + 1, 3, now), Some(Act::Menu(3, (50, 10))));
        g.motion((3.0, 3.0), Part::Edge(ResizeEdge::Left));
        assert_eq!(g.press(LEFT + 1, 4, now), None);
        assert_eq!(g.press(LEFT, 5, now), Some(Act::Resize(5, ResizeEdge::Left)));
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
