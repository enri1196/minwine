//! What data objects hand over: `STGMEDIUM`s, and the clipboard handles
//! they are made from and turned into (D1319, D1414).

use core::sync::atomic::{AtomicBool, Ordering};

use com::hr;
use guest_common::invoke;
use guest_common::object::{Com, check, received};
use nt_types::abi::{
    Bitmap, BitmapInfoHeader, FormatEtc, IDataObjectVtbl, IStorageVtbl, IStreamVtbl, MetafilePict, StgMedium,
};
use nt_types::{Ptr, SPtr, narrow, wide};
use ole_core::{dib::Dib, doc};

use crate::handle::HGlobal;
use crate::imports::{self as k, GlobalBlock};
use crate::lockbytes::{CreateILockBytesOnHGlobal, GetHGlobalFromILockBytes};
use crate::metafile;
use crate::old::base::{Vector, copied};
use crate::old::stamps;
use crate::ptr::{self, GuestPtr, addr_of};
use crate::storage::{StgCreateDocfileOnILockBytes, StgOpenStorageOnILockBytes};
use guest_common::handle::{HModule, Handle};

pub const HGLOBAL: u32 = 1;
pub const ISTREAM: u32 = 4;
pub const ISTORAGE: u32 = 8;
pub const GDI: u32 = 16;
pub const MFPICT: u32 = 32;
pub const ENHMF: u32 = 64;

pub const CF_BITMAP: u32 = 2;
pub const CF_METAFILEPICT: u32 = 3;
pub const CF_DIB: u32 = 8;
pub const CF_PALETTE: u32 = 9;
pub const CF_ENHMETAFILE: u32 = 14;

pub const GMEM_MOVEABLE: u32 = 2;
/// A storage in memory only ole32 sees.
const PRIVATE: u32 = doc::STGM_READWRITE | doc::STGM_SHARE_EXCLUSIVE;

/// The medium a clipboard format's handle is.
pub fn natural(cf: u32) -> u32 {
    match cf {
        CF_BITMAP | CF_PALETTE => GDI,
        CF_METAFILEPICT => MFPICT,
        CF_ENHMETAFILE => ENHMF,
        _ => HGLOBAL,
    }
}

/// gdi32's function `name` (with its NUL). gdi32 is loaded when it is first
/// needed: a program of storages alone has no use for it.
pub fn gdi(name: &[u8]) -> Option<u64> {
    const LOAD_LIBRARY_SEARCH_SYSTEM32: u32 = 0x800;
    let mut dll = [0u16; 10];
    for (d, c) in dll.iter_mut().zip("gdi32.dll".encode_utf16()) {
        *d = c;
    }
    let at = addr_of(&mut dll);
    let m = match k::GetModuleHandleW(at) {
        0 => k::LoadLibraryExW(GuestPtr::new(at), Handle::NULL, LOAD_LIBRARY_SEARCH_SYSTEM32),
        m => HModule::from_wide(m),
    };
    let f = if m.is_null() { 0 } else { k::GetProcAddress(m, ptr::start_of(name)) };
    if f == 0 {
        static NOTED: AtomicBool = AtomicBool::new(false);
        if !NOTED.swap(true, Ordering::Relaxed) {
            crate::dragdrop::log(b"ole32: gdi32 has no function for a GDI object");
        }
    }
    (f != 0).then_some(f)
}

/// What a gdi32 function made.
pub fn made(h: u64) -> Result<u64, u32> {
    if h == 0 { Err(hr::E_OUTOFMEMORY) } else { Ok(h) }
}

pub fn need(name: &[u8]) -> Result<u64, u32> {
    gdi(name).ok_or(hr::E_OUTOFMEMORY)
}

pub fn free_gdi(name: &[u8], h: u64) {
    if let Some(f) = gdi(name) {
        ptr::call1(f, h);
    }
}

/// Free a GDI medium's handle.
pub fn delete_gdi(kind: u32, h: u64) {
    match kind {
        GDI => free_gdi(b"DeleteObject\0", h),
        ENHMF => free_gdi(b"DeleteEnhMetaFile\0", h),
        MFPICT => {
            if let Ok(mf) = with_global(h, metafile_of)
                && mf != 0
            {
                free_gdi(b"DeleteMetaFile\0", mf);
            }
            drop(GlobalBlock::from_raw(h));
        }
        _ => {}
    }
}

/// The metafile a locked `METAFILEPICT` names.
fn metafile_of(p: u64, n: u64) -> u64 {
    if n < size_of::<MetafilePict>() as u64 { 0 } else { wide(GuestPtr::<MetafilePict>::new(p).read().metafile) }
}

/// Run `f` with the address and size of the bytes of the global block `h`.
pub fn with_global<R>(h: u64, f: impl FnOnce(u64, u64) -> R) -> Result<R, u32> {
    let h = HGlobal::from_wide(h);
    let p = if h.is_null() { 0 } else { k::GlobalLock(h).addr() };
    if p == 0 {
        return Err(hr::DV_E_STGMEDIUM);
    }
    let r = f(p, k::GlobalSize(h));
    k::GlobalUnlock(h);
    Ok(r)
}

/// A new global block filled by `f`, which gets its address.
pub fn new_global(flags: u32, n: u64, f: impl FnOnce(u64)) -> Result<u64, u32> {
    let b = GlobalBlock::with_flags(flags, n).ok_or(hr::E_OUTOFMEMORY)?;
    if n != 0 {
        with_global(b.addr(), |p, _| f(p))?;
    }
    Ok(b.into_raw())
}

pub fn global_from(data: &[u8]) -> Result<u64, u32> {
    let n = data.len() as u64;
    new_global(GMEM_MOVEABLE, n, |p| ptr::copy(p, data.as_ptr() as u64, n))
}

/// A copy of the clipboard handle `h` of format `cf`.
pub fn duplicate(h: u64, cf: u32, flags: u32) -> Result<u64, u32> {
    match cf {
        _ if h == 0 => Err(hr::DV_E_STGMEDIUM),
        CF_BITMAP => duplicate_bitmap(h),
        CF_PALETTE => duplicate_palette(h),
        CF_ENHMETAFILE => made(ptr::call2(need(b"CopyEnhMetaFileW\0")?, h, 0)),
        CF_METAFILEPICT => {
            let from = with_global(h, |p, n| {
                (n >= size_of::<MetafilePict>() as u64).then(|| GuestPtr::<MetafilePict>::new(p).read())
            })?;
            let from = from.ok_or(hr::DV_E_STGMEDIUM)?;
            // A dead metafile is no error (native run r2); that the copy has
            // none then is inferred.
            let copy = ptr::call2(need(b"CopyMetaFileW\0")?, wide(from.metafile), 0);
            let to = MetafilePict { metafile: narrow(copy), ..from };
            new_global(flags, size_of::<MetafilePict>() as u64, |p| GuestPtr::<MetafilePict>::new(p).write(to))
                .inspect_err(|_| free_gdi(b"DeleteMetaFile\0", copy))
        }
        _ => with_global(h, |from, n| new_global(flags, n, |to| ptr::copy(to, from, n)))?,
    }
}

/// A new bitmap with the size and the bits of `h`, for no device.
fn duplicate_bitmap(h: u64) -> Result<u64, u32> {
    let n = size_of::<Bitmap>() as u32;
    let mut b = Bitmap::default();
    if ptr::call3(need(b"GetObjectW\0")?, h, u64::from(n), addr_of(&mut b)) as u32 != n {
        return Err(hr::DV_E_STGMEDIUM);
    }
    let size = u64::from(b.width_bytes.unsigned_abs()) * u64::from(b.height.unsigned_abs()) * u64::from(b.planes);
    let size = u32::try_from(size).map_err(|_| hr::E_OUTOFMEMORY)?;
    let mut bits = crate::old::base::zeroed(size as usize)?;
    let at = bits.as_mut_ptr() as u64;
    if ptr::call3(need(b"GetBitmapBits\0")?, h, u64::from(size), at) as u32 != size {
        return Err(hr::DV_E_STGMEDIUM);
    }
    let sizes = [b.width, b.height].map(|n| u64::from(n.unsigned_abs()));
    let [planes, depth] = [b.planes, b.bits_pixel].map(u64::from);
    made(ptr::call5(need(b"CreateBitmap\0")?, sizes[0], sizes[1], planes, depth, at))
}

/// A new palette with the entries of `h`.
fn duplicate_palette(h: u64) -> Result<u64, u32> {
    // A LOGPALETTE: its version, the count, and four bytes for each entry.
    const VERSION: u16 = 0x300;
    let mut count = 0u16;
    if ptr::call3(need(b"GetObjectW\0")?, h, 2, addr_of(&mut count)) as u32 != 2 || count == 0 {
        return Err(hr::DV_E_STGMEDIUM);
    }
    let mut log = crate::old::base::copied(&[VERSION, count])?;
    log.try_reserve_exact(usize::from(count) * 2).map_err(|_| hr::E_OUTOFMEMORY)?;
    log.resize(2 + usize::from(count) * 2, 0);
    let entries = log[2..].as_mut_ptr() as u64;
    if ptr::call4(need(b"GetPaletteEntries\0")?, h, 0, u64::from(count), entries) as u32 != u32::from(count) {
        return Err(hr::DV_E_STGMEDIUM);
    }
    made(ptr::call1(need(b"CreatePalette\0")?, log.as_ptr() as u64))
}

/// The storage as a compound file, in a new global block.
fn storage_image(storage: u64) -> Result<u64, u32> {
    let bytes = received(|p| check(CreateILockBytesOnHGlobal(HGlobal::NULL, 0, GuestPtr::new(p))))?;
    let mut h = HGlobal::NULL;
    let made = (|| {
        let mode = PRIVATE | doc::STGM_CREATE;
        let to =
            received(|p| check(StgCreateDocfileOnILockBytes(GuestPtr::new(bytes.addr()), mode, 0, GuestPtr::new(p))))?;
        invoke!(storage, IStorageVtbl.copy_to(0u32, 0u64, 0u64, &to))?;
        invoke!(to.addr(), IStorageVtbl.commit(0u32))
    })();
    check(GetHGlobalFromILockBytes(GuestPtr::new(bytes.addr()), GuestPtr::of(&mut h)))?;
    let h = GlobalBlock::from_raw(h.wide()).ok_or(hr::E_OUTOFMEMORY)?;
    made?;
    Ok(h.into_raw())
}

/// What a medium holds, out of any handle: a bitmap as a `CF_DIB`, a
/// metafile as its records.
#[derive(Debug)]
pub struct Flat {
    pub data: Vector<u8>,
    /// A bitmap's in pixels, a metafile's picture's in hundredths of a
    /// millimetre; 0 for the rest.
    pub size: [u32; 2],
}

impl Flat {
    /// The bytes of format `cf`, which are no metafile's; those of a damaged
    /// bitmap are none.
    pub fn of(cf: u32, data: Vector<u8>) -> Result<Flat, u32> {
        let size = match cf {
            CF_BITMAP | CF_DIB => Dib::parse(&data).map(|d| [d.width, d.height]).map_err(|_| hr::DV_E_STGMEDIUM)?,
            _ => [0; 2],
        };
        Ok(Flat { data, size })
    }

    pub fn try_clone(&self) -> Result<Flat, u32> {
        Ok(Flat { data: copied(&self.data)?, size: self.size })
    }
}

/// The bytes of format `cf` on a medium that stays the program's.
pub fn bytes_on(m: &StgMedium, cf: u32) -> Result<Flat, u32> {
    let h = wide(m.handle);
    let of_global = |h: u64| with_global(h, |p, n| copied(ptr::bytes(p, n as usize)))?;
    let data = match m.tymed {
        _ if h == 0 => return Err(hr::DV_E_STGMEDIUM),
        MFPICT if cf == CF_METAFILEPICT => return metafile::of_picture(h),
        ENHMF if cf == CF_ENHMETAFILE => return metafile::of_enhanced(h),
        _ if matches!(cf, CF_METAFILEPICT | CF_ENHMETAFILE) => return Err(hr::DV_E_TYMED),
        HGLOBAL => of_global(h)?,
        ISTREAM => {
            invoke!(h, IStreamVtbl.seek(ptr::Arg64(0), 0u32, 0u64))?;
            stamps::read_rest(h)?
        }
        ISTORAGE => of_global(GlobalBlock::from_raw(storage_image(h)?).ok_or(hr::E_OUTOFMEMORY)?.addr())?,
        GDI if cf == CF_BITMAP => dib_of(h)?,
        _ => return Err(hr::DV_E_TYMED),
    };
    Flat::of(cf, data)
}

/// A screen's device context.
pub struct Screen(pub u64);

impl Screen {
    pub fn get() -> Result<Screen, u32> {
        made(k::GetDC(0)).map(Screen)
    }
}

impl Drop for Screen {
    fn drop(&mut self) {
        k::ReleaseDC(0, self.0);
    }
}

const DIB_RGB_COLORS: u32 = 0;

/// The bitmap as a `CF_DIB`: of 32 bits a pixel when it has those, else 24.
fn dib_of(h: u64) -> Result<Vector<u8>, u32> {
    type GetDiBits = extern "system" fn(Ptr, Ptr, u32, u32, Ptr, Ptr, u32) -> u32;
    let n = size_of::<Bitmap>() as u32;
    let mut b = Bitmap::default();
    if ptr::call3(need(b"GetObjectW\0")?, h, u64::from(n), addr_of(&mut b)) as u32 != n {
        return Err(hr::DV_E_STGMEDIUM);
    }
    let rows = b.height.unsigned_abs();
    let bit_count = if b.bits_pixel == 32 { 32 } else { 24 };
    let size = u64::from(b.width.unsigned_abs() * bit_count).div_ceil(32) * 4 * u64::from(rows);
    let mut head = BitmapInfoHeader {
        size: size_of::<BitmapInfoHeader>() as u32,
        width: b.width,
        height: b.height,
        planes: 1,
        bit_count: bit_count as u16,
        size_image: u32::try_from(size).map_err(|_| hr::E_OUTOFMEMORY)?,
        ..Default::default()
    };
    let at = head.size as usize;
    let mut dib = crate::old::base::zeroed(at + size as usize)?;
    let screen = Screen::get()?;
    let bits = dib[at..].as_mut_ptr() as u64;
    let get = ptr::GuestFn::<GetDiBits>::new(need(b"GetDIBits\0")?);
    let info = addr_of(&mut head);
    if get.call((narrow(screen.0), narrow(h), 0, rows, narrow(bits), narrow(info), DIB_RGB_COLORS)) != rows {
        return Err(hr::DV_E_STGMEDIUM);
    }
    ptr::copy(dib.as_mut_ptr() as u64, info, at as u64);
    Ok(dib)
}

/// A bitmap for the screen with the picture of `dib`.
fn bitmap_of(dib: &[u8]) -> Result<u64, u32> {
    const CBM_INIT: u64 = 4;
    let bits = Dib::parse(dib)?.bits;
    let screen = Screen::get()?;
    let (info, at) = (dib.as_ptr() as u64, dib[bits..].as_ptr() as u64);
    made(ptr::call6(need(b"CreateDIBitmap\0")?, screen.0, info, CBM_INIT, at, info, u64::from(DIB_RGB_COLORS)))
}

/// Draw `dib` in the rectangle `to`: its left, top, right and bottom.
pub fn draw_dib(dc: u64, to: [i32; 4], dib: &[u8]) -> Result<(), u32> {
    type Stretch = extern "system" fn(Ptr, i32, i32, i32, i32, i32, i32, i32, i32, Ptr, Ptr, u32, u32) -> u32;
    const COLORONCOLOR: u64 = 3;
    const SRCCOPY: u32 = 0x00CC_0020;
    let d = Dib::parse(dib)?;
    let draw = ptr::GuestFn::<Stretch>::new(gdi(b"StretchDIBits\0").ok_or(hr::VIEW_E_DRAW)?);
    if let Some(f) = gdi(b"SetStretchBltMode\0") {
        ptr::call2(f, dc, COLORONCOLOR);
    }
    let [x, y, right, bottom] = to;
    let (width, height) = (d.width.cast_signed(), d.height.cast_signed());
    let (info, bits) = (narrow(dib.as_ptr() as u64), narrow(dib[d.bits..].as_ptr() as u64));
    let size = [right.wrapping_sub(x), bottom.wrapping_sub(y)];
    let args = (narrow(dc), x, y, size[0], size[1], 0, 0, width, height, bits, info, DIB_RGB_COLORS, SRCCOPY);
    match draw.call(args) {
        0 | u32::MAX => Err(hr::VIEW_E_DRAW),
        _ => Ok(()),
    }
}

/// An owned `STGMEDIUM`: `ReleaseStgMedium` on drop.
#[derive(Debug)]
pub struct Medium(StgMedium);

impl Drop for Medium {
    fn drop(&mut self) {
        crate::ReleaseStgMedium(narrow(addr_of(&mut self.0)));
    }
}

impl Medium {
    fn of(tymed: u32, handle: u64) -> Medium {
        Medium(StgMedium { tymed, handle: narrow(handle), ..Default::default() })
    }

    /// `IDataObject::GetData`.
    pub fn get(object: &Com, etc: &FormatEtc) -> Result<Medium, u32> {
        let (mut etc, mut m) = (*etc, StgMedium::default());
        invoke!(object.addr(), IDataObjectVtbl.get_data(addr_of(&mut etc), addr_of(&mut m)))?;
        let m = Medium(m);
        if m.handle() == 0 || m.kind() & etc.tymed == 0 {
            return Err(hr::DV_E_STGMEDIUM);
        }
        Ok(m)
    }

    /// The address of the `STGMEDIUM`, for a call that only reads it.
    pub fn at(&self) -> u64 {
        core::ptr::from_ref(&self.0) as u64
    }

    /// What [`bytes_on`] says of it.
    pub fn bytes(&self, cf: u32) -> Result<Flat, u32> {
        bytes_on(&self.0, cf)
    }

    /// The way back from [`bytes_on`]: a medium of `tymed` with `flat`.
    pub fn of_bytes(flat: &Flat, cf: u32, tymed: u32) -> Result<Medium, u32> {
        let (own, data) = (natural(cf), &flat.data[..]);
        if own != HGLOBAL {
            if tymed & own == 0 {
                return Err(hr::DV_E_TYMED);
            }
            let h = match cf {
                CF_BITMAP => bitmap_of(data)?,
                CF_METAFILEPICT => metafile::picture(data, flat.size)?,
                CF_ENHMETAFILE => metafile::enhanced(data)?,
                _ => return Err(hr::DV_E_TYMED),
            };
            return Ok(Medium::of(own, h));
        }
        let h = GlobalBlock::from_raw(global_from(data)?).ok_or(hr::E_OUTOFMEMORY)?;
        if tymed & HGLOBAL != 0 { Ok(Medium::of(HGLOBAL, h.into_raw())) } else { Medium::copy_of(h.addr(), cf, tymed) }
    }

    pub fn kind(&self) -> u32 {
        self.0.tymed
    }

    pub fn handle(&self) -> u64 {
        wide(self.0.handle)
    }

    fn take(self) -> StgMedium {
        let m = self.0;
        core::mem::forget(self);
        m
    }

    /// Give it to the program, in its `STGMEDIUM`.
    pub fn give(self, out: u64) {
        GuestPtr::<StgMedium>::new(out).write(self.take());
    }

    /// The clipboard handle of format `cf` with this data, which then is
    /// the caller's to free.
    pub fn into_handle(self, cf: u32) -> Result<u64, u32> {
        match self.kind() {
            ISTREAM => {
                let stream = self.handle();
                invoke!(stream, IStreamVtbl.seek(ptr::Arg64(0), 0u32, 0u64))?;
                global_from(&stamps::read_rest(stream)?)
            }
            ISTORAGE => storage_image(self.handle()),
            HGLOBAL | GDI | MFPICT | ENHMF => {
                if self.0.unk_for_release == 0 {
                    return Ok(wide(self.take().handle));
                }
                duplicate(self.handle(), cf, GMEM_MOVEABLE)
            }
            _ => Err(hr::DV_E_TYMED),
        }
    }

    /// A copy of the clipboard handle `h` of format `cf` on the first medium
    /// of `tymed` it can have.
    pub fn copy_of(h: u64, cf: u32, tymed: u32) -> Result<Medium, u32> {
        let own = natural(cf);
        if tymed & own != 0 {
            return Ok(Medium::of(own, duplicate(h, cf, GMEM_MOVEABLE)?));
        }
        if own != HGLOBAL || tymed & (ISTREAM | ISTORAGE) == 0 {
            return Err(hr::DV_E_TYMED);
        }
        let copy = GlobalBlock::from_raw(duplicate(h, cf, GMEM_MOVEABLE)?).ok_or(hr::E_OUTOFMEMORY)?;
        if tymed & ISTREAM != 0 {
            let s = received(|p| check(k::CreateStreamOnHGlobal(copy.addr(), 1, p)))?;
            copy.into_raw();
            return Ok(Medium::of(ISTREAM, s.into_raw()));
        }
        let bytes =
            received(|p| check(CreateILockBytesOnHGlobal(HGlobal::from_wide(copy.addr()), 1, GuestPtr::new(p))))?;
        copy.into_raw();
        let s = received(|p| {
            let (bytes, none) = (GuestPtr::new(bytes.addr()), GuestPtr::null());
            check(StgOpenStorageOnILockBytes(bytes, none, PRIVATE, GuestPtr::null(), 0, GuestPtr::new(p)))
        })?;
        Ok(Medium::of(ISTORAGE, s.into_raw()))
    }

    /// The same data of format `cf` on one of the media `tymed`: a storage's
    /// as its compound file, a flat medium's as they are.
    pub fn on(self, cf: u32, tymed: u32) -> Result<Medium, u32> {
        if self.kind() & tymed != 0 {
            return Ok(self);
        }
        if natural(cf) != HGLOBAL || self.kind() & (HGLOBAL | ISTREAM | ISTORAGE) == 0 {
            return Err(hr::DV_E_TYMED);
        }
        let h = GlobalBlock::from_raw(self.into_handle(cf)?).ok_or(hr::E_OUTOFMEMORY)?;
        Medium::copy_of(h.addr(), cf, tymed)
    }

    /// Put the data where the program's medium at `out` already is
    /// (`IDataObject::GetDataHere`): a global block, a stream or a storage.
    pub fn fill(&self, out: u64) -> Result<(), u32> {
        let to = GuestPtr::<StgMedium>::new(out).read();
        let place = wide(to.handle);
        if place == 0 {
            return Err(hr::E_INVALIDARG);
        }
        match (self.kind(), to.tymed) {
            (HGLOBAL, HGLOBAL) => with_global(self.handle(), |from, n| {
                with_global(place, |p, room| {
                    if n > room {
                        return Err(hr::STG_E_MEDIUMFULL);
                    }
                    ptr::copy(p, from, n);
                    Ok(())
                })?
            })?,
            (HGLOBAL, ISTREAM) => {
                with_global(self.handle(), |p, n| crate::old::storage::write_all(place, ptr::bytes(p, n as usize)))??;
                Ok(())
            }
            (ISTORAGE, ISTORAGE) => {
                invoke!(self.handle(), IStorageVtbl.copy_to(0u32, 0u64, 0u64, place))?;
                Ok(())
            }
            _ => Err(hr::DV_E_TYMED),
        }
    }
}

/// `HANDLE OleDuplicateData(HANDLE hSrc, CLIPFORMAT cfFormat, UINT uiFlags)`:
/// a copy of a clipboard handle, for flags of 0 in movable memory.
#[unsafe(no_mangle)]
pub extern "system" fn OleDuplicateData(h: SPtr, cf: u16, flags: u32) -> u64 {
    let flags = if flags == 0 { GMEM_MOVEABLE } else { flags };
    duplicate(nt_types::wide_s(h), u32::from(cf), flags).unwrap_or(0)
}
