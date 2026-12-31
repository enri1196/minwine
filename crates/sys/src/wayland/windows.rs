//! The windows' Wayland objects: a `wl_surface` for each window's life, and
//! an `xdg_surface` with its `xdg_toplevel`, or `xdg_popup`, for as long as it
//! shows.
//! [`Toplevel`] decides; this carries its steps out and turns what comes of
//! them into the program's events.

use std::collections::BTreeMap;
use std::ffi::c_void;
use std::ptr::NonNull;
use std::time::Instant;

use wayland_client::protocol::{wl_callback, wl_compositor, wl_output, wl_region, wl_registry, wl_seat, wl_surface};
use wayland_client::{Connection, Dispatch, Proxy, QueueHandle};
use wayland_protocols::wp::fractional_scale::v1::client::{wp_fractional_scale_manager_v1, wp_fractional_scale_v1};
use wayland_protocols::wp::viewporter::client::{wp_viewport, wp_viewporter};
use wayland_protocols::xdg::decoration::zv1::client::{zxdg_decoration_manager_v1, zxdg_toplevel_decoration_v1};
use wayland_protocols::xdg::shell::client::{xdg_popup, xdg_positioner, xdg_surface, xdg_toplevel, xdg_wm_base};

use super::cursor::Picture as Image;
use super::extras::{Extras, Managers};
use super::hold::Rect;
use super::scale::{Scale, Source};
use super::titlebar::{self, Act, Button, Look, Part, TitleBar};
use super::toplevel::{Size, States, Step, Toplevel};
use super::{Global, State};
use crate::sdl::bars::{Bars, Objects, Picture};
use crate::sdl::{present_gate, same_shape};
use crate::window::{DisplayInfo, FIXED_ONE, WindowEvent};

/// Whose event it is: a window, and which of its shows.
#[derive(Clone, Copy, Debug)]
struct Of {
    id: u64,
    show: u32,
}

/// What a surface that shows is.
#[derive(Debug)]
enum Shell {
    Top(xdg_toplevel::XdgToplevel),
    Popup(xdg_popup::XdgPopup),
}

/// A menu, a list or a tooltip (D370): the place of its corner in the parent's
/// units.
#[derive(Clone, Copy, Debug)]
struct Popup {
    parent: u64,
    at: Size,
    /// Its size on the screen: over the picture of a smaller mode it is scaled
    /// like the picture (D1651).
    shown: Size,
    /// The place and the size the compositor was told.
    told: (Size, Size),
    /// The program shows it. While the parent is hidden it is not to be seen.
    wanted: bool,
    tooltip: bool,
}

/// Where a popup goes.
struct Place {
    parent: xdg_surface::XdgSurface,
    /// The size of the parent's geometry, and the place in it.
    within: Size,
    at: Size,
    size: Size,
}

/// A popup of `size` at `at` touches its parent, which has the size `within`:
/// xdg-shell does not have it anywhere else.
fn touching(at: Size, size: Size, within: Size) -> Size {
    let (x, y) = (at.0.clamp(-size.0, within.0), at.1.clamp(-size.1, within.1));
    // Corner to corner does not count.
    let apart = |v: i32, size: i32, within: i32| v == -size || v == within;
    if apart(x, size.0, within.0) && apart(y, size.1, within.1) {
        return (if x < 0 { x + 1 } else { x - 1 }, y);
    }
    (x, y)
}

#[derive(Debug)]
struct Window {
    surface: wl_surface::WlSurface,
    role: Option<(xdg_surface::XdgSurface, Shell)>,
    popup: Option<Popup>,
    /// The compositor's title bar, for as long as the role.
    decoration: Option<zxdg_toplevel_decoration_v1::ZxdgToplevelDecorationV1>,
    /// The compositor leaves the title bar to the window.
    undecorated: bool,
    /// minwine's own title bar, for as long as the role.
    bar: Option<TitleBar>,
    /// The bar changed and no frame of the program's is to come for it.
    stale: bool,
    /// The bar's button that the mouse is on, and whether it is down.
    hot: Option<(titlebar::Button, bool)>,
    /// The output it is to be fullscreen on; `None` leaves the choice to the
    /// compositor.
    full: Option<wl_output::WlOutput>,
    /// The size of the program's display mode, which a fullscreen window has;
    /// its picture is scaled to the output (D1205).
    mode: Option<Size>,
    /// The mode the program asked for last. It counts once the window is not
    /// about to leave another output.
    wanted: Option<Size>,
    /// The window has a caption (D824).
    decorated: bool,
    /// What the surface was fitted to last.
    fitted: Option<Fit>,
    /// The size the program was told last, in logical units and in pixels.
    told: Option<(Size, Size)>,
    /// Fits a buffer of any size to the window's logical size.
    viewport: Option<wp_viewport::WpViewport>,
    fractional: Option<wp_fractional_scale_v1::WpFractionalScaleV1>,
    scale: Scale,
    top: Toplevel,
    title: String,
    /// Its buffers have an alpha channel (D443).
    transparent: bool,
    /// The output the program was told last.
    output: Option<u32>,
    /// A frame of it was committed that may not be drawn yet.
    frame: bool,
    extras: Extras,
}

/// How a surface shows its buffer, in logical units.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Fit {
    size: Size,
    /// The window's geometry: its corner in the surface, and its size.
    at: Size,
    geometry: Size,
    /// The buffer's scale where there is no viewport.
    whole: i32,
}

impl Window {
    /// The picture of a smaller mode that a fullscreen window shows, and the
    /// mode. Only a viewport can scale it.
    fn picture(&self) -> Option<(Picture, Size)> {
        let mode = self.mode.filter(|_| self.top.states().fullscreen && self.viewport.is_some())?;
        let output = self.top.size();
        let picture = Picture::new(output, mode);
        // 1366 x 768 is 16:9 but for a pixel, which nobody misses.
        Some((if same_shape(output, mode) { Picture { at: (0, 0), size: output, output } } else { picture }, mode))
    }

    /// The window's size as the program has it, in logical units and in pixels
    /// of its buffer.
    fn sizes(&self) -> (Size, Size) {
        match self.picture() {
            Some((_, mode)) => (mode, mode),
            None => (self.top.size(), self.scale.pixels(self.top.size())),
        }
    }

    /// The surface has the window's size from its next commit on, whatever its
    /// buffer has. `display` is the connection's.
    fn fit(&mut self, id: u64, by: &mut Fitters) -> Result<(), String> {
        let (bars, display) = (&mut by.bars, by.display);
        let picture = self.picture().map(|p| p.0);
        let mut r = Ok(());
        if let (Some(display), Some(surface)) = (display, NonNull::new(self.surface.id().as_ptr().cast())) {
            // SAFETY: the live surface of this window on the live display.
            // `Windows::destroy` lets the bars go before the surface, and
            // `Windows::teardown` before the display.
            r = unsafe { bars.show(id, Objects { display, surface }, picture) };
        }
        let own = self.popup.map_or(self.top.size(), |p| p.shown);
        let around = bars.around(id);
        // With the black around it the window covers the output; without, the
        // compositor puts the picture in the middle (D1228).
        let bar = self.top.bar();
        let fit = Fit {
            size: picture.map_or(own, |p| p.size),
            at: around.map_or((0, -bar), |p| (-p.at.0, -p.at.1)),
            geometry: around.map(|p| p.output).or(picture.map(|p| p.size)).unwrap_or((own.0, own.1 + bar)),
            whole: self.scale.whole(),
        };
        let titled = self.title_bar(id, &by.titles);
        r = r.and(titled.as_ref().map(|_| ()).map_err(Clone::clone));
        if self.fitted.replace(fit) == Some(fit) {
            self.stale |= titled == Ok(true);
            return r;
        }
        if let Some(v) = &self.viewport {
            v.set_destination(fit.size.0, fit.size.1);
        } else if self.surface.version() >= wl_surface::REQ_SET_BUFFER_SCALE_SINCE {
            self.surface.set_buffer_scale(fit.whole);
        }
        self.top.shows(fit.geometry);
        if let Some((xdg, _)) = &self.role {
            xdg.set_window_geometry(fit.at.0, fit.at.1, fit.geometry.0, fit.geometry.1);
        }
        r
    }

    /// minwine's own title bar as the window is now, from the next commit on.
    /// Whether it changed.
    fn title_bar(&mut self, id: u64, by: &titlebar::Bars) -> Result<bool, String> {
        let states = self.top.states();
        let look = (self.top.bar() > 0).then(|| Look {
            width: self.top.size().0,
            milli: self.scale.screen_milli(),
            title: self.title.clone(),
            active: states.activated,
            maximized: states.maximized,
            hot: self.hot,
        });
        let border = (look.is_some() && states.floating()).then(|| self.whole());
        if self.bar.is_none() && look.is_some() && self.role.is_some() {
            self.bar = TitleBar::new(by, id, &self.surface);
        }
        let Some(b) = &mut self.bar else { return Ok(false) };
        let resized = b.set_border(border);
        Ok(b.set(by, look)? || resized)
    }

    /// The window's size with minwine's title bar.
    fn whole(&self) -> Size {
        let (w, h) = self.top.size();
        (w, h + self.top.bar())
    }

    /// Show what of the title bar changed alone. The driver commits the same
    /// surface (D1089).
    fn refresh(&mut self, id: u64) {
        if std::mem::take(&mut self.stale) {
            let _changing = present_gate::changing(id);
            self.commit();
        }
    }

    /// Ask for the compositor's title bar, or for none.
    fn decorate(&mut self) {
        self.undecorated = false;
        use zxdg_toplevel_decoration_v1::Mode;
        if let Some(d) = &self.decoration {
            d.set_mode(if self.decorated { Mode::ServerSide } else { Mode::ClientSide });
        }
    }

    fn toplevel(&self) -> Option<&xdg_toplevel::XdgToplevel> {
        match &self.role {
            Some((_, Shell::Top(t))) => Some(t),
            _ => None,
        }
    }

    /// The output to name to the compositor, unless it is gone.
    fn full(&self) -> Option<&wl_output::WlOutput> {
        self.full.as_ref().filter(|o| o.is_alive())
    }

    /// What was changed counts now, without a frame of the program's. One that
    /// waits for its first frame has it from that.
    fn commit(&self) {
        if self.top.drawable() {
            self.surface.commit();
        }
    }

    /// The event that tells the program its size.
    fn size_event(&mut self, id: u64) -> WindowEvent {
        let ((w, h), (pw, ph)) = *self.told.insert(self.sizes());
        WindowEvent::Size(id, w, h, pw, ph)
    }
}

/// Every window of the process.
#[derive(Debug, Default)]
pub(super) struct Windows {
    compositor: Option<wl_compositor::WlCompositor>,
    base: Option<xdg_wm_base::XdgWmBase>,
    decorations: Option<zxdg_decoration_manager_v1::ZxdgDecorationManagerV1>,
    viewporter: Option<wp_viewporter::WpViewporter>,
    fractional: Option<wp_fractional_scale_manager_v1::WpFractionalScaleManagerV1>,
    managers: Managers,
    /// The program keeps the screen on.
    awake: bool,
    list: BTreeMap<u64, Window>,
    pub by: Fitters,
    pub app_id: String,
    pub events: Vec<WindowEvent>,
}

/// What a window is fitted with.
#[derive(Debug, Default)]
pub(super) struct Fitters {
    /// The black around the pictures of smaller modes (D1228).
    bars: Bars,
    pub titles: titlebar::Bars,
    /// The connection's `wl_display`.
    pub display: Option<NonNull<c_void>>,
}

/// What a present needs of a window.
#[derive(Debug)]
pub(super) struct Target {
    pub surface: wl_surface::WlSurface,
    /// The buffer's size, in pixels.
    pub size: Size,
    pub transparent: bool,
}

impl Windows {
    pub(super) fn bind(&mut self, registry: &wl_registry::WlRegistry, globals: &[Global], qh: &QueueHandle<State>) {
        for g in globals {
            if g.interface == wl_compositor::WlCompositor::interface().name {
                self.compositor = Some(registry.bind(g.name, g.version.min(6), qh, ()));
            } else if g.interface == xdg_wm_base::XdgWmBase::interface().name {
                self.base = Some(registry.bind(g.name, g.version.min(6), qh, ()));
            } else if g.interface == zxdg_decoration_manager_v1::ZxdgDecorationManagerV1::interface().name {
                self.decorations = Some(registry.bind(g.name, 1, qh, ()));
            } else if g.interface == wp_viewporter::WpViewporter::interface().name {
                self.viewporter = Some(registry.bind(g.name, 1, qh, ()));
            } else if g.interface == wp_fractional_scale_manager_v1::WpFractionalScaleManagerV1::interface().name {
                self.fractional = Some(registry.bind(g.name, 1, qh, ()));
            } else {
                self.managers.bind(registry, g, qh);
            }
        }
        self.by.titles.bind(registry, globals, self.compositor.as_ref(), self.viewporter.as_ref(), qh);
    }

    /// A hidden window; with `dense` its buffer is in output pixels, else in
    /// logical units (D340).
    #[allow(clippy::too_many_arguments)]
    pub(super) fn create(
        &mut self,
        id: u64,
        title: &str,
        size: Size,
        dense: bool,
        transparent: bool,
        outputs: &[DisplayInfo],
        qh: &QueueHandle<State>,
    ) -> Result<(), String> {
        if self.list.contains_key(&id) || size.0 <= 0 || size.1 <= 0 {
            return Err("invalid window request".into());
        }
        let surface = self.compositor.as_ref().ok_or("own windows: no wl_compositor")?.create_surface(qh, id);
        let viewport = self.viewporter.as_ref().map(|v| v.get_viewport(&surface, qh, ()));
        let fractional = self.fractional.as_ref().map(|f| f.get_fractional_scale(&surface, qh, id));
        let scale = Scale::new(dense, viewport.is_some(), outputs);
        let mut extras = Extras::default();
        extras.set_awake(&self.managers, &surface, self.awake, qh);
        let w = Window {
            surface,
            role: None,
            popup: None,
            decoration: None,
            undecorated: false,
            bar: None,
            stale: false,
            hot: None,
            full: None,
            mode: None,
            wanted: None,
            decorated: true,
            fitted: None,
            told: None,
            viewport,
            fractional,
            scale,
            top: Toplevel::new(size),
            title: title.into(),
            transparent,
            output: None,
            frame: false,
            extras,
        };
        self.list.insert(id, w);
        Ok(())
    }

    /// Window `id`, just made, is a popup of window `parent` from now on: `at`
    /// is its place from the parent's corner. Nothing is clicked in a
    /// `tooltip`.
    pub(super) fn set_popup(
        &mut self,
        id: u64,
        parent: u64,
        at: Size,
        tooltip: bool,
        qh: &QueueHandle<State>,
    ) -> Result<(), String> {
        let output = self.get(parent)?.output;
        let w = self.list.get_mut(&id).ok_or("unknown native window")?;
        w.popup = Some(Popup { parent, at, shown: w.top.size(), told: ((0, 0), (0, 0)), wanted: false, tooltip });
        w.output = output;
        if let Some(c) = self.compositor.as_ref().filter(|_| tooltip) {
            let nothing = c.create_region(qh, ());
            w.surface.set_input_region(Some(&nothing));
            nothing.destroy();
        }
        Ok(())
    }

    /// The popups of window `id`, the newest first; with `wanted` those that
    /// the program shows.
    pub(super) fn popups(&self, id: u64, wanted: bool) -> Vec<u64> {
        let of = |w: &Window| w.popup.is_some_and(|p| p.parent == id && (p.wanted || !wanted));
        self.list.iter().rev().filter(|(_, w)| of(w)).map(|(id, _)| *id).collect()
    }

    /// The program shows or hides window `id`. Whether it can be shown: a
    /// popup needs a parent to be seen on.
    pub(super) fn want(&mut self, id: u64, show: bool) -> Result<bool, String> {
        let w = self.list.get_mut(&id).ok_or("unknown native window")?;
        let Some(p) = &mut w.popup else { return Ok(true) };
        p.wanted = show;
        let parent = p.parent;
        Ok(self.list.get(&parent).is_some_and(|p| p.top.drawable()))
    }

    /// The window that has the keyboard when window `id`'s surface does: a
    /// menu does not take it from its owner (D386).
    pub(super) fn keyboard_of(&self, id: u64) -> u64 {
        self.list.get(&id).and_then(|w| w.popup).map_or(id, |p| p.parent)
    }

    /// Where popup `id` goes; `None` for another window and while the parent
    /// does not show. Over the picture of a smaller mode it is a part of the
    /// picture: at its place of it, and scaled with it (D1651).
    fn place_of(&self, id: u64) -> Option<Place> {
        let w = self.list.get(&id)?;
        let popup = w.popup?;
        let parent = self.list.get(&popup.parent)?;
        let Fit { geometry: within, at: corner, .. } = parent.fitted?;
        let (at, size) = match parent.picture() {
            Some((p, mode)) => {
                let size = p.place(w.sizes().1, mode);
                (p.place(popup.at, mode), (size.0.max(1), size.1.max(1)))
            }
            None => (popup.at, w.top.size()),
        };
        // The black around a picture and minwine's title bar are the parent's too.
        let at = (at.0 - corner.0, at.1 - corner.1);
        Some(Place { parent: parent.role.as_ref()?.0.clone(), within, at: touching(at, size, within), size })
    }

    fn positioner(base: &xdg_wm_base::XdgWmBase, p: &Place, qh: &QueueHandle<State>) -> xdg_positioner::XdgPositioner {
        use xdg_positioner::{Anchor, ConstraintAdjustment as Adjust, Gravity};
        let by = base.create_positioner(qh, ());
        by.set_size(p.size.0, p.size.1);
        by.set_anchor_rect(0, 0, p.within.0, p.within.1);
        by.set_anchor(Anchor::TopLeft);
        by.set_gravity(Gravity::BottomRight);
        // At the edge of the monitor the compositor moves it.
        by.set_constraint_adjustment(Adjust::SlideX | Adjust::SlideY);
        by.set_offset(p.at.0, p.at.1);
        by
    }

    fn get(&self, id: u64) -> Result<&Window, String> {
        self.list.get(&id).ok_or_else(|| "unknown native window".into())
    }

    /// The height of the title bar minwine draws for `w`.
    fn bar_of(&self, w: &Window) -> i32 {
        let left_to_us = self.decorations.is_none() || w.undecorated;
        let has = w.decorated && w.popup.is_none() && left_to_us && self.by.titles.possible();
        if has { titlebar::HEIGHT } else { 0 }
    }

    /// Call window `id`'s state machine and carry out its steps.
    pub(super) fn run(
        &mut self,
        id: u64,
        qh: &QueueHandle<State>,
        call: impl FnOnce(&mut Toplevel, &mut Vec<Step>),
    ) -> Result<(), String> {
        let bar = self.bar_of(self.get(id)?);
        let w = self.list.get_mut(&id).ok_or("unknown native window")?;
        let mut steps = Vec::new();
        w.top.set_bar(bar, &mut steps);
        call(&mut w.top, &mut steps);
        // One that leaves keeps its picture until the compositor's answer.
        if w.top.fullscreen().is_some() && !w.top.moves() {
            w.mode = w.wanted;
        } else if !w.top.states().fullscreen {
            w.mode = None;
        }
        let place = self.place_of(id);
        let w = self.list.get_mut(&id).ok_or("unknown native window")?;
        let mut moved = false;
        if let (Some(p), Some(place)) = (&mut w.popup, &place) {
            p.shown = place.size;
            moved = std::mem::replace(&mut p.told, (place.at, place.size)) != (place.at, place.size);
        }
        // The driver is kept out to the end of the steps (D1089).
        let (mut held, mut failed) = (None, None);
        for step in steps {
            match step {
                Step::Map(show) => {
                    let base = self.base.as_ref().ok_or("own windows: no xdg_wm_base")?;
                    w.surface.attach(None, 0, 0);
                    w.surface.commit();
                    let of = Of { id, show };
                    let xdg = base.get_xdg_surface(&w.surface, qh, of);
                    w.fitted = None;
                    if w.popup.is_some() {
                        let place = place.as_ref().ok_or("own windows: a popup's parent is hidden")?;
                        let by = Self::positioner(base, place, qh);
                        let popup = xdg.get_popup(Some(&place.parent), &by, qh, of);
                        by.destroy();
                        w.surface.commit();
                        w.role = Some((xdg, Shell::Popup(popup)));
                        continue;
                    }
                    let toplevel = xdg.get_toplevel(qh, of);
                    if !self.app_id.is_empty() {
                        toplevel.set_app_id(self.app_id.clone());
                    }
                    toplevel.set_title(w.title.clone());
                    w.extras.show_icon(&self.managers, &toplevel);
                    if w.top.maximize() {
                        toplevel.set_maximized();
                    }
                    if w.top.fullscreen().is_some() {
                        toplevel.set_fullscreen(w.full());
                    }
                    w.decoration = self.decorations.as_ref().map(|d| d.get_toplevel_decoration(&toplevel, qh, id));
                    w.decorate();
                    w.surface.commit();
                    w.role = Some((xdg, Shell::Top(toplevel)));
                }
                Step::Unmap => {
                    self.by.bars.hide(id);
                    if let Some(b) = w.bar.take() {
                        b.destroy();
                    }
                    if let Some(d) = w.decoration.take() {
                        d.destroy();
                    }
                    if let Some((xdg, shell)) = w.role.take() {
                        match shell {
                            Shell::Top(t) => t.destroy(),
                            Shell::Popup(p) => p.destroy(),
                        }
                        xdg.destroy();
                    }
                    w.surface.attach(None, 0, 0);
                    w.surface.commit();
                    w.frame = false;
                }
                Step::Hold => held = held.or_else(|| Some(present_gate::changing(id))),
                Step::Resize(_) => {
                    failed = failed.or(w.fit(id, &mut self.by).err());
                    if let (Some((_, Shell::Popup(p))), Some(place), Some(base)) = (&w.role, &place, &self.base)
                        && moved
                        && p.version() >= xdg_popup::REQ_REPOSITION_SINCE
                    {
                        let by = Self::positioner(base, place, qh);
                        p.reposition(&by, 0);
                        by.destroy();
                    }
                }
                Step::Ack(serial) => {
                    // Its state alone may change how the picture is shown.
                    failed = failed.or(w.fit(id, &mut self.by).err());
                    if let Some((xdg, _)) = &w.role {
                        xdg.ack_configure(serial);
                    }
                }
                Step::Maximize(on) => {
                    held = held.or_else(|| Some(present_gate::changing(id)));
                    w.surface.commit();
                    match w.toplevel() {
                        Some(toplevel) if on => toplevel.set_maximized(),
                        Some(toplevel) => toplevel.unset_maximized(),
                        None => {}
                    }
                }
                Step::Fullscreen(on) => {
                    held = held.or_else(|| Some(present_gate::changing(id)));
                    w.surface.commit();
                    match w.toplevel() {
                        Some(toplevel) if on.is_some() => toplevel.set_fullscreen(w.full()),
                        Some(toplevel) => toplevel.unset_fullscreen(),
                        None => {}
                    }
                }
                Step::Minimize => {
                    if let Some(toplevel) = w.toplevel() {
                        toplevel.set_minimized();
                    }
                }
                Step::TellSize(_) => self.events.push(w.size_event(id)),
                Step::TellState(state) => self.events.push(WindowEvent::State(id, state)),
                Step::Expose => self.events.push(WindowEvent::Exposed(id)),
                Step::Settle(show, serial) => {
                    if let Some(backend) = w.surface.backend().upgrade() {
                        Connection::from_backend(backend).display().sync(qh, (Of { id, show }, serial));
                    }
                }
            }
        }
        if w.top.drawable() {
            failed = failed.or(w.fit(id, &mut self.by).err());
            if w.told != Some(w.sizes()) {
                self.events.extend([w.size_event(id), WindowEvent::Exposed(id)]);
            }
        }
        w.refresh(id);
        self.events.extend(failed.map(|e| WindowEvent::Error(id, e)));
        Ok(())
    }

    /// Window `id`'s `wl_surface`.
    pub(super) fn surface(&self, id: u64) -> Result<&wl_surface::WlSurface, String> {
        Ok(&self.get(id)?.surface)
    }

    /// The scale of window `id`'s screen, in thousandths.
    pub(super) fn screen_milli(&self, id: u64) -> u32 {
        self.list.get(&id).map_or(1000, |w| w.scale.screen_milli())
    }

    /// A surface that is no window's, for a cursor.
    pub(super) fn bare_surface(
        &self,
        qh: &QueueHandle<State>,
    ) -> Option<(wl_surface::WlSurface, Option<wp_viewport::WpViewport>)> {
        let surface = self.compositor.as_ref()?.create_surface(qh, ());
        let viewport = self.viewporter.as_ref().map(|v| v.get_viewport(&surface, qh, ()));
        Some((surface, viewport))
    }

    /// The program shows window `id`.
    pub(super) fn shown(&self, id: u64) -> Result<bool, String> {
        let top = &self.get(id)?.top;
        Ok(top.drawable() || top.waiting())
    }

    /// The first configure of window `id`'s show has not come.
    pub(super) fn waiting(&self, id: u64) -> bool {
        self.list.get(&id).is_some_and(|w| w.top.waiting())
    }

    /// Where a frame of window `id` goes; `None` while it may have none.
    pub(super) fn target(&self, id: u64) -> Result<Option<Target>, String> {
        let w = self.get(id)?;
        let target = || Target { surface: w.surface.clone(), size: w.sizes().1, transparent: w.transparent };
        Ok(w.top.drawable().then(target))
    }

    /// A frame of window `id` was committed.
    pub(super) fn committed(&mut self, id: u64, now: Instant) {
        if let Some(w) = self.list.get_mut(&id) {
            w.top.committed(now);
            w.frame = true;
        }
    }

    /// The part of window `id`'s frame at `at` of its `surface`.
    pub(super) fn part(&self, (id, surface): (u64, titlebar::Surface), at: (f64, f64)) -> Option<Part> {
        Some(Part::at(surface, self.list.get(&id)?.whole(), at))
    }

    /// The mouse is on button `hot` of window `id`'s title bar, or on none.
    pub(super) fn set_hot(&mut self, id: u64, hot: Option<(titlebar::Button, bool)>, qh: &QueueHandle<State>) {
        if let Some(w) = self.list.get_mut(&id)
            && std::mem::replace(&mut w.hot, hot) != hot
        {
            let _ = self.run(id, qh, |_, _| {});
        }
    }

    /// The user does `act` to window `id` on its frame, by `seat`.
    pub(super) fn act(&mut self, id: u64, act: Act, seat: &wl_seat::WlSeat, qh: &QueueHandle<State>) {
        let Some(w) = self.list.get(&id) else { return };
        let Some(toplevel) = w.toplevel() else { return };
        match act {
            Act::Move(serial) => toplevel._move(seat, serial),
            Act::Resize(serial, edge) => toplevel.resize(seat, serial, edge),
            Act::Menu(serial, (x, y)) => toplevel.show_window_menu(seat, serial, x, y),
            Act::Press(Button::Close) => self.events.push(WindowEvent::Close(id)),
            Act::Press(Button::Minimize) => {
                let _ = self.run(id, qh, |top, out| top.ask(1, out));
            }
            Act::Press(Button::Maximize) => {
                let state = if w.top.states().maximized { 0 } else { 2 };
                let _ = self.run(id, qh, |top, out| top.ask(state, out));
            }
        }
    }

    /// The menus and lists of window `id` go, as the user clicked elsewhere.
    pub(super) fn dismiss(&mut self, id: u64, qh: &QueueHandle<State>) {
        for popup in self.popups(id, true) {
            self.dismiss(popup, qh);
            if self.list.get(&popup).and_then(|w| w.popup).is_some_and(|p| !p.tooltip) {
                let _ = self.run(popup, qh, Toplevel::hide);
                self.events.push(WindowEvent::Close(popup));
            }
        }
    }

    /// The windows whose last frame `undrawn` does not know as undrawn have
    /// it drawn; and time went by for the rest.
    pub(super) fn frames(&mut self, qh: &QueueHandle<State>, now: Instant, mut undrawn: impl FnMut(u64) -> bool) {
        let ids: Vec<u64> = self.list.iter().filter(|(_, w)| w.frame).map(|(id, _)| *id).collect();
        for id in ids {
            let drawn = !undrawn(id);
            if let Some(w) = self.list.get_mut(&id) {
                w.frame = !drawn;
            }
            let _ = self.run(id, qh, |top, out| if drawn { top.drawn(out) } else { top.tick(now, out) });
        }
    }

    /// When [`Windows::frames`] has something to do, if no frame is drawn
    /// before.
    pub(super) fn due(&self) -> Option<Instant> {
        self.list.values().filter(|w| w.frame).filter_map(|w| w.top.due()).min()
    }

    pub(super) fn set_title(&mut self, id: u64, title: &str, qh: &QueueHandle<State>) -> Result<(), String> {
        let w = self.list.get_mut(&id).ok_or("unknown native window")?;
        // The protocol's strings end at a NUL.
        w.title = title.split('\0').next().unwrap_or_default().into();
        if let Some(toplevel) = w.toplevel() {
            toplevel.set_title(w.title.clone());
        }
        self.run(id, qh, |_, _| {})
    }

    /// The compositor draws all of window `id` with `alpha`.
    pub(super) fn set_alpha(&mut self, id: u64, alpha: u8, qh: &QueueHandle<State>) -> Result<(), String> {
        let w = self.list.get_mut(&id).ok_or("unknown native window")?;
        w.extras.set_alpha(&self.managers, &w.surface, alpha, qh)?;
        w.commit();
        Ok(())
    }

    /// Window `id` has the icon that `images` makes, where the compositor
    /// takes one.
    pub(super) fn set_icon(
        &mut self,
        id: u64,
        images: impl FnOnce() -> Result<Vec<Image>, String>,
        qh: &QueueHandle<State>,
    ) -> Result<(), String> {
        let w = self.list.get_mut(&id).ok_or("unknown native window")?;
        self.managers.takes_icons()?;
        w.extras.set_icon(&self.managers, images()?, qh);
        if let Some(toplevel) = w.toplevel() {
            w.extras.show_icon(&self.managers, toplevel);
            w.commit();
        }
        Ok(())
    }

    /// The program keeps the screen on, or no more. The protocol has it by
    /// window: each does.
    pub(super) fn set_awake(&mut self, on: bool, qh: &QueueHandle<State>) -> Result<(), String> {
        self.awake = on;
        for w in self.list.values_mut() {
            w.extras.set_awake(&self.managers, &w.surface, on, qh);
        }
        if on { self.managers.holds_screen() } else { Ok(()) }
    }

    /// The point `at` of window `id`'s surface in the window's units, which are
    /// others over the picture of a smaller mode.
    pub(super) fn point(&self, id: Option<u64>, at: (f64, f64)) -> (f64, f64) {
        let sizes = |w: &Window| Some((w.fitted?.size, w.sizes().0));
        match id.and_then(|id| self.list.get(&id)).and_then(sizes) {
            Some((shown, own)) if shown != own => {
                let scale = |v: f64, shown: i32, own: i32| v * f64::from(own) / f64::from(shown.max(1));
                (scale(at.0, shown.0, own.0), scale(at.1, shown.1, own.1))
            }
            _ => at,
        }
    }

    /// How many units of window `id`'s surface one of the window's own is, both
    /// ways.
    fn stretch(&self, id: u64) -> Option<(f64, f64)> {
        let w = self.list.get(&id)?;
        let (shown, own) = (w.fitted?.size, w.sizes().0);
        let by = |shown: i32, own: i32| f64::from(shown) / f64::from(own.max(1));
        Some((by(shown.0, own.0), by(shown.1, own.1)))
    }

    /// The point `at` in window `id`'s units on its surface, the other way of
    /// [`Windows::point`]; the nearest one there is.
    pub(super) fn point_on(&self, id: u64, at: (f64, f64)) -> (f64, f64) {
        let (Some((x, y)), Some(size)) = (self.stretch(id), self.list.get(&id).and_then(|w| w.fitted)) else {
            return at;
        };
        let inside = |v: f64, size: i32| v.clamp(0.0, f64::from(size.max(1)) - 1.0 / f64::from(FIXED_ONE));
        (inside(at.0 * x, size.size.0), inside(at.1 * y, size.size.1))
    }

    /// The whole units of window `id`'s surface that show `rect` of the window.
    pub(super) fn part_on(&self, id: u64, (x, y, w, h): Rect) -> Option<Rect> {
        let (sx, sy) = self.stretch(id)?;
        let span = |at: i32, size: i32, by: f64| {
            let from = (f64::from(at) * by).ceil() as i32;
            (from, ((f64::from(at) + f64::from(size)) * by).floor() as i32 - from)
        };
        let ((x, w), (y, h)) = (span(x, w, sx), span(y, h, sy));
        Some((x, y, w.max(1), h.max(1)))
    }

    /// `rect` for a request; the caller destroys it.
    pub(super) fn region(&self, (x, y, w, h): Rect, qh: &QueueHandle<State>) -> Option<wl_region::WlRegion> {
        let r = self.compositor.as_ref()?.create_region(qh, ());
        r.add(x, y, w, h);
        Some(r)
    }

    /// What was asked for window `id`'s surface counts now. The driver commits
    /// the same surface (D1089).
    pub(super) fn commit(&self, id: u64) {
        if let Some(w) = self.list.get(&id) {
            let _changing = present_gate::changing(id);
            w.commit();
        }
    }

    /// Read what the bars were sent; none of it is used.
    pub(super) fn dispatch_bars(&mut self) {
        self.by.bars.dispatch();
    }

    /// The connection is about to go.
    pub(super) fn teardown(&mut self) {
        self.by.bars.teardown();
        self.by.display = None;
    }

    /// Window `id` is fullscreen on `output` in the program's `mode`, or no
    /// more.
    pub(super) fn set_fullscreen(
        &mut self,
        id: u64,
        on: bool,
        output: Option<(u32, wl_output::WlOutput)>,
        mode: Option<Size>,
        qh: &QueueHandle<State>,
    ) -> Result<(), String> {
        let (number, proxy) = output.unzip();
        let w = self.list.get_mut(&id).ok_or("unknown native window")?;
        w.full = proxy;
        w.wanted = mode;
        self.run(id, qh, |top, out| top.ask_fullscreen(on.then_some(number.unwrap_or(0)), out))
    }

    /// A title bar and border for window `id`, or none.
    pub(super) fn set_decorated(&mut self, id: u64, on: bool, qh: &QueueHandle<State>) -> Result<(), String> {
        let w = self.list.get_mut(&id).ok_or("unknown native window")?;
        if w.decorated != on {
            w.decorated = on;
            w.decorate();
        }
        self.run(id, qh, |_, _| {})
    }

    /// Window `id`'s output, its scale in thousandths, its size in logical
    /// units and in pixels, and its state (1 minimized, 2 maximized, 4
    /// fullscreen).
    pub(super) fn place(&self, id: u64) -> Result<(Option<u32>, u32, Size, Size, u32), String> {
        let w = self.get(id)?;
        let s = w.top.states();
        let minimized = w.top.minimized() && w.top.drawable();
        let state = match s {
            States { fullscreen: true, .. } => 4 | u32::from(minimized),
            _ if minimized => 1,
            _ => u32::from(s.maximized) << 1,
        };
        let (size, pixels) = w.sizes();
        Ok((w.top.output().or(w.output), w.scale.milli(), size, pixels, state))
    }

    /// Window `id` goes, with all it has.
    pub(super) fn destroy(&mut self, id: u64, qh: &QueueHandle<State>) {
        let _ = self.run(id, qh, Toplevel::hide);
        self.by.bars.forget(id);
        if let Some(w) = self.list.remove(&id) {
            // All before their surface, as their protocols ask.
            w.extras.destroy();
            if let Some(f) = &w.fractional {
                f.destroy();
            }
            if let Some(v) = &w.viewport {
                v.destroy();
            }
            w.surface.destroy();
        }
    }

    pub(super) fn ids(&self) -> Vec<u64> {
        self.list.keys().copied().collect()
    }

    /// Output `output` was unplugged.
    pub(super) fn output_gone(&mut self, output: u32) {
        for id in self.ids() {
            self.outputs_of(id, |top| top.left(Some(output)));
        }
    }

    /// Change the outputs window `id` is on, and tell the program of a new
    /// one. One it is on no more is not told: a hidden window stays where it
    /// was.
    fn outputs_of(&mut self, id: u64, change: impl FnOnce(&mut Toplevel)) {
        let Some(w) = self.list.get_mut(&id) else { return };
        change(&mut w.top);
        let now = w.top.output();
        if let Some(output) = now
            && now != w.output
        {
            w.output = now;
            self.events.push(WindowEvent::Display(id, output, w.scale.milli()));
        }
    }

    /// Change window `id`'s scale with `change`, which says whether it is
    /// another one; then its picture is needed in the new size.
    fn rescale(&mut self, id: u64, change: impl FnOnce(&mut Scale, &Toplevel) -> bool) {
        let Some(w) = self.list.get_mut(&id) else { return };
        if !change(&mut w.scale, &w.top) {
            return;
        }
        // A hidden window takes it at its next show.
        if w.top.drawable() {
            let r = w.fit(id, &mut self.by);
            self.events.extend(r.err().map(|e| WindowEvent::Error(id, e)));
            self.events.extend([w.size_event(id), WindowEvent::Exposed(id)]);
            w.refresh(id);
        }
        if let Some(output) = w.top.output() {
            self.events.push(WindowEvent::Display(id, output, w.scale.milli()));
        }
    }

    /// The outputs are `outputs` now: the scale of the windows for which the
    /// compositor names none.
    pub(super) fn outputs_changed(&mut self, outputs: &[DisplayInfo]) {
        for id in self.ids() {
            self.rescale(id, |scale, top| scale.set_outputs(top.outputs(), outputs));
        }
    }
}

impl Dispatch<wl_surface::WlSurface, u64> for State {
    fn event(
        s: &mut Self,
        _: &wl_surface::WlSurface,
        event: wl_surface::Event,
        &id: &u64,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let known = |output: &wl_output::WlOutput| s.outputs.id_of(output);
        match event {
            wl_surface::Event::Enter { output } => {
                let output = known(&output);
                s.windows.outputs_of(id, |top| top.entered(output));
            }
            wl_surface::Event::Leave { output } => {
                let output = known(&output);
                s.windows.outputs_of(id, |top| top.left(output));
            }
            wl_surface::Event::PreferredBufferScale { factor } => {
                let scale = u32::try_from(factor).unwrap_or(0).saturating_mul(120);
                return s.windows.rescale(id, |w, _| w.set(Source::Surface, scale));
            }
            _ => return,
        }
        let outputs = s.displays();
        s.windows.rescale(id, |scale, top| scale.set_outputs(top.outputs(), &outputs));
    }
}

impl Dispatch<wp_fractional_scale_v1::WpFractionalScaleV1, u64> for State {
    fn event(
        s: &mut Self,
        _: &wp_fractional_scale_v1::WpFractionalScaleV1,
        event: wp_fractional_scale_v1::Event,
        &id: &u64,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wp_fractional_scale_v1::Event::PreferredScale { scale } = event {
            s.windows.rescale(id, |w, _| w.set(Source::Fractional, scale));
        }
    }
}

impl Dispatch<xdg_wm_base::XdgWmBase, ()> for State {
    fn event(
        _: &mut Self,
        base: &xdg_wm_base::XdgWmBase,
        event: xdg_wm_base::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let xdg_wm_base::Event::Ping { serial } = event {
            base.pong(serial);
        }
    }
}

impl Dispatch<xdg_surface::XdgSurface, Of> for State {
    fn event(
        s: &mut Self,
        _: &xdg_surface::XdgSurface,
        event: xdg_surface::Event,
        of: &Of,
        _: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        if let xdg_surface::Event::Configure { serial } = event {
            let _ = s.windows.run(of.id, qh, |top, out| top.configured(of.show, serial, Instant::now(), out));
        }
    }
}

impl Dispatch<wl_callback::WlCallback, (Of, u32)> for State {
    fn event(
        s: &mut Self,
        _: &wl_callback::WlCallback,
        _: wl_callback::Event,
        &(of, serial): &(Of, u32),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let Some(w) = s.windows.list.get_mut(&of.id) {
            w.top.settled(of.show, serial);
        }
    }
}

impl Dispatch<xdg_toplevel::XdgToplevel, Of> for State {
    fn event(
        s: &mut Self,
        _: &xdg_toplevel::XdgToplevel,
        event: xdg_toplevel::Event,
        of: &Of,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let Some(w) = s.windows.list.get_mut(&of.id) else { return };
        match event {
            xdg_toplevel::Event::Configure { width, height, states } => {
                w.top.configure(of.show, (width, height), States::read(&states));
            }
            xdg_toplevel::Event::ConfigureBounds { width, height } => w.top.bounds(of.show, (width, height)),
            xdg_toplevel::Event::WmCapabilities { capabilities } => w.top.capabilities(of.show, &capabilities),
            xdg_toplevel::Event::Close if w.top.current(of.show) => s.windows.events.push(WindowEvent::Close(of.id)),
            _ => {}
        }
    }
}

impl Dispatch<zxdg_toplevel_decoration_v1::ZxdgToplevelDecorationV1, u64> for State {
    fn event(
        s: &mut Self,
        of: &zxdg_toplevel_decoration_v1::ZxdgToplevelDecorationV1,
        event: zxdg_toplevel_decoration_v1::Event,
        &id: &u64,
        _: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        use zxdg_toplevel_decoration_v1::{Event, Mode};
        let (Event::Configure { mode }, Some(w)) = (event, s.windows.list.get_mut(&id)) else { return };
        // One of an earlier show counts for nothing.
        if w.decoration.as_ref() == Some(of) {
            w.undecorated = matches!(mode.into_result(), Ok(Mode::ClientSide));
            let _ = s.windows.run(id, qh, |_, _| {});
        }
    }
}

impl Dispatch<xdg_popup::XdgPopup, Of> for State {
    fn event(
        s: &mut Self,
        _: &xdg_popup::XdgPopup,
        event: xdg_popup::Event,
        of: &Of,
        _: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        let Some(w) = s.windows.list.get_mut(&of.id) else { return };
        match event {
            // Its place may be another one than asked, which the program is not
            // told; its size is its own.
            xdg_popup::Event::Configure { .. } => w.top.configure(of.show, (0, 0), States::default()),
            // The compositor shows it no more.
            xdg_popup::Event::PopupDone if w.top.current(of.show) => {
                let _ = s.windows.run(of.id, qh, Toplevel::hide);
                s.windows.events.push(WindowEvent::Close(of.id));
            }
            _ => {}
        }
    }
}

wayland_client::delegate_noop!(State: xdg_positioner::XdgPositioner);
wayland_client::delegate_noop!(State: wl_region::WlRegion);
wayland_client::delegate_noop!(State: wl_compositor::WlCompositor);
wayland_client::delegate_noop!(State: zxdg_decoration_manager_v1::ZxdgDecorationManagerV1);
wayland_client::delegate_noop!(State: wp_viewporter::WpViewporter);
wayland_client::delegate_noop!(State: wp_viewport::WpViewport);
wayland_client::delegate_noop!(State: wp_fractional_scale_manager_v1::WpFractionalScaleManagerV1);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_popup_touches_its_parent() {
        let at = |x, y| touching((x, y), (100, 50), (640, 480));
        assert_eq!(at(20, 30), (20, 30));
        assert_eq!(at(-40, 470), (-40, 470), "over the edge");
        assert_eq!(at(700, 30), (640, 30), "beside it");
        assert_eq!(at(20, -300), (20, -50));
        assert_eq!(at(700, 500), (639, 480), "not only the corners");
        assert_eq!(at(-900, -900), (-99, -50));
    }
}
