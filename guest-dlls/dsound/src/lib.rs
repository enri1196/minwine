//! Our dsound.dll (M11, D818): DirectSound over our mmdevapi.dll, as
//! Windows' DirectSound sits on WASAPI since Vista.
//!
//! - [`device`]: `DirectSoundCreate`, `DirectSoundCreate8`,
//!   `DirectSoundEnumerateA/W` and the device object's `IDirectSound8`;
//! - [`factory`]: `DllGetClassObject`, for `CoCreateInstance` (D1188);
//! - [`buffer`]: the primary and secondary buffers' `IDirectSoundBuffer8`;
//! - [`mixer`]: each device object's mixing thread, a shared-mode WASAPI
//!   client that mixes the playing buffers;
//! - [`state`]: the process's table of device objects and buffers, under
//!   one SRW lock, and the COM blocks the program holds;
//! - [`com`]: the mixing thread's COM client of mmdevapi;
//! - [`base`]: the log and the vtables.
//!
//! The logic that can be tested on the host is in `crates/dsound`.

#![no_std]
#![allow(non_snake_case)]

extern crate alloc;

use nt_types::Ptr;

guest_common::explicit_allocators_only!();

#[cfg(windows)]
core::arch::global_asm!(include_str!(concat!(env!("OUT_DIR"), "/forwarders.s")));

/// `f!(function)`: a function's guest address, for a vtable or a thread.
pub(crate) use guest_common::fn_addr as f;

pub mod base;
pub mod buffer;
pub mod com;
pub mod device;
pub mod factory;
mod imports;
pub mod mixer;
pub mod ptr;
pub mod state;

const DLL_PROCESS_ATTACH: u32 = 1;

/// The table and the vtables, made once at process attach; FALSE without
/// memory.
extern "system" fn dll_main(_instance: Ptr, reason: u32, _reserved: Ptr) -> u32 {
    if reason != DLL_PROCESS_ATTACH {
        return 1;
    }
    u32::from(state::init() && device::init() && factory::init() && buffer::init())
}

guest_common::dll_entry!(dll_main);

// Export `name` at its `exports.def` ordinal (D818).
guest_common::own_entry! {
    DirectSoundCreate, DirectSoundEnumerateA, DirectSoundEnumerateW, DllCanUnloadNow, DllGetClassObject,
    DirectSoundCreate8,
}

/// `HRESULT DllCanUnloadNow(void)`.
pub extern "system" fn DllCanUnloadNow() -> u32 {
    factory::can_unload_now()
}

/// `HRESULT DllGetClassObject(REFCLSID, REFIID, LPVOID *)`: DirectSound's two
/// classes.
pub extern "system" fn DllGetClassObject(clsid: Ptr, iid: Ptr, out: Ptr) -> u32 {
    factory::get_class_object(nt_types::wide(clsid), nt_types::wide(iid), nt_types::wide(out))
}

/// `HRESULT DirectSoundCreate(LPCGUID, LPDIRECTSOUND *, LPUNKNOWN)`: a
/// device object that answers `IDirectSound`.
pub extern "system" fn DirectSoundCreate(guid: Ptr, out: Ptr, outer: Ptr) -> u32 {
    let guid = nt_types::wide(guid);
    let out = nt_types::wide(out);
    let outer = nt_types::wide(outer);
    device::create(guid, out, outer, false)
}

/// `HRESULT DirectSoundCreate8(LPCGUID, LPDIRECTSOUND8 *, LPUNKNOWN)`: a
/// device object that answers `IDirectSound8` too, its buffers
/// `IDirectSoundBuffer8`.
pub extern "system" fn DirectSoundCreate8(guid: Ptr, out: Ptr, outer: Ptr) -> u32 {
    let guid = nt_types::wide(guid);
    let out = nt_types::wide(out);
    let outer = nt_types::wide(outer);
    device::create(guid, out, outer, true)
}

/// `HRESULT DirectSoundEnumerateA(LPDSENUMCALLBACKA, LPVOID)`.
pub extern "system" fn DirectSoundEnumerateA(callback: Ptr, context: Ptr) -> u32 {
    let callback = nt_types::wide(callback);
    let context = nt_types::wide(context);
    device::enumerate(callback, context, false)
}

/// `HRESULT DirectSoundEnumerateW(LPDSENUMCALLBACKW, LPVOID)`.
pub extern "system" fn DirectSoundEnumerateW(callback: Ptr, context: Ptr) -> u32 {
    let callback = nt_types::wide(callback);
    let context = nt_types::wide(context);
    device::enumerate(callback, context, true)
}
