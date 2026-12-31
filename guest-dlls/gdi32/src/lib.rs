//! Original gdi32 (M9 Task 24, D335 to D338): the clear/blit subset. GDI
//! objects live behind the private window bridge (`crates/gdi` in the
//! host); this DLL marshals arguments and owns one thing itself, the guest
//! memory of DIB sections (`section`), which it allocates when the host has
//! checked the BITMAPINFO and frees when the host says the section is gone.
//! D438 adds the DC's state, mapping and clipping, pens and shapes, pixels,
//! alpha blending, palettes and the display DC (`dc`); D439 private fonts
//! and glyph data (`font`). D764 the D3DKMT thunks DXVK imports (`d3dkmt`).
//! D905 the pixel-format functions, which call opengl32's WGL as D546 has
//! it (`pixel_format`), and PtInRegion (`dc`). P11 (D1312) metafiles: every
//! call to the host goes by the recorder of a metafile's DC (`record`).
#![no_std]
#![allow(non_snake_case)]
extern crate alloc;
guest_common::explicit_allocators_only!();

mod bridge;
mod color;
mod convert;
mod d3dkmt;
mod dc;
mod ext;
mod ext_font;
mod font;
mod handle;
mod imports;
mod meta;
mod module;
mod picture;
mod pixel_format;
mod play;
mod print;
mod ptr;
mod record;
mod section;
mod swap;
mod text;
mod types;

use bridge::{OrLast, Win32, ask, fail};
use handle::*;
use nt_types::window::{self as op, FreeBits, StretchDibits};
use ptr::GuestPtr;
use section::{BitmapInfo, free_bits};

guest_common::dll_entry!();

/// Touch a BITMAPINFO the way Windows does: an unreadable one is an access
/// violation in the caller (run r3, noaccess-info-exception), not an error.
fn touch(info: GuestPtr<BitmapInfo>) {
    if !info.is_null() {
        let _ = info.cast::<u32>().read_once();
    }
}

// ------------------------------------------------------------ objects

#[unsafe(no_mangle)]
pub extern "system" fn GetStockObject(index: i32) -> HGdiObj {
    ask(op::GDI_STOCK, (index,)).told()
}

#[unsafe(no_mangle)]
pub extern "system" fn CreateSolidBrush(color: u32) -> HBrush {
    ask(op::GDI_BRUSH, (color,)).told()
}

#[unsafe(no_mangle)]
pub extern "system" fn CreateRectRgn(left: i32, top: i32, right: i32, bottom: i32) -> HRgn {
    ask(op::GDI_RECT_RGN, (left, top, right, bottom)).told()
}

#[unsafe(no_mangle)]
pub extern "system" fn CreateCompatibleDC(hdc: HDc) -> HDc {
    ask(op::GDI_CREATE_DC, (hdc,)).told()
}

#[unsafe(no_mangle)]
pub extern "system" fn CreateCompatibleBitmap(hdc: HDc, width: i32, height: i32) -> HBitmap {
    ask(op::GDI_COMPAT_BITMAP, (hdc, width, height)).told()
}

#[unsafe(no_mangle)]
pub extern "system" fn CreateBitmap(width: i32, height: i32, planes: u32, bpp: u32, bits: GuestPtr<u8>) -> HBitmap {
    ask(op::GDI_CREATE_BITMAP, (width, height, planes, bpp, bits)).told()
}

#[unsafe(no_mangle)]
pub extern "system" fn SelectObject(hdc: HDc, object: HGdiObj) -> HGdiObj {
    let mut free = FreeBits::default();
    let was = ask(op::GDI_SELECT, (hdc, object, GuestPtr::of(&mut free))).told();
    free_bits(&free);
    was
}

#[unsafe(no_mangle)]
pub extern "system" fn DeleteObject(object: HGdiObj) -> u32 {
    if HDc::from(object).is_meta() {
        return record::delete_dc(object.into()).or_last();
    }
    let mut free = FreeBits::default();
    let done = ask(op::GDI_DELETE, (object, GuestPtr::of(&mut free))).told();
    free_bits(&free);
    done
}

/// The DC of a Windows metafile that is being made stays, and its recording goes
/// on; an enhanced one goes with its DC (run C50).
#[unsafe(no_mangle)]
pub extern "system" fn DeleteDC(hdc: HDc) -> u32 {
    if hdc.is_meta() { record::delete_dc(hdc).or_last() } else { delete_dc(hdc).told() }
}

#[unsafe(no_mangle)]
pub extern "system" fn GetObjectW(object: HGdiObj, size: i32, buffer: GuestPtr<u8>) -> i32 {
    ask(op::GDI_OBJECT, (object, size.max(0), buffer, false)).told()
}

#[unsafe(no_mangle)]
pub extern "system" fn GetObjectA(object: HGdiObj, size: i32, buffer: GuestPtr<u8>) -> i32 {
    ask(op::GDI_OBJECT, (object, size.max(0), buffer, true)).told()
}

#[unsafe(no_mangle)]
pub extern "system" fn GetDeviceCaps(hdc: HDc, index: i32) -> i32 {
    ask(op::GDI_CAPS, (hdc, index)).told()
}

// ------------------------------------------------------------ drawing

#[unsafe(no_mangle)]
pub extern "system" fn PatBlt(hdc: HDc, x: i32, y: i32, w: i32, h: i32, rop: u32) -> u32 {
    ask(op::GDI_PATBLT, (hdc, x, y, w, h, rop)).told()
}

#[unsafe(no_mangle)]
pub extern "system" fn BitBlt(dst: HDc, x: i32, y: i32, w: i32, h: i32, src: HDc, sx: i32, sy: i32, rop: u32) -> u32 {
    ask(op::GDI_BLT, (dst, x, y, w, h, src, sx, sy, 0i32, 0i32, rop, false)).told()
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn StretchBlt(
    dst: HDc,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    src: HDc,
    sx: i32,
    sy: i32,
    sw: i32,
    sh: i32,
    rop: u32,
) -> u32 {
    let done: u32 = ask(op::GDI_BLT, (dst, x, y, w, h, src, sx, sy, sw, sh, rop, true)).told();
    if done == 0 && src.is_null() {
        // Native run 51923981536, D1404.
        return fail(Win32::INVALID_HANDLE);
    }
    done
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn SetDIBitsToDevice(
    hdc: HDc,
    x: i32,
    y: i32,
    w: u32,
    h: u32,
    xs: i32,
    ys: i32,
    start: u32,
    lines: u32,
    bits: GuestPtr<u8>,
    info: GuestPtr<BitmapInfo>,
    usage: u32,
) -> i32 {
    touch(info);
    ask(op::GDI_SET_DIBITS, (hdc, x, y, w as i32, h as i32, xs, ys, start, lines, bits, info, usage)).told()
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn StretchDIBits(
    hdc: HDc,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    xs: i32,
    ys: i32,
    ws: i32,
    hs: i32,
    bits: GuestPtr<u8>,
    info: GuestPtr<BitmapInfo>,
    usage: u32,
    rop: u32,
) -> i32 {
    use bridge::Slot;
    touch(info);
    let mut args = StretchDibits {
        hdc: hdc.slot(),
        x: x.slot(),
        y: y.slot(),
        width: w.slot(),
        height: h.slot(),
        src_x: xs.slot(),
        src_y: ys.slot(),
        src_width: ws.slot(),
        src_height: hs.slot(),
        bits: bits.slot(),
        info: info.slot(),
        usage: usage.slot(),
        rop: rop.slot(),
    };
    ask(op::GDI_STRETCH_DIBITS, (GuestPtr::of(&mut args),)).told()
}

#[unsafe(no_mangle)]
pub extern "system" fn GetDIBits(
    hdc: HDc,
    bitmap: HBitmap,
    start: u32,
    lines: u32,
    bits: GuestPtr<u8>,
    info: GuestPtr<BitmapInfo>,
    usage: u32,
) -> i32 {
    touch(info);
    ask(op::GDI_GET_DIBITS, (hdc, bitmap, start, lines, bits, info, usage)).told()
}
