//! gdiplus.dll's drawing behind the GDI bridge (D744, D746): `GDI_DC`'s
//! `GP_*` selectors. The graphics' target and state (its world transform
//! and page scale included) come in a `GpTarget` block, a string's in a
//! `GpString`; the pixels are `crates/gdiplus`'s work, on
//! a DC's surface (through its clip and mapping, as gdi32's drawing) or on
//! a GDI+ bitmap's memory in the guest. The font engine is never locked
//! with `gdi` (text.rs).

use crate::{Runtime, dispatch::lock, vm::Host};
use gdi::blit::Surface;
use gdi::format::{GuestBits, Layout, Pixel};
use gdi::rect::Rect;
use gdi::xform::Matrix;
use gdiplus::compose::{Alpha, Mode, compose};
use gdiplus::cov::{self, Cov, Width};
use gdiplus::layout::{self, Format, Measures, Refused};
use guest_mem::{GuestMemoryExt, GuestPtr};
use nt_types::abi::LogFontW;
use nt_types::window::{GpString, GpTarget, gdi_dc as sel};

type R = std::result::Result<u64, u32>;

const BAD_POINTER: u32 = 998;
const INVALID_PARAMETER: u32 = 87;
const INVALID_HANDLE: u32 = 6;
/// What gdiplus.dll answers `NotImplemented` for (D744's limits).
const NOT_IMPLEMENTED: u32 = 120;
/// The longest string drawn at once.
const MAX_UNITS: u64 = 1 << 16;
/// The largest bitmap encoded, in bytes of pixels.
const MAX_PNG_PIXELS: u64 = 1 << 30;

/// A float carried in a bridge slot's low 32 bits.
fn f(v: u64) -> f64 {
    f64::from(f32::from_bits(v as u32))
}

/// A graphics' world-to-device-before-the-DC mapping (D746): its world
/// transform, then the page unit's scale.
fn world_page(t: &GpTarget) -> Matrix {
    let w = Matrix::from_floats([t.m11, t.m12, t.m21, t.m22, t.dx, t.dy]);
    let s = f64::from(t.scale);
    w.then(&Matrix { m11: s, m22: s, ..Matrix::IDENTITY })
}

/// A pen's width slot and its `world` flag (D746).
fn pen_width(v: u64, world: u64) -> Width {
    if world == 1 { Width::World(f(v)) } else { Width::Device(f(v)) }
}

/// The union of `clip` within `bounds`: where a drawing may land.
fn limit_of(clip: &[Rect], bounds: Rect) -> Rect {
    clip.iter().fold(Rect::default(), |a, c| a.union(c)).intersect(&bounds)
}

/// A bitmap target's memory: (address of the first row in memory, bytes,
/// layout, format, alpha rule).
fn bitmap_of(t: &GpTarget) -> std::result::Result<(u64, u64, Layout, Pixel, Alpha), u32> {
    let bpp = gdiplus::format::bytes(t.format).ok_or(INVALID_PARAMETER)?;
    let (w, h) = (t.width, t.height);
    let stride = t.stride.unsigned_abs();
    if w == 0 || h == 0 || t.bits == 0 || stride < u64::from(w) * u64::from(bpp) || stride > u64::from(u32::MAX) {
        return Err(INVALID_PARAMETER);
    }
    let len = stride.checked_mul(u64::from(h)).ok_or(INVALID_PARAMETER)?;
    let first = if t.stride < 0 { t.bits.wrapping_sub(stride * u64::from(h - 1)) } else { t.bits };
    let layout = Layout { width: w, height: h, stride: stride as u32, top_down: t.stride > 0 };
    let (pixel, alpha) = match t.format {
        gdiplus::format::ARGB32 => (Pixel::Rgb32, Alpha::Straight),
        gdiplus::format::PARGB32 => (Pixel::Rgb32, Alpha::Premultiplied),
        gdiplus::format::RGB24 => (Pixel::Rgb24, Alpha::ColourOnly),
        _ => (Pixel::Rgb32, Alpha::ColourOnly),
    };
    Ok((first, len, layout, pixel, alpha))
}

impl<H: Host> Runtime<H> {
    pub(crate) fn gdiplus_op(&self, a: [u64; 12]) -> R {
        match a[0] {
            sel::GP_FILL | sel::GP_ELLIPSE => {
                let t = self.gp_target(a[1])?;
                let wp = world_page(&t);
                let r = (f(a[3]), f(a[4]), f(a[5]), f(a[6]));
                if !(r.2 > 0.0 && r.3 > 0.0) {
                    return Ok(1);
                }
                let aa = gdiplus::anti_aliased(t.smoothing);
                let ellipse = a[0] == sel::GP_ELLIPSE;
                self.gp_paint(&t, a[2] as u32, &mut |m, limit| {
                    let m = wp.then(m);
                    if ellipse { cov::ellipse(r, &m, aa, limit) } else { cov::fill_rect(r, &m, aa, limit) }
                })
            }
            sel::GP_LINE => {
                let t = self.gp_target(a[1])?;
                let wp = world_page(&t);
                let width = pen_width(a[3], a[8]);
                let (p1, p2) = ((f(a[4]), f(a[5])), (f(a[6]), f(a[7])));
                let aa = gdiplus::anti_aliased(t.smoothing);
                self.gp_paint(&t, a[2] as u32, &mut |m, limit| cov::stroke(p1, p2, width, &wp.then(m), aa, limit))
            }
            sel::GP_FRAME => {
                let t = self.gp_target(a[1])?;
                let wp = world_page(&t);
                let width = pen_width(a[3], a[8]);
                let r = (f(a[4]), f(a[5]), f(a[6]), f(a[7]));
                let aa = gdiplus::anti_aliased(t.smoothing);
                self.gp_paint(&t, a[2] as u32, &mut |m, limit| cov::frame(r, width, &wp.then(m), aa, limit))
            }
            sel::GP_STRING => self.gp_string(a[1], a[2]),
            sel::GP_PNG => self.gp_png(a),
            _ => Err(INVALID_PARAMETER),
        }
    }

    fn gp_target(&self, at: u64) -> std::result::Result<GpTarget, u32> {
        let t: GpTarget = self.mem.read_pod(GuestPtr::new(at)).map_err(|_| BAD_POINTER)?;
        let world = [t.m11, t.m12, t.m21, t.m22, t.dx, t.dy];
        if !(t.scale.is_finite() && t.scale > 0.0) || world.iter().any(|v| !v.is_finite()) {
            return Err(INVALID_PARAMETER);
        }
        Ok(t)
    }

    /// Paint `argb` on `t` through the coverage `cover` makes from the
    /// page-to-surface mapping (the DC's own, or none for a bitmap) and the
    /// area it may land in.
    fn gp_paint(&self, t: &GpTarget, argb: u32, cover: &mut dyn FnMut(&Matrix, Rect) -> Cov) -> R {
        let mode = Mode::from_raw(t.compositing);
        let mem = &*self.mem;
        if t.hdc != 0 {
            let f = self.rt_frames();
            let mut g = lock(&self.gdi);
            let map = g.dc(t.hdc).ok_or(INVALID_HANDLE)?.map.matrix();
            return g
                .on_surface(t.hdc, mem, &f, &mut |surf, clip, (ox, oy)| {
                    let m = map.then(&Matrix { dx: f64::from(ox), dy: f64::from(oy), ..Matrix::IDENTITY });
                    let limit = limit_of(clip, surf.layout.bounds());
                    let c = cover(&m, limit);
                    if c.is_empty() {
                        return Ok(Rect::default());
                    }
                    compose(surf, Alpha::ColourOnly, &c, clip, argb, mode)
                })
                .map(|()| 1);
        }
        let (first, len, layout, pixel, alpha) = bitmap_of(t)?;
        let mut bits = GuestBits { mem, base: first, len };
        let mut surf = Surface { layout, pixel: &pixel, bits: &mut bits };
        let all = [layout.bounds()];
        let c = cover(&Matrix::IDENTITY, layout.bounds());
        if c.is_empty() {
            return Ok(1);
        }
        compose(&mut surf, alpha, &c, &all, argb, mode).map(|_| 1).map_err(|_| INVALID_PARAMETER)
    }

    /// GdipDrawString (D744): one line laid out and drawn.
    fn gp_string(&self, target: u64, string: u64) -> R {
        let t = self.gp_target(target)?;
        let g: GpString = self.mem.read_pod(GuestPtr::new(string)).map_err(|_| BAD_POINTER)?;
        if g.length > MAX_UNITS {
            return Err(INVALID_PARAMETER);
        }
        let units: Vec<u16> = if g.length == 0 {
            Vec::new()
        } else {
            let b = self.mem.read_vec(g.text, 2 * g.length as usize).map_err(|_| BAD_POINTER)?;
            b.as_chunks::<2>().0.iter().map(|&c| u16::from_le_bytes(c)).collect()
        };
        if units.is_empty() {
            return Ok(1);
        }
        let mut lf: LogFontW = self.mem.read_pod(GuestPtr::new(g.logfont)).map_err(|_| BAD_POINTER)?;
        // D746: a world transform that moves and scales evenly is honoured;
        // any other is a limit.
        let w = Matrix::from_floats([t.m11, t.m12, t.m21, t.m22, t.dx, t.dy]);
        if !(w.axis_aligned() && w.m11 == w.m22 && w.m11 > 0.0) {
            self.restriction(
                "gdiplus-transformed-text",
                "absent",
                "GdipDrawString through a world transform other than a move and an even scale answers NotImplemented (D746)",
            );
            return Err(NOT_IMPLEMENTED);
        }
        let k = w.m11;
        let s = f64::from(t.scale) * k;
        if s != 1.0 {
            lf.height = gdi::xform::round(f64::from(lf.height) * s);
            lf.width = gdi::xform::round(f64::from(lf.width) * s);
        }
        let font = self.realize(&lf)?;
        let (lay, ell) = {
            let mut e = lock(&self.fonts);
            (e.layout(&font, &units), e.layout(&font, &[layout::ELLIPSIS]).width)
        };
        let m = Measures {
            extents: &lay.extents,
            width: lay.width,
            ellipsis: ell,
            em: f64::from(font.size),
            line: f64::from(font.metrics.height + font.metrics.external_leading),
        };
        let ps = f64::from(t.scale);
        let rect = (
            (f64::from(g.x) * k + w.dx) * ps,
            (f64::from(g.y) * k + w.dy) * ps,
            f64::from(g.width) * s,
            f64::from(g.height) * s,
        );
        let fmt = Format { flags: g.flags, align: g.align, line_align: g.line_align, trimming: g.trimming };
        let line = match layout::line(&units, &m, rect, fmt) {
            Ok(l) => l,
            Err(Refused::MultiLine) => {
                self.restriction(
                    "gdiplus-multiline",
                    "absent",
                    "GdipDrawString of text that needs more than one line answers NotImplemented (D744)",
                );
                return Err(NOT_IMPLEMENTED);
            }
            Err(Refused::Direction) => {
                self.restriction(
                    "gdiplus-text-direction",
                    "absent",
                    "GdipDrawString of right-to-left or vertical text answers NotImplemented (D744)",
                );
                return Err(NOT_IMPLEMENTED);
            }
        };
        let mut shown = units[..line.keep].to_vec();
        if line.ellipsis {
            shown.push(layout::ELLIPSIS);
        }
        if shown.is_empty() {
            return Ok(1);
        }
        let (_, mask) = lock(&self.fonts).render(&font, &shown);
        let aa = gdiplus::text_anti_aliased(t.text_hint);
        self.gp_paint(&t, g.argb, &mut |mm, limit| {
            let (ox, oy) = mm.apply(line.x, line.y);
            let (ix, iy) = (gdi::xform::round(ox), gdi::xform::round(oy));
            let mut c = Cov::from_alpha(mask.left + ix, mask.top + iy, mask.width, mask.height, mask.alpha.clone());
            let mut keep = limit;
            if let Some((l, tp, r, b)) = line.clip {
                let (l, tp) = mm.apply(l, tp);
                let (r, b) = mm.apply(r, b);
                let c = |v: f64| v.ceil().clamp(f64::from(i32::MIN), f64::from(i32::MAX)) as i32;
                keep = keep.intersect(&Rect::new(c(l.min(r)), c(tp.min(b)), c(l.max(r)), c(tp.max(b))));
            }
            c.clip_to(keep);
            if !aa {
                c.threshold();
            }
            c
        })
    }

    /// The PNG encoder (D744): `[bits*, stride, width, height, format,
    /// out*, capacity]`; the encoded size, the bytes written to `out` when
    /// they fit.
    fn gp_png(&self, a: [u64; 12]) -> R {
        let (bits, stride, w, h, fmt, out, cap) =
            (a[1], a[2] as i64, a[3] as u32, a[4] as u32, a[5] as u32, a[6], a[7]);
        let bpp = gdiplus::format::bytes(fmt).ok_or(INVALID_PARAMETER)?;
        let row = u64::from(w) * u64::from(bpp);
        if w == 0 || h == 0 || row * u64::from(h) > MAX_PNG_PIXELS || stride.unsigned_abs() < row {
            return Err(INVALID_PARAMETER);
        }
        let mut rows = Vec::with_capacity((row * u64::from(h)) as usize);
        for y in 0..i64::from(h) {
            let at = bits.wrapping_add_signed(y * stride);
            rows.extend(self.mem.read_vec(at, row as usize).map_err(|_| BAD_POINTER)?);
        }
        let png = gdiplus::png::encode(&rows, w, h, fmt).map_err(|_| INVALID_PARAMETER)?;
        let n = png.len() as u64;
        if out != 0 && cap >= n {
            self.mem.write(out, &png).map_err(|_| BAD_POINTER)?;
        }
        Ok(n)
    }
}
