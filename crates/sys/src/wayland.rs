//! minwine's own Wayland connection (`docs/plans/wayland-without-sdl.md`):
//! the owner of windows, input and cursors that takes SDL's place.
//!
//! It connects, reads what the compositor offers, names what is missing, lists
//! the monitors, makes the windows, hears the keyboards and mice, shows the
//! cursors, shares the clipboard, has the input methods and asks for
//! windows to be raised. What it does not do yet it refuses by name.

mod activation;
mod clipboard;
mod cursor;
mod extras;
mod hold;
mod ime;
mod keyboard;
mod outputs;
mod pointer;
mod reader;
mod scale;
mod seat;
mod titlebar;
mod toplevel;
mod touch;
mod windows;
mod xkb;

use wayland_client::backend::WaylandError;
use wayland_client::protocol::{
    wl_compositor, wl_data_device_manager, wl_output, wl_registry, wl_seat, wl_shm, wl_subcompositor,
};
use wayland_client::{Connection, Dispatch, EventQueue, Proxy, QueueHandle};
use wayland_protocols::wp::{
    alpha_modifier::v1::client::wp_alpha_modifier_v1, cursor_shape::v1::client::wp_cursor_shape_manager_v1,
    fifo::v1::client::wp_fifo_manager_v1, fractional_scale::v1::client::wp_fractional_scale_manager_v1,
    idle_inhibit::zv1::client::zwp_idle_inhibit_manager_v1,
    pointer_constraints::zv1::client::zwp_pointer_constraints_v1, pointer_warp::v1::client::wp_pointer_warp_v1,
    relative_pointer::zv1::client::zwp_relative_pointer_manager_v1, tablet::zv2::client::zwp_tablet_manager_v2,
    text_input::zv3::client::zwp_text_input_manager_v3, viewporter::client::wp_viewporter,
};
use wayland_protocols::xdg::{
    activation::v1::client::xdg_activation_v1,
    decoration::zv1::client::zxdg_decoration_manager_v1,
    shell::client::xdg_wm_base,
    toplevel_icon::v1::client::xdg_toplevel_icon_manager_v1,
    xdg_output::zv1::client::{zxdg_output_manager_v1, zxdg_output_v1},
};

use std::ptr::NonNull;
use std::time::{Duration, Instant};

use rustix::event::{PollFd, PollFlags};

use crate::sdl::{frame_pace, present_gate, shm_present};
use crate::window::{CursorShape, DisplayInfo, Presented, Ring, Titler, WindowEvent, WsiSize, WsiWindow};

/// A protocol of the compositor's that minwine uses.
#[derive(Clone, Copy, Debug)]
struct Used {
    interface: &'static str,
    /// What is lost without it; `None` when there is no window without it.
    without: Option<&'static str>,
}

/// The protocols minwine uses, those it cannot do without first (the plan's
/// section 4).
fn used() -> [Used; 23] {
    let needed = |interface| Used { interface, without: None };
    let optional = |interface, without| Used { interface, without: Some(without) };
    [
        needed(wl_compositor::WlCompositor::interface().name),
        needed(xdg_wm_base::XdgWmBase::interface().name),
        needed(wl_shm::WlShm::interface().name),
        needed(wl_seat::WlSeat::interface().name),
        needed(wl_output::WlOutput::interface().name),
        optional(wl_subcompositor::WlSubcompositor::interface().name, "no black around a smaller mode's picture"),
        optional(wl_data_device_manager::WlDataDeviceManager::interface().name, "no clipboard with other programs"),
        optional(zxdg_decoration_manager_v1::ZxdgDecorationManagerV1::interface().name, "minwine draws the title bars"),
        optional(wp_viewporter::WpViewporter::interface().name, "whole-number scales only"),
        optional(
            wp_fractional_scale_manager_v1::WpFractionalScaleManagerV1::interface().name,
            "whole-number scales only",
        ),
        optional(
            zxdg_output_manager_v1::ZxdgOutputManagerV1::interface().name,
            "the monitors' places and sizes come from wl_output",
        ),
        optional(
            zwp_relative_pointer_manager_v1::ZwpRelativePointerManagerV1::interface().name,
            "no relative mouse motion",
        ),
        optional(
            zwp_pointer_constraints_v1::ZwpPointerConstraintsV1::interface().name,
            "the mouse cannot be held in a window",
        ),
        optional(wp_pointer_warp_v1::WpPointerWarpV1::interface().name, "the mouse is moved through a lock"),
        optional(
            wp_cursor_shape_manager_v1::WpCursorShapeManagerV1::interface().name,
            "cursors come from the cursor theme",
        ),
        optional(zwp_text_input_manager_v3::ZwpTextInputManagerV3::interface().name, "no input methods"),
        optional(xdg_activation_v1::XdgActivationV1::interface().name, "windows cannot be raised"),
        optional(
            zwp_idle_inhibit_manager_v1::ZwpIdleInhibitManagerV1::interface().name,
            "the screen saver cannot be held off",
        ),
        optional(wp_alpha_modifier_v1::WpAlphaModifierV1::interface().name, "no opacity of whole windows"),
        optional(
            xdg_toplevel_icon_manager_v1::XdgToplevelIconManagerV1::interface().name,
            "icons come from the desktop entry",
        ),
        optional(
            zwp_tablet_manager_v2::ZwpTabletManagerV2::interface().name,
            "a pen is what the compositor makes of it",
        ),
        optional(wp_fifo_manager_v1::WpFifoManagerV1::interface().name, "frames are paced by callbacks alone"),
        // KDE's own (D1035); its client code is `sdl::output_order`'s.
        optional("kde_output_order_v1", "the first monitor comes from XWayland, if at all"),
    ]
}

/// A global: its name in the registry, its interface and its version.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Global {
    name: u32,
    interface: String,
    version: u32,
}

/// What this connection's queue delivers.
#[derive(Debug, Default)]
struct State {
    globals: Vec<Global>,
    /// The protocols that are treated as missing, by [`WITHOUT`].
    without: String,
    /// The first list of globals is in: an output or a
    /// seat from now on is new.
    started: bool,
    /// Bound before the first output, where there is one.
    logical: Option<zxdg_output_manager_v1::ZxdgOutputManagerV1>,
    outputs: outputs::Outputs,
    windows: windows::Windows,
    seats: seat::Seats,
    clipboard: clipboard::Clipboard,
    methods: ime::InputMethods,
    activation: activation::Activation,
    cursors: cursor::Cursors,
}

/// The variable of minwine's host environment that names, with commas between,
/// protocols to do without.
const WITHOUT: &str = "MINWINE_WAYLAND_WITHOUT";

impl State {
    fn has(&self, interface: &str) -> bool {
        self.globals.iter().any(|g| g.interface == interface)
    }

    /// The monitors, but for the primary that KDE names.
    fn displays(&self) -> Vec<DisplayInfo> {
        self.outputs.displays(!self.has(wp_viewporter::WpViewporter::interface().name))
    }

    fn add_seat(&mut self, registry: &wl_registry::WlRegistry, g: &Global, qh: &QueueHandle<Self>) {
        let seat = self.seats.add(registry, g, qh);
        self.clipboard.add(g.name, &seat, qh);
        self.methods.add(g.name, &seat, qh);
    }

    /// Bind output `g`; its events follow.
    fn add_output(&mut self, registry: &wl_registry::WlRegistry, g: &Global, qh: &QueueHandle<Self>) {
        let output: wl_output::WlOutput = registry.bind(g.name, g.version.min(4), qh, g.name);
        let logical = self.logical.as_ref().map(|m| m.get_xdg_output(&output, qh, g.name));
        self.outputs.add(g.name, output, logical);
    }
}

/// What `globals` have of [`used`], in a line for the log, and one for what
/// is missing; an error when there can be no window.
fn offer(globals: &[Global]) -> (Vec<String>, Result<(), String>) {
    let mut has = Vec::new();
    let (mut missing, mut needed) = (Vec::new(), Vec::new());
    for u in used() {
        // One wl_output for each monitor.
        match (globals.iter().filter(|g| g.interface == u.interface).map(|g| g.version).max(), u.without) {
            (Some(v), _) => has.push(format!("{} {v}", u.interface)),
            (None, Some(lost)) => missing.push(format!("{} ({lost})", u.interface)),
            (None, None) => needed.push(u.interface),
        }
    }
    let mut lines = vec![format!("own windows: the compositor offers {}", has.join(", "))];
    if !missing.is_empty() {
        lines.push(format!("own windows: the compositor lacks {}", missing.join(", ")));
    }
    if needed.is_empty() {
        return (lines, Ok(()));
    }
    let e = format!("own windows: no window is possible: the compositor lacks {}", needed.join(", "));
    lines.push(e.clone());
    (lines, Err(e))
}

/// How long a show waits for the compositor's first configure. A window whose
/// configure comes later gets its picture then.
const CONFIGURE_LIMIT: Duration = Duration::from_secs(5);

/// When what a full socket did not take is sent again.
const FULL: Duration = Duration::from_millis(8);

pub use clipboard::Reading;

fn blocked(e: &WaylandError) -> bool {
    matches!(e, WaylandError::Io(e) if e.kind() == std::io::ErrorKind::WouldBlock)
}

fn lost(e: impl std::fmt::Display) -> String {
    format!("own windows: the connection to the compositor is lost: {e}")
}

/// The live connection.
#[derive(Debug)]
struct Link {
    conn: Connection,
    queue: EventQueue<State>,
    state: State,
}

impl Link {
    /// Connect to the session's compositor and read its registry.
    fn open() -> Result<Link, String> {
        // `connect_to_env` panics without the library.
        if !wayland_sys::client::is_lib_available() {
            return Err("own windows: libwayland-client could not be loaded".into());
        }
        xkb::available()?;
        let conn = Connection::connect_to_env().map_err(|e| format!("own windows: no Wayland compositor: {e}"))?;
        let mut queue = conn.new_event_queue::<State>();
        let qh = queue.handle();
        let registry = conn.display().get_registry(&qh, ());
        let mut state = State { without: std::env::var(WITHOUT).unwrap_or_default(), ..State::default() };
        let failed = |e| format!("own windows: the registry: {e}");
        queue.roundtrip(&mut state).map_err(failed)?;
        let globals = state.globals.clone();
        let logical = zxdg_output_manager_v1::ZxdgOutputManagerV1::interface().name;
        if let Some(g) = globals.iter().find(|g| g.interface == logical) {
            state.logical = Some(registry.bind(g.name, g.version.min(3), &qh, ()));
        }
        for g in globals.iter().filter(|g| g.interface == wl_output::WlOutput::interface().name) {
            state.add_output(&registry, g, &qh);
        }
        state.windows.by.display = NonNull::new(conn.backend().display_ptr().cast());
        state.windows.bind(&registry, &globals, &qh);
        state.cursors.bind(&registry, &globals, &qh);
        state.seats.bind(&registry, &globals, &qh);
        state.clipboard.bind(&registry, &globals, &qh);
        state.methods.bind(&registry, &globals, &qh);
        state.activation.bind(&registry, &globals, &qh);
        for g in globals.iter().filter(|g| g.interface == wl_seat::WlSeat::interface().name) {
            state.add_seat(&registry, g, &qh);
        }
        state.started = true;
        // An output's or a seat's facts are sent when it is bound.
        queue.roundtrip(&mut state).map_err(failed)?;
        // A keyboard's keymap, which is the program's layout from its start,
        // when the seat has said that there is one.
        queue.roundtrip(&mut state).map_err(failed)?;
        state.outputs.sort();
        state.outputs.take_changed();
        Ok(Link { conn, queue, state })
    }

    /// The monitors as the compositor last described them.
    fn displays(&self) -> Vec<DisplayInfo> {
        let mut v = self.state.displays();
        crate::sdl::output_order::mark_primary(self.conn.backend().display_ptr().cast(), &mut v);
        v
    }

    /// Every pointer in a window of the program's shows its cursor.
    fn cursor_changed(&mut self) {
        let State { seats, cursors, windows, .. } = &mut self.state;
        seats.cursor_changed(cursors, windows, &self.queue.handle());
    }

    /// The input methods are on and off, and know the text's place, as the
    /// program wants it.
    fn settle_methods(&mut self) {
        let State { methods, windows, .. } = &mut self.state;
        methods.settle(windows, &self.conn, &self.queue.handle());
    }

    /// Send what is queued; whether the socket took it all.
    fn flush(&self) -> Result<bool, String> {
        match self.conn.flush() {
            Err(e) if blocked(&e) => Ok(false),
            r => r.map(|()| true).map_err(lost),
        }
    }

    /// Send what is queued, read what has come and run it, without waiting.
    fn dispatch(&mut self) -> Result<(), String> {
        self.flush()?;
        if let Some(read) = self.queue.prepare_read() {
            // A read of an empty socket waits for the other threads that wait
            // for the socket.
            let mut fds = [PollFd::from_borrowed_fd(read.connection_fd(), PollFlags::IN)];
            let come = rustix::event::poll(&mut fds, Some(&rustix::event::Timespec::default()));
            if come.is_ok_and(|n| n > 0) {
                match read.read() {
                    Err(e) if !blocked(&e) => return Err(lost(e)),
                    _ => {}
                }
            }
        }
        self.queue.dispatch_pending(&mut self.state).map(|_| ()).map_err(lost)
    }

    /// Run events until window `id`'s show has its first configure, for
    /// [`CONFIGURE_LIMIT`] at most.
    fn wait_configured(&mut self, id: u64) -> Result<(), String> {
        let end = Instant::now() + CONFIGURE_LIMIT;
        loop {
            self.dispatch()?;
            let left = end.saturating_duration_since(Instant::now());
            if !self.state.windows.waiting(id) || left.is_zero() {
                return Ok(());
            }
            let Some(read) = self.queue.prepare_read() else { continue };
            let mut fds = [PollFd::from_borrowed_fd(read.connection_fd(), PollFlags::IN)];
            let left = rustix::event::Timespec { tv_sec: left.as_secs() as i64, tv_nsec: left.subsec_nanos().into() };
            let _ = rustix::event::poll(&mut fds, Some(&left));
            // The next round reads.
        }
    }
}

/// The owner of the connection and of everything made on it, on the
/// process's main thread.
#[derive(Debug, Default)]
pub struct Owner {
    link: Option<Link>,
    /// Reads the connection while the owner sleeps, and wakes it with `ring`.
    reader: Option<reader::Reader>,
    ring: Option<Ring>,
    /// Why there is no connection any more, or no window: it stays so.
    failed: Option<String>,
    events: Vec<WindowEvent>,
    /// The commands refused so far: each is reported once.
    refused: std::collections::BTreeSet<String>,
    /// Drawn frames in `wl_shm` buffers (D1031).
    shm: shm_present::Presenter<shm_present::wayland::Wayland>,
    /// Windows a Vulkan surface holds: no drawn frame is shown in them (D754).
    wsi: std::collections::BTreeSet<u64>,
    /// Those of them that go at their release (D761).
    wsi_doomed: std::collections::BTreeSet<u64>,
    /// The graphics driver was told the display and may use it at any time.
    lent: bool,
    /// The program keeps the screen on (D436).
    awake: bool,
    /// Draws the titles of minwine's own title bars (D1652).
    titler: Option<Titler>,
}

impl Owner {
    /// Contacts no compositor yet.
    pub fn new() -> Owner {
        Owner::default()
    }

    /// What draws the titles where the compositor draws no title bars: to be
    /// given before the first window.
    pub fn set_titler(&mut self, titler: Titler) {
        self.titler = Some(titler);
    }

    /// What wakes the owner's thread when [`Owner::pump`] has something to do:
    /// to be given before the first window. Without it nothing does.
    pub fn set_ring(&mut self, ring: Ring) {
        self.ring = Some(ring);
    }

    /// Connect, the first time it is called.
    pub fn initialize_video(&mut self) -> Result<String, String> {
        if let Some(e) = &self.failed {
            return Err(e.clone());
        }
        if self.link.is_none() {
            let opened = Link::open().map_err(|e| (vec![e.clone()], e)).and_then(|link| {
                let (lines, usable) = offer(&link.state.globals);
                let start = |ring: &Ring| reader::Reader::start(link.conn.clone(), ring.clone());
                match usable.and_then(|()| self.ring.as_ref().map(start).transpose()) {
                    Ok(reader) => Ok((lines, link, reader)),
                    Err(e) => Err((lines, e)),
                }
            });
            match opened {
                Ok((lines, link, reader)) => {
                    self.reader = reader;
                    self.events.extend(lines.into_iter().map(WindowEvent::Report));
                    let link = self.link.insert(link);
                    link.state.windows.by.titles.titler = self.titler.clone();
                    // Asked for before there was a connection: `offer` has
                    // named a missing protocol.
                    let _ = link.state.windows.set_awake(self.awake, &link.queue.handle());
                }
                Err((lines, e)) => {
                    self.events.extend(lines.into_iter().map(WindowEvent::Report));
                    self.failed = Some(e.clone());
                    return Err(e);
                }
            }
        }
        Ok("wayland".into())
    }

    /// Refuse the window command `name`, which is not built yet.
    pub fn refuse(&mut self, name: &str) -> String {
        let e = format!("own windows: {name} is not built yet");
        if self.refused.insert(name.into()) {
            self.events.push(WindowEvent::Report(e.clone()));
        }
        e
    }

    /// Every monitor, the likely primary first.
    pub fn displays(&mut self) -> Result<Vec<DisplayInfo>, String> {
        self.initialize_video()?;
        Ok(self.link.as_ref().map(Link::displays).unwrap_or_default())
    }

    /// The primary monitor's logical size and its refresh rate in hertz.
    pub fn display(&mut self) -> Result<(i32, i32, i32), String> {
        let v = self.displays()?;
        let d = v.first().ok_or("own windows: the compositor has no monitor")?;
        Ok((d.w, d.h, (f64::from(d.refresh_mhz) / 1000.0).round() as i32))
    }

    /// The connection, made when there is none.
    fn link(&mut self) -> Result<&mut Link, String> {
        self.initialize_video()?;
        self.link.as_mut().ok_or_else(|| "own windows: not connected".into())
    }

    /// The app id of the windows shown from now on.
    pub fn set_identity(&mut self, app_id: &str) -> Result<(), String> {
        self.link()?.state.windows.app_id = app_id.replace('\0', "");
        Ok(())
    }

    /// A hidden window of `width` by `height` logical units. Its buffer is in
    /// the output's pixels with `high_density`, else in logical units, which
    /// the compositor scales (D340). It has an alpha channel when it is
    /// `transparent` (D443).
    pub fn create_window(
        &mut self,
        id: u64,
        title: &str,
        width: i32,
        height: i32,
        high_density: bool,
        transparent: bool,
    ) -> Result<(), String> {
        let link = self.link()?;
        let (size, outputs) = ((width, height), link.state.displays());
        link.state.windows.create(id, title, size, high_density, transparent, &outputs, &link.queue.handle())
    }

    /// A hidden popup of window `parent`: a menu, a list or a tooltip, at `r`
    /// (x, y, width, height) from the parent's corner in its logical units
    /// (D370, D386).
    pub fn create_popup(
        &mut self,
        id: u64,
        parent: u64,
        r: (i32, i32, i32, i32),
        tooltip: bool,
        high_density: bool,
    ) -> Result<(), String> {
        self.link()?.state.windows.shown(parent)?;
        self.create_window(id, "", r.2, r.3, high_density, false)?;
        let link = self.link()?;
        link.state.windows.set_popup(id, parent, (r.0, r.1), tooltip, &link.queue.handle())
    }

    /// Show or hide window `id`. A show ends with the compositor's first
    /// configure, so its size is among the events then. The popups go and come
    /// with their parent. One that is to `activate`, and is no popup, asks to be raised; the
    /// first of those has the token of who started the program (D367).
    pub fn show_window(&mut self, id: u64, show: bool, activate: bool) -> Result<(), String> {
        if !self.link()?.state.windows.want(id, show)? && show {
            return Ok(());
        }
        if !show {
            for popup in self.link()?.state.windows.popups(id, false) {
                self.map_window(popup, false)?;
            }
        }
        let windows = &self.link()?.state.windows;
        let raise = show && activate && !windows.shown(id)? && windows.keyboard_of(id) == id;
        self.map_window(id, show)?;
        if raise {
            match crate::hostenv::take(activation::TOKEN) {
                Some(token) => {
                    let State { activation, windows, .. } = &self.link()?.state;
                    activation.activate(token, windows.surface(id)?);
                }
                None => self.raise_window(id)?,
            }
        }
        if show {
            for popup in self.link()?.state.windows.popups(id, true) {
                self.show_window(popup, true, false)?;
            }
        }
        Ok(())
    }

    fn map_window(&mut self, id: u64, show: bool) -> Result<(), String> {
        if self.link()?.state.windows.shown(id)? == show {
            return Ok(());
        }
        if show {
            self.shm.reset(id);
        } else {
            self.shm.hide(id);
        }
        frame_pace::visibility(id, show);
        let link = self.link()?;
        let qh = link.queue.handle();
        // The driver's presents of it wait meanwhile (D1089).
        let _changing = present_gate::changing(id);
        let r = if show {
            link.state.windows.run(id, &qh, toplevel::Toplevel::show)?;
            link.wait_configured(id)
        } else {
            link.state.windows.run(id, &qh, toplevel::Toplevel::hide)?;
            link.dispatch()
        };
        r.map_err(|e| self.lost(e))
    }

    /// Ask the compositor to raise window `id` and give it the keyboard (D367).
    /// It may refuse without telling, and otherwise the focus comes.
    pub fn raise_window(&mut self, id: u64) -> Result<(), String> {
        self.ask(id, true)
    }

    /// Ask for the user's attention for window `id` (D367).
    pub fn flash_window(&mut self, id: u64) -> Result<(), String> {
        self.ask(id, false)
    }

    /// `offer` has named a missing protocol.
    fn ask(&mut self, id: u64, raise: bool) -> Result<(), String> {
        let link = self.link()?;
        let State { activation, windows, seats, .. } = &mut link.state;
        windows.surface(id)?;
        let (from, press) = seats.last();
        let from = from.and_then(|id| windows.surface(id).ok());
        activation.ask(id, from, press.filter(|_| raise), &link.queue.handle());
        Ok(())
    }

    /// Size window `id`, in logical units.
    pub fn set_size(&mut self, id: u64, width: i32, height: i32) -> Result<(), String> {
        let link = self.link()?;
        let qh = link.queue.handle();
        link.state.windows.run(id, &qh, |top, out| top.resize((width, height), out))
    }

    pub fn set_title(&mut self, id: u64, title: &str) -> Result<(), String> {
        let link = self.link()?;
        link.state.windows.set_title(id, title, &link.queue.handle())
    }

    /// The compositor's title bar and border for window `id`, or none (D824).
    pub fn set_bordered(&mut self, id: u64, on: bool) -> Result<(), String> {
        let link = self.link()?;
        link.state.windows.set_decorated(id, on, &link.queue.handle())
    }

    /// Draw all of window `id` with `alpha`, 255 being opaque (D443).
    pub fn set_opacity(&mut self, id: u64, alpha: u8) -> Result<(), String> {
        let link = self.link()?;
        // The driver commits the same surface (D1089).
        let _changing = present_gate::changing(id);
        link.state.windows.set_alpha(id, alpha, &link.queue.handle())
    }

    /// Window `id`'s icon (D375): `images` of width, height and ARGB pixels
    /// (top-down, 0xAARRGGBB), of different sizes.
    pub fn set_window_icon(&mut self, id: u64, images: &[(i32, i32, Vec<u8>)]) -> Result<(), String> {
        let link = self.link()?;
        let _changing = present_gate::changing(id);
        let State { windows, cursors, .. } = &mut link.state;
        let qh = link.queue.handle();
        windows.set_icon(id, || cursors.icon(images, &qh), &qh)
    }

    /// Let the screen saver run, or hold it off while a window of the
    /// program's can be seen (D436). Before there is a connection the choice is
    /// kept.
    pub fn set_screen_saver(&mut self, allow: bool) -> Result<(), String> {
        self.awake = !allow;
        match &mut self.link {
            Some(link) => link.state.windows.set_awake(!allow, &link.queue.handle()),
            None => Ok(()),
        }
    }

    /// Ask the compositor to minimize (1), maximize (2) or restore (0) window
    /// `id`.
    pub fn set_state(&mut self, id: u64, state: u32) -> Result<(), String> {
        let link = self.link()?;
        let qh = link.queue.handle();
        link.state.windows.run(id, &qh, |top, out| top.ask(state, out))
    }

    /// Fullscreen on or off for window `id`, on monitor `display` when it is
    /// not 0 (D824). With `mode`, the size of a display mode the program set
    /// there, the window has that size and the compositor scales it to the
    /// monitor (D1205).
    pub fn set_fullscreen(&mut self, id: u64, on: bool, display: u32, mode: Option<(i32, i32)>) -> Result<(), String> {
        let link = self.link()?;
        let qh = link.queue.handle();
        let output = link.state.outputs.proxy(display).map(|o| (display, o));
        link.state.windows.set_fullscreen(id, on, output, mode, &qh)
    }

    /// Where window `id` is: its display, the scale in thousandths, its
    /// logical and its pixel size, and its state (1 minimized, 2 maximized, 4
    /// fullscreen).
    pub fn window_place(&mut self, id: u64) -> Result<[i32; 7], String> {
        let link = self.link()?;
        let (output, scale, (w, h), (pw, ph), state) = link.state.windows.place(id)?;
        let display = output.or_else(|| link.displays().first().map(|d| d.id)).unwrap_or(0);
        Ok([display as i32, scale as i32, w, h, pw, ph, state as i32])
    }

    /// Show the program's cursor `key`, making it at its first use: the
    /// desktop's `system` one, or an image of `width` by `height` ARGB pixels
    /// (top-down, 0xAARRGGBB) with its hot spot. That image also stands in for
    /// a `system` cursor that the desktop does not have.
    pub fn set_cursor(
        &mut self,
        key: u64,
        system: Option<CursorShape>,
        width: i32,
        height: i32,
        hot: (i32, i32),
        argb: &[u8],
    ) -> Result<(), String> {
        let link = self.link()?;
        link.state.cursors.set(key, system, (width, height), hot, argb, &link.queue.handle())?;
        link.cursor_changed();
        Ok(())
    }

    /// Show or hide the cursor over the program's windows (ShowCursor's count,
    /// D369).
    pub fn show_cursor(&mut self, show: bool) -> Result<(), String> {
        let link = self.link()?;
        link.state.cursors.show(show);
        link.cursor_changed();
        Ok(())
    }

    /// Move the mouse to (`x`, `y`) of window `id`, its logical units in fixed
    /// point, when it is in that window (D432).
    pub fn warp_mouse(&mut self, id: u64, x: i32, y: i32) -> Result<(), String> {
        let link = self.link()?;
        let State { seats, windows, .. } = &mut link.state;
        seats.warp(id, (x, y), windows, &link.queue.handle())
    }

    /// Hold the mouse in `rect` (x, y, width, height in window `id`'s logical
    /// units) while the window has the keyboard, or let it go (D432).
    pub fn mouse_rect(&mut self, id: u64, rect: Option<(i32, i32, i32, i32)>) -> Result<(), String> {
        let link = self.link()?;
        let State { seats, windows, .. } = &mut link.state;
        seats.set_rect(id, rect.filter(|r| r.2 > 0 && r.3 > 0), windows, &link.queue.handle())
    }

    /// Relative mode for window `id`: while it has the keyboard the mouse is
    /// hidden and stands still, and its motion comes without the desktop's
    /// acceleration (D432).
    pub fn relative_mouse(&mut self, id: u64, on: bool) -> Result<(), String> {
        let link = self.link()?;
        let State { seats, windows, cursors, .. } = &mut link.state;
        seats.set_relative(id, on, windows, &link.queue.handle())?;
        cursors.set_relative(id, on);
        link.cursor_changed();
        Ok(())
    }

    /// Offer other programs what this one copied, with these MIME types
    /// (D368). A window of the program's has to have the keyboard (D403).
    pub fn offer_clipboard(&mut self, mimes: &[String]) -> Result<(), String> {
        let link = self.link()?;
        let by = link.state.seats.keyed().ok_or("own windows: no window has the keyboard")?;
        link.state.clipboard.offer(mimes, by, &link.queue.handle())
    }

    /// Ask for what another program copied as `mime` (D368). It may answer
    /// late or never, so another thread waits for it.
    pub fn read_clipboard(&mut self, mime: &str) -> Result<Reading, String> {
        let link = self.link()?;
        let seat = link.state.seats.keyed().map(|(seat, _)| seat);
        let pipe = link.state.clipboard.ask(mime, seat)?;
        link.dispatch().map_err(|e| self.lost(e))?;
        Ok(Reading(pipe))
    }

    /// Input methods write in window `id` while it has the keyboard, or no more
    /// (D410). Without the protocol there are none, which `offer` has named.
    pub fn text_input(&mut self, id: u64, on: bool) -> Result<(), String> {
        let link = self.link()?;
        link.state.methods.want(id, on);
        link.settle_methods();
        Ok(())
    }

    /// The place of the text in window `id`, which an input method's own
    /// window must not cover: x, y, width and height in its logical units.
    pub fn text_area(&mut self, id: u64, area: (i32, i32, i32, i32)) -> Result<(), String> {
        let link = self.link()?;
        link.state.methods.place(id, area);
        link.settle_methods();
        Ok(())
    }

    /// Drop the input method's composition in window `id` (D418).
    pub fn clear_composition(&mut self, id: u64) -> Result<(), String> {
        let link = self.link()?;
        link.state.methods.clear(id, &link.conn, &link.queue.handle());
        Ok(())
    }

    /// The program destroyed its cursor `key`.
    pub fn free_cursor(&mut self, key: u64) {
        if let Some(link) = &mut self.link
            && link.state.cursors.free(key)
        {
            link.cursor_changed();
        }
    }

    /// Destroy window `id`. One that a Vulkan surface holds is hidden now and
    /// goes at its release: the driver uses its surface until then (D761).
    pub fn destroy_window(&mut self, id: u64) {
        if self.wsi.contains(&id) {
            let _ = self.show_window(id, false, false);
            self.wsi_doomed.insert(id);
            return;
        }
        for popup in self.link.as_ref().map(|l| l.state.windows.popups(id, false)).unwrap_or_default() {
            self.destroy_window(popup);
        }
        // The presenter lets go of the surface before it is destroyed (D1031).
        if let Some(m) = self.shm.forget(id) {
            self.events.push(WindowEvent::Error(id, m));
        }
        if let Some(link) = &mut self.link {
            let _changing = present_gate::changing(id);
            link.state.seats.forget(id, &mut link.state.windows.events);
            link.state.methods.forget(id);
            link.state.activation.forget(id);
            link.state.windows.destroy(id, &link.queue.handle());
        }
    }

    /// The refresh rate of window `id`'s monitor, in thousandths of a hertz; 0
    /// when it is not known.
    fn refresh_of(&self, id: u64) -> u32 {
        let Some(link) = &self.link else { return 0 };
        let on = link.state.windows.place(id).ok().and_then(|p| p.0);
        let displays = link.displays();
        displays.iter().find(|d| Some(d.id) == on).or(displays.first()).map_or(0, |d| d.refresh_mhz)
    }

    /// Give window `id` to a Vulkan surface: what
    /// [`crate::sdl::Owner::wsi_acquire`] does (D754 "Acquire").
    pub fn wsi_acquire(&mut self, id: u64) -> Result<WsiWindow, String> {
        let link = self.link()?;
        let display = link.conn.backend().display_ptr() as u64;
        let surface = link.state.windows.surface(id)?.id().as_ptr() as u64;
        let hidden = !link.state.windows.shown(id)?;
        if self.wsi_doomed.contains(&id) {
            return Err("the window is being destroyed".into());
        }
        if display == 0 || surface == 0 {
            return Err("the window has no Wayland surface".into());
        }
        let (size, refresh) = (self.wsi_size_of(id)?, self.refresh_of(id));
        self.lent = true;
        self.wsi.insert(id);
        self.shm.suspend(id);
        // SAFETY: the link's live display and window `id`'s live surface.
        // `wsi_release` closes the pacing before the surface is destroyed,
        // which waits for it (D761), and `disconnect` before the link goes.
        unsafe { frame_pace::open(id, display, surface, hidden, refresh) };
        Ok(WsiWindow { display, surface, size })
    }

    /// Window `id`'s size and scale as a Vulkan surface sees them (D754).
    pub fn wsi_size_of(&mut self, id: u64) -> Result<WsiSize, String> {
        let (_, scale_milli, _, (width, height), state) = self.link()?.state.windows.place(id)?;
        Ok(WsiSize { width: width as u32, height: height as u32, scale_milli, minimized: state & 1 != 0 })
    }

    /// Give window `id` back to GDI (D754 "Release"); with `destroy`, or when
    /// its destruction waited for this, it goes now.
    pub fn wsi_release(&mut self, id: u64, destroy: bool) {
        self.wsi.remove(&id);
        frame_pace::close(id);
        if self.wsi_doomed.remove(&id) || destroy {
            self.destroy_window(id);
        } else {
            self.shm.resume(id);
        }
    }

    /// The connection's `wl_display`, for Vulkan's presentation support.
    pub fn wayland_display(&mut self) -> Result<u64, String> {
        let display = self.link()?.conn.backend().display_ptr() as u64;
        self.lent = true;
        Ok(display)
    }

    /// Show rectangle `r` of a frame on window `id`: what
    /// [`crate::sdl::Owner::present`] does, on a window of our own.
    #[allow(clippy::too_many_arguments)]
    pub fn present(
        &mut self,
        id: u64,
        width: u32,
        height: u32,
        pixels: &[u8],
        r: [i32; 4],
        fit: bool,
        alpha: bool,
    ) -> Result<Presented, String> {
        let Some(link) = &mut self.link else { return Ok(Presented::Skipped) };
        let Some(target) = link.state.windows.target(id)? else { return Ok(Presented::Skipped) };
        let display = NonNull::new(link.conn.backend().display_ptr().cast()).ok_or("own windows: no wl_display")?;
        let surface = shm_present::Surface {
            ptr: NonNull::new(target.surface.id().as_ptr().cast()).ok_or("own windows: the window has no surface")?,
            width: target.size.0,
            height: target.size.1,
            transparent: target.transparent,
        };
        let source = shm_present::copy::Source { pixels, width, height };
        let frame = shm_present::Frame { source, dirty: r, fit, alpha };
        let first = self.shm.wire().is_none();
        let now = Instant::now();
        // SAFETY: the link's live display; the presenter is torn down before
        // the link goes (`disconnect`).
        let open = || unsafe { shm_present::wayland::Wayland::open(display) };
        // SAFETY: window `id`'s live surface on that display; `destroy_window`
        // forgets the window before it destroys the surface, and `disconnect`
        // tears the presenter down before the link goes.
        let shown = unsafe { self.shm.present(id, open, surface, frame, now) };
        if let (true, Some(reader), Some(wire)) = (first, &self.reader, self.shm.wire()) {
            reader.add(wire.connection());
        }
        let shown = shown?;
        if shown == Presented::Shown {
            link.state.windows.committed(id, now);
        }
        Ok(shown)
    }

    /// Window `id`'s last commit is not drawn yet (D1034).
    pub fn waiting(&mut self, id: u64) -> bool {
        self.shm.waiting(id, Instant::now())
    }

    pub fn pump(&mut self) {
        let Some(link) = &mut self.link else { return };
        if let Err(e) = link.dispatch() {
            self.lost(e);
            return;
        }
        let now = Instant::now();
        // After what has come: a key that went up repeats no more.
        let State { seats, cursors, windows, .. } = &mut link.state;
        seats.tick(now, cursors, windows, &link.queue.handle());
        link.settle_methods();
        let changed = link.state.outputs.take_changed();
        if changed {
            let displays = link.displays();
            link.state.windows.outputs_changed(&displays);
            self.events.push(WindowEvent::Displays(displays));
        }
        // A broken connection is reported by the next present.
        let _ = self.shm.dispatch();
        if let Some(reader) = &self.reader {
            reader.ran();
        }
        link.state.windows.dispatch_bars();
        let qh = link.queue.handle();
        link.state.windows.frames(&qh, now, |id| self.shm.waiting(id, now));
        if changed {
            for &id in &self.wsi {
                frame_pace::refresh(id, self.refresh_of(id));
            }
        }
    }

    /// Send what is queued, before the owner sleeps: how long it may, while
    /// presents of the windows `deferred` wait. Until it is woken for `None`.
    pub fn rest(&mut self, deferred: &std::collections::BTreeSet<u64>) -> Option<Duration> {
        let link = self.link.as_ref()?;
        let sent = match link.flush() {
            Ok(sent) => sent,
            // The next pump finds it too, and tells.
            Err(_) => return Some(Duration::ZERO),
        };
        let now = Instant::now();
        let presents = deferred.iter().filter_map(|&id| self.shm.wait_ends(id)).min();
        let again = (!sent).then(|| now + FULL);
        let due = [link.state.seats.due(now), link.state.windows.due(), presents, again];
        due.into_iter().flatten().min().map(|t| t.saturating_duration_since(now))
    }

    pub fn drain_window_events(&mut self) -> Vec<WindowEvent> {
        let windows = self.link.as_mut().map(|l| std::mem::take(&mut l.state.windows.events)).unwrap_or_default();
        for e in &windows {
            match e {
                // The next frame is whole and waits for nothing (D1031,
                // D1034, D1089).
                WindowEvent::Exposed(id) => {
                    self.shm.reset(*id);
                    frame_pace::cancel(*id);
                }
                WindowEvent::Display(id, ..) => frame_pace::refresh(*id, self.refresh_of(*id)),
                _ => {}
            }
        }
        self.events.extend(windows);
        std::mem::take(&mut self.events)
    }

    /// The connection ended with error `e`: no window is possible any more.
    fn lost(&mut self, e: String) -> String {
        self.disconnect();
        self.events.push(WindowEvent::Report(e.clone()));
        self.failed = Some(e.clone());
        e
    }

    fn disconnect(&mut self) {
        // It uses the queues of the presenter and the link.
        self.reader = None;
        frame_pace::close_all();
        self.shm.teardown();
        let mut link = self.link.take();
        if let Some(link) = &mut link {
            link.state.windows.teardown();
        }
        if self.lent {
            // Memory only: the socket of a lost connection is of no use, and
            // at the shutdown the process ends.
            std::mem::forget(link);
        }
    }

    /// Hide every window and disconnect.
    pub fn shutdown(&mut self) {
        for id in self.link.as_ref().map(|l| l.state.windows.ids()).unwrap_or_default() {
            self.destroy_window(id);
        }
        if let Some(link) = &self.link {
            let _ = link.conn.flush();
        }
        self.disconnect();
        self.events.clear();
    }
}

impl Dispatch<wl_registry::WlRegistry, ()> for State {
    fn event(
        s: &mut Self,
        registry: &wl_registry::WlRegistry,
        event: wl_registry::Event,
        _: &(),
        _: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        match event {
            wl_registry::Event::Global { interface, .. } if s.without.split(',').any(|w| w == interface) => {}
            wl_registry::Event::Global { name, interface, version } => {
                let g = Global { name, interface, version };
                if s.started && g.interface == wl_output::WlOutput::interface().name {
                    s.add_output(registry, &g, qh);
                } else if s.started && g.interface == wl_seat::WlSeat::interface().name {
                    s.add_seat(registry, &g, qh);
                }
                s.globals.push(g);
            }
            wl_registry::Event::GlobalRemove { name } => {
                s.globals.retain(|g| g.name != name);
                if let Some(id) = s.outputs.remove(name) {
                    s.windows.output_gone(id);
                }
                s.clipboard.remove(name);
                s.methods.remove(name, &mut s.windows.events);
                s.seats.remove(name, &mut s.windows.events);
            }
            _ => {}
        }
    }
}

impl Dispatch<wl_output::WlOutput, u32> for State {
    fn event(
        s: &mut Self,
        _: &wl_output::WlOutput,
        event: wl_output::Event,
        &global: &u32,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        s.outputs.output_event(global, event);
    }
}

impl Dispatch<zxdg_output_v1::ZxdgOutputV1, u32> for State {
    fn event(
        s: &mut Self,
        _: &zxdg_output_v1::ZxdgOutputV1,
        event: zxdg_output_v1::Event,
        &global: &u32,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        s.outputs.logical_event(global, event);
    }
}

wayland_client::delegate_noop!(State: zxdg_output_manager_v1::ZxdgOutputManagerV1);

#[cfg(test)]
mod tests {
    use super::*;

    fn globals(names: &[&str]) -> Vec<Global> {
        names.iter().zip(1..).map(|(n, name)| Global { name, interface: n.to_string(), version: name }).collect()
    }

    #[test]
    fn what_is_missing_is_named() {
        let all = globals(&used().map(|u| u.interface));
        let (lines, usable) = offer(&all);
        assert_eq!((lines.len(), usable), (1, Ok(())), "{lines:?}");
        assert!(lines[0].starts_with("own windows: the compositor offers wl_compositor 1, xdg_wm_base 2,"));

        let (lines, usable) = offer(&all[..5]);
        assert_eq!((lines.len(), usable), (2, Ok(())), "nothing after wl_output is needed");
        assert!(lines[1].contains("zwp_text_input_manager_v3 (no input methods)"), "{}", lines[1]);
    }

    #[test]
    fn no_window_without_what_is_needed() {
        let (lines, usable) = offer(&globals(&["wl_compositor", "wl_shm", "wl_output", "wl_output", "wl_other"]));
        let e = "own windows: no window is possible: the compositor lacks xdg_wm_base, wl_seat";
        assert_eq!(usable, Err(e.into()));
        assert_eq!(lines[0], "own windows: the compositor offers wl_compositor 1, wl_shm 2, wl_output 4");
        assert_eq!(lines[2], e);
    }

    #[test]
    fn a_refused_command_is_reported_once() {
        let mut o = Owner::new();
        assert_eq!(o.refuse("Create"), "own windows: Create is not built yet");
        o.refuse("Create");
        assert_eq!(o.drain_window_events().len(), 1);
    }
}
