//! Our mfplat.dll (M11, D945, D1002): the Media Foundation platform
//! functions NieR Replicant looks up. Attribute stores and media types
//! ([`attrs`]), the DXGI device manager ([`dxgi`]), asynchronous results
//! and MFInvokeCallback ([`asyncres`]), and the arithmetic helpers, whose
//! rules are `crates/mfcore`'s. No decoding happens here (D945).

#![no_std]
#![allow(non_snake_case)]

extern crate alloc;

guest_common::explicit_allocators_only!();

#[cfg(windows)]
core::arch::global_asm!(include_str!(concat!(env!("OUT_DIR"), "/forwarders.s")));

/// `f!(function)`: a function's guest address, for a vtable or a thread.
pub(crate) use guest_common::fn_addr as f;

pub mod asyncres;
pub mod attrs;
pub mod com;
pub mod dxgi;
mod imports;
pub mod ptr;
pub mod store;

use mfcore::hr;

const DLL_PROCESS_ATTACH: u32 = 1;

/// The vtables, built once at process attach; FALSE without memory.
extern "system" fn dll_main(_instance: u64, reason: u32, _reserved: u64) -> u32 {
    if reason != DLL_PROCESS_ATTACH {
        return 1;
    }
    u32::from(attrs::init() && dxgi::init() && asyncres::init())
}

guest_common::dll_entry!(dll_main);

/// `HRESULT MFStartup(ULONG Version, DWORD dwFlags)`.
#[unsafe(no_mangle)]
pub extern "system" fn MFStartup(version: u32, _flags: u32) -> u32 {
    mfcore::startup(version)
}

/// `HRESULT MFShutdown(void)`.
#[unsafe(no_mangle)]
pub extern "system" fn MFShutdown() -> u32 {
    hr::S_OK
}

#[unsafe(no_mangle)]
pub extern "system" fn MFCreateAttributes(out: u64, _initial: u32) -> u32 {
    attrs::create_attributes(out)
}

#[unsafe(no_mangle)]
pub extern "system" fn MFCreateMediaType(out: u64) -> u32 {
    attrs::create_media_type(out)
}

#[unsafe(no_mangle)]
pub extern "system" fn MFCreateDXGIDeviceManager(token: u64, out: u64) -> u32 {
    dxgi::create(token, out)
}

#[unsafe(no_mangle)]
pub extern "system" fn MFCreateAsyncResult(object: u64, callback: u64, state: u64, out: u64) -> u32 {
    asyncres::create(object, callback, state, out)
}

#[unsafe(no_mangle)]
pub extern "system" fn MFInvokeCallback(result: u64) -> u32 {
    asyncres::invoke(result)
}

/// `LONGLONG MFllMulDiv(LONGLONG a, LONGLONG b, LONGLONG c, LONGLONG d)`.
#[unsafe(no_mangle)]
pub extern "system" fn MFllMulDiv(a: i64, b: i64, c: i64, d: i64) -> i64 {
    mfcore::ll_mul_div(a, b, c, d)
}

/// `HRESULT MFGetStrideForBitmapInfoHeader(DWORD format, DWORD dwWidth, LONG *pStride)`.
#[unsafe(no_mangle)]
pub extern "system" fn MFGetStrideForBitmapInfoHeader(format: u32, width: u32, out: u64) -> u32 {
    if out == 0 {
        return hr::E_POINTER;
    }
    match mfcore::stride(format, width) {
        Some(s) => {
            ptr::write_u32(out, s as u32);
            hr::S_OK
        }
        None => hr::MF_E_INVALIDMEDIATYPE,
    }
}

/// `HRESULT MFCopyImage(BYTE *pDest, LONG lDestStride, const BYTE *pSrc,
/// LONG lSrcStride, DWORD dwWidthInBytes, DWORD dwLines)`.
#[unsafe(no_mangle)]
pub extern "system" fn MFCopyImage(
    dst: u64,
    dst_stride: i32,
    src: u64,
    src_stride: i32,
    width: u32,
    lines: u32,
) -> u32 {
    for (d, s) in mfcore::rows(dst_stride, src_stride, lines) {
        ptr::copy(dst.wrapping_add_signed(d), src.wrapping_add_signed(s), u64::from(width));
    }
    hr::S_OK
}
