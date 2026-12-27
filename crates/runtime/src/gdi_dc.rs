//! A DC's state, mapping and clipping, regions, pens and brushes, lines
//! and shapes, pixels, colour tables, alpha blending, palettes and the
//! display DC (D438), transparent blits and gradient fills (D737), and the
//! getters, arcs, region painting, flood fills and masked blits of D1139,
//! and the extents of D1200, behind the private window bridge: the logic is the `gdi` crate's; this
//! reads and writes the guest's structures.

use crate::{Runtime, dispatch::lock, vm::Host};
use gdi::objects::dc::{Extent, point, state};
use gdi::objects::shapes::{Close, Shape};
use gdi::rect::Rect;
use gdi::xform::Matrix;
use guest_mem::{GuestMemoryExt, GuestPtr, Plain, field};
use nt_types::abi::{GradientRect, GradientTriangle, LogPalette, PaletteEntry, Point, TriVertex, XForm};
use nt_types::window::{FreeBits, gdi_dc as sel, gdi_ext};

type R = std::result::Result<u64, u32>;

const BAD_POINTER: u32 = 998;
const INVALID_PARAMETER: u32 = 87;
const INSUFFICIENT_BUFFER: u32 = 122;
const INVALID_PRINTER_NAME: u32 = 1801;
/// The most points a Polyline, Polygon or DPtoLP takes at once.
const MAX_POINTS: u64 = 1 << 20;
/// Set in the value of the selectors whose answer may be 0.
const OK: u64 = sel::OK;
/// GetICMProfileW's answer: the profile Windows associates with a display
/// that has none of its own (D438).
const SRGB_PROFILE: &str = r"C:\Windows\system32\spool\drivers\color\sRGB Color Space Profile.icm";

fn i(v: u64) -> i32 {
    v as i32
}

impl<H: Host> Runtime<H> {
    pub(crate) fn read_points(&self, at: u64, count: u64) -> std::result::Result<Vec<(i32, i32)>, u32> {
        if count > MAX_POINTS {
            return Err(INVALID_PARAMETER);
        }
        if count == 0 {
            return Ok(Vec::new());
        }
        let b = self.mem.read_vec(at, Point::SIZE * count as usize).map_err(|_| BAD_POINTER)?;
        Ok(b.as_chunks::<{ Point::SIZE }>()
            .0
            .iter()
            .map(|c| {
                let p = Point::read_from(c).expect("a POINT's bytes");
                (p.x, p.y)
            })
            .collect())
    }

    pub(crate) fn write_points(&self, at: u64, pts: &[(i32, i32)]) -> std::result::Result<(), u32> {
        if pts.is_empty() {
            return Ok(());
        }
        let mut b = vec![0u8; Point::SIZE * pts.len()];
        for (c, &(x, y)) in b.as_chunks_mut::<{ Point::SIZE }>().0.iter_mut().zip(pts) {
            Point { x, y }.write_to(c);
        }
        self.mem.write(at, &b).map_err(|_| BAD_POINTER)
    }

    pub(crate) fn write_dc_point(&self, at: u64, p: (i32, i32)) -> std::result::Result<(), u32> {
        if at == 0 {
            return Ok(());
        }
        self.mem.write_pod(GuestPtr::new(at), &Point { x: p.0, y: p.1 }).map_err(|_| BAD_POINTER)
    }

    /// The primary monitor's rectangle in the caller's view: the screen
    /// DC's surface.
    pub(crate) fn screen_rect(&self) -> Rect {
        let d = self.caps_display();
        Rect::sized(d.width, d.height)
    }

    /// A NUL-terminated UTF-16 string (at most 260 units), or `None` for
    /// NULL.
    fn wide_arg(&self, at: u64) -> std::result::Result<Option<String>, u32> {
        if at == 0 {
            return Ok(None);
        }
        let mut units = Vec::new();
        for k in 0..260u64 {
            let b = self.mem.read_vec(at + 2 * k, 2).map_err(|_| BAD_POINTER)?;
            match u16::from_le_bytes([b[0], b[1]]) {
                0 => break,
                c => units.push(c),
            }
        }
        Ok(Some(String::from_utf16_lossy(&units)))
    }

    /// CreateDCW: the display only. The driver "DISPLAY" (any case), or no
    /// driver and the device name of a monitor (`\\.\DISPLAYn`), makes a
    /// DC of the display; anything else names a printer driver or device,
    /// none of which exists: NULL with ERROR_INVALID_PRINTER_NAME (D438;
    /// printing is not in M9). CreateICW with `info`.
    fn display_dc(&self, driver: u64, device: u64, info: bool) -> R {
        let drv = self.wide_arg(driver)?;
        let dev = self.wide_arg(device)?;
        let is_display = |name: &str| {
            let lower = name.to_ascii_lowercase();
            let Some(n) = lower.strip_prefix(r"\\.\display").and_then(|n| n.parse::<u32>().ok()) else { return false };
            self.display_ready();
            lock(&self.windows).display.topology.by_device(n).is_some()
        };
        let ok = match (&drv, &dev) {
            (Some(d), _) if d.eq_ignore_ascii_case("display") => true,
            (Some(d), _) if is_display(d) => true,
            (None, Some(d)) => is_display(d),
            (None, None) => return Err(0),
            _ => false,
        };
        if !ok {
            return Err(INVALID_PRINTER_NAME);
        }
        let tid = self.tid();
        lock(&self.gdi).create_display_dc(tid, info)
    }

    /// GetDeviceGammaRamp and SetDeviceGammaRamp of a display DC (a memory
    /// DC is ERROR_INVALID_PARAMETER). The ramp read is the identity
    /// (`i * 257`); a Wayland client cannot set the output's gamma, so a
    /// set fails as Windows does when the driver refuses, with a
    /// restriction line (D438).
    fn gamma(&self, hdc: u64, ramp: u64, set: bool) -> R {
        if !lock(&self.gdi).is_display_dc(hdc) {
            return Err(INVALID_PARAMETER);
        }
        if ramp == 0 {
            return Err(INVALID_PARAMETER);
        }
        if set {
            self.mem.read_vec(ramp, 1536).map_err(|_| BAD_POINTER)?;
            self.restriction(
                "display-gamma",
                "absent (protocol)",
                "SetDeviceGammaRamp asked; a Wayland client cannot set an output's gamma ramp: FALSE",
            );
            return Err(0);
        }
        let b: Vec<u8> = (0..3).flat_map(|_| (0..256u32).flat_map(|v| ((v * 257) as u16).to_le_bytes())).collect();
        self.mem.write(ramp, &b).map_err(|_| BAD_POINTER)?;
        Ok(1)
    }

    /// GetICMProfileW (Learn): the profile's path into the buffer of
    /// `*size` characters; a NULL buffer is TRUE with the size needed, too
    /// small a buffer FALSE with ERROR_INSUFFICIENT_BUFFER and the size.
    fn icm(&self, hdc: u64, size: u64, name: u64) -> R {
        if !lock(&self.gdi).is_dc(hdc) {
            return Err(0);
        }
        if size == 0 {
            return Err(INVALID_PARAMETER);
        }
        let need = SRGB_PROFILE.encode_utf16().count() as u32 + 1;
        let have = self.mem.read_u32(size).map_err(|_| BAD_POINTER)?;
        self.mem.write(size, &need.to_le_bytes()).map_err(|_| BAD_POINTER)?;
        if name == 0 {
            return Ok(1);
        }
        if have < need {
            return Err(INSUFFICIENT_BUFFER);
        }
        let b: Vec<u8> = SRGB_PROFILE.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect();
        self.mem.write(name, &b).map_err(|_| BAD_POINTER)?;
        Ok(1)
    }

    pub(crate) fn gdi_dc_op(&self, a: [u64; 12]) -> R {
        let mem = &*self.mem;
        let hdc = a[1];
        if a[0] >= gdi_ext::LP_TO_DP {
            return self.gdi_ext_op(a);
        }
        match a[0] {
            sel::STATE => {
                let set = (a[3] != 0).then_some(a[4] as u32);
                let d = self.caps_display();
                let v = lock(&self.gdi).dc_state(hdc, a[2] as u32, set, d)?;
                if a[2] as u32 == state::LAYOUT && set.is_some_and(|v| v & gdi::objects::dc::LAYOUT_RTL != 0) {
                    self.restriction(
                        "gdi-rtl-layout",
                        "absent",
                        "SetLayout(LAYOUT_RTL) asked; the layout is kept and reported but drawing is not mirrored",
                    );
                }
                Ok(OK | u64::from(v))
            }
            sel::POINT => {
                let (which, x, y) = (a[2] as u32, i(a[3]), i(a[4]));
                let mut g = lock(&self.gdi);
                // MoveToEx also ends the figure of an open path (D1310).
                let old = match which {
                    point::MOVE_TO => g.move_to(hdc, x, y)?,
                    _ => g.dc_point(hdc, which, x, y)?,
                };
                drop(g);
                self.write_dc_point(a[5], old)?;
                Ok(1)
            }
            sel::DP_TO_LP => {
                let pts = self.read_points(a[2], a[3])?;
                let out = lock(&self.gdi).dp_to_lp(hdc, &pts)?;
                self.write_points(a[2], &out)?;
                Ok(1)
            }
            sel::WORLD => {
                let x = self.mem.read_pod(GuestPtr::<XForm>::new(a[2])).map_err(|_| BAD_POINTER)?;
                let f = [x.m11, x.m12, x.m21, x.m22, x.dx, x.dy];
                lock(&self.gdi).set_world(hdc, Matrix::from_floats(f)).map(|()| 1)
            }
            sel::SAVE => lock(&self.gdi).save_dc(hdc).map(u64::from),
            sel::RESTORE => {
                let free = lock(&self.gdi).restore_dc(hdc, i(a[2]))?;
                self.write_free_bits(a[3], free)?;
                Ok(1)
            }
            sel::COMBINE => lock(&self.gdi).combine_rgn(a[1], a[2], a[3], i(a[4])).map(|k| k as u64),
            sel::ROUND_RGN => lock(&self.gdi).create_round_rgn(i(a[1]), i(a[2]), i(a[3]), i(a[4]), i(a[5]), i(a[6])),
            sel::SELECT_CLIP => lock(&self.gdi).select_clip(hdc, a[2], i(a[3])).map(|k| k as u64),
            sel::CLIP_RECT => {
                let r = Rect::new(i(a[2]), i(a[3]), i(a[4]), i(a[5]));
                lock(&self.gdi).clip_rect(hdc, r, a[6] != 0).map(|k| k as u64)
            }
            sel::CLIP_BOX => {
                let screen = self.screen_rect();
                let f = self.rt_frames();
                let (kind, r) = lock(&self.gdi).clip_box(hdc, &f, screen)?;
                self.mem.write(a[2], &r.to_bytes()).map_err(|_| BAD_POINTER)?;
                Ok(kind as u64)
            }
            sel::GET_CLIP => lock(&self.gdi).get_clip(hdc, a[2]).map(|v| OK | v as u64),
            sel::RECT_VISIBLE => {
                let screen = self.screen_rect();
                let f = self.rt_frames();
                let r = Rect::new(i(a[2]), i(a[3]), i(a[4]), i(a[5]));
                lock(&self.gdi).rect_visible(hdc, r, &f, screen).map(u64::from)
            }
            sel::PEN => lock(&self.gdi).create_pen(a[1] as u32, i(a[2]), a[3] as u32),
            sel::EXT_PEN => {
                let (count, styles) = (a[6], a[7]);
                let user = if count != 0 || styles != 0 {
                    if count > 16 || styles == 0 {
                        return Err(INVALID_PARAMETER);
                    }
                    let b = self.mem.read_vec(styles, 4 * count as usize).map_err(|_| BAD_POINTER)?;
                    Some(b.as_chunks::<4>().0.iter().map(|&c| u32::from_le_bytes(c)).collect::<Vec<_>>())
                } else {
                    None
                };
                lock(&self.gdi).ext_create_pen(
                    a[1] as u32,
                    a[2] as u32,
                    (a[3] as u32, a[4] as u32, a[5]),
                    user.as_deref(),
                )
            }
            sel::HATCH => lock(&self.gdi).create_hatch_brush(i(a[1]), a[2] as u32),
            sel::PATTERN => lock(&self.gdi).create_pattern_brush(mem, a[1]),
            sel::LINE_TO => {
                let f = self.rt_frames();
                lock(&self.gdi).line_to(hdc, mem, &f, i(a[2]), i(a[3])).map(|()| 1)
            }
            sel::POLY => {
                if !lock(&self.gdi).is_dc(hdc) {
                    return Err(gdi::objects::err::INVALID_HANDLE);
                }
                let pts = self.read_points(a[2], a[3])?;
                let f = self.rt_frames();
                lock(&self.gdi).poly(hdc, mem, &f, &pts, a[4] != 0).map(|()| 1)
            }
            sel::SHAPE => {
                let shape = match a[2] {
                    0 => Shape::Rectangle,
                    1 => Shape::RoundRect(i(a[7]), i(a[8])),
                    _ => Shape::Ellipse,
                };
                let f = self.rt_frames();
                let r = Rect::new(i(a[3]), i(a[4]), i(a[5]), i(a[6]));
                lock(&self.gdi).shape(hdc, mem, &f, r, shape).map(|()| 1)
            }
            sel::PIXEL => {
                let f = self.rt_frames();
                let set = (a[4] != 0).then_some(a[5] as u32);
                lock(&self.gdi).pixel(hdc, mem, &f, i(a[2]), i(a[3]), set).map(|v| OK | u64::from(v))
            }
            sel::SET_DIBITS => lock(&self.gdi)
                .set_bitmap_dibits(mem, hdc, a[2], a[3] as u32, a[4] as u32, a[5], a[6], a[7] as u32)
                .map(u64::from),
            sel::COLOR_TABLE => {
                let (start, count, quads, set) = (a[2] as u32, a[3] as u32, a[4], a[5] != 0);
                if quads == 0 {
                    return Err(0);
                }
                let n = count.min(256);
                if set {
                    let b = self.mem.read_vec(quads, 4 * n as usize).map_err(|_| BAD_POINTER)?;
                    let v: Vec<u32> = b.as_chunks::<4>().0.iter().map(|&c| u32::from_le_bytes(c)).collect();
                    return lock(&self.gdi).color_table(hdc, start, n, Some(&v)).map(|v| v.len() as u64);
                }
                let v = lock(&self.gdi).color_table(hdc, start, n, None)?;
                let b: Vec<u8> = v.iter().flat_map(|c| c.to_le_bytes()).collect();
                if !b.is_empty() {
                    self.mem.write(quads, &b).map_err(|_| BAD_POINTER)?;
                }
                Ok(v.len() as u64)
            }
            sel::ALPHA => {
                let f = self.rt_frames();
                let (d, s) = ((i(a[2]), i(a[3]), i(a[4]), i(a[5])), (i(a[7]), i(a[8]), i(a[9]), i(a[10])));
                lock(&self.gdi).alpha_blend(mem, &f, a[1], d, a[6], s, a[11] as u32).map(|()| 1)
            }
            sel::TRANSPARENT => {
                let f = self.rt_frames();
                let (d, s) = ((i(a[2]), i(a[3]), i(a[4]), i(a[5])), (i(a[7]), i(a[8]), i(a[9]), i(a[10])));
                lock(&self.gdi).transparent_blt(mem, &f, a[1], d, a[6], s, a[11] as u32).map(|()| 1)
            }
            sel::GRADIENT => self.gradient_fill(mem, hdc, a),
            sel::GP_FILL | sel::GP_LINE | sel::GP_STRING | sel::GP_PNG | sel::GP_ELLIPSE | sel::GP_FRAME => {
                self.gdiplus_op(a)
            }
            sel::PALETTE => {
                // The header's four bytes, then palNumEntries entries.
                let p = GuestPtr::<LogPalette>::new(a[1]);
                self.mem.read_pod(field!(p, LogPalette.version)).map_err(|_| BAD_POINTER)?;
                let n = usize::from(self.mem.read_pod(field!(p, LogPalette.num_entries)).map_err(|_| BAD_POINTER)?);
                let at = field!(p, LogPalette.pal_entry).addr();
                let b = if n == 0 {
                    Vec::new()
                } else {
                    self.mem.read_vec(at, PaletteEntry::SIZE * n).map_err(|_| BAD_POINTER)?
                };
                let entries = b.as_chunks::<{ PaletteEntry::SIZE }>().0.to_vec();
                lock(&self.gdi).create_palette(entries)
            }
            sel::SELECT_PALETTE => lock(&self.gdi).select_palette(hdc, a[2]),
            sel::REALIZE => lock(&self.gdi).realize_palette(hdc).map(|v| OK | u64::from(v)),
            sel::DISPLAY_DC => self.display_dc(a[1], a[2], a[3] != 0),
            sel::GAMMA => self.gamma(hdc, a[2], a[3] != 0),
            sel::ICM => self.icm(hdc, a[2], a[3]),
            sel::GET_POINT => {
                if a[3] == 0 {
                    return Err(INVALID_PARAMETER);
                }
                let p =
                    if a[2] == 5 { self.dc_origin(hdc)? } else { lock(&self.gdi).get_dc_point(hdc, a[2] as u32)? };
                self.write_dc_point(a[3], p)?;
                Ok(1)
            }
            sel::RGN_BOX => {
                let (kind, r) = {
                    let g = lock(&self.gdi);
                    // No region sets no error (run 51923981536).
                    let r = g.region(a[1]).ok_or(0u32)?;
                    (r.kind(), r.bounds())
                };
                self.mem.write(a[2], &r.to_bytes()).map_err(|_| BAD_POINTER)?;
                Ok(kind as u64)
            }
            sel::PALETTE_ENTRIES => {
                let g = lock(&self.gdi);
                let (n, v) = g.palette_entries(a[1], a[2] as u32, a[3] as u32)?;
                if a[4] == 0 {
                    return Ok(u64::from(n));
                }
                if !v.is_empty() {
                    self.mem.write(a[4], v.as_flattened()).map_err(|_| BAD_POINTER)?;
                }
                Ok(v.len() as u64)
            }
            sel::HALFTONE => lock(&self.gdi).create_halftone_palette(),
            sel::BITMAP_BITS => {
                let count = (a[3] != 0).then_some(a[2] as u32);
                let (size, b) = lock(&self.gdi).bitmap_bits(mem, a[1], count)?;
                if count.is_none() {
                    return Ok(u64::from(size));
                }
                if !b.is_empty() {
                    self.mem.write(a[3], &b).map_err(|_| BAD_POINTER)?;
                }
                Ok(b.len() as u64)
            }
            sel::RGN_PAINT => {
                let f = self.rt_frames();
                lock(&self.gdi).region_paint(hdc, mem, &f, a[2] as u32, a[3], a[4], (i(a[5]), i(a[6]))).map(|()| 1)
            }
            sel::ARC => {
                let close = match a[2] {
                    0 => Close::Open,
                    1 => Close::Chord,
                    _ => Close::Pie,
                };
                let f = self.rt_frames();
                let r = Rect::new(i(a[3]), i(a[4]), i(a[5]), i(a[6]));
                let shape = Shape::Arc(close, (i(a[7]), i(a[8])), (i(a[9]), i(a[10])));
                lock(&self.gdi).shape(hdc, mem, &f, r, shape).map(|()| 1)
            }
            sel::FLOOD => {
                let f = self.rt_frames();
                let at = (i(a[2]), i(a[3]));
                lock(&self.gdi).flood_fill(hdc, mem, &f, at, a[4] as u32, a[5] as u32).map(|()| 1)
            }
            sel::MASK_BLT => {
                let f = self.rt_frames();
                let d = (i(a[3]), i(a[4]), i(a[2]), i(a[2] >> 32));
                let (s, m) = ((i(a[6]), i(a[7])), (i(a[9]), i(a[10])));
                lock(&self.gdi).mask_blt(mem, &f, a[1], d, a[5], s, a[8], m, a[11] as u32).map(|()| 1)
            }
            sel::EXTENT => {
                let how = match a[3] {
                    0 => Extent::Get,
                    1 => Extent::Set(i(a[4]), i(a[5])),
                    _ => Extent::Scale((i(a[4]), i(a[5])), (i(a[6]), i(a[7]))),
                };
                let old = lock(&self.gdi).dc_extent(hdc, a[2] != 0, how)?;
                self.write_dc_point(a[8], old)?;
                Ok(1)
            }
            sel::CURRENT_OBJECT => lock(&self.gdi).current_object(hdc, a[2] as u32),
            sel::OBJECT_TYPE => lock(&self.gdi).object_type(a[1]).map(u64::from),
            sel::PT_VISIBLE => {
                let screen = self.screen_rect();
                let f = self.rt_frames();
                lock(&self.gdi).point_visible(hdc, i(a[2]), i(a[3]), &f, screen).map(|v| OK | u64::from(v))
            }
            _ => Err(INVALID_PARAMETER),
        }
    }

    /// GetDCOrgEx: where the DC's (0, 0) is on the screen, in the caller's
    /// view; (0, 0) for a memory DC.
    pub(crate) fn dc_origin(&self, hdc: u64) -> std::result::Result<(i32, i32), u32> {
        let (hwnd, (ox, oy)) = lock(&self.gdi).dc_place(hdc)?;
        if hwnd == 0 {
            return Ok((0, 0));
        }
        self.display_ready();
        let tid = self.tid();
        let ui = lock(&self.windows);
        let (x, y) = self.client_origin(&ui, tid, hwnd)?;
        Ok((x.saturating_add(ox), y.saturating_add(oy)))
    }

    /// GdiGradientFill (D737): `[hdc, vertices*, count, mesh*, count,
    /// mode]`. The arrays are read here; a NULL array with a count, or one
    /// that cannot be read, is ERROR_INVALID_PARAMETER or ERROR_NOACCESS.
    fn gradient_fill(&self, mem: &dyn guest_mem::GuestMemory, hdc: u64, a: [u64; 12]) -> R {
        let (vp, nv, mp, nm, mode) = (a[2], a[3] as u32 as u64, a[4], a[5] as u32 as u64, a[6] as u32);
        if nv > MAX_POINTS || nm > MAX_POINTS || (vp == 0 && nv != 0) || (mp == 0 && nm != 0) {
            return Err(INVALID_PARAMETER);
        }
        let mut vertices = Vec::with_capacity(nv as usize);
        for k in 0..nv {
            let v: TriVertex =
                self.mem.read_pod(GuestPtr::new(vp + k * TriVertex::SIZE as u64)).map_err(|_| BAD_POINTER)?;
            vertices.push((v.x, v.y, [v.red, v.green, v.blue]));
        }
        let mut mesh = Vec::with_capacity(nm as usize);
        for k in 0..nm {
            mesh.push(if mode == 2 {
                let t: GradientTriangle = self
                    .mem
                    .read_pod(GuestPtr::new(mp + k * GradientTriangle::SIZE as u64))
                    .map_err(|_| BAD_POINTER)?;
                [t.vertex1, t.vertex2, t.vertex3]
            } else {
                let r: GradientRect =
                    self.mem.read_pod(GuestPtr::new(mp + k * GradientRect::SIZE as u64)).map_err(|_| BAD_POINTER)?;
                [r.upper_left, r.lower_right, 0]
            });
        }
        let f = self.rt_frames();
        lock(&self.gdi).gradient_fill(mem, &f, hdc, &vertices, &mesh, mode).map(|()| 1)
    }

    /// DIB bits to free, as GDI_SELECT writes them.
    fn write_free_bits(&self, at: u64, free: gdi::objects::Free) -> std::result::Result<(), u32> {
        if at == 0 {
            return Ok(());
        }
        let (base, len) = free.unwrap_or((0, 0));
        self.mem.write_pod(GuestPtr::new(at), &FreeBits { base, len }).map_err(|_| BAD_POINTER)
    }
}
