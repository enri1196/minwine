//! Cursors, icons and the caret (M9 Task 26, D369) behind the private
//! window bridge. The objects are nt-layer's (`Desktop::cursors`); their
//! bitmaps reach GDI as new device bitmaps (GetIconInfo) and DrawIconEx
//! draws through GDI's blits.

use crate::{Runtime, dispatch::lock, vm::Host};
use guest_mem::{GuestMemoryExt, GuestPtr};
use nt_layer::cursors::{Image, Origin, from_planes, mono_stride};
use nt_types::abi::{IconInfo, Point};
use nt_types::window::{CaretRecord, cursor as sel};
use platform::video::{Command as Video, CursorShape};

/// The desktop's shape of a system cursor id (D369); IDC_UPARROW and
/// IDC_HELP have none and use their own images.
fn shape_of(id: u32) -> Option<CursorShape> {
    Some(match id {
        32512 => CursorShape::Arrow,
        32513 => CursorShape::Text,
        32514 => CursorShape::Wait,
        32515 => CursorShape::Crosshair,
        32650 => CursorShape::Progress,
        32642 => CursorShape::ResizeNwse,
        32643 => CursorShape::ResizeNesw,
        32644 => CursorShape::ResizeWe,
        32645 => CursorShape::ResizeNs,
        32646 => CursorShape::Move,
        32648 => CursorShape::NotAllowed,
        32649 => CursorShape::Hand,
        _ => return None,
    })
}

type R = std::result::Result<u64, u32>;

/// `ICONINFOEX`'s names, with their end (MAX_PATH units).
const ORIGIN_NAME: usize = 260;
const BAD_POINTER: u32 = 998;
const INVALID_PARAMETER: u32 = 87;
const NOT_SUPPORTED: u32 = 50;
const SRCAND: u32 = 0x0088_00C6;
const SRCINVERT: u32 = 0x0066_0046;
const SRCCOPY: u32 = 0x00CC_0020;
const DI_MASK: u64 = 1;
const DI_IMAGE: u64 = 2;
/// BLENDFUNCTION { AC_SRC_OVER, 0, 255, AC_SRC_ALPHA }.
const AC_SRC_ALPHA_OVER: u32 = 0x01FF_0000;

impl<H: Host> Runtime<H> {
    pub(crate) fn cursor_op(&self, a: [u64; 12]) -> R {
        let tid = self.tid();
        match a[0] {
            sel::SYSTEM => {
                let id = a[2];
                // A string name is no system resource (run r3 cur-load-bad-name).
                if id > 0xFFFF {
                    return Err(if a[1] != 0 { 1813 } else { 1814 });
                }
                Ok(lock(&self.windows).cursors.system(a[1] != 0, id as u32)?)
            }
            sel::INFO => {
                let img = lock(&self.windows).cursors.get(a[1])?.clone();
                let mut g = lock(&self.gdi);
                let mask = g.create_bitmap(img.width, img.mask_height(), 1, 1, Some(&img.mask))?;
                let color = match &img.color {
                    Some(c) => match g.create_bitmap(img.width, img.height, 1, 32, Some(c)) {
                        Ok(h) => h,
                        Err(e) => {
                            let _ = g.delete_object(mask);
                            return Err(e);
                        }
                    },
                    None => 0,
                };
                drop(g);
                let info = IconInfo {
                    icon: u32::from(img.icon),
                    x_hotspot: img.hot.0 as u32,
                    y_hotspot: img.hot.1 as u32,
                    _pad0: Default::default(),
                    mask,
                    color,
                };
                if self.mem.write_pod(GuestPtr::new(a[2]), &info).is_err() {
                    let mut g = lock(&self.gdi);
                    let _ = g.delete_object(mask);
                    if color != 0 {
                        let _ = g.delete_object(color);
                    }
                    return Err(BAD_POINTER);
                }
                Ok(1)
            }
            sel::ORIGIN if a[2] == 0 => {
                // An integer resource, or its name as far as GetIconInfoEx
                // tells it.
                let origin = if a[4] <= 0xFFFF {
                    Origin { module: a[3], id: a[4] as u16, name: Vec::new() }
                } else {
                    let name = nt_layer::windows::wide(&*self.mem, a[4])?;
                    let mut name: Vec<u16> = name.encode_utf16().collect();
                    name.truncate(ORIGIN_NAME - 1);
                    Origin { module: a[3], id: 0, name }
                };
                lock(&self.windows).cursors.set_origin(a[1], origin)?;
                Ok(1)
            }
            sel::ORIGIN => {
                let ui = lock(&self.windows);
                let origin = ui.cursors.origin(a[1])?.cloned();
                drop(ui);
                let system = origin.as_ref().is_some_and(|o| o.module == 0);
                let origin = origin.unwrap_or_default();
                if a[2] == 2 {
                    return Ok(u64::from(origin.id) | u64::from(system) << 32);
                }
                let mut units = origin.name;
                units.push(0);
                let bytes: Vec<u8> = units.iter().flat_map(|u| u.to_le_bytes()).collect();
                self.mem.write(a[3], &bytes).map_err(|_| BAD_POINTER)?;
                Ok(origin.module)
            }
            sel::REPLACE => {
                let to = lock(&self.windows).cursors.replace_system(a[1] as u32, a[2])?;
                self.video(Video::FreeCursor { key: to });
                self.video(Video::FreeCursor { key: a[2] });
                self.native_cursor();
                Ok(1)
            }
            sel::DESTROY => {
                let gone = lock(&self.windows).cursors.destroy(a[1])?;
                if gone && lock(&self.windows).cursors.get(a[1]).is_err() {
                    self.video(Video::FreeCursor { key: a[1] });
                }
                Ok(u64::from(gone))
            }
            sel::CREATE => {
                let (icon, hx, hy, w, h) = (a[1] != 0, a[2] as i32, a[3] as i32, a[4] as i32, a[5] as i32);
                if w <= 0 || h <= 0 || w > 256 || h > 256 {
                    return Err(INVALID_PARAMETER);
                }
                let n = mono_stride(w) * h as usize;
                let and = self.mem.read_vec(a[6], n).map_err(|_| BAD_POINTER)?;
                let xor = self.mem.read_vec(a[7], n).map_err(|_| BAD_POINTER)?;
                let img = from_planes(icon, (hx, hy), w, h, &and, &xor);
                Ok(lock(&self.windows).cursors.create(img, false)?)
            }
            sel::INDIRECT => self.icon_indirect(a[1]),
            sel::COPY => {
                let (h, cx, cy, shared) = (a[1], a[2] as i32, a[3] as i32, a[4] != 0);
                let mut ui = lock(&self.windows);
                let img = ui.cursors.get(h)?.clone();
                if shared && (cx <= 0 || cx == img.width) && (cy <= 0 || cy == img.height) {
                    return Ok(h);
                }
                Ok(ui.cursors.create(img.scaled(cx, cy), false)?)
            }
            sel::SET => {
                let (old, prev) = {
                    let mut ui = lock(&self.windows);
                    let old = ui.cursors.current;
                    (old, ui.cursors.set(a[1])?)
                };
                // A cursor destroyed while current went with this change.
                if old != 0 && old != a[1] && lock(&self.windows).cursors.get(old).is_err() {
                    self.video(Video::FreeCursor { key: old });
                }
                self.native_cursor();
                Ok(prev)
            }
            sel::GET => Ok(lock(&self.windows).cursors.current),
            sel::SHOW_COUNT => Ok(lock(&self.windows).cursors.show_count as i64 as u64),
            sel::SHOW => {
                let n = lock(&self.windows).cursors.show(a[1] != 0);
                self.native_cursor();
                Ok(n as i64 as u64)
            }
            sel::DRAW => self.draw_icon(a),
            sel::FROM_RESOURCE => {
                let (at, size, icon, cx, cy) = (a[1], a[2] as usize, a[3] != 0, a[4] as i32, a[5] as i32);
                let data = self.mem.read_vec(at, size.min(1 << 20)).map_err(|_| BAD_POINTER)?;
                // A DIB or a PNG image (D441); one that does not decode is
                // NULL.
                let Some(img) = nt_layer::cursors::from_resource(&data, icon) else { return Ok(0) };
                let img = img.scaled(cx, cy);
                Ok(lock(&self.windows).cursors.create(img, false)?)
            }
            sel::VALID => Ok(u64::from(lock(&self.windows).cursors.get(a[1]).is_ok())),
            sel::WINDOW_ICON => {
                let r = self.window_icon(a[1], a[2], a[3] != 0, a[4]);
                // WM_SETICON: the toplevel's icon for the compositor (D375).
                if a[3] != 0 && r.is_ok() {
                    self.sync_icon(a[1]);
                }
                r
            }
            sel::CARET_CREATE => {
                let mut ui = lock(&self.windows);
                let nt_layer::windows::Desktop { windows, input, .. } = &mut *ui;
                Ok(u64::from(input.create_caret(windows, tid, a[1], a[2], a[3] as i32, a[4] as i32)?.is_some()))
            }
            sel::CARET_DESTROY => {
                lock(&self.windows).input.destroy_caret(tid)?;
                Ok(1)
            }
            sel::CARET_SHOW => Ok(u64::from(lock(&self.windows).input.show_caret(tid, a[1], a[2] != 0)?.is_some())),
            sel::CARET_SET_POS => {
                lock(&self.windows).input.set_caret_pos(tid, a[1] as i32, a[2] as i32)?;
                Ok(1)
            }
            sel::CARET_INVERT => {
                let (mode, hwnd, record) = (a[1], a[2], a[3]);
                let (flip, current) = {
                    let mut ui = lock(&self.windows);
                    let flip = ui.input.caret_invert(tid, mode, hwnd);
                    (flip, ui.input.state(tid).caret)
                };
                let c = flip.or(current).unwrap_or_default();
                let w = if c.width > 0 { c.width } else { 1 };
                let r = CaretRecord {
                    hwnd: c.hwnd,
                    x: c.x as i64 as u64,
                    y: c.y as i64 as u64,
                    width: w as i64 as u64,
                    height: c.height as i64 as u64,
                };
                self.mem.write_pod(GuestPtr::new(record), &r).map_err(|_| BAD_POINTER)?;
                Ok(u64::from(flip.is_some()))
            }
            sel::BITMAP => {
                let (w, h, bits) = if a[1] == 0 {
                    nt_layer::cursors::system_bitmap(a[2] as u32).ok_or(1812u32)?
                } else {
                    let data = self.mem.read_vec(a[2], (a[3] as usize).min(64 << 20)).map_err(|_| BAD_POINTER)?;
                    nt_layer::cursors::decode_dib(&data).ok_or(NOT_SUPPORTED)?
                };
                lock(&self.gdi).create_bitmap(w, h, 1, 32, Some(&bits))
            }
            sel::CARET_GET_POS => {
                let (x, y) = lock(&self.windows).input.caret_pos(tid);
                self.mem.write_pod(GuestPtr::new(a[1]), &Point { x, y }).map_err(|_| BAD_POINTER)?;
                Ok(1)
            }
            _ => Err(INVALID_PARAMETER),
        }
    }

    /// Keep the native cursor in step with the logical one (D369): the
    /// current cursor while ShowCursor's count is 0 or more, none otherwise;
    /// a system cursor is the desktop theme's, the others their own image.
    fn native_cursor(&self) {
        let (cur, show, want, system, img) = {
            let ui = lock(&self.windows);
            let c = &ui.cursors;
            let show = c.show_count >= 0 && c.current != 0;
            let want = (c.current, show);
            if c.native == Some(want) {
                return;
            }
            let system = c.system_id(c.current).and_then(shape_of);
            (c.current, show, want, system, c.get(c.current).ok().cloned())
        };
        let ok = if !show {
            self.video(Video::ShowCursor { show: false })
        } else {
            let Some(img) = img else { return };
            // Of a system cursor too: a desktop may not have it.
            let argb = img.argb();
            let cmd = Video::Cursor { key: cur, system, width: img.width, height: img.height, hot: img.hot, argb };
            self.video(cmd) && self.video(Video::ShowCursor { show: true })
        };
        if ok {
            lock(&self.windows).cursors.native = Some(want);
        }
    }

    /// CreateIconIndirect: the bitmaps are copied (run r3
    /// icon-info-indirect-after-delete-bitmaps); a monochrome mask is
    /// required (icon-indirect-no-mask: 0, no error). A colour DIB section of
    /// 32 bits with alpha makes an alpha-blended icon (Learn, "Creating an
    /// alpha-blended cursor or icon"); a deeper mask is made monochrome,
    /// inferred: its white hides (D1623).
    fn icon_indirect(&self, at: u64) -> R {
        let i = self.mem.read_pod(GuestPtr::<IconInfo>::new(at)).map_err(|_| BAD_POINTER)?;
        let (icon, hx, hy, mask, color) = (i.icon != 0, i.x_hotspot as i32, i.y_hotspot as i32, i.mask, i.color);
        if mask == 0 {
            return Ok(0);
        }
        let g = lock(&self.gdi);
        let copied = |h: u64, mono: bool| {
            let bm = g.bitmap(h)?;
            let deep = bm.section.is_some() && bm.pixel.bpp() == 32;
            Some((bm.layout.width, bm.layout.height, deep, g.device_copy(&*self.mem, h, mono)?))
        };
        let (mw, mh, _, mbits) = copied(mask, true).ok_or(INVALID_PARAMETER)?;
        let img = if color != 0 {
            let (cw, ch, deep, cbits) = copied(color, false).ok_or(INVALID_PARAMETER)?;
            let alpha = deep && cbits.as_chunks::<4>().0.iter().any(|&[.., a]| a != 0);
            let (width, height) = (cw as i32, ch as i32);
            Image { icon, hot: (hx, hy), width, height, mask: mbits, color: Some(cbits), alpha }
        } else {
            let (width, height) = (mw as i32, mh as i32 / 2);
            Image { icon, hot: (hx, hy), width, height, mask: mbits, color: None, alpha: false }
        };
        drop(g);
        let hot = if icon { (img.width / 2, img.height / 2) } else { img.hot };
        lock(&self.windows).cursors.create(Image { hot, ..img }, false)
    }

    /// DrawIconEx (D369): the mask with SRCAND, then the image with
    /// SRCINVERT (a monochrome image's XOR plane, or its colour plane),
    /// stretched to `cx` by `cy` (0: the image's size). An image with
    /// alpha (D441) is blended instead, as GdiAlphaBlend with AC_SRC_ALPHA
    /// blends its premultiplied colour, the mask aside; DI_MASK alone
    /// still draws the mask.
    fn draw_icon(&self, a: [u64; 12]) -> R {
        let (hdc, x, y, h, flags) = (a[1], a[2] as i32, a[3] as i32, a[4], a[7]);
        let img = lock(&self.windows).cursors.get(h)?.clone();
        let cx = if a[5] as i32 > 0 { a[5] as i32 } else { img.width };
        let cy = if a[6] as i32 > 0 { a[6] as i32 } else { img.height };
        let flags = if flags & 3 == 0 { 3 } else { flags };
        let f = self.rt_frames();
        let tid = self.tid();
        let mut g = lock(&self.gdi);
        if !g.is_dc(hdc) {
            return Err(6);
        }
        let mdc = g.create_compatible_dc(hdc, tid)?;
        let mask = g.create_bitmap(img.width, img.mask_height(), 1, 1, Some(&img.mask))?;
        let blend = if flags & DI_IMAGE != 0 { img.premultiplied() } else { None };
        let color = match (&blend, &img.color) {
            (Some(c), _) | (None, Some(c)) => g.create_bitmap(img.width, img.height, 1, 32, Some(c))?,
            _ => 0,
        };
        let dst = (x, y, cx, cy);
        let mut r = Ok(());
        if blend.is_some() {
            if g.select(mdc, color).is_ok() {
                r = g.alpha_blend(&*self.mem, &f, hdc, dst, mdc, (0, 0, img.width, img.height), AC_SRC_ALPHA_OVER);
            }
        } else if g.select(mdc, mask).is_ok() {
            if flags & DI_MASK != 0 {
                let rop = if flags & DI_IMAGE != 0 { SRCAND } else { SRCCOPY };
                r = g.stretch_blt(&*self.mem, &f, hdc, dst, mdc, (0, 0, img.width, img.height), rop, true);
            }
            if r.is_ok() && flags & DI_IMAGE != 0 {
                if color != 0 {
                    let _ = g.select(mdc, color);
                    r = g.stretch_blt(&*self.mem, &f, hdc, dst, mdc, (0, 0, img.width, img.height), SRCINVERT, true);
                } else {
                    let src = (0, img.height, img.width, img.height);
                    r = g.stretch_blt(&*self.mem, &f, hdc, dst, mdc, src, SRCINVERT, true);
                }
            }
        }
        let _ = g.delete_dc(mdc);
        let _ = g.delete_object(mask);
        if color != 0 {
            let _ = g.delete_object(color);
        }
        r.map(|()| 1)
    }

    /// DefWindowProc's WM_SETICON and WM_GETICON (D369, run r3 icon-wm-*):
    /// a window's own big and small icons (not its class's); ICON_SMALL2
    /// answers the small icon, else one made from the big icon.
    fn window_icon(&self, hwnd: u64, which: u64, set: bool, value: u64) -> R {
        let mut ui = lock(&self.windows);
        let nt_layer::windows::Desktop { windows, cursors, .. } = &mut *ui;
        let w = windows.get_mut(hwnd)?;
        if set {
            if value != 0 && cursors.get(value).is_err() {
                return Err(6);
            }
            let old = if which == 1 {
                w.icon_made = 0;
                std::mem::replace(&mut w.icon_big, value)
            } else {
                std::mem::replace(&mut w.icon_small, value)
            };
            return Ok(old);
        }
        Ok(match which {
            1 => w.icon_big,
            0 => w.icon_small,
            _ if w.icon_small != 0 => w.icon_small,
            _ if w.icon_big != 0 => {
                if w.icon_made == 0
                    && let Ok(img) = cursors.get(w.icon_big)
                {
                    let small = img.scaled(16, 16);
                    w.icon_made = cursors.create(small, false).unwrap_or(0);
                }
                w.icon_made
            }
            _ => 0,
        })
    }
}
