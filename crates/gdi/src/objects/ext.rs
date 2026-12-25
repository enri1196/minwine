//! The rest of a DC's state, and region objects (P10, D1310). A DC keeps what these functions set in one field, [`Extra`],
//! made in `new_dc` and copied by SaveDC like everything else.

use super::path::PathState;
use super::*;
use crate::xform::Matrix;
use nt_types::abi::{ColorAdjustment, RgnDataHeader};
use nt_types::window::gdi_ext as sel;

/// GetBoundsRect's and SetBoundsRect's flags.
pub mod dcb {
    pub const RESET: u32 = 1;
    pub const ACCUMULATE: u32 = 2;
    pub const ENABLE: u32 = 4;
    pub const DISABLE: u32 = 8;
    /// DCB_SET: the bounding rectangle is not empty.
    pub const SET: u32 = RESET | ACCUMULATE;
}

pub const AD_COUNTERCLOCKWISE: u32 = 1;
pub const AD_CLOCKWISE: u32 = 2;

/// COLORADJUSTMENT as a new DC has it: no change (Learn: a gamma of 10000
/// is none, 0 and 10000 are the reference black and white).
const NO_ADJUSTMENT: ColorAdjustment = ColorAdjustment {
    size: ColorAdjustment::SIZE as u16,
    flags: 0,
    illuminant: 0,
    red_gamma: 10000,
    green_gamma: 10000,
    blue_gamma: 10000,
    reference_black: 0,
    reference_white: 10000,
    contrast: 0,
    brightness: 0,
    colorfulness: 0,
    red_green_tint: 0,
};

/// What P10's functions keep in a DC.
///
/// A recording DC (metafiles, P11) has its place beside `path`: every line,
/// curve and shape function asks [`Gdi::to_path`] first, which hands its
/// figures to an open path instead of the surface.
#[derive(Clone, Debug)]
pub struct Extra {
    pub arc_direction: u32,
    pub miter: f32,
    /// SetTextCharacterExtra, in logical units.
    pub char_extra: i32,
    pub mapper: u32,
    /// SetTextJustification: the extra space (logical units) and the break
    /// characters it is spread over.
    pub justify: (i32, i32),
    pub adjust: ColorAdjustment,
    /// SetBoundsRect: whether drawing is accumulated, and the rectangle (in
    /// device units).
    pub bounds_on: bool,
    pub bounds: Rect,
    /// SetMetaRgn's region, which bounds the clip region.
    pub meta: Option<Region>,
    pub path: PathState,
}

impl Default for Extra {
    fn default() -> Extra {
        Extra {
            arc_direction: AD_COUNTERCLOCKWISE,
            miter: 10.0,
            char_extra: 0,
            mapper: 0,
            justify: (0, 0),
            adjust: NO_ADJUSTMENT,
            bounds_on: false,
            bounds: Rect::default(),
            meta: None,
            path: PathState::None,
        }
    }
}

/// Whether a coordinate fits a region (28 bits, run r1's rgn-huge).
fn fits(v: i32) -> bool {
    (region::MIN_COORD..=region::MAX_COORD).contains(&v)
}

fn fits_rect(r: &Rect) -> bool {
    fits(r.left) && fits(r.top) && fits(r.right) && fits(r.bottom)
}

/// The union of rectangles, halves first so many of them stay cheap.
fn union_of(rects: &[Rect]) -> Region {
    match rects {
        [] => Region::new(),
        [r] => Region::from_rect(*r),
        _ => {
            let (a, b) = rects.split_at(rects.len() / 2);
            union_of(a).union(&union_of(b))
        }
    }
}

impl Gdi {
    // ------------------------------------------------------------ regions

    /// CreatePolygonRgn and CreatePolyPolygonRgn: the pixels inside, by the
    /// ALTERNATE (1) or WINDING (2) rule.
    pub fn create_poly_rgn(&mut self, polys: &[Vec<(i32, i32)>], mode: i32) -> Result<Handle, Failed> {
        let pts = || polys.iter().flatten();
        if !(1..=2).contains(&mode) || polys.is_empty() || !pts().all(|p| fits(p.0) && fits(p.1)) {
            return Err(err::INVALID_PARAMETER);
        }
        let bounds = pts().fold(Rect::default(), |a, p| a.union(&Rect::new(p.0, p.1, p.0 + 1, p.1 + 1)));
        let polys: Vec<Vec<(f64, f64)>> =
            polys.iter().map(|p| p.iter().map(|&(x, y)| (f64::from(x), f64::from(y))).collect()).collect();
        self.add(Object::Region(polygons(&polys, mode == 2, bounds)))
    }

    /// SetRectRgn: the corners in any order.
    pub fn set_rect_rgn(&mut self, h: Handle, r: Rect) -> Result<(), Failed> {
        self.region(h).ok_or(err::INVALID_HANDLE)?;
        if !fits_rect(&r) {
            return Err(err::INVALID_PARAMETER);
        }
        self.set_region(h, Region::from_rect(r));
        Ok(())
    }

    /// OffsetRgn: the region's type.
    pub fn offset_rgn(&mut self, h: Handle, x: i32, y: i32) -> Result<i32, Failed> {
        let r = self.region(h).ok_or(err::INVALID_HANDLE)?;
        let b = r.bounds();
        let moved = [b.left.checked_add(x), b.right.checked_add(x), b.top.checked_add(y), b.bottom.checked_add(y)];
        if !r.is_empty() && !moved.iter().all(|v| v.is_some_and(fits)) {
            return Err(err::INVALID_PARAMETER);
        }
        let r = r.offset(x, y);
        let kind = r.kind();
        self.set_region(h, r);
        Ok(kind)
    }

    /// GetRegionData: the RGNDATA of a region.
    pub fn region_data(&self, h: Handle) -> Result<Vec<u8>, Failed> {
        let r = self.region(h).ok_or(err::INVALID_HANDLE)?;
        let rects: Vec<u8> = r.rects().iter().flat_map(Rect::to_bytes).collect();
        let b = r.bounds();
        let head = RgnDataHeader {
            size: RgnDataHeader::SIZE as u32,
            kind: 1,
            count: r.rects().len() as u32,
            rgn_size: rects.len() as u32,
            bound: nt_types::abi::Rect { left: b.left, top: b.top, right: b.right, bottom: b.bottom },
        };
        let mut out = vec![0u8; RgnDataHeader::SIZE];
        head.write_to(&mut out);
        out.extend(rects);
        Ok(out)
    }

    /// ExtCreateRegion: the union of the data's rectangles, each through
    /// the transform when there is one.
    pub fn ext_create_region(&mut self, m: Option<Matrix>, rects: &[Rect]) -> Result<Handle, Failed> {
        let r = match m.filter(|m| *m != Matrix::IDENTITY) {
            None => {
                if !rects.iter().all(fits_rect) {
                    return Err(err::INVALID_PARAMETER);
                }
                union_of(rects)
            }
            Some(m) => {
                let at = |x: i32, y: i32| m.apply(f64::from(x), f64::from(y));
                let round = |p: (f64, f64)| (xform::round(p.0), xform::round(p.1));
                let mut parts = Vec::new();
                let mut whole = Region::new();
                for r in rects {
                    let c = [at(r.left, r.top), at(r.right, r.top), at(r.right, r.bottom), at(r.left, r.bottom)];
                    let i = c.map(round);
                    let b = Rect::new(
                        i.iter().map(|p| p.0).min().unwrap_or(0),
                        i.iter().map(|p| p.1).min().unwrap_or(0),
                        i.iter().map(|p| p.0).max().unwrap_or(0),
                        i.iter().map(|p| p.1).max().unwrap_or(0),
                    );
                    if !fits_rect(&b) {
                        return Err(err::INVALID_PARAMETER);
                    }
                    if m.axis_aligned() {
                        parts.push(b);
                    } else {
                        whole = whole.union(&polygons(&[c.to_vec()], false, b));
                    }
                }
                whole.union(&union_of(&parts))
            }
        };
        self.add(Object::Region(r))
    }

    // ------------------------------------------------------------ clipping

    /// The type of what the DC may draw on.
    fn drawable_kind(&self, hdc: Handle) -> i32 {
        self.dc(hdc).map_or(region::ERROR, |dc| Self::clip_region(dc, self.dc_bounds(dc)).kind())
    }

    /// OffsetClipRgn (logical units): the clip's type.
    pub fn offset_clip(&mut self, hdc: Handle, x: i32, y: i32) -> Result<i32, Failed> {
        let dc = self.dc(hdc).ok_or(err::INVALID_HANDLE)?;
        let m = dc.map.matrix();
        let (fx, fy) = (f64::from(x), f64::from(y));
        let (dx, dy) = (xform::round(fx * m.m11 + fy * m.m21), xform::round(fx * m.m12 + fy * m.m22));
        if let Some(c) = &dc.clip {
            let c = c.offset(dx, dy);
            self.dc_mut(hdc).expect("dc").clip = Some(c);
        }
        Ok(self.drawable_kind(hdc))
    }

    /// GetRandomRgn: the clip region (1), the meta region (2) or both
    /// intersected (3) into `hrgn`; `false` when there is none. The system
    /// region (4, SYSRGN) is the runtime's, through [`Gdi::system_region`].
    pub fn random_region(&mut self, hdc: Handle, hrgn: Handle, which: i32) -> Result<bool, Failed> {
        let dc = self.dc(hdc).ok_or(err::INVALID_HANDLE)?;
        let r = match which {
            1 => dc.clip.clone(),
            2 => dc.more.meta.clone(),
            3 => match (&dc.clip, &dc.more.meta) {
                (Some(a), Some(b)) => Some(a.intersect(b)),
                (a, b) => a.clone().or_else(|| b.clone()),
            },
            _ => return Err(err::INVALID_PARAMETER),
        };
        self.region(hrgn).ok_or(err::INVALID_HANDLE)?;
        let some = r.is_some();
        if let Some(r) = r {
            self.set_region(hrgn, r);
        }
        Ok(some)
    }

    /// SYSRGN: what of the DC's window is visible (a memory DC's bitmap,
    /// the screen), without the clip and meta regions, moved by `origin` to
    /// the screen (Learn, GetRandomRgn).
    pub fn system_region(
        &mut self,
        hdc: Handle,
        hrgn: Handle,
        origin: (i32, i32),
        frames: &dyn Frames,
        screen: Rect,
    ) -> Result<(), Failed> {
        let mut dc = self.dc(hdc).ok_or(err::INVALID_HANDLE)?.clone();
        self.region(hrgn).ok_or(err::INVALID_HANDLE)?;
        dc.clip = None;
        dc.more.meta = None;
        let r = self.visible(&dc, frames, screen).offset(origin.0, origin.1);
        self.set_region(hrgn, r);
        Ok(())
    }

    /// SetMetaRgn: the clip region intersected with the meta region becomes
    /// the meta region, and the clip region goes; the new meta region's
    /// type (with neither region, that of what the DC can draw on).
    pub fn set_meta(&mut self, hdc: Handle) -> Result<i32, Failed> {
        let dc = self.dc_mut(hdc).ok_or(err::INVALID_HANDLE)?;
        if let Some(c) = dc.clip.take() {
            dc.more.meta = Some(match &dc.more.meta {
                Some(m) => m.intersect(&c),
                None => c,
            });
        }
        let kind = dc.more.meta.as_ref().map(Region::kind);
        Ok(kind.unwrap_or_else(|| self.drawable_kind(hdc)))
    }

    // ------------------------------------------------------------ objects

    /// GetNearestColor: the colour the DC's surface shows for a COLORREF.
    pub fn nearest_color(&self, hdc: Handle, color: u32) -> Result<u32, Failed> {
        let dc = self.dc(hdc).ok_or(err::INVALID_HANDLE)?;
        let rgb = self.rgb_in(dc, color);
        let shown = match (&dc.kind, self.bitmap(dc.bitmap)) {
            (DcKind::Memory, Some(b)) => b.pixel.decode(b.pixel.encode(rgb)),
            _ => rgb,
        };
        Ok(colorref_rgb(shown & 0xFF_FFFF))
    }

    // ------------------------------------------------------------ values

    /// One of the DC's further values (`gdi_ext::VALUE_*`): get it, or set
    /// it to `set`; the value is the one before. A value out of its range
    /// is ERROR_INVALID_PARAMETER.
    pub fn dc_value(&mut self, hdc: Handle, which: u64, set: Option<u32>) -> Result<u32, Failed> {
        let more = &mut self.dc_mut(hdc).ok_or(err::INVALID_HANDLE)?.more;
        let ok = set.is_none_or(|v| match which {
            sel::VALUE_ARC_DIRECTION => (AD_COUNTERCLOCKWISE..=AD_CLOCKWISE).contains(&v),
            sel::VALUE_MITER => f32::from_bits(v) >= 1.0,
            _ => true,
        });
        if !ok {
            return Err(err::INVALID_PARAMETER);
        }
        let old = match which {
            sel::VALUE_ARC_DIRECTION => more.arc_direction,
            sel::VALUE_MITER => more.miter.to_bits(),
            sel::VALUE_CHAR_EXTRA => more.char_extra as u32,
            sel::VALUE_MAPPER => more.mapper,
            _ => return Err(err::INVALID_PARAMETER),
        };
        if let Some(v) = set {
            match which {
                sel::VALUE_ARC_DIRECTION => more.arc_direction = v,
                sel::VALUE_MITER => more.miter = f32::from_bits(v),
                sel::VALUE_CHAR_EXTRA => more.char_extra = v as i32,
                _ => more.mapper = v,
            }
        }
        Ok(old)
    }

    /// SetTextJustification: `extra` logical units over `breaks` break
    /// characters; no breaks, or an extra of 0, ends it.
    pub fn set_justification(&mut self, hdc: Handle, extra: i32, breaks: i32) -> Result<(), Failed> {
        self.dc_mut(hdc).ok_or(err::INVALID_HANDLE)?.more.justify = (extra, breaks);
        Ok(())
    }

    /// GetColorAdjustment and SetColorAdjustment: a structure whose size or
    /// a value of whose is outside Learn's ranges is
    /// ERROR_INVALID_PARAMETER.
    pub fn color_adjustment(&mut self, hdc: Handle, set: Option<ColorAdjustment>) -> Result<ColorAdjustment, Failed> {
        let more = &mut self.dc_mut(hdc).ok_or(err::INVALID_HANDLE)?.more;
        if let Some(a) = set {
            let gamma = |g: u16| (2500..=65000).contains(&g);
            let percent = |v: i16| (-100..=100).contains(&v);
            let ok = usize::from(a.size) == ColorAdjustment::SIZE
                && a.flags & !3 == 0
                && a.illuminant <= 8
                && gamma(a.red_gamma)
                && gamma(a.green_gamma)
                && gamma(a.blue_gamma)
                && a.reference_black <= 4000
                && (6000..=10000).contains(&a.reference_white)
                && percent(a.contrast)
                && percent(a.brightness)
                && percent(a.colorfulness)
                && percent(a.red_green_tint);
            if !ok {
                return Err(err::INVALID_PARAMETER);
            }
            more.adjust = a;
        }
        Ok(more.adjust)
    }

    // ------------------------------------------------------------ the bounding rectangle

    /// SetBoundsRect: the DCB_* state before the call. The rectangle, in
    /// logical units, joins the DC's with DCB_ACCUMULATE.
    pub fn set_bounds(&mut self, hdc: Handle, r: Option<Rect>, flags: u32) -> Result<u32, Failed> {
        let dc = self.dc(hdc).ok_or(err::INVALID_HANDLE)?;
        if flags & (dcb::ENABLE | dcb::DISABLE) == dcb::ENABLE | dcb::DISABLE || flags > 15 {
            return Err(err::INVALID_PARAMETER);
        }
        let add = r.filter(|_| flags & dcb::ACCUMULATE != 0).map(|r| Self::device_rect(dc, r));
        let more = &mut self.dc_mut(hdc).expect("dc").more;
        let old = if more.bounds_on { dcb::ENABLE } else { dcb::DISABLE }
            | if more.bounds.is_empty() { dcb::RESET } else { dcb::SET };
        if flags & dcb::RESET != 0 {
            more.bounds = Rect::default();
        }
        if let Some(r) = add {
            more.bounds = more.bounds.union(&r);
        }
        if flags & (dcb::ENABLE | dcb::DISABLE) != 0 {
            more.bounds_on = flags & dcb::ENABLE != 0;
        }
        Ok(old)
    }

    /// GetBoundsRect: the rectangle in logical units and the DCB_* state;
    /// DCB_RESET empties it afterwards.
    pub fn get_bounds(&mut self, hdc: Handle, flags: u32) -> Result<(Rect, u32), Failed> {
        let dc = self.dc_mut(hdc).ok_or(err::INVALID_HANDLE)?;
        let b = dc.more.bounds;
        let state = if b.is_empty() { dcb::RESET } else { dcb::SET };
        let lp = |x, y| dc.map.to_logical(x, y).unwrap_or((x, y));
        let (a, c) = (lp(b.left, b.top), lp(b.right, b.bottom));
        let r = if b.is_empty() { Rect::default() } else { Rect::new(a.0, a.1, c.0, c.1).normalized() };
        if flags & dcb::RESET != 0 {
            dc.more.bounds = Rect::default();
        }
        Ok((r, state))
    }

    /// Something was drawn within `area` (device units): what DCB_ENABLE
    /// accumulates, clipped to where the DC may draw (inferred).
    pub(super) fn drawn(&mut self, hdc: Handle, area: Rect) {
        let Some(dc) = self.dc(hdc).filter(|d| d.more.bounds_on) else { return };
        let area = area.intersect(&self.limit(dc));
        if !area.is_empty() {
            let b = &mut self.dc_mut(hdc).expect("dc").more.bounds;
            *b = b.union(&area);
        }
    }
}

/// The pixels within polygons, inside `limit`.
pub(super) fn polygons(polys: &[Vec<(f64, f64)>], winding: bool, limit: Rect) -> Region {
    let mut rows = crate::raster::Rows::new();
    crate::raster::polygon(polys, winding, limit, &mut rows);
    crate::raster::region(&rows)
}
