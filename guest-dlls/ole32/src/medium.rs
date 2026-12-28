//! What data objects hand over: `STGMEDIUM`s, and the clipboard handles
//! they are made from and turned into (D1319, D1414, D1484).

use com::hr;
use guest_common::class;
use guest_common::com::{Com, IDataObject, IStorage, IStream, IUnknown, received};
use guest_common::object::check;
use nt_types::abi::{Bitmap, BitmapInfoHeader, FormatEtc, LogPalette, MetafilePict, PaletteEntry, Rect, StgMedium};
use nt_types::{Ptr, wide};
use ole_core::{dib::Dib, doc};

use crate::base::{Vector, zeroed};
use crate::handle::{
    Freed, HBitmap, HData, HDc, HEnhMetafile, HGdiObj, HGlobal, HMetafile, HPalette, HPicture, Hwnd, Owned,
};
use crate::imports::{self as k, ProcessHeap};
use crate::lockbytes::{CreateILockBytesOnHGlobal, GetHGlobalFromILockBytes};
use crate::ptr::{self, GuestPtr, GuestSlice, Pod, start_of, start_of_mut};
use crate::storage::{StgCreateDocfileOnILockBytes, StgOpenStorageOnILockBytes, write_all};
use crate::{field, gdi, metafile, stamps};

/// `TYMED_*`: what a medium is.
pub const HGLOBAL: u32 = 1;
const FILE: u32 = 2;
pub const ISTREAM: u32 = 4;
pub const ISTORAGE: u32 = 8;
const GDI: u32 = 16;
const MFPICT: u32 = 32;
const ENHMF: u32 = 64;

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

// ------------------------------------------------------------ global memory

/// A global block, locked for as long as this lasts, and its bytes: they are
/// the program's, or it knows where they are.
#[derive(Debug)]
pub struct Locked {
    h: HGlobal,
    bytes: GuestSlice<u8>,
}

impl Locked {
    pub fn of(h: HGlobal) -> Result<Locked, u32> {
        let at = if h.is_null() { GuestPtr::null() } else { k::GlobalLock(h) };
        if at.is_null() {
            return Err(hr::DV_E_STGMEDIUM);
        }
        Ok(Locked { h, bytes: GuestSlice::new(at, k::GlobalSize(h) as usize) })
    }

    pub fn bytes(&self) -> GuestSlice<u8> {
        self.bytes
    }

    /// The `T` that the block begins with; `None` when it is too small.
    pub fn read<T: Pod>(&self) -> Option<T> {
        (self.bytes.len() >= size_of::<T>()).then(|| self.bytes.ptr().cast().read())
    }

    fn copy(&self) -> Result<Vector<u8>, u32> {
        let mut v = zeroed(self.bytes.len())?;
        ptr::read_bytes_into(self.bytes.ptr(), &mut v);
        Ok(v)
    }
}

impl Drop for Locked {
    fn drop(&mut self) {
        k::GlobalUnlock(self.h);
    }
}

/// A new global block with `data`.
pub fn global_from(data: &[u8]) -> Result<Owned<HGlobal>, u32> {
    let h = Owned::global(GMEM_MOVEABLE, data.len())?;
    if !data.is_empty() {
        ptr::write_bytes(Locked::of(h.get())?.bytes().ptr(), data);
    }
    Ok(h)
}

/// A new global block with `v`.
pub fn global_of<T: Pod>(flags: u32, v: T) -> Result<Owned<HGlobal>, u32> {
    let h = Owned::global(flags, size_of::<T>())?;
    Locked::of(h.get())?.bytes().ptr().cast().write(v);
    Ok(h)
}

/// A copy of the global block `h`.
fn global_like(h: HGlobal, flags: u32) -> Result<Owned<HGlobal>, u32> {
    let from = Locked::of(h)?;
    let n = from.bytes().len();
    let copy = Owned::global(flags, n)?;
    if n != 0 {
        let to = Locked::of(copy.get())?;
        ptr::copy(to.bytes().ptr().addr(), from.bytes().ptr().addr(), n as u64);
    }
    Ok(copy)
}

/// A new global block with a `METAFILEPICT` like `pict`, which has `metafile`
/// from now on.
pub fn picture_of(flags: u32, pict: MetafilePict, metafile: Option<Owned<HMetafile>>) -> Result<Owned<HPicture>, u32> {
    let named = metafile.as_ref().map_or(HMetafile::NULL, Owned::get);
    let block = global_of(flags, MetafilePict { metafile: named.raw(), ..pict })?;
    metafile.map(Owned::into_handle);
    Owned::made(block.into_handle().into())
}

// ------------------------------------------------------------ handles

/// What a clipboard format's handle names, which is this value's.
#[derive(Debug)]
pub enum Content {
    Global(Owned<HGlobal>),
    /// A bitmap or a palette.
    Object(Owned<HGdiObj>),
    Picture(Owned<HPicture>),
    Enhanced(Owned<HEnhMetafile>),
}

impl Content {
    /// Take what `h` names, a handle of format `cf`; `None` for NULL.
    pub fn from_handle(h: HData, cf: u32) -> Option<Content> {
        Some(match natural(cf) {
            GDI => Content::Object(Owned::new(h.into())?),
            MFPICT => Content::Picture(Owned::new(h.into())?),
            ENHMF => Content::Enhanced(Owned::new(h.into())?),
            _ => Content::Global(Owned::new(h.into())?),
        })
    }

    fn tymed(&self) -> u32 {
        match self {
            Content::Global(_) => HGLOBAL,
            Content::Object(_) => GDI,
            Content::Picture(_) => MFPICT,
            Content::Enhanced(_) => ENHMF,
        }
    }

    /// The handle, which somebody else frees from now on.
    pub fn into_handle(self) -> HData {
        fn handed<H: Freed + Into<HData>>(h: Owned<H>) -> HData {
            h.into_handle().into()
        }
        match self {
            Content::Global(h) => handed(h),
            Content::Object(h) => handed(h),
            Content::Picture(h) => handed(h),
            Content::Enhanced(h) => handed(h),
        }
    }
}

/// A copy of the clipboard handle `h` of format `cf`; global memory is
/// allocated with `flags`.
pub fn duplicate(h: HData, cf: u32, flags: u32) -> Result<Content, u32> {
    if h.is_null() {
        return Err(hr::DV_E_STGMEDIUM);
    }
    Ok(match cf {
        CF_BITMAP => Content::Object(bitmap_like(HGdiObj::from(h).into())?),
        CF_PALETTE => Content::Object(palette_like(HGdiObj::from(h).into())?),
        CF_ENHMETAFILE => Content::Enhanced(Owned::made(gdi::CopyEnhMetaFileW(h.into(), GuestPtr::null())?)?),
        CF_METAFILEPICT => {
            let from = Locked::of(HPicture::from(h).into())?.read::<MetafilePict>().ok_or(hr::DV_E_STGMEDIUM)?;
            // A dead metafile is no error (native run r2); that the copy has
            // none then is inferred.
            let copy = Owned::new(gdi::CopyMetaFileW(HMetafile::new(from.metafile), GuestPtr::null())?);
            Content::Picture(picture_of(flags, from, copy)?)
        }
        _ => Content::Global(global_like(h.into(), flags)?),
    })
}

/// What gdi32 says of the bitmap.
pub fn bitmap_info(h: HBitmap) -> Result<Bitmap, u32> {
    let n = size_of::<Bitmap>() as u32;
    let mut b = Bitmap::default();
    if gdi::GetObjectW(h.into(), n, GuestPtr::of(&mut b).cast())? != n { Err(hr::DV_E_STGMEDIUM) } else { Ok(b) }
}

/// A new bitmap with the size and the bits of `h`, for no device.
fn bitmap_like(h: HBitmap) -> Result<Owned<HGdiObj>, u32> {
    let b = bitmap_info(h)?;
    let size = u64::from(b.width_bytes.unsigned_abs()) * u64::from(b.height.unsigned_abs()) * u64::from(b.planes);
    let size = i32::try_from(size).map_err(|_| hr::E_OUTOFMEMORY)?;
    let mut bits = zeroed(size as usize)?;
    if gdi::GetBitmapBits(h, size, start_of_mut(&mut bits))? != size {
        return Err(hr::DV_E_STGMEDIUM);
    }
    let [width, height] = [b.width, b.height].map(i32::wrapping_abs);
    let copy = gdi::CreateBitmap(width, height, b.planes.into(), b.bits_pixel.into(), start_of(&bits))?;
    Owned::made(copy.into())
}

/// A new palette with the entries of `h`.
fn palette_like(h: HPalette) -> Result<Owned<HGdiObj>, u32> {
    const VERSION: u16 = 0x300;
    let mut count = 0u16;
    if gdi::GetObjectW(h.into(), 2, GuestPtr::of(&mut count).cast())? != 2 || count == 0 {
        return Err(hr::DV_E_STGMEDIUM);
    }
    let n = usize::from(count);
    // A LOGPALETTE has room for one entry.
    let mut room = zeroed(size_of::<LogPalette>() + (n - 1) * size_of::<PaletteEntry>())?;
    let log = start_of_mut(&mut room).cast::<LogPalette>();
    field!(log, LogPalette.version).write(VERSION);
    field!(log, LogPalette.num_entries).write(count);
    let entries = field!(log, LogPalette.pal_entry).cast();
    if gdi::GetPaletteEntries(h, 0, count.into(), entries)? != u32::from(count) {
        return Err(hr::DV_E_STGMEDIUM);
    }
    Owned::made(gdi::CreatePalette(log)?.into())
}

/// The storage as a compound file, in a new global block.
fn storage_image(storage: GuestPtr<IStorage>) -> Result<Owned<HGlobal>, u32> {
    let bytes = received(|out| CreateILockBytesOnHGlobal(HGlobal::NULL, 0, out))?;
    let made = (|| {
        let mode = PRIVATE | doc::STGM_CREATE;
        let to: Com<IStorage> = received(|out| StgCreateDocfileOnILockBytes(bytes.ptr(), mode, 0, out))?;
        check(storage.copy_to(0, GuestPtr::null(), GuestPtr::null(), to.ptr()))?;
        check(to.ptr().commit(0))
    })();
    let mut h = HGlobal::NULL;
    check(GetHGlobalFromILockBytes(bytes.ptr(), GuestPtr::of(&mut h)))?;
    let h = Owned::made(h)?;
    made?;
    Ok(h)
}

// ------------------------------------------------------------ bytes

/// What a medium holds, out of any handle: a bitmap as a `CF_DIB`, a
/// metafile as its records.
#[derive(Debug)]
pub struct Flat {
    pub data: Vector<u8>,
    /// A bitmap's in pixels, a metafile's picture's in hundredths of a
    /// millimetre; 0 for the rest.
    pub size: [u32; 2],
}

class! { Flat in ProcessHeap { IUnknown } }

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
}

/// What is on a medium, whose it stays.
#[derive(Clone, Copy, Debug)]
pub enum On {
    /// `TYMED_NULL`, a handle of NULL, or a kind that there is not.
    Nothing,
    Global(HGlobal),
    File(GuestPtr<u16>),
    Stream(GuestPtr<IStream>),
    Storage(GuestPtr<IStorage>),
    Object(HGdiObj),
    Picture(HPicture),
    Enhanced(HEnhMetafile),
}

impl On {
    pub fn medium(m: &StgMedium) -> On {
        let h = m.handle;
        match m.tymed {
            _ if h == 0 => On::Nothing,
            HGLOBAL => On::Global(HGlobal::new(h)),
            FILE => On::File(GuestPtr::new(wide(h))),
            ISTREAM => On::Stream(GuestPtr::new(wide(h))),
            ISTORAGE => On::Storage(GuestPtr::new(wide(h))),
            GDI => On::Object(HGdiObj::new(h)),
            MFPICT => On::Picture(HPicture::new(h)),
            ENHMF => On::Enhanced(HEnhMetafile::new(h)),
            _ => On::Nothing,
        }
    }
}

/// The bytes of format `cf` on a medium that stays the program's.
pub fn bytes_on(m: &StgMedium, cf: u32) -> Result<Flat, u32> {
    if m.handle == 0 {
        return Err(hr::DV_E_STGMEDIUM);
    }
    let data = match (On::medium(m), cf) {
        (On::Picture(h), CF_METAFILEPICT) => return metafile::of_picture(h),
        (On::Enhanced(h), CF_ENHMETAFILE) => return metafile::of_enhanced(h),
        (_, CF_METAFILEPICT | CF_ENHMETAFILE) => return Err(hr::DV_E_TYMED),
        (On::Global(h), _) => Locked::of(h)?.copy()?,
        (On::Stream(stream), _) => whole(stream)?,
        (On::Storage(storage), _) => Locked::of(storage_image(storage)?.get())?.copy()?,
        (On::Object(h), CF_BITMAP) => dib_of(h.into())?,
        _ => return Err(hr::DV_E_TYMED),
    };
    Flat::of(cf, data)
}

fn whole(stream: GuestPtr<IStream>) -> Result<Vector<u8>, u32> {
    stamps::go_to(stream, 0)?;
    stamps::read_rest(stream)
}

// ------------------------------------------------------------ bitmaps

/// A screen's device context.
#[derive(Debug)]
pub struct Screen(HDc);

impl Screen {
    pub fn get() -> Result<Screen, u32> {
        let dc = k::GetDC(Hwnd::NULL);
        if dc.is_null() { Err(hr::E_OUTOFMEMORY) } else { Ok(Screen(dc)) }
    }

    pub fn dc(&self) -> HDc {
        self.0
    }
}

impl Drop for Screen {
    fn drop(&mut self) {
        k::ReleaseDC(Hwnd::NULL, self.0);
    }
}

const DIB_RGB_COLORS: u32 = 0;

/// The bitmap as a `CF_DIB`: of 32 bits a pixel when it has those, else 24.
fn dib_of(h: HBitmap) -> Result<Vector<u8>, u32> {
    let b = bitmap_info(h)?;
    let rows = b.height.unsigned_abs();
    let bit_count: u16 = if b.bits_pixel == 32 { 32 } else { 24 };
    // Of as many whole 32-bit words a row as it needs.
    let row = (u64::from(b.width.unsigned_abs()) * u64::from(bit_count)).div_ceil(32) * 4;
    let size = row.checked_mul(rows.into()).and_then(|n| u32::try_from(n).ok()).ok_or(hr::E_OUTOFMEMORY)?;
    let head = BitmapInfoHeader {
        size: size_of::<BitmapInfoHeader>() as u32,
        width: b.width,
        height: b.height,
        planes: 1,
        bit_count,
        size_image: size,
        ..Default::default()
    };
    let all = (size as usize).checked_add(size_of::<BitmapInfoHeader>()).ok_or(hr::E_OUTOFMEMORY)?;
    let mut dib = zeroed(all)?;
    let info = start_of_mut(&mut dib).cast::<BitmapInfoHeader>();
    info.write(head);
    let screen = Screen::get()?;
    if gdi::GetDIBits(screen.dc(), h, 0, rows, info.add(1).cast(), info, DIB_RGB_COLORS)? != rows {
        return Err(hr::DV_E_STGMEDIUM);
    }
    Ok(dib)
}

/// A bitmap for the screen with the picture of `dib`.
fn bitmap_of(dib: &[u8]) -> Result<Owned<HGdiObj>, u32> {
    const CBM_INIT: u32 = 4;
    let bits = start_of(&dib[Dib::parse(dib)?.bits..]);
    let screen = Screen::get()?;
    let info = start_of(dib).cast();
    Owned::made(gdi::CreateDIBitmap(screen.dc(), info, CBM_INIT, bits, info, DIB_RGB_COLORS)?.into())
}

/// Draw `dib` in the rectangle `to`.
pub fn draw_dib(dc: HDc, to: Rect, dib: &[u8]) -> Result<(), u32> {
    const COLORONCOLOR: i32 = 3;
    const SRCCOPY: u32 = 0x00CC_0020;
    const GDI_ERROR: i32 = -1;
    let d = Dib::parse(dib)?;
    // How it is made smaller; it is drawn without, too.
    let _ = gdi::SetStretchBltMode(dc, COLORONCOLOR);
    let (info, bits) = (start_of(dib).cast(), start_of(&dib[d.bits..]));
    let (width, height) = (to.right.wrapping_sub(to.left), to.bottom.wrapping_sub(to.top));
    let (from_width, from_height) = (d.width.cast_signed(), d.height.cast_signed());
    let drawn = gdi::StretchDIBits(
        dc,
        to.left,
        to.top,
        width,
        height,
        0,
        0,
        from_width,
        from_height,
        bits,
        info,
        DIB_RGB_COLORS,
        SRCCOPY,
    );
    match drawn {
        Err(_) | Ok(0 | GDI_ERROR) => Err(hr::VIEW_E_DRAW),
        Ok(_) => Ok(()),
    }
}

// ------------------------------------------------------------ media

/// An owned `STGMEDIUM`: `ReleaseStgMedium` on drop.
#[derive(Debug)]
pub struct Medium(StgMedium);

impl Drop for Medium {
    fn drop(&mut self) {
        crate::ReleaseStgMedium(GuestPtr::of(&mut self.0));
    }
}

impl Medium {
    fn with(tymed: u32, handle: Ptr) -> Medium {
        Medium(StgMedium { tymed, handle, ..Default::default() })
    }

    fn of(content: Content) -> Medium {
        Medium::with(content.tymed(), content.into_handle().raw())
    }

    /// `IDataObject::GetData`.
    pub fn get(object: GuestPtr<IDataObject>, etc: &FormatEtc) -> Result<Medium, u32> {
        let (mut asked, mut m) = (*etc, StgMedium::default());
        check(object.get_data(GuestPtr::of(&mut asked), GuestPtr::of(&mut m)))?;
        let m = Medium(m);
        if m.0.handle == 0 || m.0.tymed & etc.tymed == 0 {
            return Err(hr::DV_E_STGMEDIUM);
        }
        Ok(m)
    }

    /// Where the `STGMEDIUM` is, for a call that only reads it.
    pub fn at(&self) -> GuestPtr<StgMedium> {
        start_of(core::slice::from_ref(&self.0))
    }

    pub fn on_it(&self) -> On {
        On::medium(&self.0)
    }

    /// What [`bytes_on`] says of it.
    pub fn bytes(&self, cf: u32) -> Result<Flat, u32> {
        bytes_on(&self.0, cf)
    }

    /// The way back from [`bytes_on`]: a medium of `tymed` with `flat`.
    pub fn of_bytes(flat: &Flat, cf: u32, tymed: u32) -> Result<Medium, u32> {
        let (own, data) = (natural(cf), &flat.data[..]);
        if own != HGLOBAL && tymed & own == 0 {
            return Err(hr::DV_E_TYMED);
        }
        Ok(Medium::of(match cf {
            CF_BITMAP => Content::Object(bitmap_of(data)?),
            CF_METAFILEPICT => Content::Picture(metafile::picture(data, flat.size)?),
            CF_ENHMETAFILE => Content::Enhanced(metafile::enhanced(data)?),
            _ if own != HGLOBAL => return Err(hr::DV_E_TYMED),
            _ => {
                let h = global_from(data)?;
                if tymed & HGLOBAL == 0 {
                    return Medium::copy_of(h.get().into(), cf, tymed);
                }
                Content::Global(h)
            }
        }))
    }

    /// Give it to the program, in its `STGMEDIUM`.
    pub fn give(self, out: GuestPtr<StgMedium>) {
        out.write(self.take());
    }

    fn take(self) -> StgMedium {
        let m = self.0;
        core::mem::forget(self);
        m
    }

    /// The data as what the clipboard handle of format `cf` names.
    pub fn into_content(self, cf: u32) -> Result<Content, u32> {
        let ours = self.0.unk_for_release == 0;
        let h = HData::new(self.0.handle);
        match self.on_it() {
            On::Stream(stream) => Ok(Content::Global(global_from(&whole(stream)?)?)),
            On::Storage(storage) => Ok(Content::Global(storage_image(storage)?)),
            On::Nothing | On::File(_) => Err(hr::DV_E_TYMED),
            _ if !ours => duplicate(h, cf, GMEM_MOVEABLE),
            on => {
                self.take();
                let content = match on {
                    On::Object(h) => Owned::new(h).map(Content::Object),
                    On::Picture(h) => Owned::new(h).map(Content::Picture),
                    On::Enhanced(h) => Owned::new(h).map(Content::Enhanced),
                    _ => Owned::new(h.into()).map(Content::Global),
                };
                content.ok_or(hr::DV_E_TYMED)
            }
        }
    }

    /// A copy of the clipboard handle `h` of format `cf` on the first medium
    /// of `tymed` it can have.
    pub fn copy_of(h: HData, cf: u32, tymed: u32) -> Result<Medium, u32> {
        let own = natural(cf);
        if tymed & own != 0 {
            return Ok(Medium::of(duplicate(h, cf, GMEM_MOVEABLE)?));
        }
        if own != HGLOBAL || tymed & (ISTREAM | ISTORAGE) == 0 {
            return Err(hr::DV_E_TYMED);
        }
        if h.is_null() {
            return Err(hr::DV_E_STGMEDIUM);
        }
        let copy = global_like(h.into(), GMEM_MOVEABLE)?;
        if tymed & ISTREAM != 0 {
            let stream: Com<IStream> = received(|out| k::CreateStreamOnHGlobal(copy.get(), 1, out))?;
            copy.into_handle();
            return Ok(Medium::with(ISTREAM, nt_types::narrow(stream.into_raw().addr())));
        }
        let bytes = received(|out| CreateILockBytesOnHGlobal(copy.get(), 1, out))?;
        copy.into_handle();
        let storage: Com<IStorage> = received(|out| {
            StgOpenStorageOnILockBytes(bytes.ptr(), GuestPtr::null(), PRIVATE, GuestPtr::null(), 0, out)
        })?;
        Ok(Medium::with(ISTORAGE, nt_types::narrow(storage.into_raw().addr())))
    }

    /// The same data of format `cf` on one of the media `tymed`: a storage's
    /// as its compound file, a flat medium's as they are.
    pub fn on(self, cf: u32, tymed: u32) -> Result<Medium, u32> {
        if self.0.tymed & tymed != 0 {
            return Ok(self);
        }
        if natural(cf) != HGLOBAL || self.0.tymed & (HGLOBAL | ISTREAM | ISTORAGE) == 0 {
            return Err(hr::DV_E_TYMED);
        }
        match self.into_content(cf)? {
            Content::Global(h) => Medium::copy_of(h.get().into(), cf, tymed),
            _ => Err(hr::DV_E_TYMED),
        }
    }

    /// Put the data where the program's medium `to` already is
    /// (`IDataObject::GetDataHere`): a global block, a stream or a storage.
    pub fn fill(&self, to: &StgMedium) -> Result<(), u32> {
        if to.handle == 0 {
            return Err(hr::E_INVALIDARG);
        }
        match (self.on_it(), On::medium(to)) {
            (On::Global(from), On::Global(to)) => {
                let (from, to) = (Locked::of(from)?, Locked::of(to)?);
                let (from, to) = (from.bytes(), to.bytes());
                if from.len() > to.len() {
                    return Err(hr::STG_E_MEDIUMFULL);
                }
                ptr::copy(to.ptr().addr(), from.ptr().addr(), from.len() as u64);
                Ok(())
            }
            (On::Global(from), On::Stream(to)) => {
                let data = Locked::of(from)?.copy()?;
                write_all(to.base(), &data).map(|_| ())
            }
            (On::Storage(from), On::Storage(to)) => {
                check(from.copy_to(0, GuestPtr::null(), GuestPtr::null(), to)).map(|_| ())
            }
            _ => Err(hr::DV_E_TYMED),
        }
    }
}

/// `HANDLE OleDuplicateData(HANDLE hSrc, CLIPFORMAT cfFormat, UINT uiFlags)`:
/// a copy of a clipboard handle, for flags of 0 in movable memory.
#[unsafe(no_mangle)]
pub extern "system" fn OleDuplicateData(h: HData, cf: u16, flags: u32) -> HData {
    let flags = if flags == 0 { GMEM_MOVEABLE } else { flags };
    duplicate(h, cf.into(), flags).map_or(HData::NULL, Content::into_handle)
}
