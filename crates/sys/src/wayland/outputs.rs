//! The monitors, from `wl_output` and `xdg-output`: what the compositor
//! sends is kept per output and becomes a [`DisplayInfo`] once it is whole.

use wayland_client::protocol::wl_output;
use wayland_client::{Proxy, WEnum};
use wayland_protocols::xdg::xdg_output::zv1::client::zxdg_output_v1;

use crate::window::DisplayInfo;

/// What the compositor says about one output.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Facts {
    /// The connector.
    name: String,
    description: String,
    model: String,
    /// `wl_output`'s place, in the compositor's space.
    at: (i32, i32),
    /// The current mode, as the monitor scans it out.
    mode: (i32, i32),
    refresh_mhz: u32,
    /// The picture is turned by 90 or 270 degrees.
    turned: bool,
    /// The whole-number scale; 0 before it is told, which means 1.
    scale: i32,
    /// `xdg-output`'s place and size, in logical units.
    logical_at: Option<(i32, i32)>,
    logical: Option<(i32, i32)>,
}

impl Facts {
    /// `without_viewports`: the compositor scales by whole numbers only.
    fn display(&self, id: u32, without_viewports: bool) -> DisplayInfo {
        let mut pixels = if self.turned { (self.mode.1, self.mode.0) } else { self.mode };
        let whole = self.scale.max(1);
        let by_whole = |(w, h): (i32, i32)| ((w / whole).max(1), (h / whole).max(1));
        let (size, scale) = match self.logical {
            // The compositor's space is in pixels: only the whole-number scale
            // makes this output's logical size.
            None => (by_whole(pixels), f64::from(whole)),
            Some(l) if l == pixels => (by_whole(l), f64::from(whole)),
            Some(l) if without_viewports => {
                pixels = (l.0 * whole, l.1 * whole);
                (l, f64::from(whole))
            }
            Some(l) => (l, f64::from(pixels.0) / f64::from(l.0)),
        };
        let (x, y) = self.logical_at.unwrap_or(self.at);
        DisplayInfo {
            id,
            name: if self.description.is_empty() { self.model.clone() } else { self.description.clone() },
            x,
            y,
            w: size.0,
            h: size.1,
            // Wayland has no notion of a work area.
            usable: [x, y, size.0, size.1],
            pixels,
            scale_milli: (scale * 1000.0).round().max(1.0) as u32,
            refresh_mhz: self.refresh_mhz,
            primary: false,
            compositor_primary: false,
        }
    }
}

#[derive(Debug)]
struct Output {
    /// The global's name in the registry.
    global: u32,
    /// The number the rest of minwine knows it by: never used again.
    id: u32,
    proxy: wl_output::WlOutput,
    logical: Option<zxdg_output_v1::ZxdgOutputV1>,
    /// As events come in, and as they were at the last `done`.
    coming: Facts,
    now: Option<Facts>,
}

impl Drop for Output {
    fn drop(&mut self) {
        if let Some(l) = &self.logical {
            l.destroy();
        }
        // A request since version 3; before it the proxy alone goes.
        if self.proxy.version() >= wl_output::REQ_RELEASE_SINCE {
            self.proxy.release();
        }
    }
}

/// Every output of the connection, in the order minwine lists them.
#[derive(Debug, Default)]
pub(super) struct Outputs {
    list: Vec<Output>,
    last_id: u32,
    changed: bool,
}

/// The version of `xdg-output` from which `wl_output.done` covers it.
const ONE_DONE: u32 = 3;

impl Outputs {
    pub(super) fn add(
        &mut self,
        global: u32,
        proxy: wl_output::WlOutput,
        logical: Option<zxdg_output_v1::ZxdgOutputV1>,
    ) {
        self.last_id += 1;
        let (id, coming) = (self.last_id, Facts::default());
        self.list.push(Output { global, id, proxy, logical, coming, now: None });
    }

    /// The output `global` was; `None` when it was none.
    pub(super) fn remove(&mut self, global: u32) -> Option<u32> {
        let i = self.list.iter().position(|o| o.global == global)?;
        let o = self.list.remove(i);
        self.changed |= o.now.is_some();
        Some(o.id)
    }

    /// The number of the output that an event names. `None` for one that is
    /// gone, which libwayland passes as null, and for an object of another
    /// queue ([`crate::sdl::output_order`] binds the outputs too).
    pub(super) fn id_of(&self, proxy: &wl_output::WlOutput) -> Option<u32> {
        self.list.iter().find(|o| o.proxy == *proxy).map(|o| o.id)
    }

    /// The output of number `id`, which a request may name.
    pub(super) fn proxy(&self, id: u32) -> Option<wl_output::WlOutput> {
        self.list.iter().find(|o| o.id == id).map(|o| o.proxy.clone())
    }

    /// Whether the monitors changed since the last call.
    pub(super) fn take_changed(&mut self) -> bool {
        std::mem::take(&mut self.changed)
    }

    /// Whether everything asked about has been answered.
    pub(super) fn known(&self) -> bool {
        self.list.iter().all(|o| o.now.is_some())
    }

    /// Put the outputs found at the start in their order: from the origin,
    /// then by place, the likely primary first. Those plugged in later stay
    /// behind them, so that a monitor does not change its number.
    pub(super) fn sort(&mut self) {
        let key = |o: &Output| {
            let f = o.now.clone().unwrap_or_default();
            let at = f.logical_at.unwrap_or(f.at);
            (at != (0, 0), at, f.name)
        };
        self.list.sort_by_key(key);
        let shown: Vec<_> = self.list.iter().filter_map(|o| o.now.as_ref()).map(|f| f.display(0, false)).collect();
        if self.known()
            && let Some(i) = likely_primary(&shown)
        {
            self.list[..=i].rotate_right(1);
        }
    }

    /// The monitors; the first is the primary as far as Wayland tells.
    pub(super) fn displays(&self, without_viewports: bool) -> Vec<DisplayInfo> {
        let mut v: Vec<_> =
            self.list.iter().filter_map(|o| Some(o.now.as_ref()?.display(o.id, without_viewports))).collect();
        if let Some(d) = v.first_mut() {
            d.primary = true;
        }
        v
    }

    fn of(&mut self, global: u32) -> Option<&mut Output> {
        self.list.iter_mut().find(|o| o.global == global)
    }

    /// The facts of `global` are whole when `done` says so and all that was
    /// asked has come.
    fn done(&mut self, global: u32) {
        let Some(o) = self.of(global) else { return };
        let whole = o.coming.mode != (0, 0) && (o.logical.is_none() || o.coming.logical.is_some());
        if whole && o.now.as_ref() != Some(&o.coming) {
            o.now = Some(o.coming.clone());
            self.changed = true;
        }
    }

    pub(super) fn output_event(&mut self, global: u32, event: wl_output::Event) {
        let Some(o) = self.of(global) else { return };
        let f = &mut o.coming;
        match event {
            wl_output::Event::Geometry { x, y, model, transform, .. } => {
                use wl_output::Transform as T;
                f.at = (x, y);
                f.model = model;
                f.turned = matches!(transform, WEnum::Value(T::_90 | T::_270 | T::Flipped90 | T::Flipped270));
            }
            wl_output::Event::Mode { flags: WEnum::Value(flags), width, height, refresh }
                if flags.contains(wl_output::Mode::Current) =>
            {
                f.mode = (width, height);
                f.refresh_mhz = refresh.max(0) as u32;
            }
            wl_output::Event::Scale { factor } => f.scale = factor,
            wl_output::Event::Name { name } => f.name = name,
            wl_output::Event::Description { description } => f.description = description,
            wl_output::Event::Done => return self.done(global),
            _ => {}
        }
        // Version 1 has no `done`.
        if o.proxy.version() < wl_output::EVT_DONE_SINCE {
            self.done(global);
        }
    }

    pub(super) fn logical_event(&mut self, global: u32, event: zxdg_output_v1::Event) {
        let Some(o) = self.of(global) else { return };
        let old = |since| o.proxy.version() < since;
        match event {
            zxdg_output_v1::Event::LogicalPosition { x, y } => o.coming.logical_at = Some((x, y)),
            zxdg_output_v1::Event::LogicalSize { width, height } if width > 0 && height > 0 => {
                o.coming.logical = Some((width, height));
            }
            // `wl_output` says both itself since version 4.
            zxdg_output_v1::Event::Name { name } if old(wl_output::EVT_NAME_SINCE) => o.coming.name = name,
            zxdg_output_v1::Event::Description { description } if old(wl_output::EVT_DESCRIPTION_SINCE) => {
                o.coming.description = description;
            }
            zxdg_output_v1::Event::Done if o.logical.as_ref().is_some_and(|l| l.version() < ONE_DONE) => {
                self.done(global);
            }
            _ => {}
        }
    }
}

/// The monitor most likely to be the primary, where the compositor names
/// none: a landscape one before a portrait one, then the larger, the faster
/// by more than 2 Hz, and the one with the smaller scale.
fn likely_primary(v: &[DisplayInfo]) -> Option<usize> {
    let landscape = |d: &DisplayInfo| d.pixels.0 >= d.pixels.1;
    let better = |d: &DisplayInfo, than: &DisplayInfo| {
        if landscape(d) != landscape(than) {
            return landscape(d);
        }
        if d.pixels != than.pixels {
            return d.pixels.0 > than.pixels.0 || d.pixels.1 > than.pixels.1;
        }
        match i64::from(d.refresh_mhz) - i64::from(than.refresh_mhz) {
            faster if faster.abs() > 2000 => faster > 0,
            _ => d.scale_milli < than.scale_milli,
        }
    };
    let mut best = 0;
    for i in 1..v.len() {
        if better(&v[i], &v[best]) {
            best = i;
        }
    }
    (!v.is_empty()).then_some(best)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn facts(mode: (i32, i32), scale: i32, logical: Option<(i32, i32)>) -> Facts {
        Facts { mode, scale, logical, model: "Model".into(), refresh_mhz: 60_000, ..Facts::default() }
    }

    /// Logical size, pixels and scale.
    fn sizes(f: &Facts, without_viewports: bool) -> ((i32, i32), (i32, i32), u32) {
        let d = f.display(1, without_viewports);
        ((d.w, d.h), d.pixels, d.scale_milli)
    }

    #[test]
    fn the_scale_is_what_the_logical_size_says() {
        let uhd = (3840, 2160);
        assert_eq!(sizes(&facts(uhd, 2, Some((2560, 1440))), false), ((2560, 1440), uhd, 1500));
        assert_eq!(sizes(&facts(uhd, 2, Some((1920, 1080))), false), ((1920, 1080), uhd, 2000));
        assert_eq!(sizes(&facts(uhd, 1, Some(uhd)), false), (uhd, uhd, 1000));
        // Pixels as the monitor has them, though the logical size is rounded.
        assert_eq!(sizes(&facts((1366, 768), 2, Some((1093, 614))), false), ((1093, 614), (1366, 768), 1250));
    }

    #[test]
    fn whole_numbers_where_nothing_better_is_known() {
        let uhd = (3840, 2160);
        assert_eq!(sizes(&facts(uhd, 2, None), false), ((1920, 1080), uhd, 2000), "no xdg-output");
        assert_eq!(sizes(&facts(uhd, 2, Some(uhd)), false), ((1920, 1080), uhd, 2000), "a space in pixels");
        assert_eq!(sizes(&facts(uhd, 0, None), false), (uhd, uhd, 1000), "a scale never told");
        // Without viewports a window's buffer is a whole multiple, which the
        // compositor then scales down.
        assert_eq!(sizes(&facts(uhd, 2, Some((2560, 1440))), true), ((2560, 1440), (5120, 2880), 2000));
    }

    #[test]
    fn a_turned_monitor_swaps_its_mode() {
        let f = Facts { turned: true, ..facts((1920, 1080), 1, Some((1080, 1920))) };
        assert_eq!(sizes(&f, false), ((1080, 1920), (1080, 1920), 1000));
    }

    #[test]
    fn the_place_and_the_name_come_from_the_better_source() {
        let mut f = Facts { at: (10, 20), ..facts((800, 600), 1, None) };
        let d = f.display(3, false);
        assert_eq!((d.id, d.name.as_str(), d.x, d.y), (3, "Model", 10, 20));
        (f.logical_at, f.description) = (Some((5, 6)), "Vendor Model (DP-1)".into());
        let d = f.display(3, false);
        assert_eq!((d.name.as_str(), d.x, d.y, d.usable), ("Vendor Model (DP-1)", 5, 6, [5, 6, 800, 600]));
    }

    #[test]
    fn the_likely_primary_is_the_large_fast_landscape_one() {
        let d = |mode, refresh_mhz, logical| Facts { refresh_mhz, ..facts(mode, 1, logical) }.display(1, false);
        let (hd, uhd) = ((1920, 1080), (3840, 2160));
        assert_eq!(likely_primary(&[]), None);
        assert_eq!(likely_primary(&[d((1080, 1920), 60_000, None), d(hd, 60_000, None)]), Some(1), "landscape");
        assert_eq!(likely_primary(&[d(uhd, 60_000, None), d(hd, 144_000, None)]), Some(0), "larger");
        assert_eq!(likely_primary(&[d(hd, 59_970, None), d(hd, 144_000, None)]), Some(1), "faster");
        assert_eq!(likely_primary(&[d(hd, 59_970, None), d(hd, 60_100, None)]), Some(0), "as good as the same");
        let scaled = d(uhd, 60_000, Some((2560, 1440)));
        assert_eq!(likely_primary(&[scaled, d(uhd, 60_000, None)]), Some(1), "the smaller scale");
    }
}
