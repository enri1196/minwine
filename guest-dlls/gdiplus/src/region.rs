//! Regions, a graphics' clip, and its saved settings (D1623). GDI holds each
//! region, in whole units: a fraction is rounded (inferred: GDI+ keeps a
//! region's parts and rounds when it draws). The infinite region is the
//! rectangle that GDI+ gives for its bounds (Learn, `Region.MakeInfinite`; the
//! numbers are inferred).

use core::mem::size_of;

use guest_common::field;
use nt_types::abi::{GpRect, Point, Rect, RectF, RgnDataHeader, XForm};
use nt_types::window::GpTarget;

use crate::handle::{HRgn, OwnRgn};
use crate::imports::{self as im, HeapBlock};
use crate::matrix::Matrix;
use crate::objects::{MatrixObject, Region, Saved};
use crate::ptr::{GuestPtr, start_of_mut};
use crate::status::Status;
use crate::{Gp, Graphics, need_start};

/// The infinite region's near and far side.
const NEAR: i32 = -4_194_304;
const FAR: i32 = 4_194_304;

/// `CombineRgn`'s modes and what it answers for no region and an empty one.
const RGN_AND: i32 = 1;
const RGN_OR: i32 = 2;
const RGN_XOR: i32 = 3;
const RGN_DIFF: i32 = 4;
const RGN_COPY: i32 = 5;
const ERROR: i32 = 0;
const NULLREGION: i32 = 1;
const SIMPLEREGION: i32 = 2;

/// `v` rounded, half up, within the infinite region.
fn round(v: f64) -> i32 {
    let v = (v + 0.5).clamp(f64::from(NEAR), f64::from(FAR));
    let whole = v as i32;
    if f64::from(whole) > v { whole - 1 } else { whole }
}

fn rect_f(r: GpRect) -> RectF {
    RectF { x: r.x as f32, y: r.y as f32, width: r.width as f32, height: r.height as f32 }
}

impl OwnRgn {
    fn rect(left: i32, top: i32, right: i32, bottom: i32) -> Result<OwnRgn, Status> {
        OwnRgn::new(im::CreateRectRgn(left, top, right, bottom))
    }

    pub(crate) fn infinite() -> Result<OwnRgn, Status> {
        OwnRgn::rect(NEAR, NEAR, FAR, FAR)
    }

    /// The rectangle `r` through `m`. One of no width or height, or a negative
    /// one, is empty (inferred).
    fn of_rect(r: RectF, m: &Matrix) -> Result<OwnRgn, Status> {
        let [x, y, w, h] = [r.x, r.y, r.width, r.height].map(f64::from);
        if ![x, y, w, h].iter().all(|v| v.is_finite()) {
            return Err(Status::InvalidParameter);
        }
        if w <= 0.0 || h <= 0.0 {
            return OwnRgn::rect(0, 0, 0, 0);
        }
        let corners = [(x, y), (x + w, y), (x + w, y + h), (x, y + h)].map(|(x, y)| m.apply(x, y));
        let mut points = corners.map(|(x, y)| Point { x: round(x), y: round(y) });
        if m.is_upright() {
            let [a, _, b, _] = points;
            return OwnRgn::rect(a.x, a.y, b.x, b.y);
        }
        OwnRgn::new(im::CreatePolygonRgn(start_of_mut(&mut points), 4, 1))
    }

    pub(crate) fn copy(rgn: HRgn) -> Result<OwnRgn, Status> {
        let new = OwnRgn::rect(0, 0, 0, 0)?;
        // What is no region is a bad argument.
        if im::CombineRgn(new.rgn(), rgn, HRgn::NULL, RGN_COPY) == ERROR {
            return Err(Status::InvalidParameter);
        }
        Ok(new)
    }

    /// A copy of `rgn` through `m`. The infinite region and the empty one stay
    /// what they are.
    fn through(rgn: HRgn, m: &Matrix) -> Result<OwnRgn, Status> {
        if is_infinite(rgn) || box_of(rgn).0 == NULLREGION {
            return OwnRgn::copy(rgn);
        }
        if let Some((x, y)) = m.whole_move() {
            let new = OwnRgn::copy(rgn)?;
            im::OffsetRgn(new.rgn(), x, y);
            return Ok(new);
        }
        let size = im::GetRegionData(rgn, 0, GuestPtr::null());
        if (size as usize) < size_of::<RgnDataHeader>() {
            return Err(Status::InvalidParameter);
        }
        let data = HeapBlock::new(size.into()).ok_or(Status::OutOfMemory)?;
        im::GetRegionData(rgn, size, data.ptr());
        let [m11, m12, m21, m22, dx, dy] = m.elements()?;
        let mut x = XForm { m11, m12, m21, m22, dx, dy };
        OwnRgn::new(im::ExtCreateRegion(GuestPtr::of(&mut x), size, data.ptr()))
    }

    /// Combine it with `other` by a `CombineMode` (Learn).
    fn combine(&self, other: HRgn, mode: u32) -> Result<(), Status> {
        let own = self.rgn();
        let (a, b, how) = match mode {
            0 => (other, HRgn::NULL, RGN_COPY),
            1 => (own, other, RGN_AND),
            2 => (own, other, RGN_OR),
            3 => (own, other, RGN_XOR),
            4 => (own, other, RGN_DIFF),
            5 => (other, own, RGN_DIFF),
            _ => return Err(Status::InvalidParameter),
        };
        if im::CombineRgn(own, a, b, how) == ERROR { Err(Status::GenericError) } else { Ok(()) }
    }
}

/// The kind of a region and its box.
fn box_of(rgn: HRgn) -> (i32, Rect) {
    let mut r = Rect::default();
    (im::GetRgnBox(rgn, GuestPtr::of(&mut r)), r)
}

fn is_infinite(rgn: HRgn) -> bool {
    let (kind, r) = box_of(rgn);
    kind == SIMPLEREGION && (r.left, r.top, r.right, r.bottom) == (NEAR, NEAR, FAR, FAR)
}

fn bounds(rgn: HRgn) -> RectF {
    let r = box_of(rgn).1;
    let side = |v: i32| v as f32;
    RectF { x: side(r.left), y: side(r.top), width: side(r.right - r.left), height: side(r.bottom - r.top) }
}

fn delete(rgn: HRgn) {
    if !rgn.is_null() {
        drop(OwnRgn::new(rgn));
    }
}

// ------------------------------------------------------------ region objects

impl Gp<Region> {
    fn rgn(self) -> Result<HRgn, Status> {
        Ok(self.get()?.read().rgn)
    }

    /// Combine with `other`, which stays.
    fn combine(self, other: &OwnRgn, mode: u32) -> Result<(), Status> {
        let own = OwnRgn::copy(self.rgn()?)?;
        own.combine(other.rgn(), mode)?;
        self.replace(own)
    }

    fn replace(self, new: OwnRgn) -> Result<(), Status> {
        let at = self.get()?;
        let old = at.read().rgn;
        at.write(Region { rgn: new.into_rgn() });
        delete(old);
        Ok(())
    }
}

/// The region that `make` makes as an object at `out`.
fn give(out: GuestPtr<Gp<Region>>, make: impl FnOnce() -> Result<OwnRgn, Status>) -> Status {
    Status::of(|| {
        if out.is_null() {
            return Err(Status::InvalidParameter);
        }
        need_start()?;
        let rgn = make()?;
        let object = Gp::create(Region { rgn: rgn.rgn() })?;
        rgn.into_rgn();
        out.write(object);
        Ok(())
    })
}

const HERE: [f32; 6] = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];

fn plain_rect(r: RectF) -> Result<OwnRgn, Status> {
    OwnRgn::of_rect(r, &Matrix::of(HERE))
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipCreateRegion(region: GuestPtr<Gp<Region>>) -> Status {
    give(region, OwnRgn::infinite)
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipCreateRegionRect(rect: GuestPtr<RectF>, region: GuestPtr<Gp<Region>>) -> Status {
    give(region, || plain_rect(read(rect)?))
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipCreateRegionRectI(rect: GuestPtr<GpRect>, region: GuestPtr<Gp<Region>>) -> Status {
    give(region, || plain_rect(rect_f(read(rect)?)))
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipCreateRegionHrgn(rgn: HRgn, region: GuestPtr<Gp<Region>>) -> Status {
    give(region, || OwnRgn::copy(rgn))
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipCloneRegion(region: Gp<Region>, copy: GuestPtr<Gp<Region>>) -> Status {
    give(copy, || OwnRgn::copy(region.rgn()?))
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipDeleteRegion(region: Gp<Region>) -> Status {
    Status::of(|| {
        delete(region.rgn()?);
        region.destroy();
        Ok(())
    })
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipSetInfinite(region: Gp<Region>) -> Status {
    Status::of(|| region.replace(OwnRgn::infinite()?))
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipSetEmpty(region: Gp<Region>) -> Status {
    Status::of(|| region.replace(OwnRgn::rect(0, 0, 0, 0)?))
}

/// What `p` points to, which is there.
fn read<T: crate::ptr::Pod>(p: GuestPtr<T>) -> Result<T, Status> {
    if p.is_null() { Err(Status::InvalidParameter) } else { Ok(p.read()) }
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipCombineRegionRect(region: Gp<Region>, rect: GuestPtr<RectF>, mode: u32) -> Status {
    Status::of(|| region.combine(&plain_rect(read(rect)?)?, mode))
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipCombineRegionRectI(region: Gp<Region>, rect: GuestPtr<GpRect>, mode: u32) -> Status {
    Status::of(|| region.combine(&plain_rect(rect_f(read(rect)?))?, mode))
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipCombineRegionRegion(region: Gp<Region>, other: Gp<Region>, mode: u32) -> Status {
    Status::of(|| region.combine(&OwnRgn::copy(other.rgn()?)?, mode))
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipTranslateRegion(region: Gp<Region>, dx: f32, dy: f32) -> Status {
    Status::of(|| {
        let by = Matrix::of([1.0, 0.0, 0.0, 1.0, round(dx.into()) as f32, round(dy.into()) as f32]);
        region.replace(OwnRgn::through(region.rgn()?, &by)?)
    })
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipTranslateRegionI(region: Gp<Region>, dx: i32, dy: i32) -> Status {
    GdipTranslateRegion(region, dx as f32, dy as f32)
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipTransformRegion(region: Gp<Region>, matrix: Gp<MatrixObject>) -> Status {
    Status::of(|| {
        let by = Matrix::of(matrix.get()?.read().m);
        region.replace(OwnRgn::through(region.rgn()?, &by)?)
    })
}

/// Answer a question about a region on a graphics. Its scale changes none of
/// the answers.
fn ask(region: Gp<Region>, graphics: Gp<Graphics>, out: GuestPtr<i32>, answer: fn(HRgn) -> bool) -> Status {
    Status::of(|| {
        let rgn = region.rgn()?;
        graphics.target()?;
        if out.is_null() {
            return Err(Status::InvalidParameter);
        }
        out.write(i32::from(answer(rgn)));
        Ok(())
    })
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipIsEmptyRegion(region: Gp<Region>, graphics: Gp<Graphics>, result: GuestPtr<i32>) -> Status {
    ask(region, graphics, result, |rgn| box_of(rgn).0 == NULLREGION)
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipIsInfiniteRegion(
    region: Gp<Region>,
    graphics: Gp<Graphics>,
    result: GuestPtr<i32>,
) -> Status {
    ask(region, graphics, result, is_infinite)
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipIsEqualRegion(
    region: Gp<Region>,
    other: Gp<Region>,
    graphics: Gp<Graphics>,
    result: GuestPtr<i32>,
) -> Status {
    Status::of(|| {
        let (a, b) = (region.rgn()?, other.rgn()?);
        graphics.target()?;
        if result.is_null() {
            return Err(Status::InvalidParameter);
        }
        result.write(i32::from(im::EqualRgn(a, b) != 0));
        Ok(())
    })
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipGetRegionBounds(
    region: Gp<Region>,
    graphics: Gp<Graphics>,
    rect: GuestPtr<RectF>,
) -> Status {
    Status::of(|| {
        let rgn = region.rgn()?;
        graphics.target()?;
        if rect.is_null() {
            return Err(Status::InvalidParameter);
        }
        rect.write(bounds(rgn));
        Ok(())
    })
}

/// A GDI region of the program's, in `graphics`' device pixels, or in the
/// region's own units without one; NULL for the infinite region (Learn,
/// `Region.GetHrgn`).
#[unsafe(no_mangle)]
pub extern "system" fn GdipGetRegionHRgn(region: Gp<Region>, graphics: Gp<Graphics>, out: GuestPtr<HRgn>) -> Status {
    Status::of(|| {
        let rgn = region.rgn()?;
        if out.is_null() {
            return Err(Status::InvalidParameter);
        }
        let new = if is_infinite(rgn) {
            HRgn::NULL
        } else if graphics.is_null() {
            OwnRgn::copy(rgn)?.into_rgn()
        } else {
            OwnRgn::through(rgn, &to_device(&graphics.target()?.read()))?.into_rgn()
        };
        out.write(new);
        Ok(())
    })
}

// ------------------------------------------------------------ clips

/// From world units to device pixels.
fn to_device(t: &GpTarget) -> Matrix {
    Matrix::world(t).scaled(t.scale)
}

impl Gp<Graphics> {
    /// The clip, a region of the caller's.
    fn clip(self) -> Result<OwnRgn, Status> {
        match self.target()?.read().clip {
            0 => OwnRgn::infinite(),
            h => OwnRgn::copy(HRgn::from_wide(h)),
        }
    }

    /// Replace the clip; an infinite one is none.
    fn set_clip(self, new: OwnRgn) -> Result<(), Status> {
        let at = field!(self.target()?, GpTarget.clip);
        let old = at.read();
        at.write(if is_infinite(new.rgn()) { 0 } else { new.into_rgn().wide() });
        delete(HRgn::from_wide(old));
        Ok(())
    }

    fn combine_clip(self, with: &OwnRgn, mode: u32) -> Result<(), Status> {
        let clip = self.clip()?;
        clip.combine(with.rgn(), mode)?;
        self.set_clip(clip)
    }

    /// The clip in world units.
    fn world_clip(self) -> Result<OwnRgn, Status> {
        let back = to_device(&self.target()?.read()).inverse().ok_or(Status::InvalidParameter)?;
        OwnRgn::through(self.clip()?.rgn(), &back)
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipSetClipRect(
    graphics: Gp<Graphics>,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    mode: u32,
) -> Status {
    Status::of(|| {
        let to = to_device(&graphics.target()?.read());
        graphics.combine_clip(&OwnRgn::of_rect(RectF { x, y, width, height }, &to)?, mode)
    })
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipSetClipRectI(
    graphics: Gp<Graphics>,
    x: i32,
    y: i32,
    width: i32,
    height: i32,
    mode: u32,
) -> Status {
    GdipSetClipRect(graphics, x as f32, y as f32, width as f32, height as f32, mode)
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipSetClipRegion(graphics: Gp<Graphics>, region: Gp<Region>, mode: u32) -> Status {
    Status::of(|| {
        let to = to_device(&graphics.target()?.read());
        graphics.combine_clip(&OwnRgn::through(region.rgn()?, &to)?, mode)
    })
}

/// A GDI region is in device pixels.
#[unsafe(no_mangle)]
pub extern "system" fn GdipSetClipHrgn(graphics: Gp<Graphics>, rgn: HRgn, mode: u32) -> Status {
    Status::of(|| graphics.combine_clip(&OwnRgn::copy(rgn)?, mode))
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipResetClip(graphics: Gp<Graphics>) -> Status {
    Status::of(|| graphics.set_clip(OwnRgn::infinite()?))
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipTranslateClip(graphics: Gp<Graphics>, dx: f32, dy: f32) -> Status {
    Status::of(|| {
        // The move is in world units, turned and scaled as they are.
        let to = to_device(&graphics.target()?.read());
        let ((x0, y0), (x, y)) = (to.apply(0.0, 0.0), to.apply(dx.into(), dy.into()));
        let by = Matrix::of([1.0, 0.0, 0.0, 1.0, round(x - x0) as f32, round(y - y0) as f32]);
        graphics.set_clip(OwnRgn::through(graphics.clip()?.rgn(), &by)?)
    })
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipTranslateClipI(graphics: Gp<Graphics>, dx: i32, dy: i32) -> Status {
    GdipTranslateClip(graphics, dx as f32, dy as f32)
}

/// The clip becomes `region`'s, in world units.
#[unsafe(no_mangle)]
pub extern "system" fn GdipGetClip(graphics: Gp<Graphics>, region: Gp<Region>) -> Status {
    Status::of(|| {
        region.get()?;
        region.replace(graphics.world_clip()?)
    })
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipGetClipBounds(graphics: Gp<Graphics>, rect: GuestPtr<RectF>) -> Status {
    Status::of(|| {
        let clip = graphics.world_clip()?;
        if rect.is_null() {
            return Err(Status::InvalidParameter);
        }
        rect.write(bounds(clip.rgn()));
        Ok(())
    })
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipGetClipBoundsI(graphics: Gp<Graphics>, rect: GuestPtr<GpRect>) -> Status {
    Status::of(|| {
        let clip = graphics.world_clip()?;
        if rect.is_null() {
            return Err(Status::InvalidParameter);
        }
        let r = box_of(clip.rgn()).1;
        rect.write(GpRect { x: r.left, y: r.top, width: r.right - r.left, height: r.bottom - r.top });
        Ok(())
    })
}

#[unsafe(no_mangle)]
pub extern "system" fn GdipIsClipEmpty(graphics: Gp<Graphics>, result: GuestPtr<i32>) -> Status {
    Status::of(|| {
        let clip = graphics.clip()?;
        if result.is_null() {
            return Err(Status::InvalidParameter);
        }
        result.write(i32::from(box_of(clip.rgn()).0 == NULLREGION));
        Ok(())
    })
}

// ------------------------------------------------------------ saved settings

/// Its settings but for where it draws: `state` is what
/// `GdipRestoreGraphics` takes.
#[unsafe(no_mangle)]
pub extern "system" fn GdipSaveGraphics(graphics: Gp<Graphics>, state: GuestPtr<u32>) -> Status {
    Status::of(|| {
        let mut target = graphics.target()?.read();
        let g = graphics.get()?;
        if state.is_null() {
            return Err(Status::InvalidParameter);
        }
        let block = HeapBlock::new(size_of::<Saved>() as u64).ok_or(Status::OutOfMemory)?;
        if target.clip != 0 {
            target.clip = graphics.clip()?.into_rgn().wide();
        }
        let Graphics { unit, page_scale, quality, states, saved, .. } = g.read();
        let id = states.wrapping_add(1).max(1);
        let new = block.into_ptr::<Saved>();
        new.write(Saved { next: saved, id, unit, page_scale, quality, target });
        field!(g, Graphics.states).write(id);
        field!(g, Graphics.saved).write(new);
        state.write(id);
        Ok(())
    })
}

/// Take the latest saved settings off, which the caller has now.
fn pop(g: GuestPtr<Graphics>) -> Option<Saved> {
    let at = field!(g, Graphics.saved);
    let block = HeapBlock::from_ptr(at.read())?;
    let saved = block.ptr::<Saved>().read();
    at.write(saved.next);
    Some(saved)
}

/// The settings of `state`, and those saved after it are gone (Learn,
/// `Graphics::Restore`). A state that is not there, one restored already for
/// instance, changes nothing (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn GdipRestoreGraphics(graphics: Gp<Graphics>, state: u32) -> Status {
    Status::of(|| {
        let target = graphics.target()?;
        let g = graphics.get()?;
        let mut at = field!(g, Graphics.saved).read();
        while !at.is_null() && field!(at, Saved.id).read() != state {
            at = field!(at, Saved.next).read();
        }
        if at.is_null() {
            return Ok(());
        }
        while let Some(saved) = pop(g) {
            if saved.id == state {
                delete(HRgn::from_wide(target.read().clip));
                target.write(saved.target);
                field!(g, Graphics.unit).write(saved.unit);
                field!(g, Graphics.page_scale).write(saved.page_scale);
                field!(g, Graphics.quality).write(saved.quality);
                break;
            }
            delete(HRgn::from_wide(saved.target.clip));
        }
        Ok(())
    })
}

/// Free what a graphics that goes away saved, and its clip.
pub(crate) fn drop_states(g: GuestPtr<Graphics>) {
    while let Some(saved) = pop(g) {
        delete(HRgn::from_wide(saved.target.clip));
    }
    delete(HRgn::from_wide(field!(g, Graphics.target).read().clip));
}
