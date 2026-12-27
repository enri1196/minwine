//! Metafiles as media and as pictures of objects (D1414), over gdi32's
//! functions for them.

use com::hr;
use nt_types::abi::MetafilePict;
use nt_types::{narrow, wide};
use ole_core::picture;

use crate::base::{Vector, zeroed};
use crate::medium::{CF_ENHMETAFILE, Flat, GMEM_MOVEABLE, Screen, free_gdi, need, new_global, with_global};
use crate::ptr::{self, GuestPtr, addr_of};

const MM_TEXT: i32 = 1;
const MM_ISOTROPIC: i32 = 7;
const MM_ANISOTROPIC: i32 = 8;

/// A metafile that is gone on drop, by gdi32's function `free`.
struct Owned {
    h: u64,
    free: &'static [u8],
}

impl Drop for Owned {
    fn drop(&mut self) {
        free_gdi(self.free, self.h);
    }
}

fn enhanced_of(h: u64) -> Result<Owned, u32> {
    // Its bytes were not a metafile's.
    if h == 0 { Err(hr::DV_E_CLIPFORMAT) } else { Ok(Owned { h, free: b"DeleteEnhMetaFile\0" }) }
}

/// What gdi32's `get` puts into a buffer: it says how much without one.
fn filled(get: impl Fn(u64, u64) -> u64) -> Result<Vector<u8>, u32> {
    let n = get(0, 0) as u32;
    let mut v = zeroed(n as usize)?;
    if n == 0 || get(n.into(), v.as_mut_ptr() as u64) as u32 != n {
        return Err(hr::DV_E_STGMEDIUM);
    }
    Ok(v)
}

fn bits_of(get: &[u8], h: u64) -> Result<Vector<u8>, u32> {
    let f = need(get)?;
    filled(|n, at| ptr::call3(f, h, n, at))
}

/// The metafile a `METAFILEPICT`'s global block names, and its picture's size.
pub fn of_picture(h: u64) -> Result<Flat, u32> {
    let whole = |n| n >= size_of::<MetafilePict>() as u64;
    let pict = with_global(h, |p, n| whole(n).then(|| GuestPtr::<MetafilePict>::new(p).read()))?;
    let pict = pict.filter(|p| p.metafile != 0).ok_or(hr::DV_E_STGMEDIUM)?;
    let data = bits_of(b"GetMetaFileBitsEx\0", wide(pict.metafile))?;
    match pict.mapping {
        MM_ISOTROPIC | MM_ANISOTROPIC => Ok(Flat { data, size: [pict.width, pict.height].map(i32::cast_unsigned) }),
        // One whose units are fixed becomes one that fits any rectangle, which
        // is all that a presentation can say of it (inferred).
        MM_TEXT..MM_ISOTROPIC => scalable(&enhanced_from(&data, pict).map_err(|_| hr::DV_E_STGMEDIUM)?),
        _ => Err(hr::DV_E_STGMEDIUM),
    }
}

pub fn of_enhanced(h: u64) -> Result<Flat, u32> {
    let data = bits_of(b"GetEnhMetaFileBits\0", h)?;
    let size = picture::frame(&data).map_err(|_| hr::DV_E_STGMEDIUM)?;
    Ok(Flat { data, size })
}

/// The Windows metafile `data` as an enhanced one of the size `pict` says.
fn enhanced_from(data: &[u8], mut pict: MetafilePict) -> Result<Owned, u32> {
    let f = need(b"SetWinMetaFileBits\0")?;
    enhanced_of(ptr::call4(f, data.len() as u64, data.as_ptr() as u64, 0, addr_of(&mut pict)))
}

/// The enhanced metafile as a Windows one in `MM_ANISOTROPIC`.
fn scalable(emf: &Owned) -> Result<Flat, u32> {
    let f = need(b"GetWinMetaFileBits\0")?;
    let screen = Screen::get()?;
    let data = filled(|n, at| ptr::call5(f, emf.h, n, at, MM_ANISOTROPIC as u64, screen.0))?;
    Ok(Flat { data, size: of_enhanced(emf.h)?.size })
}

/// A global block with the `METAFILEPICT` of the metafile `data`.
pub fn picture(data: &[u8], size: [u32; 2]) -> Result<u64, u32> {
    let mf = windows_of(data)?;
    let [width, height] = size.map(u32::cast_signed);
    let pict = MetafilePict { mapping: MM_ANISOTROPIC, width, height, metafile: narrow(mf.h), ..Default::default() };
    let h = new_global(GMEM_MOVEABLE, size_of::<MetafilePict>() as u64, |p| GuestPtr::new(p).write(pict))?;
    core::mem::forget(mf);
    Ok(h)
}

fn windows_of(data: &[u8]) -> Result<Owned, u32> {
    let h = ptr::call2(need(b"SetMetaFileBitsEx\0")?, data.len() as u64, data.as_ptr() as u64);
    if h == 0 { Err(hr::DV_E_CLIPFORMAT) } else { Ok(Owned { h, free: b"DeleteMetaFile\0" }) }
}

/// The handle of the enhanced metafile `data`.
pub fn enhanced(data: &[u8]) -> Result<u64, u32> {
    let e = own_enhanced(data)?;
    let h = e.h;
    core::mem::forget(e);
    Ok(h)
}

fn own_enhanced(data: &[u8]) -> Result<Owned, u32> {
    enhanced_of(ptr::call2(need(b"SetEnhMetaFileBits\0")?, data.len() as u64, data.as_ptr() as u64))
}

/// Where a picture is drawn: the rectangle `to` of `dc`, its left, top, right
/// and bottom. When `dc` records a Windows metafile, `window` is the one it
/// has: the origin, then the extent.
pub struct Place {
    pub dc: u64,
    pub to: [i32; 4],
    pub window: Option<[i32; 4]>,
}

/// Draw the metafile `data` of format `cf`, whose picture has the size `size`.
pub fn draw(data: &[u8], size: [u32; 2], cf: u32, place: &Place) -> Result<(), u32> {
    const OBJ_METADC: u32 = 4;
    const GM_ADVANCED: u32 = 2;
    let dc = place.dc;
    let ask = |name: &[u8]| need(name).map(|f| ptr::call1(f, dc) as u32);
    let records = ask(b"GetObjectType\0")? == OBJ_METADC;
    let drawn = match (cf, records) {
        (CF_ENHMETAFILE, true) => {
            let w = scalable(&own_enhanced(data)?)?;
            nested(&w.data, w.size, place)?
        }
        (CF_ENHMETAFILE, false) => play(&own_enhanced(data)?, place)?,
        (_, true) => nested(data, size, place)?,
        // Its viewport cannot say where a world transform puts it.
        _ if ask(b"GetGraphicsMode\0")? == GM_ADVANCED => {
            let [width, height] = size.map(u32::cast_signed);
            let pict = MetafilePict { mapping: MM_ANISOTROPIC, width, height, ..Default::default() };
            play(&enhanced_from(data, pict)?, place)?
        }
        _ => stretched(data, size, place)?,
    };
    if drawn { Ok(()) } else { Err(hr::VIEW_E_DRAW) }
}

fn play(emf: &Owned, place: &Place) -> Result<bool, u32> {
    let mut to = place.to;
    Ok(ptr::call3(need(b"PlayEnhMetaFile\0")?, place.dc, emf.h, addr_of(&mut to)) as u32 != 0)
}

/// Run `f` between a `SaveDC` and its `RestoreDC`.
fn saved(dc: u64, f: impl FnOnce() -> Result<bool, u32>) -> Result<bool, u32> {
    let restore = need(b"RestoreDC\0")?;
    if ptr::call1(need(b"SaveDC\0")?, dc) as u32 == 0 {
        return Ok(false);
    }
    let r = f();
    ptr::call2(restore, dc, u64::from(u32::MAX));
    r
}

/// Play the Windows metafile `data` in `place`: its viewport is the rectangle,
/// and its window, until it sets one, the picture's size (inferred).
fn stretched(data: &[u8], size: [u32; 2], place: &Place) -> Result<bool, u32> {
    let (dc, mf, mut at) = (place.dc, windows_of(data)?, place.to);
    let play = need(b"PlayMetaFile\0")?;
    let word = |v: i32| u64::from(v.cast_unsigned());
    if ptr::call3(need(b"LPtoDP\0")?, dc, addr_of(&mut at), 2) as u32 == 0 {
        return Ok(false);
    }
    let room = [at[2].wrapping_sub(at[0]), at[3].wrapping_sub(at[1])];
    // A size of 0 is none, and a negative one a ratio.
    let own = |i: usize| match size[i].cast_signed().unsigned_abs() {
        0 => u64::from(room[i].unsigned_abs().max(1)),
        n => u64::from(n),
    };
    saved(dc, || {
        ptr::call2(need(b"SetMapMode\0")?, dc, MM_ANISOTROPIC as u64);
        ptr::call4(need(b"SetWindowOrgEx\0")?, dc, 0, 0, 0);
        ptr::call4(need(b"SetWindowExtEx\0")?, dc, own(0), own(1), 0);
        ptr::call4(need(b"SetViewportOrgEx\0")?, dc, word(at[0]), word(at[1]), 0);
        ptr::call4(need(b"SetViewportExtEx\0")?, dc, word(room[0]), word(room[1]), 0);
        Ok(ptr::call2(play, dc, mf.h) as u32 != 0)
    })
}

/// Play the Windows metafile `data` into the one `place`'s DC records, which
/// has a rectangle of its own only by its window.
fn nested(data: &[u8], size: [u32; 2], place: &Place) -> Result<bool, u32> {
    let window = place.window.ok_or(hr::VIEW_E_DRAW)?;
    let mf = windows_of(&picture::nested(&crate::base::HEAP, data, size, place.to, window)?)?;
    let play = need(b"PlayMetaFile\0")?;
    saved(place.dc, || Ok(ptr::call2(play, place.dc, mf.h) as u32 != 0))
}
