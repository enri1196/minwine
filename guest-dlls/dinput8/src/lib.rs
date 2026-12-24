//! Our dinput8.dll (M9 Task 30, D460 to D463): DirectInput8Create,
//! DllCanUnloadNow and DllGetClassObject at Windows' ordinals 1 to 3 (run r2
//! `exports-dinput8`), over `dinput-core`, which dinput.dll shares. The
//! registration exports and GetdfDIJoystick stay post-M9 (D459).

#![no_std]
#![allow(non_snake_case)]

#[cfg(windows)]
core::arch::global_asm!(include_str!(concat!(env!("OUT_DIR"), "/forwarders.s")));

use dinput_core::guid::{CLSID_DIRECTINPUT8, CLSID_DIRECTINPUTDEVICE8};
use dinput_core::{Kind, base, factory};
use nt_types::Ptr;

const DLL_PROCESS_ATTACH: u32 = 1;

extern "system" fn dll_main(_instance: Ptr, reason: u32, _reserved: Ptr) -> u32 {
    if reason == DLL_PROCESS_ATTACH { u32::from(dinput_core::init()) } else { 1 }
}

guest_common::dll_entry!(dll_main);

// Export `name` at its `exports.def` ordinal: each export is an assembly
// label that jumps to the Rust function, which guest-build's
// `-export:name,@N` directive exports (as xinput1_4's and oleaut32's,
// D321).
guest_common::own_entry! { DirectInput8Create, DllCanUnloadNow, DllGetClassObject }

/// `HRESULT DirectInput8Create(HINSTANCE hinst, DWORD dwVersion, REFIID
/// riidltf, LPVOID *ppvOut, LPUNKNOWN punkOuter)` (D460).
pub extern "system" fn DirectInput8Create(hinst: Ptr, version: u32, iid: Ptr, out: Ptr, outer: Ptr) -> u32 {
    let hinst = nt_types::wide(hinst);
    let iid = nt_types::wide(iid);
    let out = nt_types::wide(out);
    let outer = nt_types::wide(outer);
    factory::direct_input8_create(hinst, version, iid, out, outer)
}

/// `HRESULT DllCanUnloadNow(void)`.
pub extern "system" fn DllCanUnloadNow() -> u32 {
    base::can_unload_now()
}

/// `HRESULT DllGetClassObject(REFCLSID, REFIID, LPVOID *)`:
/// CLSID_DirectInput8 and CLSID_DirectInputDevice8.
pub extern "system" fn DllGetClassObject(clsid: Ptr, iid: Ptr, out: Ptr) -> u32 {
    let clsid = nt_types::wide(clsid);
    let iid = nt_types::wide(iid);
    let out = nt_types::wide(out);
    factory::get_class_object(
        clsid,
        iid,
        out,
        &[(CLSID_DIRECTINPUT8, Kind::Di8), (CLSID_DIRECTINPUTDEVICE8, Kind::Dev8)],
    )
}
