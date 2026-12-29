//! What FAudio's WMA decoder asks of Media Foundation (D1602): its functions,
//! from mfplat.dll, which is loaded when the first xWMA voice is made. The
//! decoder itself, wmadmod.dll, FAudio loads by its name.

use core::sync::atomic::{AtomicU64, Ordering};

use guest_common::com::{IMFMediaBuffer, IMFMediaType, IMFSample};
use xaudio2::hr::E_FAIL;

use crate::com;
use crate::ptr::{GuestFn, GuestPtr, Signature};

type CreateMediaType = extern "system" fn(out: GuestPtr<GuestPtr<IMFMediaType>>) -> u32;
type CreateMemoryBuffer = extern "system" fn(max: u32, out: GuestPtr<GuestPtr<IMFMediaBuffer>>) -> u32;
type CreateSample = extern "system" fn(out: GuestPtr<GuestPtr<IMFSample>>) -> u32;

/// mfplat's function `name`, whose address `at` keeps once it is found.
fn mfplat<F: Signature>(at: &AtomicU64, name: &core::ffi::CStr) -> Option<GuestFn<F>> {
    let mut found = at.load(Ordering::Relaxed);
    if found == 0 {
        found = com::proc("mfplat.dll", name);
        at.store(found, Ordering::Relaxed);
    }
    (found != 0).then(|| GuestFn::new(found))
}

pub extern "system" fn create_media_type(out: GuestPtr<GuestPtr<IMFMediaType>>) -> u32 {
    static AT: AtomicU64 = AtomicU64::new(0);
    mfplat::<CreateMediaType>(&AT, c"MFCreateMediaType").map_or(E_FAIL, |f| f.call((out,)))
}

pub extern "system" fn create_memory_buffer(max: u32, out: GuestPtr<GuestPtr<IMFMediaBuffer>>) -> u32 {
    static AT: AtomicU64 = AtomicU64::new(0);
    mfplat::<CreateMemoryBuffer>(&AT, c"MFCreateMemoryBuffer").map_or(E_FAIL, |f| f.call((max, out)))
}

pub extern "system" fn create_sample(out: GuestPtr<GuestPtr<IMFSample>>) -> u32 {
    static AT: AtomicU64 = AtomicU64::new(0);
    mfplat::<CreateSample>(&AT, c"MFCreateSample").map_or(E_FAIL, |f| f.call((out,)))
}
