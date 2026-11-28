//! Original gdi32 (M9 Task 24, D335 to D338): the clear/blit subset. GDI
//! objects live behind the private window bridge (`crates/gdi` in the
//! host); this DLL marshals arguments and owns one thing itself, the guest
//! memory of DIB sections, which it allocates when the host has checked
//! the BITMAPINFO and frees when the host says the section is gone. D438
//! adds the DC's state, mapping and clipping, pens and shapes, pixels,
//! alpha blending, palettes and the display DC (`dc`); D439 private fonts
//! and glyph data (`font`).
#![no_std]
#![allow(non_snake_case)]
mod dc;
mod font;
mod imports;
mod ptr;
mod text;

use imports as k;
use nt_types::{RawCall, Sysno, window as op};

guest_common::dll_entry!();

/// One bridge call: the value and the Win32 error (0 for none).
fn call_e(operation: u32, args: &[u64]) -> (u64, u32) {
    let mut slots = [0u64; 12];
    slots[..args.len()].copy_from_slice(args);
    let mut result = [0u64; 2];
    let status = ptr::gate_call(&RawCall::new(
        Sysno::MinwineWindow,
        &[u64::from(operation), slots.as_ptr() as u64, result.as_mut_ptr() as u64],
    ));
    if status != nt_types::NtStatus::SUCCESS {
        return (0, 998);
    }
    (result[0], result[1] as u32)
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

const CURRENT_PROCESS: u64 = u64::MAX;
const MEM_COMMIT_RESERVE: u32 = 0x3000;
const MEM_RELEASE: u32 = 0x8000;
const PAGE_READWRITE: u32 = 4;

/// Touch a BITMAPINFO the way Windows does: an unreadable one is an access
/// violation in the caller (run r3, noaccess-info-exception), not an error.
fn touch(info: u64) {
    if info != 0 {
        let _ = ptr::read_u32_volatile(info);
    }
}

/// Free DIB bits the host handed back: `free` is (base, size).
fn free_bits(free: &[u64; 2]) {
    if free[0] != 0 {
        let mut base = free[0];
        let mut size = 0u64;
        k::NtFreeVirtualMemory(CURRENT_PROCESS, ptr::addr_of(&mut base), ptr::addr_of(&mut size), MEM_RELEASE);
    }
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
pub extern "system" fn CreateCompatibleDC(hdc: u64) -> u64 {
    call(op::GDI_CREATE_DC, &[hdc])
}

#[unsafe(no_mangle)]
pub extern "system" fn CreateCompatibleBitmap(hdc: u64, width: i32, height: i32) -> u64 {
    call(op::GDI_COMPAT_BITMAP, &[hdc, s(width), s(height)])
}

#[unsafe(no_mangle)]
pub extern "system" fn CreateBitmap(width: i32, height: i32, planes: u32, bpp: u32, bits: u64) -> u64 {
    call(op::GDI_CREATE_BITMAP, &[s(width), s(height), u64::from(planes), u64::from(bpp), bits])
}

/// CreateDIBSection: the host checks the BITMAPINFO and says how many
/// bytes; the bits are committed read-write pages here. A section over a
/// file mapping (`hSection`) is not in the subset (ERROR_NOT_SUPPORTED).
#[unsafe(no_mangle)]
pub extern "system" fn CreateDIBSection(
    hdc: u64,
    info: u64,
    usage: u32,
    bits_out: u64,
    section: u64,
    offset: u32,
) -> u64 {
    let _ = offset;
    if section != 0 {
        if bits_out != 0 {
            ptr::write_u64(bits_out, 0);
        }
        ptr::set_last_error(50);
        return 0;
    }
    touch(info);
    let mut out = [0u64; 2];
    let (ok, e) = call_e(op::GDI_DIB_PREPARE, &[hdc, info, u64::from(usage), ptr::addr_of(&mut out)]);
    if ok == 0 {
        // JPEG and PNG leave *ppvBits alone (run r1, dib-jpeg).
        if out[1] & 1 == 0 && bits_out != 0 {
            ptr::write_u64(bits_out, 0);
        }
        if e != 0 {
            ptr::set_last_error(e);
        }
        return 0;
    }
    let mut base = 0u64;
    let mut size = out[0];
    let st = k::NtAllocateVirtualMemory(
        CURRENT_PROCESS,
        ptr::addr_of(&mut base),
        0,
        ptr::addr_of(&mut size),
        MEM_COMMIT_RESERVE,
        PAGE_READWRITE,
    );
    if st != 0 {
        if bits_out != 0 {
            ptr::write_u64(bits_out, 0);
        }
        ptr::set_last_error(8);
        return 0;
    }
    let (h, e) = call_e(op::GDI_DIB_CREATE, &[hdc, info, u64::from(usage), base]);
    if h == 0 {
        free_bits(&[base, size]);
        if bits_out != 0 {
            ptr::write_u64(bits_out, 0);
        }
        if e != 0 {
            ptr::set_last_error(e);
        }
        return 0;
    }
    if bits_out != 0 {
        ptr::write_u64(bits_out, base);
    }
    // A V4 or V5 header succeeds with ERROR_INVALID_PARAMETER set (run r1).
    if out[1] & 2 != 0 {
        ptr::set_last_error(87);
    }
    h
}

#[unsafe(no_mangle)]
pub extern "system" fn SelectObject(hdc: u64, object: u64) -> u64 {
    let mut free = [0u64; 2];
    let v = call(op::GDI_SELECT, &[hdc, object, ptr::addr_of(&mut free)]);
    free_bits(&free);
    v
}

#[unsafe(no_mangle)]
pub extern "system" fn DeleteObject(object: u64) -> u32 {
    let mut free = [0u64; 2];
    let v = call(op::GDI_DELETE, &[object, ptr::addr_of(&mut free)]);
    free_bits(&free);
    v as u32
}

#[unsafe(no_mangle)]
pub extern "system" fn DeleteDC(hdc: u64) -> u32 {
    let mut free = [0u64; 2];
    let v = call(op::GDI_DELETE_DC, &[hdc, ptr::addr_of(&mut free)]);
    free_bits(&free);
    v as u32
}

#[unsafe(no_mangle)]
pub extern "system" fn GetObjectW(object: u64, size: i32, buffer: u64) -> i32 {
    call(op::GDI_OBJECT, &[object, size.max(0) as u64, buffer, 0]) as i32
}

#[unsafe(no_mangle)]
pub extern "system" fn GetObjectA(object: u64, size: i32, buffer: u64) -> i32 {
    call(op::GDI_OBJECT, &[object, size.max(0) as u64, buffer, 1]) as i32
}

#[unsafe(no_mangle)]
pub extern "system" fn GetDeviceCaps(hdc: u64, index: i32) -> i32 {
    call(op::GDI_CAPS, &[hdc, s(index)]) as i32
}

// ------------------------------------------------------------ drawing

#[unsafe(no_mangle)]
pub extern "system" fn PatBlt(hdc: u64, x: i32, y: i32, w: i32, h: i32, rop: u32) -> u32 {
    call(op::GDI_PATBLT, &[hdc, s(x), s(y), s(w), s(h), u64::from(rop)]) as u32
}

#[unsafe(no_mangle)]
pub extern "system" fn BitBlt(dst: u64, x: i32, y: i32, w: i32, h: i32, src: u64, sx: i32, sy: i32, rop: u32) -> u32 {
    call(op::GDI_BLT, &[dst, s(x), s(y), s(w), s(h), src, s(sx), s(sy), 0, 0, u64::from(rop), 0]) as u32
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn StretchBlt(
    dst: u64,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    src: u64,
    sx: i32,
    sy: i32,
    sw: i32,
    sh: i32,
    rop: u32,
) -> u32 {
    call(op::GDI_BLT, &[dst, s(x), s(y), s(w), s(h), src, s(sx), s(sy), s(sw), s(sh), u64::from(rop), 1]) as u32
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn SetDIBitsToDevice(
    hdc: u64,
    x: i32,
    y: i32,
    w: u32,
    h: u32,
    xs: i32,
    ys: i32,
    start: u32,
    lines: u32,
    bits: u64,
    info: u64,
    usage: u32,
) -> i32 {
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
    hdc: u64,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    xs: i32,
    ys: i32,
    ws: i32,
    hs: i32,
    bits: u64,
    info: u64,
    usage: u32,
    rop: u32,
) -> i32 {
    touch(info);
    let mut args =
        [hdc, s(x), s(y), s(w), s(h), s(xs), s(ys), s(ws), s(hs), bits, info, u64::from(usage), u64::from(rop)];
    call(op::GDI_STRETCH_DIBITS, &[ptr::addr_of(&mut args)]) as i32
}

#[unsafe(no_mangle)]
pub extern "system" fn GetDIBits(
    hdc: u64,
    bitmap: u64,
    start: u32,
    lines: u32,
    bits: u64,
    info: u64,
    usage: u32,
) -> i32 {
    touch(info);
    call(op::GDI_GET_DIBITS, &[hdc, bitmap, u64::from(start), u64::from(lines), bits, info, u64::from(usage)]) as i32
}
