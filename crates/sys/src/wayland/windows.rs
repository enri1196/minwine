//! The windows' Wayland objects: a `wl_surface` for each window's life, and
//! an `xdg_surface` with its `xdg_toplevel` for as long as it shows.
//! [`Toplevel`] decides; this carries its steps out and turns what comes of
//! them into the program's events.

use std::collections::BTreeMap;
use std::ffi::c_void;
use std::ptr::NonNull;
use std::time::Instant;

use wayland_client::protocol::{wl_compositor, wl_output, wl_registry, wl_surface};
use wayland_client::{Connection, Dispatch, Proxy, QueueHandle};
use wayland_protocols::wp::fractional_scale::v1::client::{wp_fractional_scale_manager_v1, wp_fractional_scale_v1};
use wayland_protocols::wp::viewporter::client::{wp_viewport, wp_viewporter};
use wayland_protocols::xdg::decoration::zv1::client::{zxdg_decoration_manager_v1, zxdg_toplevel_decoration_v1};
use wayland_protocols::xdg::shell::client::{xdg_surface, xdg_toplevel, xdg_wm_base};

use super::scale::{Scale, Source};
use super::toplevel::{Size, States, Step, Toplevel};
use super::{Global, State};
use crate::sdl::bars::{Bars, Objects, Picture};
use crate::sdl::{present_gate, same_shape};
use crate::window::{DisplayInfo, WindowEvent};

/// Whose event it is: a window, and which of its shows.
#[derive(Clone, Copy, Debug)]
struct Of {
    id: u64,
    show: u32,
}

#[derive(Debug)]
struct Window {
    surface: wl_surface::WlSurface,
    role: Option<(xdg_surface::XdgSurface, xdg_toplevel::XdgToplevel)>,
    /// The compositor's title bar, for as long as the role.
    decoration: Option<zxdg_toplevel_decoration_v1::ZxdgToplevelDecorationV1>,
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
    fn fit(&mut self, id: u64, bars: &mut Bars, display: Option<NonNull<c_void>>) -> Result<(), String> {
        let picture = self.picture().map(|p| p.0);
        let mut r = Ok(());
        if let (Some(display), Some(surface)) = (display, NonNull::new(self.surface.id().as_ptr().cast())) {
            // SAFETY: the live surface of this window on the live display.
            // `Windows::destroy` lets the bars go before the surface, and
            // `Windows::teardown` before the display.
            r = unsafe { bars.show(id, Objects { display, surface }, picture) };
        }
        let own = self.top.size();
        let around = bars.around(id);
        // With the black around it the window covers the output; without, the
        // compositor puts the picture in the middle (D1228).
        let fit = Fit {
            size: picture.map_or(own, |p| p.size),
            at: around.map_or((0, 0), |p| (-p.at.0, -p.at.1)),
            geometry: around.map(|p| p.output).or(picture.map(|p| p.size)).unwrap_or(own),
            whole: self.scale.whole(),
        };
        if self.fitted.replace(fit) == Some(fit) {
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

    /// Ask for the compositor's title bar, or for none.
    fn decorate(&self) {
        use zxdg_toplevel_decoration_v1::Mode;
        if let Some(d) = &self.decoration {
            d.set_mode(if self.decorated { Mode::ServerSide } else { Mode::ClientSide });
        }
    }

    /// The output to name to the compositor, unless it is gone.
    fn full(&self) -> Option<&wl_output::WlOutput> {
        self.full.as_ref().filter(|o| o.is_alive())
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
    list: BTreeMap<u64, Window>,
    /// The black around the pictures of smaller modes (D1228).
    bars: Bars,
    /// The connection's `wl_display`.
    pub display: Option<NonNull<c_void>>,
    pub app_id: String,
    pub events: Vec<WindowEvent>,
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
            }
        }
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
        let w = Window {
            surface,
            role: None,
            decoration: None,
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
        };
        self.list.insert(id, w);
        Ok(())
    }

    fn get(&self, id: u64) -> Result<&Window, String> {
        self.list.get(&id).ok_or_else(|| "unknown native window".into())
    }

    /// Call window `id`'s state machine and carry out its steps.
    pub(super) fn run(
        &mut self,
        id: u64,
        qh: &QueueHandle<State>,
        call: impl FnOnce(&mut Toplevel, &mut Vec<Step>),
    ) -> Result<(), String> {
        let w = self.list.get_mut(&id).ok_or("unknown native window")?;
        let mut steps = Vec::new();
        call(&mut w.top, &mut steps);
        // One that leaves keeps its picture until the compositor's answer.
        if w.top.fullscreen().is_some() && !w.top.moves() {
            w.mode = w.wanted;
        } else if !w.top.states().fullscreen {
            w.mode = None;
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
                    let toplevel = xdg.get_toplevel(qh, of);
                    if !self.app_id.is_empty() {
                        toplevel.set_app_id(self.app_id.clone());
                    }
                    toplevel.set_title(w.title.clone());
                    if w.top.maximize() {
                        toplevel.set_maximized();
                    }
                    if w.top.fullscreen().is_some() {
                        toplevel.set_fullscreen(w.full());
                    }
                    w.decoration = self.decorations.as_ref().map(|d| d.get_toplevel_decoration(&toplevel, qh, ()));
                    w.decorate();
                    w.surface.commit();
                    w.role = Some((xdg, toplevel));
                    w.fitted = None;
                }
                Step::Unmap => {
                    self.bars.hide(id);
                    if let Some(d) = w.decoration.take() {
                        d.destroy();
                    }
                    if let Some((xdg, toplevel)) = w.role.take() {
                        toplevel.destroy();
                        xdg.destroy();
                    }
                    w.surface.attach(None, 0, 0);
                    w.surface.commit();
                    w.frame = false;
                }
                Step::Hold => held = held.or_else(|| Some(present_gate::changing(id))),
                Step::Resize(_) => failed = failed.or(w.fit(id, &mut self.bars, self.display).err()),
                Step::Ack(serial) => {
                    // Its state alone may change how the picture is shown.
                    failed = failed.or(w.fit(id, &mut self.bars, self.display).err());
                    if let Some((xdg, _)) = &w.role {
                        xdg.ack_configure(serial);
                    }
                }
                Step::Maximize(on) => {
                    held = held.or_else(|| Some(present_gate::changing(id)));
                    w.surface.commit();
                    match &w.role {
                        Some((_, toplevel)) if on => toplevel.set_maximized(),
                        Some((_, toplevel)) => toplevel.unset_maximized(),
                        None => {}
                    }
                }
                Step::Fullscreen(on) => {
                    held = held.or_else(|| Some(present_gate::changing(id)));
                    w.surface.commit();
                    match &w.role {
                        Some((_, toplevel)) if on.is_some() => toplevel.set_fullscreen(w.full()),
                        Some((_, toplevel)) => toplevel.unset_fullscreen(),
                        None => {}
                    }
                }
                Step::Minimize => {
                    if let Some((_, toplevel)) = &w.role {
                        toplevel.set_minimized();
                    }
                }
                Step::TellSize(_) => self.events.push(w.size_event(id)),
                Step::TellState(state) => self.events.push(WindowEvent::State(id, state)),
                Step::Expose => self.events.push(WindowEvent::Exposed(id)),
            }
        }
        if w.top.drawable() {
            failed = failed.or(w.fit(id, &mut self.bars, self.display).err());
            if w.told != Some(w.sizes()) {
                self.events.extend([w.size_event(id), WindowEvent::Exposed(id)]);
            }
        }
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

    pub(super) fn set_title(&mut self, id: u64, title: &str) -> Result<(), String> {
        let w = self.list.get_mut(&id).ok_or("unknown native window")?;
        // The protocol's strings end at a NUL.
        w.title = title.split('\0').next().unwrap_or_default().into();
        if let Some((_, toplevel)) = &w.role {
            toplevel.set_title(w.title.clone());
        }
        Ok(())
    }

    /// The point `at` of window `id`'s surface in the window's units: those of
    /// the mode it shows, if any.
    pub(super) fn point(&self, id: Option<u64>, at: (f64, f64)) -> (f64, f64) {
        match id.and_then(|id| self.list.get(&id)).and_then(Window::picture) {
            Some((p, mode)) => {
                let scale = |v: f64, size: i32, mode: i32| v * f64::from(mode) / f64::from(size.max(1));
                (scale(at.0, p.size.0, mode.0), scale(at.1, p.size.1, mode.1))
            }
            None => at,
        }
    }

    /// Read what the bars were sent; none of it is used.
    pub(super) fn dispatch_bars(&mut self) {
        self.bars.dispatch();
    }

    /// The connection is about to go.
    pub(super) fn teardown(&mut self) {
        self.bars.teardown();
        self.display = None;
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

    /// The compositor's title bar and border for window `id`, or none.
    pub(super) fn set_decorated(&mut self, id: u64, on: bool) -> Result<(), String> {
        let w = self.list.get_mut(&id).ok_or("unknown native window")?;
        if w.decorated != on {
            w.decorated = on;
            w.decorate();
        }
        Ok(())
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
        self.bars.forget(id);
        if let Some(w) = self.list.remove(&id) {
            // Both before their surface, as their protocols ask.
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
            let r = w.fit(id, &mut self.bars, self.display);
            self.events.extend(r.err().map(|e| WindowEvent::Error(id, e)));
            self.events.extend([w.size_event(id), WindowEvent::Exposed(id)]);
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

wayland_client::delegate_noop!(State: wl_compositor::WlCompositor);
wayland_client::delegate_noop!(State: zxdg_decoration_manager_v1::ZxdgDecorationManagerV1);
// The mode it tells matters where the compositor draws no title bar.
wayland_client::delegate_noop!(State: ignore zxdg_toplevel_decoration_v1::ZxdgToplevelDecorationV1);
wayland_client::delegate_noop!(State: wp_viewporter::WpViewporter);
wayland_client::delegate_noop!(State: wp_viewport::WpViewport);
wayland_client::delegate_noop!(State: wp_fractional_scale_manager_v1::WpFractionalScaleManagerV1);
