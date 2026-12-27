//! Layered windows, window regions and message filters (M9 Task 46,
//! D443): SetLayeredWindowAttributes and GetLayeredWindowAttributes,
//! SetWindowRgn, GetWindowRgn and GetWindowRgnBox, the hit test both
//! shape, and ChangeWindowMessageFilterEx.
//!
//! Window state is nt-layer's (`Window::layered`, `region`, `msg_filter`,
//! `native`); a top-level window's layering reaches the compositor as its
//! SDL window's opacity (wp_alpha_modifier_v1) and, for a window made with
//! an alpha channel, as its frame's [`Shape`]. Lock order as in `paint`:
//! `windows`, then `gdi`, then `frames`, then a frame.

use crate::paint::{RDW_ALLCHILDREN, RDW_ERASE, RDW_FRAME, RDW_INVALIDATE};
use crate::{Runtime, dispatch::lock, vm::Host};
use gdi::region::Region;
use guest_mem::{GuestMemoryExt, GuestPtr, field};
use nt_layer::windows::{LWA_ALPHA, LWA_COLORKEY, Layered, Surface, WS_EX_LAYERED};
use nt_types::abi::ChangeFilterStruct;
use nt_types::window::{self as op, LayeredAttributes, shape as sel};
use platform::video::{Command as Video, Picture, Shape};

type R = std::result::Result<u64, u32>;

const INVALID_HANDLE: u32 = 6;
const NOT_SUPPORTED: u32 = 50;
const INVALID_PARAMETER: u32 = 87;
const BAD_POINTER: u32 = 998;

/// ChangeWindowMessageFilterEx's actions and CHANGEFILTERSTRUCT's ExtStatus
/// values (Learn, ChangeWindowMessageFilterEx and CHANGEFILTERSTRUCT).
const MSGFLT_RESET: u32 = 0;
const MSGFLT_ALLOW: u32 = 1;
const MSGFLT_DISALLOW: u32 = 2;
const MSGFLTINFO_NONE: u32 = 0;
const MSGFLTINFO_ALREADYALLOWED_FORWND: u32 = 1;
const MSGFLTINFO_ALREADYDISALLOWED_FORWND: u32 = 2;

/// A COLORREF (0x00BBGGRR) as a frame pixel's colour (0x00RRGGBB).
pub(crate) fn rgb_of(colorref: u32) -> u32 {
    ((colorref & 0xFF) << 16) | (colorref & 0xFF00) | ((colorref >> 16) & 0xFF)
}

impl<H: Host> Runtime<H> {
    /// The [`op::SHAPE`] operation; `None` for another.
    pub(crate) fn shape_call(&self, operation: u32, a: [u64; 12]) -> Option<R> {
        if operation != op::SHAPE {
            return None;
        }
        let hwnd = a[1];
        Some(match a[0] {
            sel::LAYERED_SET => self.set_layered(hwnd, a[2] as u32, a[3] as u8, a[4] as u32),
            sel::LAYERED_GET => (|| {
                let l = {
                    let ui = lock(&self.windows);
                    let w = ui.windows.get(hwnd)?;
                    // Only after SetLayeredWindowAttributes (Learn); the
                    // error code is memory.
                    match w.layered {
                        // Nor for a window that UpdateLayeredWindow draws.
                        Some(l) if w.ex_style & WS_EX_LAYERED != 0 && w.surface.is_none() => l,
                        _ => return Err(INVALID_PARAMETER),
                    }
                };
                let attributes = LayeredAttributes { key: l.key, alpha: u32::from(l.alpha), flags: l.flags };
                self.mem.write_pod(GuestPtr::new(a[2]), &attributes).map_err(|_| BAD_POINTER)?;
                Ok(1)
            })(),
            sel::RGN_SET => self.set_region(hwnd, a[2], a[3] != 0),
            sel::RGN_GET => (|| {
                let r = lock(&self.windows).windows.get(hwnd)?.region.as_ref().map(|(r, _)| r.clone());
                // No window region: ERROR (Learn, GetWindowRgn).
                let Some(r) = r else { return Ok(gdi::region::ERROR as u64) };
                let kind = r.kind();
                if !lock(&self.gdi).set_region(a[2], r) {
                    return Ok(gdi::region::ERROR as u64);
                }
                Ok(kind as u64)
            })(),
            sel::RGN_BOX => (|| {
                let r = lock(&self.windows).windows.get(hwnd)?.region.as_ref().map(|(r, _)| r.clone());
                let Some(r) = r else { return Ok(gdi::region::ERROR as u64) };
                self.mem.write(a[2], &r.bounds().to_bytes()).map_err(|_| BAD_POINTER)?;
                Ok(r.kind() as u64)
            })(),
            sel::HIT => (|| {
                let keyed = |root: u64, x: i32, y: i32, key: u32| self.pixel_is(root, x, y, rgb_of(key));
                Ok(u64::from(lock(&self.windows).windows.hit_shape(hwnd, a[2] as i32, a[3] as i32, &keyed)?))
            })(),
            sel::MSG_FILTER => self.message_filter(hwnd, a[2] as u32, a[3] as u32, a[4]),
            sel::UPDATE => self.update_layered(&a[1..8]),
            _ => Err(INVALID_PARAMETER),
        })
    }

    /// UpdateLayeredWindow's host part (Learn, D1314). ERROR_INVALID_PARAMETER
    /// for a window that is not layered, and for one whose attributes came
    /// from SetLayeredWindowAttributes, until its WS_EX_LAYERED is set anew.
    fn update_layered(&self, a: &[u64]) -> R {
        let (hwnd, flags) = (a[0], a[4]);
        let was_hidden = {
            let mut ui = lock(&self.windows);
            let w = ui.windows.get_mut(hwnd)?;
            if w.ex_style & WS_EX_LAYERED == 0 || (w.layered.is_some() && w.surface.is_none()) {
                return Err(INVALID_PARAMETER);
            }
            if w.parent != 0 {
                drop(ui);
                self.limit("update-layered-child", "UpdateLayeredWindow does not draw a child window");
                return Err(NOT_SUPPORTED);
            }
            if flags & sel::UPDATE_CHECK != 0 {
                return Ok(1);
            }
            if a[1] != 0 {
                let g = lock(&self.gdi);
                let b = g.bitmap(a[1]).ok_or(INVALID_PARAMETER)?;
                let gdi::objects::Store::Owned(pixels) = &b.store else { return Err(INVALID_PARAMETER) };
                if b.pixel.bpp() != 32 {
                    return Err(INVALID_PARAMETER);
                }
                let key = (flags & sel::UPDATE_KEY != 0).then(|| rgb_of(a[2] as u32));
                let part = [a[5] as i32, (a[5] >> 32) as i32, a[6] as i32, (a[6] >> 32) as i32];
                let part = (flags & sel::UPDATE_PART != 0).then_some(part);
                let size = (b.layout.width, b.layout.height);
                w.surface =
                    Some(Surface::of(size, pixels, key, flags & sel::UPDATE_ALPHA != 0, part, w.surface.as_ref()));
            }
            let was = w.layered_hidden();
            if w.surface.is_some() {
                let alpha =
                    if flags & sel::UPDATE_CONSTANT != 0 { a[3] as u8 } else { w.layered.map_or(255, |l| l.alpha) };
                w.layered = Some(Layered { key: 0, alpha, flags: LWA_ALPHA });
            }
            was
        };
        self.layering_changed(hwnd, was_hidden);
        Ok(1)
    }

    /// Whether the pixel at (x, y) of window `root`'s frame is `rgb`
    /// (0x00RRGGBB).
    pub(crate) fn pixel_is(&self, root: u64, x: i32, y: i32, rgb: u32) -> bool {
        let Some(f) = lock(&self.frames).get(&root).cloned() else { return false };
        let f = lock(&f);
        if x < 0 || y < 0 || x as u32 >= f.width || y as u32 >= f.height {
            return false;
        }
        let i = (y as usize * f.width as usize + x as usize) * 4;
        f.pixels.get(i..i + 3).is_some_and(|p| u32::from_le_bytes([p[0], p[1], p[2], 0]) == rgb)
    }

    /// SetLayeredWindowAttributes (Learn): the window must have
    /// WS_EX_LAYERED (a child window too: minwine models Windows 10, and
    /// Windows 8 and later layer child windows); unknown flags and a window
    /// that is not layered are ERROR_INVALID_PARAMETER (memory).
    fn set_layered(&self, hwnd: u64, key: u32, alpha: u8, flags: u32) -> R {
        let was_hidden = {
            let mut ui = lock(&self.windows);
            let w = ui.windows.get_mut(hwnd)?;
            if flags & !(LWA_COLORKEY | LWA_ALPHA) != 0 || w.ex_style & WS_EX_LAYERED == 0 {
                return Err(INVALID_PARAMETER);
            }
            let was = w.layered_hidden();
            w.layered = Some(Layered { key, alpha, flags });
            w.surface = None;
            was
        };
        self.layering_changed(hwnd, was_hidden);
        Ok(1)
    }

    /// GWL_EXSTYLE changed WS_EX_LAYERED: layered state and its native
    /// effect follow (`was_hidden`: the window showed nothing before).
    pub(crate) fn layered_style_changed(&self, hwnd: u64, old_ex: u32, was_hidden: bool) {
        let new_ex = match lock(&self.windows).windows.get(hwnd) {
            Ok(w) => w.ex_style,
            Err(_) => return,
        };
        if (old_ex ^ new_ex) & WS_EX_LAYERED != 0 {
            self.layering_changed(hwnd, was_hidden);
        }
    }

    /// A window's layering changed: a top-level window's SDL window
    /// follows; a child is redrawn, and so is the part of its parent it
    /// now uncovers or covers.
    fn layering_changed(&self, hwnd: u64, was_hidden: bool) {
        let (parent, visible, hidden, partial, rect) = {
            let ui = lock(&self.windows);
            let Ok(w) = ui.windows.get(hwnd) else { return };
            let l = w.layered.filter(|_| w.ex_style & WS_EX_LAYERED != 0);
            let partial = l.is_some_and(|l| {
                l.flags & LWA_COLORKEY != 0 || (l.flags & LWA_ALPHA != 0 && l.alpha != 0 && l.alpha != 255)
            });
            let r = w.geo.rect;
            (w.parent, w.visible, w.layered_hidden(), partial, gdi::rect::Rect::new(r.left, r.top, r.right, r.bottom))
        };
        if parent == 0 {
            self.sync_native_shape(hwnd);
            return;
        }
        if partial {
            self.limit(
                "layered-child",
                "a layered child window's colour key or partial alpha is kept, answered and hit-tested, but its \
                 pixels are drawn opaque into its top-level window's frame",
            );
        }
        if !visible {
            return;
        }
        if !hidden {
            let _ = self.redraw_one(hwnd, None, RDW_INVALIDATE | RDW_ERASE | RDW_FRAME | RDW_ALLCHILDREN);
        }
        if hidden != was_hidden {
            let _ = self.redraw_one(parent, Some(&Region::from_rect(rect)), RDW_INVALIDATE | RDW_ERASE);
        }
    }

    /// A declared limit of minwine's own, logged once per process.
    fn limit(&self, row: &str, detail: &str) {
        if lock(&self.windows).input.note_restriction(row) {
            self.log(&format!("limit {row}: {detail}"));
        }
    }

    /// A show of `hwnd` waits while it is a layered window without
    /// attributes (Learn, "Layered Windows": it "will not become visible
    /// until the SetLayeredWindowAttributes or UpdateLayeredWindow function
    /// has been called"); true when this show is held. A hide ends a hold.
    pub(crate) fn hold_show(&self, hwnd: u64, visible: bool, activate: bool) -> bool {
        let mut ui = lock(&self.windows);
        let Ok(w) = ui.windows.get_mut(hwnd) else { return false };
        if !visible {
            w.native.held = None;
            return false;
        }
        if w.ex_style & WS_EX_LAYERED != 0 && w.layered.is_none() {
            w.native.held = Some(activate);
            return true;
        }
        false
    }

    /// A top-level window's layering and region to its SDL window (D443):
    /// the opacity through wp_alpha_modifier_v1, the colour key and region
    /// as its frame's alpha (an SDL window made with an alpha channel), and
    /// a show held for the attributes.
    pub(crate) fn sync_native_shape(&self, hwnd: u64) {
        let s = {
            let mut ui = lock(&self.windows);
            let Ok(w) = ui.windows.get(hwnd) else { return };
            if w.parent != 0 || (w.geo.popup_of != 0 && !w.geo.popup_live) {
                return;
            }
            let l = w.layered.filter(|_| w.ex_style & WS_EX_LAYERED != 0);
            let alpha = l.filter(|l| l.flags & LWA_ALPHA != 0).map_or(255, |l| l.alpha);
            let key = l.filter(|l| l.flags & LWA_COLORKEY != 0).map(|l| rgb_of(l.key));
            // The window region in frame coordinates: from the window's
            // top-left, which the frame (its native rectangle) is offset from.
            let surface = w.surface.clone().filter(|_| w.ex_style & WS_EX_LAYERED != 0);
            let picture = |at| surface.map(|s| Picture { at, width: s.width, height: s.height, argb: s.argb });
            let (decorated, region, picture) = match ui.windows.rect_in_root(hwnd) {
                Ok((_, r)) => {
                    let n = w.geo.native_rect();
                    let decorated = (r.left, r.top, r.width(), r.height()) != (n.left, n.top, n.width(), n.height());
                    let region = w.region.as_ref().map(|(rgn, _)| {
                        rgn.offset(r.left, r.top).rects().iter().map(|x| [x.left, x.top, x.right, x.bottom]).collect()
                    });
                    (decorated, region, picture((r.left, r.top)))
                }
                Err(_) => (false, None, None),
            };
            let through = w.mouse_through() && w.layered.is_some();
            let release = w.native.held.filter(|_| !(w.ex_style & WS_EX_LAYERED != 0 && w.layered.is_none()));
            let native = w.native;
            let visible = w.visible;
            let w = ui.windows.get_mut(hwnd).expect("checked");
            if release.is_some() {
                w.native.held = None;
            }
            (alpha, key, region, picture, decorated, through, release, native, visible)
        };
        let (alpha, key, region, picture, decorated, through, release, native, visible) = s;
        // The opacity, through the compositor's wp_alpha_modifier_v1.
        let mut refused = native.alpha_refused;
        if alpha != native.alpha {
            refused = !self.video(Video::Opacity { id: hwnd, alpha });
            if refused {
                self.restriction(
                    "layered-alpha",
                    "policy",
                    "the compositor took no window opacity (SDL_SetWindowOpacity needs wp_alpha_modifier_v1); \
                     a layered window made with WS_EX_LAYERED carries its alpha in its buffer, any other shows \
                     opaque",
                );
            }
            if let Ok(w) = lock(&self.windows).windows.get_mut(hwnd) {
                w.native.alpha = if refused { 255 } else { alpha };
                w.native.alpha_refused = refused && alpha != 255;
            }
        }
        let buffer_alpha = if refused && native.transparent { alpha } else { 255 };
        let shaped = key.is_some() || region.is_some();
        let drawn = picture.is_some();
        let shape = (drawn || (native.transparent && (shaped || buffer_alpha != 255))).then(|| Shape {
            key,
            region: region.clone(),
            alpha: buffer_alpha,
            picture,
        });
        if (shaped || drawn) && !native.transparent {
            self.restriction(
                "shape-opaque-window",
                "absent (SDL)",
                "a colour key, window region or picture given to a top-level window made without WS_EX_LAYERED is kept \
                 for drawing and hit testing, but its SDL window has no alpha channel (SDL_WINDOW_TRANSPARENT \
                 is fixed at creation), so the compositor shows those pixels",
            );
        }
        if shaped || drawn || through {
            self.restriction(
                "shape-input",
                "absent (SDL)",
                "pointer input over a top-level window's transparent pixels or outside its window region still \
                 reaches its surface (SDL 3.4.20 sets no Wayland input region); minwine takes it as no hit and \
                 drops it instead of passing it to what is beneath",
            );
        }
        if region.is_some() && decorated {
            self.restriction(
                "region-frame",
                "absent (protocol)",
                "a window region clips the window's drawing and hit testing but not the compositor's \
                 decorations around its client",
            );
        }
        // The frame's alpha, presented whole.
        if let Some(f) = lock(&self.frames).get(&hwnd).cloned() {
            let mut f = lock(&f);
            if f.shape != shape {
                f.shape = shape;
                f.mark_all();
            }
        }
        if let Some(c) = self.platform.get() {
            c.present(hwnd);
        }
        if let Some(activate) = release
            && visible
        {
            let _ = self.video(Video::Show { id: hwnd, visible: true, activate });
        }
    }

    /// SetWindowRgn's host part (Learn): the region, in window coordinates,
    /// is the system's from now on (the handle is deleted when another
    /// region replaces it or the window goes); with `redraw` a visible
    /// window is redrawn, and so is what it uncovers of its parent.
    fn set_region(&self, hwnd: u64, hrgn: u64, redraw: bool) -> R {
        let region = if hrgn == 0 {
            None
        } else {
            // A handle that is no region: ERROR_INVALID_HANDLE (memory).
            Some(lock(&self.gdi).region(hrgn).cloned().ok_or(INVALID_HANDLE)?)
        };
        let (old, before, after, visible, parent) = {
            let mut ui = lock(&self.windows);
            ui.windows.get(hwnd)?;
            let before = ui.windows.covered_in_parent(hwnd);
            let w = ui.windows.get_mut(hwnd)?;
            let old = w.region.take().map(|(_, h)| h);
            w.region = region.map(|r| (r, hrgn));
            let (visible, parent) = (w.visible, w.parent);
            (old, before, ui.windows.covered_in_parent(hwnd), visible, parent)
        };
        if let Some(h) = old.filter(|h| *h != hrgn) {
            let _ = lock(&self.gdi).delete_object(h);
        }
        if parent == 0 {
            self.sync_native_shape(hwnd);
        }
        if redraw && visible {
            let _ = self.redraw_one(hwnd, None, RDW_INVALIDATE | RDW_ERASE | RDW_FRAME | RDW_ALLCHILDREN);
            if let Some((p, b)) = before {
                let a = after.map_or_else(Region::new, |(_, a)| a);
                // Past the limit (D1310) all it covered is redrawn.
                let uncovered = b.subtract(&a).unwrap_or(b);
                if !uncovered.is_empty() {
                    let _ = self.redraw_one(p, Some(&uncovered), RDW_INVALIDATE | RDW_ERASE);
                }
            }
        }
        Ok(1)
    }

    /// ChangeWindowMessageFilterEx (Learn). minwine has no integrity levels:
    /// every process of the prefix runs at one level, so User Interface
    /// Privilege Isolation, which only blocks a lower level sending to a
    /// higher one, never blocks a message, and the filter changes no
    /// delivery. The window's list is kept so the function answers as
    /// Windows does for its own changes.
    fn message_filter(&self, hwnd: u64, message: u32, action: u32, cfs: u64) -> R {
        if cfs != 0 {
            // CHANGEFILTERSTRUCT's cbSize must be its size, 8 (Learn; the
            // error code is memory).
            let p = GuestPtr::<ChangeFilterStruct>::new(cfs);
            let size = self.mem.read_pod(field!(p, ChangeFilterStruct.cb_size)).map_err(|_| BAD_POINTER)?;
            if size != size_of::<ChangeFilterStruct>() as u32 {
                return Err(INVALID_PARAMETER);
            }
        }
        if action > MSGFLT_DISALLOW {
            return Err(INVALID_PARAMETER);
        }
        let status = {
            let mut ui = lock(&self.windows);
            let w = ui.windows.get_mut(hwnd)?;
            let entry = w.msg_filter.iter().position(|(m, _)| *m == message);
            match action {
                MSGFLT_RESET => {
                    w.msg_filter.clear();
                    MSGFLTINFO_NONE
                }
                MSGFLT_ALLOW => match entry {
                    Some(i) if w.msg_filter[i].1 => MSGFLTINFO_ALREADYALLOWED_FORWND,
                    Some(i) => {
                        w.msg_filter[i].1 = true;
                        MSGFLTINFO_NONE
                    }
                    None => {
                        w.msg_filter.push((message, true));
                        MSGFLTINFO_NONE
                    }
                },
                _ => match entry {
                    Some(i) if !w.msg_filter[i].1 => MSGFLTINFO_ALREADYDISALLOWED_FORWND,
                    Some(i) => {
                        w.msg_filter[i].1 = false;
                        MSGFLTINFO_NONE
                    }
                    None => {
                        w.msg_filter.push((message, false));
                        MSGFLTINFO_NONE
                    }
                },
            }
        };
        if cfs != 0 {
            // ExtStatus alone; cbSize stays the caller's.
            let p = GuestPtr::<ChangeFilterStruct>::new(cfs);
            self.mem.write_pod(field!(p, ChangeFilterStruct.ext_status), &status).map_err(|_| BAD_POINTER)?;
        }
        Ok(1)
    }

    /// The window region handles of windows that go: deleted with them.
    pub(crate) fn drop_region_handles(&self, handles: Vec<u64>) {
        if handles.is_empty() {
            return;
        }
        let mut g = lock(&self.gdi);
        for h in handles {
            let _ = g.delete_object(h);
        }
    }
}
