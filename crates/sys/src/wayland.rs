//! minwine's own Wayland connection (`docs/plans/wayland-without-sdl.md`):
//! the owner of windows, input and cursors that takes SDL's place.
//!
//! It connects, reads what the compositor offers and names what is missing.
//! The windows follow; until then every window command is refused.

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
    activation::v1::client::xdg_activation_v1, decoration::zv1::client::zxdg_decoration_manager_v1,
    shell::client::xdg_wm_base, toplevel_icon::v1::client::xdg_toplevel_icon_manager_v1,
    xdg_output::zv1::client::zxdg_output_manager_v1,
};

use crate::window::WindowEvent;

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
        let conn = Connection::connect_to_env().map_err(|e| format!("own windows: no Wayland compositor: {e}"))?;
        let mut queue = conn.new_event_queue::<State>();
        let _registry = conn.display().get_registry(&queue.handle(), ());
        let mut state = State::default();
        queue.roundtrip(&mut state).map_err(|e| format!("own windows: the registry: {e}"))?;
        Ok(Link { conn, queue, state })
    }

    /// Send what is queued, read what has come and run it, without waiting.
    fn dispatch(&mut self) -> Result<(), String> {
        use wayland_client::backend::WaylandError;
        let blocked = |e: &WaylandError| matches!(e, WaylandError::Io(e) if e.kind() == std::io::ErrorKind::WouldBlock);
        let failed = |e: &dyn std::fmt::Display| format!("own windows: the connection to the compositor is lost: {e}");
        match self.conn.flush() {
            Err(e) if !blocked(&e) => return Err(failed(&e)),
            _ => {}
        }
        if let Some(read) = self.queue.prepare_read() {
            match read.read() {
                Err(e) if !blocked(&e) => return Err(failed(&e)),
                _ => {}
            }
        }
        self.queue.dispatch_pending(&mut self.state).map(|_| ()).map_err(|e| failed(&e))
    }
}

/// The owner of the connection and of everything made on it, on the
/// process's main thread.
#[derive(Debug, Default)]
pub struct Owner {
    link: Option<Link>,
    /// Why there is no connection any more, or no window: it stays so.
    failed: Option<String>,
    events: Vec<WindowEvent>,
    /// The commands refused so far: each is reported once.
    refused: std::collections::BTreeSet<String>,
}

impl Owner {
    /// Contacts no compositor yet.
    pub fn new() -> Owner {
        Owner::default()
    }

    /// Connect, the first time it is called.
    pub fn initialize_video(&mut self) -> Result<String, String> {
        if let Some(e) = &self.failed {
            return Err(e.clone());
        }
        if self.link.is_none() {
            let opened = Link::open().map_err(|e| (vec![e.clone()], e)).and_then(|link| {
                let (lines, usable) = offer(&link.state.globals);
                match usable {
                    Ok(()) => Ok((lines, link)),
                    Err(e) => Err((lines, e)),
                }
            });
            match opened {
                Ok((lines, link)) => {
                    self.events.extend(lines.into_iter().map(WindowEvent::Report));
                    self.link = Some(link);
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

    pub fn pump(&mut self) {
        let Some(link) = &mut self.link else { return };
        if let Err(e) = link.dispatch() {
            self.link = None;
            self.events.push(WindowEvent::Report(e.clone()));
            self.failed = Some(e);
        }
    }

    pub fn drain_window_events(&mut self) -> Vec<WindowEvent> {
        std::mem::take(&mut self.events)
    }

    /// Disconnect.
    pub fn shutdown(&mut self) {
        self.link = None;
        self.events.clear();
    }
}

impl Dispatch<wl_registry::WlRegistry, ()> for State {
    fn event(
        s: &mut Self,
        _: &wl_registry::WlRegistry,
        event: wl_registry::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            wl_registry::Event::Global { name, interface, version } => {
                s.globals.push(Global { name, interface, version });
            }
            wl_registry::Event::GlobalRemove { name } => s.globals.retain(|g| g.name != name),
            _ => {}
        }
    }
}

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
