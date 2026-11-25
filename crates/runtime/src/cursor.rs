//! Cursors, icons and the caret (M9 Task 26, D369) behind the private
//! window bridge. The objects are nt-layer's (`Desktop::cursors`); their
//! bitmaps reach GDI as new device bitmaps (GetIconInfo) and DrawIconEx
//! draws through GDI's blits.

use crate::{Runtime, dispatch::lock, vm::Host};
use guest_mem::GuestMemoryExt;
use nt_layer::cursors::{Image, from_planes, mono_stride};
use nt_types::window::cursor as sel;
use platform::video::Command as Video;

/// The SDL system cursor of a system cursor id (D369); IDC_UPARROW and
/// IDC_HELP have none and use their own images.
fn sdl_system_cursor(id: u32) -> Option<i32> {
    // SDL_SystemCursor: DEFAULT 0, TEXT 1, WAIT 2, CROSSHAIR 3, PROGRESS 4,
    // NWSE 5, NESW 6, EW 7, NS 8, MOVE 9, NOT_ALLOWED 10, POINTER 11.
    Some(match id {
        32512 => 0,
        32513 => 1,
        32514 => 2,
        32515 => 3,
        32650 => 4,
        32642 => 5,
        32643 => 6,
        32644 => 7,
        32645 => 8,
        32646 => 9,
        32648 => 10,
        32649 => 11,
        _ => return None,
    })
}

type R = std::result::Result<u64, u32>;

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
                let mut b = [0u8; 32];
                b[..4].copy_from_slice(&u32::from(img.icon).to_le_bytes());
                b[4..8].copy_from_slice(&(img.hot.0 as u32).to_le_bytes());
                b[8..12].copy_from_slice(&(img.hot.1 as u32).to_le_bytes());
                b[16..24].copy_from_slice(&mask.to_le_bytes());
                b[24..32].copy_from_slice(&color.to_le_bytes());
                if self.mem.write(a[2], &b).is_err() {
                    let mut g = lock(&self.gdi);
                    let _ = g.delete_object(mask);
                    if color != 0 {
                        let _ = g.delete_object(color);
                    }
                    return Err(BAD_POINTER);
                }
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
                let v = [c.hwnd, c.x as i64 as u64, c.y as i64 as u64, w as i64 as u64, c.height as i64 as u64];
                let b: Vec<u8> = v.iter().flat_map(|x| x.to_le_bytes()).collect();
                self.mem.write(record, &b).map_err(|_| BAD_POINTER)?;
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
                let mut b = [0u8; 8];
                b[..4].copy_from_slice(&x.to_le_bytes());
                b[4..].copy_from_slice(&y.to_le_bytes());
                self.mem.write(a[1], &b).map_err(|_| BAD_POINTER)?;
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
            let system = c.system_id(c.current).and_then(sdl_system_cursor);
            (c.current, show, want, system, c.get(c.current).ok().cloned())
        };
        let ok = if !show {
            self.video(Video::ShowCursor { show: false })
        } else {
            let Some(img) = img else { return };
            let argb = if system.is_some() { Vec::new() } else { img.argb() };
            let cmd = Video::Cursor { key: cur, system, width: img.width, height: img.height, hot: img.hot, argb };
            self.video(cmd) && self.video(Video::ShowCursor { show: true })
        };
        if ok {
            lock(&self.windows).cursors.native = Some(want);
        }
    }

    /// CreateIconIndirect: the bitmaps are copied (run r3
    /// icon-info-indirect-after-delete-bitmaps); a monochrome mask is
    /// required (icon-indirect-no-mask: 0, no error).
    fn icon_indirect(&self, at: u64) -> R {
        let b = self.mem.read_vec(at, 32).map_err(|_| BAD_POINTER)?;
        let q = |i: usize| u64::from_le_bytes(b[i..i + 8].try_into().expect("8"));
        let d = |i: usize| u32::from_le_bytes(b[i..i + 4].try_into().expect("4"));
        let (icon, hx, hy, mask, color) = (d(0) != 0, d(4) as i32, d(8) as i32, q(16), q(24));
        if mask == 0 {
            return Ok(0);
        }
        let g = lock(&self.gdi);
        let owned = |h: u64| -> Option<(u32, u32, u32, Vec<u8>)> {
            let bm = g.bitmap(h)?;
            let gdi::objects::Store::Owned(data) = &bm.store else { return None };
            Some((bm.layout.width, bm.layout.height, bm.pixel.bpp(), data.clone()))
        };
        let (mw, mh, mbpp, mbits) = owned(mask).ok_or(INVALID_PARAMETER)?;
        if mbpp != 1 {
            return Err(NOT_SUPPORTED);
        }
        let img = if color != 0 {
            let (cw, ch, cbpp, cbits) = owned(color).ok_or(INVALID_PARAMETER)?;
            if cbpp != 32 {
                return Err(NOT_SUPPORTED);
            }
            let (width, height) = (cw as i32, ch as i32);
            Image { icon, hot: (hx, hy), width, height, mask: mbits, color: Some(cbits), alpha: false }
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
