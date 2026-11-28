//! Our mmdevapi.dll (M9 Task 32, D477 to D482): MMDeviceEnumerator and its
//! device half over window-bridge operation 114 (`docs/abi.md`, "M9 audio
//! service").
//!
//! - [`factory`]: the class factory and DllGetClassObject (D479);
//! - [`enumerator`], [`collection`], [`dev`], [`store`]: IMMDeviceEnumerator,
//!   IMMDeviceCollection, IMMDevice/IMMEndpoint and the read-only
//!   IPropertyStore (D480);
//! - [`notify`]: the notification clients and their worker (D481);
//! - [`table`]: one consistent read of the endpoint table;
//! - [`base`]: the heap, vtables, counts, operation 114 and the HRESULT
//!   map (D482).
//!
//! The logic that can be tested on the host is in `crates/wasapi`. The
//! client half (IAudioClient and its services) is slice 4's: until then
//! `IMMDevice::Activate` answers E_NOINTERFACE for it, logged (D480).

#![no_std]
#![allow(non_snake_case)]

pub mod base;
pub mod collection;
pub mod dev;
pub mod enumerator;
pub mod factory;
mod imports;
pub mod notify;
pub mod ptr;
pub mod store;
pub mod table;

const DLL_PROCESS_ATTACH: u32 = 1;

/// The vtables, built once at process attach; FALSE without memory.
extern "system" fn dll_main(_instance: u64, reason: u32, _reserved: u64) -> u32 {
    if reason != DLL_PROCESS_ATTACH {
        return 1;
    }
    let ok = factory::init() && enumerator::init() && collection::init() && dev::init() && store::init();
    u32::from(ok)
}

guest_common::dll_entry!(dll_main);

/// `HRESULT DllGetClassObject(REFCLSID, REFIID, LPVOID *)`:
/// CLSID_MMDeviceEnumerator.
#[unsafe(no_mangle)]
pub extern "system" fn DllGetClassObject(clsid: u64, iid: u64, out: u64) -> u32 {
    factory::get_class_object(clsid, iid, out)
}

/// `HRESULT DllCanUnloadNow(void)`.
#[unsafe(no_mangle)]
pub extern "system" fn DllCanUnloadNow() -> u32 {
    base::can_unload_now()
}
