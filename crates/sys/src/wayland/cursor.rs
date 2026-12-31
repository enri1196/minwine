//! What the mouse looks like over the program's windows (D369, D381): a
//! cursor of the desktop's, by its name where the compositor knows names and
//! from the cursor theme where it does not, or the program's own image.

use std::collections::BTreeMap;
use std::io::Write;
use std::os::fd::AsFd;
use std::rc::Rc;
use std::time::{Duration, Instant};

use wayland_client::protocol::{wl_buffer, wl_pointer, wl_registry, wl_shm, wl_shm_pool, wl_surface};
use wayland_client::{Dispatch, Proxy, QueueHandle};
use wayland_protocols::wp::cursor_shape::v1::client::{
    wp_cursor_shape_device_v1::{Shape, WpCursorShapeDeviceV1},
    wp_cursor_shape_manager_v1::WpCursorShapeManagerV1,
};
use wayland_protocols::wp::tablet::zv2::client::zwp_tablet_tool_v2::ZwpTabletToolV2;
use wayland_protocols::wp::viewporter::client::wp_viewport;

use super::extras::squared;
use super::windows::Windows;
use super::{Global, State};
use crate::window::CursorShape;

/// A cursor's nominal size where the desktop sets none.
const SIZE: u32 = 24;

/// `shape` for the compositor.
fn shape_of(shape: CursorShape) -> Shape {
    match shape {
        CursorShape::Arrow => Shape::Default,
        CursorShape::Text => Shape::Text,
        CursorShape::Wait => Shape::Wait,
        CursorShape::Crosshair => Shape::Crosshair,
        CursorShape::Progress => Shape::Progress,
        CursorShape::ResizeNwse => Shape::NwseResize,
        CursorShape::ResizeNesw => Shape::NeswResize,
        CursorShape::ResizeWe => Shape::EwResize,
        CursorShape::ResizeNs => Shape::NsResize,
        CursorShape::Move => Shape::AllScroll,
        CursorShape::NotAllowed => Shape::NotAllowed,
        CursorShape::Hand => Shape::Pointer,
    }
}

/// `shape`'s names in a cursor theme: CSS's, then one that older themes have.
fn names_of(shape: CursorShape) -> [&'static str; 2] {
    match shape {
        CursorShape::Arrow => ["default", "left_ptr"],
        CursorShape::Text => ["text", "xterm"],
        CursorShape::Wait => ["wait", "watch"],
        CursorShape::Crosshair => ["crosshair", "cross"],
        CursorShape::Progress => ["progress", "left_ptr_watch"],
        CursorShape::ResizeNwse => ["nwse-resize", "nw-resize"],
        CursorShape::ResizeNesw => ["nesw-resize", "ne-resize"],
        CursorShape::ResizeWe => ["ew-resize", "col-resize"],
        CursorShape::ResizeNs => ["ns-resize", "row-resize"],
        CursorShape::Move => ["all-scroll", "fleur"],
        CursorShape::NotAllowed => ["not-allowed", "crossed_circle"],
        CursorShape::Hand => ["pointer", "hand2"],
    }
}

/// `argb` (0xAARRGGBB, little-endian) with its colours times its alpha, as
/// Wayland has them.
fn premultiplied(argb: &[u8]) -> Vec<u8> {
    let one = |&[b, g, r, a]: &[u8; 4]| {
        let by = |c: u8| ((u16::from(c) * u16::from(a) + 127) / 255) as u8;
        [by(b), by(g), by(r), a]
    };
    argb.as_chunks::<4>().0.iter().flat_map(one).collect()
}

/// The images of a cursor file whose nominal size is nearest to `size`: one,
/// or those of an animation in order.
fn nearest(images: Vec<xcursor::parser::Image>, size: u32) -> Vec<xcursor::parser::Image> {
    let best = images.iter().map(|i| i.size).min_by_key(|s| s.abs_diff(size));
    images.into_iter().filter(|i| Some(i.size) == best).collect()
}

/// `v` pixels in logical units, at a scale in thousandths.
fn logical(v: i32, milli: u32) -> i32 {
    ((i64::from(v) * 1000 + i64::from(milli / 2)) / i64::from(milli.max(1))) as i32
}

/// The desktop's cursor theme and size, where they are set.
fn theme() -> (String, u32) {
    let var = |name| std::env::var(name).ok().filter(|v| !v.is_empty());
    let size = var("XCURSOR_SIZE").and_then(|v| v.parse().ok()).filter(|s| (1..=512).contains(s));
    (var("XCURSOR_THEME").unwrap_or_else(|| "default".into()), size.unwrap_or(SIZE))
}

/// One image of a cursor, whose memory never changes.
#[derive(Debug)]
pub(super) struct Picture {
    buffer: wl_buffer::WlBuffer,
    size: (i32, i32),
    hot: (i32, i32),
    /// How long an animation shows it.
    delay: Duration,
}

impl Picture {
    pub(super) fn buffer(&self) -> &wl_buffer::WlBuffer {
        &self.buffer
    }
}

impl Drop for Picture {
    fn drop(&mut self) {
        self.buffer.destroy();
    }
}

/// A buffer of `size` with `pixels`, Wayland's argb8888, which never change.
/// `data` is for its release.
pub(super) fn pixels<U: Send + Sync + 'static>(
    shm: &wl_shm::WlShm,
    size: (i32, i32),
    pixels: &[u8],
    qh: &QueueHandle<State>,
    data: U,
) -> Result<wl_buffer::WlBuffer, String>
where
    State: Dispatch<wl_buffer::WlBuffer, U>,
{
    let (w, h) = size;
    let bytes = if w > 0 && h > 0 { i64::from(w) * i64::from(h) * 4 } else { 0 };
    let len = i32::try_from(bytes).ok().filter(|&n| n > 0 && pixels.len() >= n as usize);
    let len = len.ok_or("own windows: an image's size")?;
    let failed = |e: std::io::Error| format!("own windows: an image for the compositor: {e}");
    let fd = rustix::fs::memfd_create("minwine-image", rustix::fs::MemfdFlags::CLOEXEC);
    let mut file = std::fs::File::from(fd.map_err(|e| failed(e.into()))?);
    file.write_all(&pixels[..len as usize]).map_err(failed)?;
    let pool = shm.create_pool(file.as_fd(), len, qh, ());
    let buffer = pool.create_buffer(0, w, h, w * 4, wl_shm::Format::Argb8888, qh, data);
    pool.destroy();
    Ok(buffer)
}

/// A cursor's images and their scale in thousandths.
#[derive(Clone, Debug)]
struct Pictures {
    images: Rc<[Picture]>,
    milli: u32,
}

/// What a pointer is to show.
#[derive(Clone, Debug)]
enum Look {
    Hidden,
    Named(CursorShape),
    Pictures(Pictures),
}

/// A cursor of the program's.
#[derive(Debug)]
struct Made {
    /// The desktop's one that it stands for.
    shape: Option<CursorShape>,
    /// Its own image, for a `shape` when the desktop has none.
    own: Rc<[Picture]>,
}

/// The program's cursors, and which one it shows.
#[derive(Debug, Default)]
pub(super) struct Cursors {
    names: Option<WpCursorShapeManagerV1>,
    shm: Option<wl_shm::WlShm>,
    made: BTreeMap<u64, Made>,
    /// The theme's cursors that were needed, by name and nominal size.
    themed: BTreeMap<(&'static str, u32), Rc<[Picture]>>,
    /// The one of `made`; the desktop's arrow for `None`.
    current: Option<u64>,
    hidden: bool,
    /// The window in relative mode, where no cursor is to be seen.
    relative: Option<u64>,
}

impl Cursors {
    pub(super) fn bind(&mut self, registry: &wl_registry::WlRegistry, globals: &[Global], qh: &QueueHandle<State>) {
        for g in globals {
            if g.interface == wl_shm::WlShm::interface().name {
                self.shm = Some(registry.bind(g.name, 1, qh, ()));
            } else if g.interface == WpCursorShapeManagerV1::interface().name {
                self.names = Some(registry.bind(g.name, 1, qh, ()));
            }
        }
    }

    /// The program shows its cursor `key` from now on: `shape`, or the image
    /// `argb` of `size` with its `hot` spot.
    pub(super) fn set(
        &mut self,
        key: u64,
        shape: Option<CursorShape>,
        size: (i32, i32),
        hot: (i32, i32),
        argb: &[u8],
        qh: &QueueHandle<State>,
    ) -> Result<(), String> {
        if !self.made.contains_key(&key) {
            let own = self.picture(size, hot, Duration::ZERO, &premultiplied(argb), qh);
            let own = match (own, shape) {
                (Ok(p), _) => Rc::from([p]),
                (Err(_), Some(_)) => Rc::from([]),
                (Err(e), None) => return Err(e),
            };
            self.made.insert(key, Made { shape, own });
        }
        self.current = Some(key);
        Ok(())
    }

    pub(super) fn show(&mut self, show: bool) {
        self.hidden = !show;
    }

    /// Window `id` is in relative mode, or no more.
    pub(super) fn set_relative(&mut self, id: u64, on: bool) {
        if on {
            self.relative = Some(id);
        } else {
            self.relative = self.relative.filter(|&r| r != id);
        }
    }

    /// The program's cursor `key` goes. The desktop's arrow takes its place;
    /// whether it had one.
    pub(super) fn free(&mut self, key: u64) -> bool {
        self.made.remove(&key);
        let shown = self.current == Some(key);
        self.current = self.current.filter(|_| !shown);
        shown
    }

    /// A window's icon of `argb` images, for the compositor.
    pub(super) fn icon(&self, images: &[(i32, i32, Vec<u8>)], qh: &QueueHandle<State>) -> Result<Vec<Picture>, String> {
        let one = |(w, h, argb): &(i32, i32, Vec<u8>)| {
            let (edge, argb) = squared((*w, *h), argb).ok_or("own windows: an icon's image size")?;
            self.picture((edge, edge), (0, 0), Duration::ZERO, &premultiplied(&argb), qh)
        };
        images.iter().map(one).collect()
    }

    /// An image of `size` in the compositor's memory; `pixels` are Wayland's
    /// argb8888.
    fn picture(
        &self,
        size: (i32, i32),
        hot: (i32, i32),
        delay: Duration,
        pixels: &[u8],
        qh: &QueueHandle<State>,
    ) -> Result<Picture, String> {
        let shm = self.shm.as_ref().ok_or("own windows: no wl_shm")?;
        let buffer = self::pixels(shm, size, pixels, qh, ())?;
        Ok(Picture { buffer, size, hot, delay })
    }

    /// The theme's `shape` for a scale of `milli` thousandths; no image when
    /// it has none.
    fn themed(&mut self, shape: CursorShape, milli: u32, qh: &QueueHandle<State>) -> Rc<[Picture]> {
        let names = names_of(shape);
        let (theme, size) = theme();
        let size = (size * milli + 500) / 1000;
        if let Some(p) = self.themed.get(&(names[0], size)) {
            return p.clone();
        }
        let theme = xcursor::CursorTheme::load(&theme);
        // Any cursor is better than none.
        let mut names = names.into_iter().chain(names_of(CursorShape::Arrow));
        let images = names.find_map(|n| xcursor::parser::parse_xcursor(&std::fs::read(theme.load_icon(n)?).ok()?));
        let picture = |i: &xcursor::parser::Image| {
            let pair = |a: u32, b: u32| (a as i32, b as i32);
            let delay = Duration::from_millis(i.delay.into());
            // `pixels_rgba` is as the file has them: argb8888.
            self.picture(pair(i.width, i.height), pair(i.xhot, i.yhot), delay, &i.pixels_rgba, qh).ok()
        };
        let images: Rc<[Picture]> =
            nearest(images.unwrap_or_default(), size).iter().filter_map(picture).collect::<Vec<_>>().into();
        self.themed.insert((names_of(shape)[0], size), images.clone());
        images
    }

    /// What a pointer shows over window `id` whose screen has a scale of `milli`
    /// thousandths: the program's cursor, or `over` that is not the program's.
    fn look(&mut self, id: u64, over: Option<CursorShape>, milli: u32, qh: &QueueHandle<State>) -> Look {
        if (self.hidden || self.relative == Some(id)) && over.is_none() {
            return Look::Hidden;
        }
        let made = self.current.filter(|_| over.is_none()).and_then(|key| self.made.get(&key));
        let arrow = over.unwrap_or(CursorShape::Arrow);
        let (shape, own) = made.map_or((Some(arrow), None), |m| (m.shape, Some(m.own.clone())));
        if let Some(shape) = shape {
            if self.names.is_some() {
                return Look::Named(shape);
            }
            let images = self.themed(shape, milli, qh);
            if !images.is_empty() {
                return Look::Pictures(Pictures { images, milli });
            }
        }
        match own.filter(|images| !images.is_empty()) {
            // One pixel of the program's is a logical unit.
            Some(images) => Look::Pictures(Pictures { images, milli: 1000 }),
            None => Look::Hidden,
        }
    }
}

/// The surface that shows a pointer's images, and how they fit it.
type Shown = (wl_surface::WlSurface, Option<wp_viewport::WpViewport>);

/// What the user moves a cursor with.
#[derive(Debug)]
pub(super) enum Held {
    Mouse(wl_pointer::WlPointer),
    Pen(ZwpTabletToolV2),
}

/// A pointer of a seat's, as the compositor shows it.
#[derive(Debug)]
pub(super) struct Hand {
    held: Held,
    device: Option<WpCursorShapeDeviceV1>,
    surface: Option<Shown>,
    /// Of its last enter, which a new cursor needs.
    serial: u32,
    /// The images it shows, which one, and since when.
    shows: Option<(Pictures, usize, Instant)>,
    /// The scale the images were taken for.
    milli: u32,
    /// The cursor of the part of minwine's own frame that it is over.
    over: Option<CursorShape>,
}

impl Hand {
    pub(super) fn new(held: Held, cursors: &Cursors, qh: &QueueHandle<State>) -> Hand {
        let device = cursors.names.as_ref().map(|m| match &held {
            Held::Mouse(p) => m.get_pointer(p, qh, ()),
            Held::Pen(t) => m.get_tablet_tool_v2(t, qh, ()),
        });
        Hand { held, device, surface: None, serial: 0, shows: None, milli: 0, over: None }
    }

    /// The pen it is.
    pub(super) fn pen(&self) -> Option<&ZwpTabletToolV2> {
        match &self.held {
            Held::Pen(t) => Some(t),
            Held::Mouse(_) => None,
        }
    }

    /// The mouse it is, and the serial of its last enter.
    pub(super) fn mouse(&self) -> Option<(&wl_pointer::WlPointer, u32)> {
        match &self.held {
            Held::Mouse(p) => Some((p, self.serial)),
            Held::Pen(_) => None,
        }
    }

    fn set_surface(&self, surface: Option<&wl_surface::WlSurface>, hot: (i32, i32)) {
        match &self.held {
            Held::Mouse(p) => p.set_cursor(self.serial, surface, hot.0, hot.1),
            Held::Pen(t) => t.set_cursor(self.serial, surface, hot.0, hot.1),
        }
    }

    /// It came into window `id`, with `serial`. Until its cursor is set the
    /// compositor shows any.
    pub(super) fn enter(
        &mut self,
        serial: u32,
        id: u64,
        cursors: &mut Cursors,
        windows: &Windows,
        qh: &QueueHandle<State>,
    ) {
        (self.serial, self.over) = (serial, None);
        self.update(id, cursors, windows, qh);
    }

    /// It is over a part of window `id`'s own frame that has the cursor
    /// `shape`; with `serial` it came just now.
    pub(super) fn over(
        &mut self,
        serial: Option<u32>,
        id: u64,
        shape: CursorShape,
        cursors: &mut Cursors,
        windows: &Windows,
        qh: &QueueHandle<State>,
    ) {
        self.serial = serial.unwrap_or(self.serial);
        if self.over.replace(shape) != Some(shape) || serial.is_some() {
            self.update(id, cursors, windows, qh);
        }
    }

    /// It left: another program's cursor shows.
    pub(super) fn leave(&mut self) {
        self.shows = None;
    }

    /// Show the cursor there is for it; it is in window `id`.
    pub(super) fn update(&mut self, id: u64, cursors: &mut Cursors, windows: &Windows, qh: &QueueHandle<State>) {
        self.shows = None;
        self.milli = windows.screen_milli(id);
        match cursors.look(id, self.over, self.milli, qh) {
            Look::Hidden => self.set_surface(None, (0, 0)),
            Look::Named(shape) => {
                if let Some(d) = &self.device {
                    d.set_shape(self.serial, shape_of(shape));
                }
            }
            Look::Pictures(p) => {
                self.surface = self.surface.take().or_else(|| windows.bare_surface(qh));
                self.shows = Some((p, 0, Instant::now()));
                self.draw();
            }
        }
    }

    /// Commit the image that it shows.
    fn draw(&self) {
        let (Some((surface, viewport)), Some((p, at, _))) = (&self.surface, &self.shows) else { return };
        let i = &p.images[*at];
        surface.attach(Some(&i.buffer), 0, 0);
        // The windows give images of another scale only with a viewport.
        if let Some(v) = viewport {
            v.set_destination(logical(i.size.0, p.milli).max(1), logical(i.size.1, p.milli).max(1));
        }
        self.set_surface(Some(surface), (logical(i.hot.0, p.milli), logical(i.hot.1, p.milli)));
        surface.damage(0, 0, i32::MAX, i32::MAX);
        surface.commit();
    }

    /// Time went by for an animation, and window `id` may be on another
    /// screen.
    pub(super) fn tick(
        &mut self,
        now: Instant,
        id: u64,
        cursors: &mut Cursors,
        windows: &Windows,
        qh: &QueueHandle<State>,
    ) {
        let Some((p, at, since)) = &mut self.shows else { return };
        if windows.screen_milli(id) != self.milli {
            return self.update(id, cursors, windows, qh);
        }
        let delay = p.images[*at].delay;
        if p.images.len() > 1 && !delay.is_zero() && now.saturating_duration_since(*since) >= delay {
            (*at, *since) = ((*at + 1) % p.images.len(), now);
            self.draw();
        }
    }

    /// When the next image of an animation is due.
    pub(super) fn due(&self) -> Option<Instant> {
        let (p, at, since) = self.shows.as_ref()?;
        let delay = p.images[*at].delay;
        (p.images.len() > 1 && !delay.is_zero()).then(|| *since + delay)
    }

    pub(super) fn destroy(self) {
        if let Some(d) = &self.device {
            d.destroy();
        }
        match &self.held {
            Held::Mouse(p) if p.version() >= wl_pointer::REQ_RELEASE_SINCE => p.release(),
            Held::Mouse(_) => {}
            Held::Pen(t) => t.destroy(),
        }
        if let Some((surface, viewport)) = &self.surface {
            if let Some(v) = viewport {
                v.destroy();
            }
            surface.destroy();
        }
    }
}

wayland_client::delegate_noop!(State: WpCursorShapeManagerV1);
wayland_client::delegate_noop!(State: WpCursorShapeDeviceV1);
wayland_client::delegate_noop!(State: wl_shm_pool::WlShmPool);
// Its formats: every compositor has argb8888.
wayland_client::delegate_noop!(State: ignore wl_shm::WlShm);
// The release of an image that never changes.
wayland_client::delegate_noop!(State: ignore wl_buffer::WlBuffer);
// The outputs a cursor is on.
wayland_client::delegate_noop!(State: ignore wl_surface::WlSurface);

#[cfg(test)]
mod tests {
    use super::*;

    fn image(size: u32, delay: u32) -> xcursor::parser::Image {
        let pixels = Vec::new();
        xcursor::parser::Image {
            size,
            width: size,
            height: size,
            xhot: 0,
            yhot: 0,
            delay,
            pixels_rgba: pixels.clone(),
            pixels_argb: pixels,
        }
    }

    #[test]
    fn colours_are_times_alpha() {
        let argb = [0x8040_20FF_u32, 0xFF10_2030, 0x00FF_FFFF].map(u32::to_le_bytes).concat();
        let want = [0x8020_1080_u32, 0xFF10_2030, 0].map(u32::to_le_bytes).concat();
        assert_eq!(premultiplied(&argb), want);
    }

    #[test]
    fn the_nearest_size_with_its_whole_animation() {
        let file = || vec![image(24, 1), image(24, 2), image(48, 3), image(48, 4)];
        let delays = |size| nearest(file(), size).iter().map(|i| i.delay).collect::<Vec<_>>();
        assert_eq!((delays(30), delays(40), delays(96)), (vec![1, 2], vec![3, 4], vec![3, 4]));
        assert!(nearest(Vec::new(), 24).is_empty());
    }

    #[test]
    fn pixels_become_logical_units() {
        assert_eq!((logical(48, 1500), logical(32, 1000), logical(25, 2000)), (32, 32, 13));
    }
}
