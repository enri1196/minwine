//! The rest of a DC's state, and region objects (P10, D1310). A DC keeps what these functions set in one field, [`Extra`],
//! made in `new_dc` and copied by SaveDC like everything else.

use super::path::PathState;
use super::*;
use crate::raster::{self, Work};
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

pub const ICM_OFF: u32 = 1;
pub const ICM_ON: u32 = 2;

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

/// The bounding rectangle once DCB_RESET has emptied it: the first rectangle
/// that joins it is all there is. A new DC's is the point 0, 0 instead, which
/// SetBoundsRect's rectangle joins (runs 51923981536 and 52106714478).
const NO_BOUNDS: Rect = Rect { left: i32::MAX, top: i32::MAX, right: i32::MIN, bottom: i32::MIN };

/// What P10's functions keep in a DC.
///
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
    /// The arc direction on the device that playing a metafile asks for,
    /// whatever the graphics mode and the mapping (P11).
    pub played_direction: Option<u32>,
    /// What drawing on a metafile's DC covered since it was last asked
    /// ([`Gdi::covered`]), in device units (P11).
    pub cover: Rect,
    /// SetColorSpace's colour space (`None`: the stock one) and SetICMMode's
    /// mode, ICM_OFF or ICM_ON (P11).
    pub color_space: Option<Handle>,
    pub icm_mode: u32,
    /// The DC has had a world transform other than the identity.
    pub had_world: bool,
    /// An information context (CreateIC): drawing on it shows nothing.
    pub info: bool,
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
            played_direction: None,
            cover: Rect::default(),
            color_space: None,
            icm_mode: ICM_OFF,
            had_world: false,
            info: false,
        }
    }
}

/// Whether a coordinate fits a region (28 bits, run r1's rgn-huge).
fn fits(v: i32) -> bool {
    (region::MIN_COORD..=region::MAX_COORD).contains(&v)
}

pub(super) fn fits_rect(r: &Rect) -> bool {
    fits(r.left) && fits(r.top) && fits(r.right) && fits(r.bottom)
}

/// The region of the pixels within polygons, inside `limit`; one that takes
/// more than [`Work::REGION`] is ERROR_NOT_ENOUGH_MEMORY.
pub(super) fn polygons<'a>(
    polys: impl Iterator<Item = &'a [(f64, f64)]>,
    winding: bool,
    limit: Rect,
) -> Result<Region, Failed> {
    raster::polygon_region(polys, winding, limit, Work::REGION).ok_or(err::NOT_ENOUGH_MEMORY)
}

impl Gdi {
    // ------------------------------------------------------------ regions

    /// CreatePolygonRgn and CreatePolyPolygonRgn: the pixels inside, by the
    /// ALTERNATE (1) or WINDING (2) rule. Another mode fails without an
    /// error code and a polygon of one point with ERROR_INVALID_PARAMETER
    /// (run 51923981536).
    pub fn create_poly_rgn(&mut self, polys: &[Vec<(i32, i32)>], mode: i32) -> Result<Handle, Failed> {
        let pts = || polys.iter().flatten();
        if !(1..=2).contains(&mode) {
            return Err(0);
        }
        if polys.is_empty() || polys.iter().any(|p| p.len() < 2) || !pts().all(|p| fits(p.0) && fits(p.1)) {
            return Err(err::INVALID_PARAMETER);
        }
        let bounds = pts().fold(Rect::default(), |a, p| a.union(&Rect::new(p.0, p.1, p.0 + 1, p.1 + 1)));
        let polys: Vec<Vec<(f64, f64)>> =
            polys.iter().map(|p| p.iter().map(|&(x, y)| (f64::from(x), f64::from(y))).collect()).collect();
        let r = polygons(polys.iter().map(Vec::as_slice), mode == 2, bounds)?;
        self.add(Object::Region(r))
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
    /// the transform when there is one; one whose corners are in the wrong
    /// order is left out (run 51923981536). At most [`Work::REGION`]'s
    /// rectangles, given and made.
    pub fn ext_create_region(&mut self, m: Option<Matrix>, rects: &[Rect]) -> Result<Handle, Failed> {
        if rects.len() > Work::REGION.rects {
            return Err(err::NOT_ENOUGH_MEMORY);
        }
        let m = m.unwrap_or(Matrix::IDENTITY);
        let mut parts: Vec<[(f64, f64); 4]> = Vec::with_capacity(rects.len());
        let mut bounds = Rect::default();
        for r in rects.iter().filter(|r| !r.is_empty()) {
            // Every part goes the same way round, so the winding rule over
            // all of them is their union.
            let c = [(r.left, r.top), (r.right, r.top), (r.right, r.bottom), (r.left, r.bottom)]
                .map(|(x, y)| m.apply(f64::from(x), f64::from(y)));
            let i = c.map(|p| (xform::round(p.0), xform::round(p.1)));
            let of = |v: [i32; 4]| (v.into_iter().min().unwrap_or(0), v.into_iter().max().unwrap_or(0));
            let ((left, right), (top, bottom)) = (of(i.map(|p| p.0)), of(i.map(|p| p.1)));
            let b = Rect::new(left, top, right, bottom);
            if !fits_rect(&b) {
                return Err(err::INVALID_PARAMETER);
            }
            bounds = bounds.union(&b);
            parts.push(if m.axis_aligned() {
                [(left, top), (right, top), (right, bottom), (left, bottom)].map(|(x, y)| (f64::from(x), f64::from(y)))
            } else {
                c
            });
        }
        let r = polygons(parts.iter().map(<[_; 4]>::as_slice), true, bounds)?;
        self.add(Object::Region(r))
    }

    // ------------------------------------------------------------ clipping

    /// The type of what the DC may draw on.
    fn drawable_kind(&self, dc: &Dc) -> Result<i32, Failed> {
        Ok(Self::clip_region(dc, self.dc_bounds(dc))?.kind())
    }

    /// OffsetClipRgn (logical units): the clip's type.
    pub fn offset_clip(&mut self, hdc: Handle, x: i32, y: i32) -> Result<i32, Failed> {
        let mut dc = self.dc(hdc).ok_or(err::INVALID_HANDLE)?.clone();
        let m = dc.map.matrix();
        let (fx, fy) = (f64::from(x), f64::from(y));
        let (dx, dy) = (xform::round(fx * m.m11 + fy * m.m21), xform::round(fx * m.m12 + fy * m.m22));
        dc.clip = dc.clip.map(|c| c.offset(dx, dy));
        let kind = self.drawable_kind(&dc)?;
        self.dc_mut(hdc).ok_or(err::INVALID_HANDLE)?.clip = dc.clip;
        Ok(kind)
    }

    /// GetRandomRgn: the clip region (1), the meta region (2) or both
    /// intersected (3) into `hrgn`; `false` when there is none and for an
    /// unknown index (run 51923981536). The system
    /// region (4, SYSRGN) is the runtime's, through [`Gdi::system_region`].
    pub fn random_region(&mut self, hdc: Handle, hrgn: Handle, which: i32) -> Result<bool, Failed> {
        let dc = self.dc(hdc).ok_or(err::INVALID_HANDLE)?;
        let r = match which {
            1 => dc.clip.clone(),
            2 => dc.more.meta.clone(),
            3 => match (&dc.clip, &dc.more.meta) {
                (Some(a), Some(b)) => Some(a.intersect(b)?),
                (a, b) => a.clone().or_else(|| b.clone()),
            },
            _ => None,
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
        let r = self.visible(&dc, frames, screen)?.offset(origin.0, origin.1);
        self.set_region(hrgn, r);
        Ok(())
    }

    /// SetMetaRgn: the clip region intersected with the meta region becomes
    /// the meta region, and the clip region goes; the new meta region's
    /// type (with neither region, that of what the DC can draw on). A
    /// refused intersection leaves both as they were.
    pub fn set_meta(&mut self, hdc: Handle) -> Result<i32, Failed> {
        let dc = self.dc_mut(hdc).ok_or(err::INVALID_HANDLE)?;
        if let Some(c) = &dc.clip {
            dc.more.meta = Some(match &dc.more.meta {
                Some(m) => m.intersect(c)?,
                None => c.clone(),
            });
            dc.clip = None;
        }
        match dc.more.meta.as_ref().map(Region::kind) {
            Some(kind) => Ok(kind),
            None => self.drawable_kind(self.dc(hdc).ok_or(err::INVALID_HANDLE)?),
        }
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

    // ------------------------------------------------------------ mapping

    /// LPtoDP: each logical point on the device. Against Learn ("exceed 27
    /// bits") it does not fail for one out of range: that one is where the
    /// origins are, as if its product with the transform were 0 (one sample of
    /// run 51923981536).
    pub fn lp_to_dp(&self, hdc: Handle, pts: &[(i32, i32)]) -> Result<Vec<(i32, i32)>, Failed> {
        let map = &self.dc(hdc).ok_or(err::INVALID_HANDLE)?.map;
        let m = map.matrix();
        let on_device = |&(x, y): &(i32, i32)| {
            let one = |a: f64, b: f64, d: f64| {
                let v = f64::from(x) * a + f64::from(y) * b;
                xform::round(if v.abs() < f64::from(1u32 << 31) { v + d } else { d })
            };
            (one(m.m11, m.m21, m.dx), one(m.m12, m.m22, m.dy))
        };
        Ok(pts.iter().map(on_device).collect())
    }

    /// ModifyWorldTransform (Learn): MWT_IDENTITY (1), `m` before the DC's
    /// transform (MWT_LEFTMULTIPLY, 2) or after it (MWT_RIGHTMULTIPLY, 3).
    /// Mode 4, which Learn does not have, takes `m` as SetWorldTransform
    /// does; any other fails without an error code (run 51923981536; that 4
    /// replaces the transform is inferred). As with [`Gdi::set_world`], only in
    /// GM_ADVANCED and only an invertible transform.
    pub fn modify_world(&mut self, hdc: Handle, mode: u32, m: Option<Matrix>) -> Result<(), Failed> {
        let old = self.dc(hdc).ok_or(err::INVALID_HANDLE)?.map.world;
        let new = match (mode, m) {
            (1, _) => Matrix::IDENTITY,
            (2, Some(m)) => m.then(&old),
            (3, Some(m)) => old.then(&m),
            (4, Some(m)) => m,
            _ => return Err(0),
        };
        self.set_world(hdc, new)
    }

    /// GetWorldTransform and GetTransform: the transform between two of the
    /// DC's spaces. The selectors of the last three are not documented: run
    /// 51923981536 found these four and no other. A failure sets no error.
    pub fn get_transform(&self, hdc: Handle, which: u64) -> Result<Matrix, Failed> {
        let map = &self.dc(hdc).ok_or(0u32)?.map;
        match which {
            sel::WORLD_TO_PAGE => Ok(map.world),
            sel::PAGE_TO_DEVICE => Ok(map.page()),
            sel::WORLD_TO_DEVICE => Ok(map.matrix()),
            sel::DEVICE_TO_WORLD => map.matrix().invert().ok_or(0),
            _ => Err(0),
        }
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
            sel::VALUE_ICM_MODE => (ICM_OFF..=ICM_ON).contains(&v),
            sel::VALUE_PLAYED_DIRECTION => v <= AD_CLOCKWISE,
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
            sel::VALUE_ICM_MODE => more.icm_mode,
            sel::VALUE_PLAYED_DIRECTION => more.played_direction.unwrap_or(0),
            _ => return Err(err::INVALID_PARAMETER),
        };
        if let Some(v) = set {
            match which {
                sel::VALUE_ARC_DIRECTION => more.arc_direction = v,
                sel::VALUE_MITER => more.miter = f32::from_bits(v),
                sel::VALUE_CHAR_EXTRA => more.char_extra = v as i32,
                sel::VALUE_ICM_MODE => more.icm_mode = v,
                sel::VALUE_PLAYED_DIRECTION => more.played_direction = (v != 0).then_some(v),
                _ => more.mapper = v,
            }
        }
        Ok(old)
    }

    /// SetTextCharacterExtra's value and SetTextJustification's two, in
    /// logical units.
    pub fn text_spacing(&self, hdc: Handle) -> Result<(i32, (i32, i32)), Failed> {
        let more = &self.dc(hdc).ok_or(err::INVALID_HANDLE)?.more;
        Ok((more.char_extra, more.justify))
    }

    /// SetTextJustification: `extra` logical units over `breaks` break
    /// characters; no breaks, or an extra of 0, ends it. The running error term
    /// that Learn speaks of does not show: in native run 51923981536 each run
    /// of a line gets what the first gets (D1404).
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
    /// logical units, joins the DC's with DCB_ACCUMULATE: on a DC whose own was
    /// never reset the point 0, 0 is in it ([`NO_BOUNDS`]), which it is not
    /// for what is drawn.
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
            more.bounds = NO_BOUNDS;
        }
        if let Some(r) = add {
            let b = more.bounds;
            more.bounds = Rect::new(b.left.min(r.left), b.top.min(r.top), b.right.max(r.right), b.bottom.max(r.bottom));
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
            dc.more.bounds = NO_BOUNDS;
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
