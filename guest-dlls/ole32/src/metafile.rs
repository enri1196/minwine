//! Metafiles as media and as pictures of objects (D1414), over gdi32's
//! functions for them.

use com::hr;
use nt_types::abi::{MetafilePict, Point, Rect, Size};
use ole_core::picture;

use crate::base::{HEAP, Vector, zeroed};
use crate::gdi;
use crate::handle::{Freed, HDc, HEnhMetafile, HMetafile, HPicture, Owned};
use crate::medium::{CF_ENHMETAFILE, Flat, GMEM_MOVEABLE, Locked, Screen, picture_of};
use crate::ptr::{GuestPtr, start_of, start_of_mut};

const MM_ANISOTROPIC: i32 = 8;

/// The metafile that gdi32 made of some bytes; NULL when they were none's.
fn made<H: Freed>(h: H) -> Result<Owned<H>, u32> {
    Owned::new(h).ok_or(hr::DV_E_CLIPFORMAT)
}

/// What gdi32's `get` puts into a buffer: it says how much without one.
fn filled(get: impl Fn(u32, GuestPtr<u8>) -> Result<u32, u32>) -> Result<Vector<u8>, u32> {
    let n = get(0, GuestPtr::null())?;
    let mut v = zeroed(n as usize)?;
    if n == 0 || get(n, start_of_mut(&mut v))? != n {
        return Err(hr::DV_E_STGMEDIUM);
    }
    Ok(v)
}

/// A picture of the size `size`, in hundredths of a millimetre, that is
/// stretched to where it is drawn.
pub fn stretching(size: [u32; 2]) -> MetafilePict {
    let [width, height] = size.map(u32::cast_signed);
    MetafilePict { mapping: MM_ANISOTROPIC, width, height, ..Default::default() }
}

/// The metafile a `METAFILEPICT`'s global block names, and its picture's size.
pub fn of_picture(h: HPicture) -> Result<Flat, u32> {
    let pict = Locked::of(h.into())?.read::<MetafilePict>();
    let pict = pict.filter(|p| p.metafile != 0).ok_or(hr::DV_E_STGMEDIUM)?;
    let data = filled(|n, out| gdi::GetMetaFileBitsEx(HMetafile::new(pict.metafile), n, out))?;
    // No other mapping mode is taken (native run r2).
    if pict.mapping != MM_ANISOTROPIC {
        return Err(hr::E_FAIL);
    }
    Ok(Flat { data, size: [pict.width, pict.height].map(i32::cast_unsigned) })
}

fn enhanced_bits(h: HEnhMetafile) -> Result<Vector<u8>, u32> {
    filled(|n, out| gdi::GetEnhMetaFileBits(h, n, out))
}

pub fn of_enhanced(h: HEnhMetafile) -> Result<Flat, u32> {
    let data = enhanced_bits(h)?;
    let size = picture::frame(&data).map_err(|_| hr::DV_E_STGMEDIUM)?;
    Ok(Flat { data, size })
}

/// The Windows metafile `data` as an enhanced one of the size `pict` says.
fn enhanced_from(data: &[u8], mut pict: MetafilePict) -> Result<Owned<HEnhMetafile>, u32> {
    made(gdi::SetWinMetaFileBits(data.len() as u32, start_of(data), HDc::NULL, GuestPtr::of(&mut pict))?)
}

/// The enhanced metafile `data` as a storage has it: a Windows one in
/// `MM_ANISOTROPIC`, in whose comments gdi32 keeps the enhanced one (inferred
/// from what native run r2 refused to load and what it loaded).
pub fn windows_with(data: &[u8]) -> Result<Vector<u8>, u32> {
    let emf = enhanced(data)?;
    let screen = Screen::get()?;
    filled(|n, out| gdi::GetWinMetaFileBits(emf.get(), n, out, MM_ANISOTROPIC, screen.dc()))
}

/// The way back from [`windows_with`]; what is no Windows metafile is an
/// invalid handle, as on Windows.
pub fn enhanced_in(data: &[u8], size: [u32; 2]) -> Result<Vector<u8>, u32> {
    const INVALID_HANDLE: u32 = 0x8007_0006;
    if !picture::is_windows(data) {
        return Err(INVALID_HANDLE);
    }
    enhanced_bits(enhanced_from(data, stretching(size)).map_err(|_| INVALID_HANDLE)?.get())
}

/// A global block with the `METAFILEPICT` of the metafile `data`.
pub fn picture(data: &[u8], size: [u32; 2]) -> Result<Owned<HPicture>, u32> {
    picture_of(GMEM_MOVEABLE, stretching(size), Some(windows(data)?))
}

/// The Windows metafile `data`.
fn windows(data: &[u8]) -> Result<Owned<HMetafile>, u32> {
    made(gdi::SetMetaFileBitsEx(data.len() as u32, start_of(data))?)
}

/// The enhanced metafile `data`.
pub fn enhanced(data: &[u8]) -> Result<Owned<HEnhMetafile>, u32> {
    made(gdi::SetEnhMetaFileBits(data.len() as u32, start_of(data))?)
}

/// The window of a DC that records a Windows metafile.
#[derive(Clone, Copy, Debug)]
pub struct Window {
    pub origin: Point,
    pub extent: Size,
}

/// Where a picture is drawn: the rectangle `to` of `dc`. When `dc` records a
/// Windows metafile, `window` is the one it has.
#[derive(Clone, Copy, Debug)]
pub struct Place {
    pub dc: HDc,
    pub to: Rect,
    pub window: Option<Window>,
}

/// Draw the metafile `data` of format `cf`, whose picture has the size `size`.
pub fn draw(data: &[u8], size: [u32; 2], cf: u32, place: &Place) -> Result<(), u32> {
    const ARITHMETIC_OVERFLOW: u32 = 0x8007_0216;
    const OBJ_METADC: u32 = 4;
    const GM_ADVANCED: i32 = 2;
    let records = gdi::GetObjectType(place.dc.into())? == OBJ_METADC;
    let drawn = match (cf, records) {
        // Windows cannot either, with this error (native run r2).
        (CF_ENHMETAFILE, true) => {
            place.window.ok_or(hr::E_INVALIDARG)?;
            return Err(ARITHMETIC_OVERFLOW);
        }
        (CF_ENHMETAFILE, false) => play(&enhanced(data)?, place)?,
        (_, true) => nested(data, size, place)?,
        // Its viewport cannot say where a world transform puts it.
        _ if gdi::GetGraphicsMode(place.dc)? == GM_ADVANCED => play(&enhanced_from(data, stretching(size))?, place)?,
        _ => stretched(data, size, place)?,
    };
    if drawn { Ok(()) } else { Err(hr::VIEW_E_DRAW) }
}

fn play(emf: &Owned<HEnhMetafile>, place: &Place) -> Result<bool, u32> {
    let mut to = place.to;
    // Nothing to draw is no error (native run r2).
    if to.left == to.right || to.top == to.bottom {
        return Ok(true);
    }
    Ok(gdi::PlayEnhMetaFile(place.dc, emf.get(), GuestPtr::of(&mut to))? != 0)
}

/// What a DC was set to, which it is again on drop.
struct Saved(HDc);

impl Saved {
    fn of(dc: HDc) -> Result<Option<Saved>, u32> {
        Ok((gdi::SaveDC(dc)? != 0).then_some(Saved(dc)))
    }
}

impl Drop for Saved {
    fn drop(&mut self) {
        const LAST: i32 = -1;
        let _ = gdi::RestoreDC(self.0, LAST);
    }
}

/// Play the Windows metafile `data` in `place`: its viewport is the rectangle,
/// and its window, until it sets one, the picture's size (inferred).
fn stretched(data: &[u8], size: [u32; 2], place: &Place) -> Result<bool, u32> {
    // What a device's coordinates hold (the limit is inferred; native run r2
    // has `E_FAIL` for rectangles to the ends of a LONG).
    const FARTHEST: u32 = 0x7FF_FFFF;
    let Rect { left, top, right, bottom } = place.to;
    if [left, top, right, bottom].iter().any(|v| v.unsigned_abs() > FARTHEST) {
        return Err(hr::E_FAIL);
    }
    let (dc, mf) = (place.dc, windows(data)?);
    let mut corners = [Point { x: left, y: top }, Point { x: right, y: bottom }];
    if gdi::LPtoDP(dc, start_of_mut(&mut corners), 2)? == 0 {
        return Ok(false);
    }
    let [from, to] = corners;
    let (width, height) = (to.x.wrapping_sub(from.x), to.y.wrapping_sub(from.y));
    // A size of 0 is none, and a negative one a ratio.
    let own = |size: u32, room: i32| match size.cast_signed().wrapping_abs() {
        0 => room.wrapping_abs().max(1),
        n => n,
    };
    let Some(_saved) = Saved::of(dc)? else { return Ok(false) };
    gdi::SetMapMode(dc, MM_ANISOTROPIC)?;
    gdi::SetWindowOrgEx(dc, 0, 0, GuestPtr::null())?;
    gdi::SetWindowExtEx(dc, own(size[0], width), own(size[1], height), GuestPtr::null())?;
    gdi::SetViewportOrgEx(dc, from.x, from.y, GuestPtr::null())?;
    gdi::SetViewportExtEx(dc, width, height, GuestPtr::null())?;
    Ok(gdi::PlayMetaFile(dc, mf.get())? != 0)
}

/// Play the Windows metafile `data` into the one `place`'s DC records, which
/// has a rectangle of its own only by its window: without that the arguments
/// are invalid (native run r2).
fn nested(data: &[u8], size: [u32; 2], place: &Place) -> Result<bool, u32> {
    let Window { origin, extent } = place.window.ok_or(hr::E_INVALIDARG)?;
    let Rect { left, top, right, bottom } = place.to;
    let window = [origin.x, origin.y, extent.cx, extent.cy];
    let mf = windows(&picture::nested(&HEAP, data, size, [left, top, right, bottom], window)?)?;
    let Some(_saved) = Saved::of(place.dc)? else { return Ok(false) };
    Ok(gdi::PlayMetaFile(place.dc, mf.get())? != 0)
}
