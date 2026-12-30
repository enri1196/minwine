//! Our mfplat.dll (M11, D945, D1002): the Media Foundation platform
//! functions NieR Replicant looks up. Attribute stores and media types
//! ([`attrs`]), the DXGI device manager ([`dxgi`]), asynchronous results
//! and MFInvokeCallback ([`asyncres`]), a byte stream on an IStream ([`bytestream`]), and the arithmetic helpers, whose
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
pub mod bytestream;
pub mod com;
pub mod dxgi;
pub mod dxgibuf;
mod imports;
pub mod ptr;
pub mod sample;
pub mod store;

use guest_common::com::{
    IMFAsyncCallback, IMFAsyncResult, IMFAttributes, IMFByteStream, IMFDXGIDeviceManager, IMFMediaBuffer, IMFMediaType,
    IMFSample, IStream, IUnknown,
};
use mfcore::{Guid, hr};

use crate::ptr::GuestPtr;

const DLL_PROCESS_ATTACH: u32 = 1;

/// The vtables, built once at process attach; FALSE without memory.
extern "system" fn dll_main(_instance: nt_types::Ptr, reason: u32, _reserved: nt_types::Ptr) -> u32 {
    if reason != DLL_PROCESS_ATTACH {
        return 1;
    }
    u32::from(
        attrs::init() && dxgi::init() && asyncres::init() && sample::init() && dxgibuf::init() && bytestream::init(),
    )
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
pub extern "system" fn MFCreateAttributes(out: GuestPtr<GuestPtr<IMFAttributes>>, _initial: u32) -> u32 {
    attrs::create_attributes(out)
}

#[unsafe(no_mangle)]
pub extern "system" fn MFCreateMediaType(out: GuestPtr<GuestPtr<IMFMediaType>>) -> u32 {
    attrs::create_media_type(out)
}

/// `HRESULT MFCreateSample(IMFSample **ppIMFSample)` (D1005).
#[unsafe(no_mangle)]
pub extern "system" fn MFCreateSample(out: GuestPtr<GuestPtr<IMFSample>>) -> u32 {
    sample::create_sample(out)
}

/// `HRESULT MFCreateMemoryBuffer(DWORD cbMaxLength, IMFMediaBuffer **ppBuffer)` (D1005).
#[unsafe(no_mangle)]
pub extern "system" fn MFCreateMemoryBuffer(max: u32, out: GuestPtr<GuestPtr<IMFMediaBuffer>>) -> u32 {
    sample::create_memory_buffer(max, out)
}

/// `HRESULT MFCreateAlignedMemoryBuffer(DWORD cbMaxLength, DWORD cbAligment,
/// IMFMediaBuffer **ppBuffer)` (D1005).
#[unsafe(no_mangle)]
pub extern "system" fn MFCreateAlignedMemoryBuffer(
    max: u32,
    align: u32,
    out: GuestPtr<GuestPtr<IMFMediaBuffer>>,
) -> u32 {
    sample::create_aligned(max, align, out)
}

/// `HRESULT MFCreateDXGISurfaceBuffer(REFIID riid, IUnknown *punkSurface,
/// UINT uSubresourceIndex, BOOL fBottomUpWhenLinear, IMFMediaBuffer
/// **ppBuffer)` (D1006).
#[unsafe(no_mangle)]
pub extern "system" fn MFCreateDXGISurfaceBuffer(
    riid: GuestPtr<Guid>,
    surface: GuestPtr<IUnknown>,
    sub: u32,
    bottom_up: u32,
    out: GuestPtr<GuestPtr<IMFMediaBuffer>>,
) -> u32 {
    dxgibuf::create(riid, surface, sub, bottom_up, out)
}

#[unsafe(no_mangle)]
pub extern "system" fn MFCreateDXGIDeviceManager(
    token: GuestPtr<u32>,
    out: GuestPtr<GuestPtr<IMFDXGIDeviceManager>>,
) -> u32 {
    dxgi::create(token, out)
}

#[unsafe(no_mangle)]
pub extern "system" fn MFCreateAsyncResult(
    object: GuestPtr<IUnknown>,
    callback: GuestPtr<IMFAsyncCallback>,
    state: GuestPtr<IUnknown>,
    out: GuestPtr<GuestPtr<IMFAsyncResult>>,
) -> u32 {
    asyncres::create(object, callback, state, out)
}

#[unsafe(no_mangle)]
pub extern "system" fn MFInvokeCallback(result: GuestPtr<IMFAsyncResult>) -> u32 {
    asyncres::invoke(result)
}

/// `HRESULT MFCreateMFByteStreamOnStream(IStream *pStream, IMFByteStream
/// **ppByteStream)` (D1640).
#[unsafe(no_mangle)]
pub extern "system" fn MFCreateMFByteStreamOnStream(
    stream: GuestPtr<IStream>,
    out: GuestPtr<GuestPtr<IMFByteStream>>,
) -> u32 {
    bytestream::create(stream, out)
}

/// `LONGLONG MFllMulDiv(LONGLONG a, LONGLONG b, LONGLONG c, LONGLONG d)`.
#[unsafe(no_mangle)]
pub extern "system" fn MFllMulDiv(a: i64, b: i64, c: i64, d: i64) -> i64 {
    mfcore::ll_mul_div(a, b, c, d)
}

/// `HRESULT MFGetStrideForBitmapInfoHeader(DWORD format, DWORD dwWidth, LONG *pStride)`.
#[unsafe(no_mangle)]
pub extern "system" fn MFGetStrideForBitmapInfoHeader(format: u32, width: u32, out: GuestPtr<i32>) -> u32 {
    if out.is_null() {
        return hr::E_POINTER;
    }
    // A refused format or width stores 0 (D1006, native run 50537807182).
    let s = mfcore::stride(format, width);
    out.write(s.unwrap_or(0));
    if s.is_some() { hr::S_OK } else { hr::MF_E_INVALIDMEDIATYPE }
}

/// `HRESULT MFCopyImage(BYTE *pDest, LONG lDestStride, const BYTE *pSrc,
/// LONG lSrcStride, DWORD dwWidthInBytes, DWORD dwLines)`.
#[unsafe(no_mangle)]
pub extern "system" fn MFCopyImage(
    dst: GuestPtr<u8>,
    dst_stride: i32,
    src: GuestPtr<u8>,
    src_stride: i32,
    width: u32,
    lines: u32,
) -> u32 {
    for (d, s) in mfcore::rows(dst_stride, src_stride, lines) {
        ptr::copy(dst.addr().wrapping_add_signed(d), src.addr().wrapping_add_signed(s), u64::from(width));
    }
    hr::S_OK
}
