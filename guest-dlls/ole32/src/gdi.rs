//! gdi32's functions, each by its name and with its types (D1484). gdi32 is
//! loaded when the first of them is called: a program of storages alone has no
//! use for it.

use core::sync::atomic::{AtomicU64, Ordering};

use com::hr;
use guest_common::com::Arg;
use guest_common::log::Once;
use nt_types::abi::{BitmapInfoHeader, LogFontW, LogPalette, MetafilePict, PaletteEntry, Point, Rect, Size};

use crate::base::Wide;
use crate::handle::{HBitmap, HDc, HEnhMetafile, HFont, HGdiObj, HMetafile, HModule, HPalette, Handle};
use crate::imports as k;
use crate::ptr::{GuestFn, GuestPtr, start_of};

/// The address of gdi32's function `name`, which ends with its NUL; it is kept
/// in `slot`. gdi32 stays loaded, as an import would keep it.
fn find(slot: &AtomicU64, name: &str) -> Result<u64, u32> {
    const LOAD_LIBRARY_SEARCH_SYSTEM32: u32 = 0x800;
    static GDI32: AtomicU64 = AtomicU64::new(0);
    static NOTED: Once = Once::new();
    let known = slot.load(Ordering::Relaxed);
    if known != 0 {
        return Ok(known);
    }
    let mut dll = HModule::from_wide(GDI32.load(Ordering::Relaxed));
    if dll.is_null() {
        dll = k::LoadLibraryExW(Wide::from_str("gdi32.dll")?.ptr(), Handle::NULL, LOAD_LIBRARY_SEARCH_SYSTEM32);
        GDI32.store(dll.wide(), Ordering::Relaxed);
    }
    let at = if dll.is_null() { 0 } else { k::GetProcAddress(dll, start_of(name.as_bytes())) };
    if at == 0 {
        NOTED.log(1, &[b"ole32: gdi32 has no function for a GDI object"]);
        return Err(hr::E_OUTOFMEMORY);
    }
    slot.store(at, Ordering::Relaxed);
    Ok(at)
}

/// Each function answers what gdi32's does, or `E_OUTOFMEMORY` when there is
/// none.
macro_rules! gdi32 {
    ($( fn $name:ident($($arg:ident: $ty:ty),* $(,)?) -> $ret:ty; )*) => { $(
        #[allow(non_snake_case)]
        #[allow(clippy::too_many_arguments)] // StretchDIBits has 13.
        pub fn $name($($arg: $ty),*) -> Result<$ret, u32> {
            static AT: AtomicU64 = AtomicU64::new(0);
            type Function = extern "system" fn($(<$ty as Arg>::Passed),*) -> <$ret as Arg>::Passed;
            let f = GuestFn::<Function>::new(find(&AT, concat!(stringify!($name), "\0"))?);
            Ok(<$ret as Arg>::take(f.call(($($arg.pass(),)*))))
        }
    )* };
}

gdi32! {
    fn CloseMetaFile(dc: HDc) -> HMetafile;
    fn CopyEnhMetaFileW(from: HEnhMetafile, file: GuestPtr<u16>) -> HEnhMetafile;
    fn CopyMetaFileW(from: HMetafile, file: GuestPtr<u16>) -> HMetafile;
    fn CreateBitmap(width: i32, height: i32, planes: u32, depth: u32, bits: GuestPtr<u8>) -> HBitmap;
    fn CreateDIBitmap(
        dc: HDc, head: GuestPtr<BitmapInfoHeader>, init: u32, bits: GuestPtr<u8>, info: GuestPtr<BitmapInfoHeader>,
        colours: u32,
    ) -> HBitmap;
    fn CreateFontIndirectW(font: GuestPtr<LogFontW>) -> HFont;
    fn CreateMetaFileW(file: GuestPtr<u16>) -> HDc;
    fn CreatePalette(entries: GuestPtr<LogPalette>) -> HPalette;
    fn DeleteEnhMetaFile(h: HEnhMetafile) -> u32;
    fn DeleteMetaFile(h: HMetafile) -> u32;
    fn DeleteObject(h: HGdiObj) -> u32;
    fn Escape(dc: HDc, what: i32, n: i32, data: GuestPtr<u8>, out: GuestPtr<u8>) -> i32;
    fn GetBitmapBits(h: HBitmap, n: i32, out: GuestPtr<u8>) -> i32;
    fn GetDIBits(
        dc: HDc, h: HBitmap, first: u32, rows: u32, out: GuestPtr<u8>, info: GuestPtr<BitmapInfoHeader>, colours: u32,
    ) -> u32;
    fn GetDeviceCaps(dc: HDc, what: i32) -> i32;
    fn GetEnhMetaFileBits(h: HEnhMetafile, n: u32, out: GuestPtr<u8>) -> u32;
    fn GetGraphicsMode(dc: HDc) -> i32;
    fn GetMetaFileBitsEx(h: HMetafile, n: u32, out: GuestPtr<u8>) -> u32;
    fn GetObjectType(h: HGdiObj) -> u32;
    fn GetObjectW(h: HGdiObj, n: u32, out: GuestPtr<u8>) -> u32;
    fn GetPaletteEntries(h: HPalette, first: u32, n: u32, out: GuestPtr<PaletteEntry>) -> u32;
    fn GetTextExtentPoint32W(dc: HDc, text: GuestPtr<u16>, n: i32, out: GuestPtr<Size>) -> u32;
    fn GetWinMetaFileBits(h: HEnhMetafile, n: u32, out: GuestPtr<u8>, mapping: i32, dc: HDc) -> u32;
    fn LPtoDP(dc: HDc, points: GuestPtr<Point>, n: i32) -> u32;
    fn PlayEnhMetaFile(dc: HDc, h: HEnhMetafile, to: GuestPtr<Rect>) -> u32;
    fn PlayMetaFile(dc: HDc, h: HMetafile) -> u32;
    fn RestoreDC(dc: HDc, saved: i32) -> u32;
    fn SaveDC(dc: HDc) -> i32;
    fn SelectObject(dc: HDc, h: HGdiObj) -> HGdiObj;
    fn SetBkMode(dc: HDc, mode: i32) -> i32;
    fn SetEnhMetaFileBits(n: u32, data: GuestPtr<u8>) -> HEnhMetafile;
    fn SetMapMode(dc: HDc, mode: i32) -> i32;
    fn SetMetaFileBitsEx(n: u32, data: GuestPtr<u8>) -> HMetafile;
    fn SetStretchBltMode(dc: HDc, mode: i32) -> i32;
    fn SetTextAlign(dc: HDc, align: u32) -> u32;
    fn SetViewportExtEx(dc: HDc, width: i32, height: i32, old: GuestPtr<Size>) -> u32;
    fn SetViewportOrgEx(dc: HDc, x: i32, y: i32, old: GuestPtr<Point>) -> u32;
    fn SetWindowExtEx(dc: HDc, width: i32, height: i32, old: GuestPtr<Size>) -> u32;
    fn SetWindowOrgEx(dc: HDc, x: i32, y: i32, old: GuestPtr<Point>) -> u32;
    fn SetWinMetaFileBits(n: u32, data: GuestPtr<u8>, dc: HDc, pict: GuestPtr<MetafilePict>) -> HEnhMetafile;
    fn StretchDIBits(
        dc: HDc, x: i32, y: i32, width: i32, height: i32, from_x: i32, from_y: i32, from_width: i32,
        from_height: i32, bits: GuestPtr<u8>, info: GuestPtr<BitmapInfoHeader>, colours: u32, operation: u32,
    ) -> i32;
    fn TextOutW(dc: HDc, x: i32, y: i32, text: GuestPtr<u16>, n: i32) -> u32;
}
