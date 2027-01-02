//! What a window has only where the compositor takes it: an opacity (D443), an
//! icon of its own (D375), and that the screen saver waits while it is seen
//! (D436).

use wayland_client::protocol::{wl_registry, wl_surface};
use wayland_client::{Proxy, QueueHandle};
use wayland_protocols::wp::alpha_modifier::v1::client::{
    wp_alpha_modifier_surface_v1::WpAlphaModifierSurfaceV1, wp_alpha_modifier_v1::WpAlphaModifierV1,
};
use wayland_protocols::wp::idle_inhibit::zv1::client::{
    zwp_idle_inhibit_manager_v1::ZwpIdleInhibitManagerV1, zwp_idle_inhibitor_v1::ZwpIdleInhibitorV1,
};
use wayland_protocols::xdg::shell::client::xdg_toplevel::XdgToplevel;
use wayland_protocols::xdg::toplevel_icon::v1::client::{
    xdg_toplevel_icon_manager_v1::XdgToplevelIconManagerV1, xdg_toplevel_icon_v1::XdgToplevelIconV1,
};

use super::cursor::Picture;
use super::{Global, State};

/// The compositor's side.
#[derive(Debug, Default)]
pub(super) struct Managers {
    alpha: Option<WpAlphaModifierV1>,
    icons: Option<XdgToplevelIconManagerV1>,
    idle: Option<ZwpIdleInhibitManagerV1>,
}

/// An icon and its images, whose buffers must outlive it.
#[derive(Debug)]
struct Icon {
    icon: XdgToplevelIconV1,
    _images: Vec<Picture>,
}

impl Drop for Icon {
    fn drop(&mut self) {
        self.icon.destroy();
    }
}

/// A window's.
#[derive(Debug, Default)]
pub(super) struct Extras {
    alpha: Option<WpAlphaModifierSurfaceV1>,
    icon: Option<Icon>,
    awake: Option<ZwpIdleInhibitorV1>,
}

/// `alpha` (255 is opaque) as the protocol's factor, whose 1 is `u32::MAX`.
fn factor(alpha: u8) -> u32 {
    u32::from(alpha) * (u32::MAX / 255)
}

/// `argb` of `size` in the middle of a square, with nothing around it; the
/// square's edge.
pub(super) fn squared(size: (i32, i32), argb: &[u8]) -> Option<(i32, Vec<u8>)> {
    let (w, h) = (usize::try_from(size.0).ok()?, usize::try_from(size.1).ok()?);
    let edge = w.max(h);
    if w.min(h) == 0 || argb.len() < w.checked_mul(h)?.checked_mul(4)? {
        return None;
    }
    let mut out = vec![0; edge.checked_mul(edge)?.checked_mul(4)?];
    let (left, top) = ((edge - w) / 2, (edge - h) / 2);
    for (to, from) in out.chunks_exact_mut(edge * 4).skip(top).zip(argb.chunks_exact(w * 4)).take(h) {
        to[left * 4..(left + w) * 4].copy_from_slice(from);
    }
    Some((i32::try_from(edge).ok()?, out))
}

impl Managers {
    pub(super) fn bind(&mut self, registry: &wl_registry::WlRegistry, g: &Global, qh: &QueueHandle<State>) {
        if g.interface == WpAlphaModifierV1::interface().name {
            self.alpha = Some(registry.bind(g.name, 1, qh, ()));
        } else if g.interface == XdgToplevelIconManagerV1::interface().name {
            self.icons = Some(registry.bind(g.name, 1, qh, ()));
        } else if g.interface == ZwpIdleInhibitManagerV1::interface().name {
            self.idle = Some(registry.bind(g.name, 1, qh, ()));
        }
    }

    /// Whether the compositor takes icons.
    pub(super) fn takes_icons(&self) -> Result<(), String> {
        let missing = "own windows: no window icon: the compositor lacks xdg_toplevel_icon_v1";
        self.icons.as_ref().map(|_| ()).ok_or_else(|| missing.into())
    }

    /// Whether the compositor can keep the screen on.
    pub(super) fn holds_screen(&self) -> Result<(), String> {
        let missing =
            "own windows: the screen saver cannot be held off: the compositor lacks zwp_idle_inhibit_manager_v1";
        self.idle.as_ref().map(|_| ()).ok_or_else(|| missing.into())
    }
}

impl Extras {
    /// From `surface`'s next commit on the compositor draws it with `alpha`.
    pub(super) fn set_alpha(
        &mut self,
        by: &Managers,
        surface: &wl_surface::WlSurface,
        alpha: u8,
        qh: &QueueHandle<State>,
    ) -> Result<(), String> {
        let missing = "own windows: no window opacity: the compositor lacks wp_alpha_modifier_v1";
        let manager = by.alpha.as_ref().ok_or(missing)?;
        self.alpha.get_or_insert_with(|| manager.get_surface(surface, qh, ())).set_multiplier(factor(alpha));
        Ok(())
    }

    /// The window has the icon of `images`, which are square and of different
    /// sizes, from its next show on, or from [`Self::show_icon`].
    pub(super) fn set_icon(&mut self, by: &Managers, images: Vec<Picture>, qh: &QueueHandle<State>) {
        self.icon = by.icons.as_ref().map(|m| {
            let icon = m.create_icon(qh, ());
            for i in &images {
                // Windows has an image for each size, not for each scale.
                icon.add_buffer(i.buffer(), 1);
            }
            Icon { icon, _images: images }
        });
    }

    /// `toplevel` shows the icon from its surface's next commit on.
    pub(super) fn show_icon(&self, by: &Managers, toplevel: &XdgToplevel) {
        if let (Some(m), Some(i)) = (&by.icons, &self.icon) {
            m.set_icon(toplevel, Some(&i.icon));
        }
    }

    /// While `surface` can be seen, the screen stays on; or not.
    pub(super) fn set_awake(
        &mut self,
        by: &Managers,
        surface: &wl_surface::WlSurface,
        on: bool,
        qh: &QueueHandle<State>,
    ) {
        match &by.idle {
            Some(m) if on => {
                self.awake.get_or_insert_with(|| m.create_inhibitor(surface, qh, ()));
            }
            _ => {
                if let Some(i) = self.awake.take() {
                    i.destroy();
                }
            }
        }
    }

    /// Before the surface goes.
    pub(super) fn destroy(self) {
        if let Some(a) = &self.alpha {
            a.destroy();
        }
        if let Some(i) = &self.awake {
            i.destroy();
        }
    }
}

wayland_client::delegate_noop!(State: WpAlphaModifierV1);
wayland_client::delegate_noop!(State: WpAlphaModifierSurfaceV1);
// The sizes it likes: the program's are what they are.
wayland_client::delegate_noop!(State: ignore XdgToplevelIconManagerV1);
wayland_client::delegate_noop!(State: XdgToplevelIconV1);
wayland_client::delegate_noop!(State: ZwpIdleInhibitManagerV1);
wayland_client::delegate_noop!(State: ZwpIdleInhibitorV1);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opaque_is_the_whole_factor() {
        assert_eq!((factor(0), factor(255)), (0, u32::MAX));
        assert_eq!(factor(128), 0x8080_8080);
    }

    #[test]
    fn an_icon_is_a_square() {
        let px = |v: &[u8]| v.iter().flat_map(|&b| [b; 4]).collect::<Vec<u8>>();
        assert_eq!(squared((2, 2), &px(&[1, 2, 3, 4])), Some((2, px(&[1, 2, 3, 4]))));
        assert_eq!(squared((3, 1), &px(&[1, 2, 3])), Some((3, px(&[0, 0, 0, 1, 2, 3, 0, 0, 0]))));
        assert_eq!(squared((1, 2), &px(&[1, 2])), Some((2, px(&[1, 0, 2, 0]))));
        assert_eq!((squared((2, 2), &px(&[1])), squared((0, 4), &[]), squared((-1, 1), &[0; 4])), (None, None, None));
    }
}
