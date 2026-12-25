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
pub mod dxgibuf;
mod imports;
pub mod ptr;
pub mod sample;
pub mod store;

use mfcore::hr;

const DLL_PROCESS_ATTACH: u32 = 1;

/// The vtables, built once at process attach; FALSE without memory.
extern "system" fn dll_main(_instance: nt_types::Ptr, reason: u32, _reserved: nt_types::Ptr) -> u32 {
    if reason != DLL_PROCESS_ATTACH {
        return 1;
    }
    u32::from(attrs::init() && dxgi::init() && asyncres::init() && sample::init() && dxgibuf::init())
}

guest_common::dll_entry!(dll_main);

/// `HRESULT MFStartup(ULONG Version, DWORD dwFlags)`.
#[unsafe(no_mangle)]
pub extern "system" fn MFStartup(version: u32, _flags: u32) -> u32 {
    let r = mfcore::startup(version);
    if r == hr::S_OK {
        asyncres::STARTED.fetch_add(1, core::sync::atomic::Ordering::AcqRel);
    }
    r
}

/// `HRESULT MFShutdown(void)`: S_OK even without a matching MFStartup
/// (D1006, native run 50536350875).
#[unsafe(no_mangle)]
pub extern "system" fn MFShutdown() -> u32 {
    let _ = asyncres::STARTED.try_update(
        core::sync::atomic::Ordering::AcqRel,
        core::sync::atomic::Ordering::Acquire,
        |n| n.checked_sub(1),
    );
    hr::S_OK
}

#[unsafe(no_mangle)]
pub extern "system" fn MFCreateAttributes(out: nt_types::Ptr, _initial: u32) -> u32 {
    let out = nt_types::wide(out);
    attrs::create_attributes(out)
}

#[unsafe(no_mangle)]
pub extern "system" fn MFCreateMediaType(out: nt_types::Ptr) -> u32 {
    let out = nt_types::wide(out);
    attrs::create_media_type(out)
}

/// `HRESULT MFCreateSample(IMFSample **ppIMFSample)` (D1005).
#[unsafe(no_mangle)]
pub extern "system" fn MFCreateSample(out: nt_types::Ptr) -> u32 {
    let out = nt_types::wide(out);
    sample::create_sample(out)
}

/// `HRESULT MFCreateMemoryBuffer(DWORD cbMaxLength, IMFMediaBuffer **ppBuffer)` (D1005).
#[unsafe(no_mangle)]
pub extern "system" fn MFCreateMemoryBuffer(max: u32, out: nt_types::Ptr) -> u32 {
    let out = nt_types::wide(out);
    sample::create_memory_buffer(max, out)
}

/// `HRESULT MFCreateAlignedMemoryBuffer(DWORD cbMaxLength, DWORD cbAligment,
/// IMFMediaBuffer **ppBuffer)` (D1005).
#[unsafe(no_mangle)]
pub extern "system" fn MFCreateAlignedMemoryBuffer(max: u32, align: u32, out: nt_types::Ptr) -> u32 {
    let out = nt_types::wide(out);
    sample::create_aligned(max, align, out)
}

/// `HRESULT MFCreateDXGISurfaceBuffer(REFIID riid, IUnknown *punkSurface,
/// UINT uSubresourceIndex, BOOL fBottomUpWhenLinear, IMFMediaBuffer
/// **ppBuffer)` (D1006).
#[unsafe(no_mangle)]
pub extern "system" fn MFCreateDXGISurfaceBuffer(
    riid: nt_types::Ptr,
    surface: nt_types::Ptr,
    sub: u32,
    bottom_up: u32,
    out: nt_types::Ptr,
) -> u32 {
    let (riid, surface, out) = (nt_types::wide(riid), nt_types::wide(surface), nt_types::wide(out));
    dxgibuf::create(riid, surface, sub, bottom_up, out)
}

#[unsafe(no_mangle)]
pub extern "system" fn MFCreateDXGIDeviceManager(token: nt_types::Ptr, out: nt_types::Ptr) -> u32 {
    let (token, out) = (nt_types::wide(token), nt_types::wide(out));
    dxgi::create(token, out)
}

#[unsafe(no_mangle)]
pub extern "system" fn MFCreateAsyncResult(
    object: nt_types::Ptr,
    callback: nt_types::Ptr,
    state: nt_types::Ptr,
    out: nt_types::Ptr,
) -> u32 {
    let (object, callback, state, out) =
        (nt_types::wide(object), nt_types::wide(callback), nt_types::wide(state), nt_types::wide(out));
    asyncres::create(object, callback, state, out)
}

#[unsafe(no_mangle)]
pub extern "system" fn MFInvokeCallback(result: nt_types::Ptr) -> u32 {
    let result = nt_types::wide(result);
    asyncres::invoke(result)
}

/// `LONGLONG MFllMulDiv(LONGLONG a, LONGLONG b, LONGLONG c, LONGLONG d)`.
#[unsafe(no_mangle)]
pub extern "system" fn MFllMulDiv(a: i64, b: i64, c: i64, d: i64) -> i64 {
    mfcore::ll_mul_div(a, b, c, d)
}

/// `HRESULT MFGetStrideForBitmapInfoHeader(DWORD format, DWORD dwWidth, LONG *pStride)`.
#[unsafe(no_mangle)]
pub extern "system" fn MFGetStrideForBitmapInfoHeader(format: u32, width: u32, out: nt_types::Ptr) -> u32 {
    let out = nt_types::wide(out);
    if out == 0 {
        return hr::E_POINTER;
    }
    // A refused format or width stores 0 (D1006, native run 50537807182).
    let s = mfcore::stride(format, width);
    ptr::write_u32(out, s.unwrap_or(0) as u32);
    if s.is_some() { hr::S_OK } else { hr::MF_E_INVALIDMEDIATYPE }
}

/// `HRESULT MFCopyImage(BYTE *pDest, LONG lDestStride, const BYTE *pSrc,
/// LONG lSrcStride, DWORD dwWidthInBytes, DWORD dwLines)`.
#[unsafe(no_mangle)]
pub extern "system" fn MFCopyImage(
    dst: nt_types::Ptr,
    dst_stride: i32,
    src: nt_types::Ptr,
    src_stride: i32,
    width: u32,
    lines: u32,
) -> u32 {
    let (dst, src) = (nt_types::wide(dst), nt_types::wide(src));
    for (d, s) in mfcore::rows(dst_stride, src_stride, lines) {
        ptr::copy(dst.wrapping_add_signed(d), src.wrapping_add_signed(s), u64::from(width));
    }
    hr::S_OK
}
