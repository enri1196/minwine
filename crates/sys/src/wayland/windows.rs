//! The windows' Wayland objects: a `wl_surface` for each window's life, and
//! an `xdg_surface` with its `xdg_toplevel` for as long as it shows.
//! [`Toplevel`] decides; this carries its steps out and turns what comes of
//! them into the program's events.

use std::collections::BTreeMap;
use std::time::Instant;

use wayland_client::protocol::{wl_compositor, wl_output, wl_registry, wl_surface};
use wayland_client::{Connection, Dispatch, Proxy, QueueHandle};
use wayland_protocols::xdg::shell::client::{xdg_surface, xdg_toplevel, xdg_wm_base};

use super::toplevel::{Size, States, Step, Toplevel};
use super::{Global, State};
use crate::sdl::present_gate;
use crate::window::WindowEvent;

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
    top: Toplevel,
    title: String,
    /// Its buffers have an alpha channel (D443).
    transparent: bool,
    /// The output the program was told last.
    output: Option<u32>,
    /// A frame of it was committed that may not be drawn yet.
    frame: bool,
}

/// Every window of the process.
#[derive(Debug, Default)]
pub(super) struct Windows {
    compositor: Option<wl_compositor::WlCompositor>,
    base: Option<xdg_wm_base::XdgWmBase>,
    list: BTreeMap<u64, Window>,
    pub app_id: String,
    pub events: Vec<WindowEvent>,
}

/// What a present needs of a window.
#[derive(Debug)]
pub(super) struct Target {
    pub surface: wl_surface::WlSurface,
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
            }
        }
    }

    /// A hidden window.
    pub(super) fn create(
        &mut self,
        id: u64,
        title: &str,
        size: Size,
        transparent: bool,
        qh: &QueueHandle<State>,
    ) -> Result<(), String> {
        if self.list.contains_key(&id) || size.0 <= 0 || size.1 <= 0 {
            return Err("invalid window request".into());
        }
        let surface = self.compositor.as_ref().ok_or("own windows: no wl_compositor")?.create_surface(qh, id);
        let (top, title) = (Toplevel::new(size), title.into());
        self.list.insert(id, Window { surface, role: None, top, title, transparent, output: None, frame: false });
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
        // The driver is kept out to the end of the steps (D1089).
        let mut held = None;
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
                    w.surface.commit();
                    w.role = Some((xdg, toplevel));
                }
                Step::Unmap => {
                    if let Some((xdg, toplevel)) = w.role.take() {
                        toplevel.destroy();
                        xdg.destroy();
                    }
                    w.surface.attach(None, 0, 0);
                    w.surface.commit();
                    w.frame = false;
                }
                Step::Hold => held = held.or_else(|| Some(present_gate::changing(id))),
                Step::Resize((width, height)) => {
                    if let Some((xdg, _)) = &w.role {
                        xdg.set_window_geometry(0, 0, width, height);
                    }
                }
                Step::Ack(serial) => {
                    if let Some((xdg, _)) = &w.role {
                        xdg.ack_configure(serial);
                    }
                }
                Step::TellSize((width, height)) => {
                    self.events.push(WindowEvent::Size(id, width, height, width, height));
                }
                Step::TellState(state) => self.events.push(WindowEvent::State(id, state)),
                Step::Expose => self.events.push(WindowEvent::Exposed(id)),
            }
        }
        Ok(())
    }

    /// The first configure of window `id`'s show has not come.
    pub(super) fn waiting(&self, id: u64) -> bool {
        self.list.get(&id).is_some_and(|w| w.top.waiting())
    }

    /// Where a frame of window `id` goes; `None` while it may have none.
    pub(super) fn target(&self, id: u64) -> Result<Option<Target>, String> {
        let w = self.get(id)?;
        let target = || Target { surface: w.surface.clone(), size: w.top.size(), transparent: w.transparent };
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

    /// Window `id`'s output, size and state (2 maximized, 4 fullscreen).
    pub(super) fn place(&self, id: u64) -> Result<(Option<u32>, Size, u32), String> {
        let w = self.get(id)?;
        let s = w.top.states();
        let state = if s.fullscreen { 4 } else { u32::from(s.maximized) << 1 };
        Ok((w.top.output().or(w.output), w.top.size(), state))
    }

    /// Window `id` goes, with all it has.
    pub(super) fn destroy(&mut self, id: u64, qh: &QueueHandle<State>) {
        let _ = self.run(id, qh, Toplevel::hide);
        if let Some(w) = self.list.remove(&id) {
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
            self.events.push(WindowEvent::Display(id, output, 1000));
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
            _ => {}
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
            xdg_toplevel::Event::Close if w.top.current(of.show) => s.windows.events.push(WindowEvent::Close(of.id)),
            _ => {}
        }
    }
}

wayland_client::delegate_noop!(State: wl_compositor::WlCompositor);
