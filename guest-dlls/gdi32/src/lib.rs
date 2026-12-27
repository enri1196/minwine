//! Original gdi32 (M9 Task 24, D335 to D338): the clear/blit subset. GDI
//! objects live behind the private window bridge (`crates/gdi` in the
//! host); this DLL marshals arguments and owns one thing itself, the guest
//! memory of DIB sections, which it allocates when the host has checked
//! the BITMAPINFO and frees when the host says the section is gone. D438
//! adds the DC's state, mapping and clipping, pens and shapes, pixels,
//! alpha blending, palettes and the display DC (`dc`); D439 private fonts
//! and glyph data (`font`). D764 the D3DKMT thunks DXVK imports (`d3dkmt`).
//! D905 the pixel-format functions, which call opengl32's WGL as D546 has
//! it (`pixel_format`), and PtInRegion (`dc`). P11 (D1312) metafiles: every
//! call to the host goes by the recorder of a metafile's DC (`record`).
#![no_std]
#![allow(non_snake_case)]
extern crate alloc;
guest_common::explicit_allocators_only!();

mod color;
mod convert;
mod d3dkmt;
mod dc;
mod ext;
mod ext_font;
mod font;
mod imports;
mod meta;
mod picture;
mod pixel_format;
mod play;
mod print;
mod ptr;
mod record;
mod swap;
mod text;

use imports::VirtualRegion;
use nt_types::{Ptr, SPtr};
use nt_types::{RawCall, Sysno, window as op};

guest_common::dll_entry!();

/// One bridge call: the value and the Win32 error (0 for none). On a
/// metafile's DC it is recorded.
fn call_e(operation: u32, args: &[u64]) -> (u64, u32) {
    record::call(operation, args)
}

/// The bridge call itself.
fn raw(operation: u32, args: &[u64]) -> (u64, u32) {
    let mut request = op::WindowCall::default();
    request.args[..args.len()].copy_from_slice(args);
    let mut result = op::WindowResult::default();
    let status = ptr::gate_call(&RawCall::new(
        Sysno::MinwineWindow,
        &[u64::from(operation), ptr::addr_of(&mut request), ptr::addr_of(&mut result)],
    ));
    if status != nt_types::NtStatus::SUCCESS {
        return (0, 998);
    }
    (result.value, result.error)
}

/// One bridge call; an error becomes the thread's last error.
fn call(operation: u32, args: &[u64]) -> u64 {
    let (v, e) = call_e(operation, args);
    if e != 0 {
        ptr::set_last_error(e);
    }
    v
}

/// A signed coordinate in a bridge slot.
fn s(v: i32) -> u64 {
    i64::from(v) as u64
}

/// Touch a BITMAPINFO the way Windows does: an unreadable one is an access
/// violation in the caller (run r3, noaccess-info-exception), not an error.
fn touch(info: u64) {
    if info != 0 {
        let _ = ptr::read_u32_volatile(info);
    }
}

/// Free DIB bits the host handed back: `free` is (base, size), the
/// region `CreateDIBSection` gave the bitmap, or the view it mapped of a
/// file mapping (D744 §9), which is unmapped; the file mapping is the
/// caller's (Learn: it closes `hSection` itself after DeleteObject).
fn free_bits(free: &op::FreeBits) {
    if free.base == 0 {
        return;
    }
    if let Some(view) = views::take(free.base) {
        imports::NtUnmapViewOfSection(CURRENT_PROCESS, view);
        return;
    }
    drop(VirtualRegion::from_raw(free.base));
}

const CURRENT_PROCESS: u64 = u64::MAX;

/// The DIB sections over file mappings (D744 §9): each one's bits address
/// and the view it is in, in a fixed table of [`views::SLOTS`] pairs (a
/// bits address 0 marks a free slot). More views at once fail with
/// ERROR_NOT_ENOUGH_MEMORY (`limit gdi-section-views`).
mod views {
    use core::sync::atomic::{AtomicU64, Ordering};

    pub const SLOTS: usize = 1024;
    static BITS: [AtomicU64; SLOTS] = [const { AtomicU64::new(0) }; SLOTS];
    static VIEW: [AtomicU64; SLOTS] = [const { AtomicU64::new(0) }; SLOTS];

    /// Record that `bits` lie in the view at `view`; false when full.
    pub fn put(bits: u64, view: u64) -> bool {
        for (b, v) in BITS.iter().zip(&VIEW) {
            if b.compare_exchange(0, u64::MAX, Ordering::AcqRel, Ordering::Acquire).is_ok() {
                v.store(view, Ordering::Release);
                b.store(bits, Ordering::Release);
                return true;
            }
        }
        false
    }

    /// The view `bits` lie in, forgotten; `None` for bits gdi32 allocated.
    pub fn take(bits: u64) -> Option<u64> {
        for (b, v) in BITS.iter().zip(&VIEW) {
            if b.load(Ordering::Acquire) == bits {
                let view = v.load(Ordering::Acquire);
                if b.compare_exchange(bits, 0, Ordering::AcqRel, Ordering::Acquire).is_ok() {
                    return Some(view);
                }
            }
        }
        None
    }
}

/// Map `size` bytes of file mapping `section` from `offset` (D744 §9):
/// the view's base and the bits' address in it. The view starts at the
/// 64 KiB allocation granularity below `offset`; a mapping that cannot be
/// mapped read-write (Learn: read-only DIB sections are not supported)
/// fails.
fn map_section(section: u64, offset: u32, size: u64) -> Option<(u64, u64)> {
    const GRANULARITY: u64 = 0x1_0000;
    const VIEW_SHARE: u32 = 1;
    const PAGE_READWRITE: u32 = 4;
    let skip = u64::from(offset) % GRANULARITY;
    let mut base = 0u64;
    let mut at = u64::from(offset) - skip;
    let mut len = skip + size;
    let status = imports::NtMapViewOfSection(
        section,
        CURRENT_PROCESS,
        ptr::addr_of(&mut base),
        0,
        0,
        ptr::addr_of(&mut at),
        ptr::addr_of(&mut len),
        VIEW_SHARE,
        0,
        PAGE_READWRITE,
    );
    (status == 0 && base != 0).then_some((base, base + skip))
}

// ------------------------------------------------------------ objects

#[unsafe(no_mangle)]
pub extern "system" fn GetStockObject(index: i32) -> u64 {
    call(op::GDI_STOCK, &[s(index)])
}

#[unsafe(no_mangle)]
pub extern "system" fn CreateSolidBrush(color: u32) -> u64 {
    call(op::GDI_BRUSH, &[u64::from(color)])
}

#[unsafe(no_mangle)]
pub extern "system" fn CreateRectRgn(left: i32, top: i32, right: i32, bottom: i32) -> u64 {
    call(op::GDI_RECT_RGN, &[s(left), s(top), s(right), s(bottom)])
}

#[unsafe(no_mangle)]
pub extern "system" fn CreateCompatibleDC(hdc: SPtr) -> u64 {
    let hdc = nt_types::wide_s(hdc);
    call(op::GDI_CREATE_DC, &[hdc])
}

#[unsafe(no_mangle)]
pub extern "system" fn CreateCompatibleBitmap(hdc: SPtr, width: i32, height: i32) -> u64 {
    let hdc = nt_types::wide_s(hdc);
    call(op::GDI_COMPAT_BITMAP, &[hdc, s(width), s(height)])
}

#[unsafe(no_mangle)]
pub extern "system" fn CreateBitmap(width: i32, height: i32, planes: u32, bpp: u32, bits: Ptr) -> u64 {
    let bits = nt_types::wide(bits);
    call(op::GDI_CREATE_BITMAP, &[s(width), s(height), u64::from(planes), u64::from(bpp), bits])
}

/// CreateDIBSection: the host checks the BITMAPINFO and says how many
/// bytes; the bits are committed read-write pages here, or a read-write
/// view of the caller's file mapping (`hSection`) at `offset` (D744 §9).
#[unsafe(no_mangle)]
pub extern "system" fn CreateDIBSection(
    hdc: SPtr,
    info: Ptr,
    usage: u32,
    bits_out: Ptr,
    section: SPtr,
    offset: u32,
) -> u64 {
    let hdc = nt_types::wide_s(hdc);
    let info = nt_types::wide(info);
    let bits_out = nt_types::wide(bits_out);
    let section = nt_types::wide_s(section);
    let fail = |e: u32| {
        if bits_out != 0 {
            ptr::write_ptr(bits_out, 0);
        }
        ptr::set_last_error(e);
        0
    };
    // Learn: the bits are DWORD-aligned, so the offset must be a multiple
    // of 4 (the error inferred).
    if section != 0 && !offset.is_multiple_of(4) {
        return fail(87);
    }
    touch(info);
    let mut out = op::DibPrepare::default();
    let (ok, e) = call_e(op::GDI_DIB_PREPARE, &[hdc, info, u64::from(usage), ptr::addr_of(&mut out)]);
    if ok == 0 {
        // JPEG and PNG leave *ppvBits alone (run r1, dib-jpeg).
        if out.flags & 1 == 0 && bits_out != 0 {
            ptr::write_ptr(bits_out, 0);
        }
        if e != 0 {
            ptr::set_last_error(e);
        }
        return 0;
    }
    if section != 0 {
        // A view of the caller's file mapping (D744 §9; the error of one
        // that cannot be mapped inferred).
        let Some((view, at)) = map_section(section, offset, out.size) else { return fail(87) };
        let (h, e) = call_e(op::GDI_DIB_CREATE, &[hdc, info, u64::from(usage), at, section, u64::from(offset)]);
        if h == 0 || !views::put(at, view) {
            if h != 0 {
                let mut free = op::FreeBits::default();
                let _ = call(op::GDI_DELETE, &[h, ptr::addr_of(&mut free)]);
            }
            imports::NtUnmapViewOfSection(CURRENT_PROCESS, view);
            return fail(if h == 0 { e } else { 8 });
        }
        if bits_out != 0 {
            ptr::write_ptr(bits_out, at);
        }
        if out.flags & 2 != 0 {
            ptr::set_last_error(87);
        }
        return h;
    }
    let Ok(bits) = VirtualRegion::commit(out.size) else {
        if bits_out != 0 {
            ptr::write_ptr(bits_out, 0);
        }
        ptr::set_last_error(8);
        return 0;
    };
    let (h, e) = call_e(op::GDI_DIB_CREATE, &[hdc, info, u64::from(usage), bits.addr()]);
    if h == 0 {
        drop(bits);
        if bits_out != 0 {
            ptr::write_ptr(bits_out, 0);
        }
        if e != 0 {
            ptr::set_last_error(e);
        }
        return 0;
    }
    // The bitmap's until the host hands them back (`free_bits`).
    let base = bits.into_raw();
    if bits_out != 0 {
        ptr::write_ptr(bits_out, base);
    }
    // A V4 or V5 header succeeds with ERROR_INVALID_PARAMETER set (run r1).
    if out.flags & 2 != 0 {
        ptr::set_last_error(87);
    }
    h
}

#[unsafe(no_mangle)]
pub extern "system" fn SelectObject(hdc: SPtr, object: Ptr) -> u64 {
    let hdc = nt_types::wide_s(hdc);
    let object = nt_types::wide(object);
    let mut free = op::FreeBits::default();
    let v = call(op::GDI_SELECT, &[hdc, object, ptr::addr_of(&mut free)]);
    free_bits(&free);
    v
}

#[unsafe(no_mangle)]
pub extern "system" fn DeleteObject(object: Ptr) -> u32 {
    let object = nt_types::wide(object);
    let mut free = op::FreeBits::default();
    let v = call(op::GDI_DELETE, &[object, ptr::addr_of(&mut free)]);
    free_bits(&free);
    v as u32
}

#[unsafe(no_mangle)]
pub extern "system" fn DeleteDC(hdc: SPtr) -> u32 {
    let hdc = nt_types::wide_s(hdc);
    let mut free = op::FreeBits::default();
    let v = call(op::GDI_DELETE_DC, &[hdc, ptr::addr_of(&mut free)]);
    free_bits(&free);
    if v != 0 && record::is_meta(hdc) {
        // A metafile that was not closed goes with its DC (inferred).
        meta::forget(hdc);
    }
    v as u32
}

#[unsafe(no_mangle)]
pub extern "system" fn GetObjectW(object: SPtr, size: i32, buffer: Ptr) -> i32 {
    let object = nt_types::wide_s(object);
    let buffer = nt_types::wide(buffer);
    call(op::GDI_OBJECT, &[object, size.max(0) as u64, buffer, 0]) as i32
}

#[unsafe(no_mangle)]
pub extern "system" fn GetObjectA(object: SPtr, size: i32, buffer: Ptr) -> i32 {
    let object = nt_types::wide_s(object);
    let buffer = nt_types::wide(buffer);
    call(op::GDI_OBJECT, &[object, size.max(0) as u64, buffer, 1]) as i32
}

#[unsafe(no_mangle)]
pub extern "system" fn GetDeviceCaps(hdc: SPtr, index: i32) -> i32 {
    let hdc = nt_types::wide_s(hdc);
    call(op::GDI_CAPS, &[hdc, s(index)]) as i32
}

// ------------------------------------------------------------ drawing

#[unsafe(no_mangle)]
pub extern "system" fn PatBlt(hdc: SPtr, x: i32, y: i32, w: i32, h: i32, rop: u32) -> u32 {
    let hdc = nt_types::wide_s(hdc);
    call(op::GDI_PATBLT, &[hdc, s(x), s(y), s(w), s(h), u64::from(rop)]) as u32
}

#[unsafe(no_mangle)]
pub extern "system" fn BitBlt(dst: SPtr, x: i32, y: i32, w: i32, h: i32, src: SPtr, sx: i32, sy: i32, rop: u32) -> u32 {
    let dst = nt_types::wide_s(dst);
    let src = nt_types::wide_s(src);
    call(op::GDI_BLT, &[dst, s(x), s(y), s(w), s(h), src, s(sx), s(sy), 0, 0, u64::from(rop), 0]) as u32
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn StretchBlt(
    dst: SPtr,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    src: SPtr,
    sx: i32,
    sy: i32,
    sw: i32,
    sh: i32,
    rop: u32,
) -> u32 {
    let dst = nt_types::wide_s(dst);
    let src = nt_types::wide_s(src);
    let done = call(op::GDI_BLT, &[dst, s(x), s(y), s(w), s(h), src, s(sx), s(sy), s(sw), s(sh), u64::from(rop), 1]);
    if done == 0 && src == 0 {
        // ERROR_INVALID_HANDLE (native run 51923981536, D1404).
        ptr::set_last_error(6);
    }
    done as u32
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn SetDIBitsToDevice(
    hdc: SPtr,
    x: i32,
    y: i32,
    w: u32,
    h: u32,
    xs: i32,
    ys: i32,
    start: u32,
    lines: u32,
    bits: Ptr,
    info: Ptr,
    usage: u32,
) -> i32 {
    let hdc = nt_types::wide_s(hdc);
    let bits = nt_types::wide(bits);
    let info = nt_types::wide(info);
    touch(info);
    let args = [
        hdc,
        s(x),
        s(y),
        s(w as i32),
        s(h as i32),
        s(xs),
        s(ys),
        u64::from(start),
        u64::from(lines),
        bits,
        info,
        u64::from(usage),
    ];
    call(op::GDI_SET_DIBITS, &args) as i32
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn StretchDIBits(
    hdc: SPtr,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    xs: i32,
    ys: i32,
    ws: i32,
    hs: i32,
    bits: Ptr,
    info: Ptr,
    usage: u32,
    rop: u32,
) -> i32 {
    let hdc = nt_types::wide_s(hdc);
    let bits = nt_types::wide(bits);
    let info = nt_types::wide(info);
    touch(info);
    let mut args = op::StretchDibits {
        hdc,
        x: s(x),
        y: s(y),
        width: s(w),
        height: s(h),
        src_x: s(xs),
        src_y: s(ys),
        src_width: s(ws),
        src_height: s(hs),
        bits,
        info,
        usage: u64::from(usage),
        rop: u64::from(rop),
    };
    call(op::GDI_STRETCH_DIBITS, &[ptr::addr_of(&mut args)]) as i32
}

#[unsafe(no_mangle)]
pub extern "system" fn GetDIBits(
    hdc: SPtr,
    bitmap: SPtr,
    start: u32,
    lines: u32,
    bits: Ptr,
    info: Ptr,
    usage: u32,
) -> i32 {
    let hdc = nt_types::wide_s(hdc);
    let bitmap = nt_types::wide_s(bitmap);
    let bits = nt_types::wide(bits);
    let info = nt_types::wide(info);
    touch(info);
    call(op::GDI_GET_DIBITS, &[hdc, bitmap, u64::from(start), u64::from(lines), bits, info, u64::from(usage)]) as i32
}
