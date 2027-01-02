//! Raising a window and asking for the user's attention (D367), over
//! `xdg-activation`. The compositor gives a token for each, and may do nothing
//! with it without saying so.

use std::collections::BTreeMap;

use wayland_client::protocol::{wl_registry, wl_seat, wl_surface};
use wayland_client::{Connection, Dispatch, Proxy, QueueHandle};
use wayland_protocols::xdg::activation::v1::client::{
    xdg_activation_token_v1::{self, XdgActivationTokenV1},
    xdg_activation_v1::XdgActivationV1,
};

use super::{Global, State};

/// The token of who started the program, which the first window it shows
/// uses.
pub(super) const TOKEN: &str = "XDG_ACTIVATION_TOKEN";

#[derive(Debug, Default)]
pub(super) struct Activation {
    manager: Option<XdgActivationV1>,
    /// The token that is on its way for each window. A new one takes its
    /// place.
    asked: BTreeMap<u64, XdgActivationTokenV1>,
}

impl Activation {
    pub(super) fn bind(&mut self, registry: &wl_registry::WlRegistry, globals: &[Global], qh: &QueueHandle<State>) {
        let manager = XdgActivationV1::interface().name;
        self.manager = globals.iter().find(|g| g.interface == manager).map(|g| registry.bind(g.name, 1, qh, ()));
    }

    /// Raise window `id`, for the user's last `press` and from the window
    /// `from` that they are in. Without a press a compositor takes it for a call
    /// for attention.
    pub(super) fn ask(
        &mut self,
        id: u64,
        from: Option<&wl_surface::WlSurface>,
        press: Option<(&wl_seat::WlSeat, u32)>,
        qh: &QueueHandle<State>,
    ) {
        let Some(m) = &self.manager else { return };
        let token = m.get_activation_token(qh, id);
        if let Some(from) = from {
            token.set_surface(from);
        }
        if let Some((seat, serial)) = press {
            token.set_serial(serial, seat);
        }
        token.commit();
        if let Some(old) = self.asked.insert(id, token) {
            old.destroy();
        }
    }

    /// Use `token` for `surface`.
    pub(super) fn activate(&self, token: String, surface: &wl_surface::WlSurface) {
        if let Some(m) = &self.manager {
            m.activate(token, surface);
        }
    }

    /// Window `id` is destroyed.
    pub(super) fn forget(&mut self, id: u64) {
        if let Some(t) = self.asked.remove(&id) {
            t.destroy();
        }
    }
}

impl Dispatch<XdgActivationTokenV1, u64> for State {
    fn event(
        s: &mut Self,
        proxy: &XdgActivationTokenV1,
        event: xdg_activation_token_v1::Event,
        &id: &u64,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let xdg_activation_token_v1::Event::Done { token } = event else { return };
        // One that another took the place of.
        if s.activation.asked.get(&id) != Some(proxy) {
            return;
        }
        s.activation.forget(id);
        if let Ok(surface) = s.windows.surface(id) {
            s.activation.activate(token, surface);
        }
    }
}

wayland_client::delegate_noop!(State: XdgActivationV1);
