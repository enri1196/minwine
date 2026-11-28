//! Our dinput.dll (M9 Task 30, D459, D460): DirectInputCreateA,
//! DirectInputCreateEx, DirectInputCreateW, DllCanUnloadNow and
//! DllGetClassObject at Windows' ordinals 1 to 5 (run r2 `exports-dinput`),
//! over `dinput-core`, which dinput8.dll shares. The registration exports
//! stay post-M9.

#![no_std]
#![allow(non_snake_case)]

#[cfg(windows)]
core::arch::global_asm!(include_str!(concat!(env!("OUT_DIR"), "/forwarders.s")));

use dinput_core::guid::{CLSID_DIRECTINPUT, CLSID_DIRECTINPUTDEVICE};
use dinput_core::{Kind, base, factory};

const DLL_PROCESS_ATTACH: u32 = 1;

extern "system" fn dll_main(_instance: u64, reason: u32, _reserved: u64) -> u32 {
    if reason == DLL_PROCESS_ATTACH { u32::from(dinput_core::init()) } else { 1 }
}

guest_common::dll_entry!(dll_main);

/// Export `name` at its `exports.def` ordinal, as dinput8's.
macro_rules! export {
    ($($name:ident),* $(,)?) => {
        $(
            #[cfg(windows)]
            core::arch::global_asm!(
                ".text",
                concat!(".globl ", stringify!($name)),
                concat!(".def ", stringify!($name), "; .scl 2; .type 32; .endef"),
                concat!(stringify!($name), ":"),
                "jmp {f}",
                f = sym $name,
            );
        )*
        // Elsewhere (a host type-check), keep the functions used.
        #[cfg(not(windows))]
        pub fn _exported() {
            $(let _ = $name as *const ();)*
        }
    };
}

export! { DirectInputCreateA, DirectInputCreateEx, DirectInputCreateW, DllCanUnloadNow, DllGetClassObject }

/// `HRESULT DirectInputCreateA(HINSTANCE, DWORD dwVersion, LPDIRECTINPUTA
/// *, LPUNKNOWN)`: versions 0x0300 to 0x0700 (D460).
pub extern "system" fn DirectInputCreateA(hinst: u64, version: u32, out: u64, outer: u64) -> u32 {
    factory::direct_input_create(hinst, version, out, outer, false)
}

/// `HRESULT DirectInputCreateW(HINSTANCE, DWORD dwVersion, LPDIRECTINPUTW
/// *, LPUNKNOWN)`.
pub extern "system" fn DirectInputCreateW(hinst: u64, version: u32, out: u64, outer: u64) -> u32 {
    factory::direct_input_create(hinst, version, out, outer, true)
}

/// `HRESULT DirectInputCreateEx(HINSTANCE, DWORD dwVersion, REFIID, LPVOID
/// *, LPUNKNOWN)`.
pub extern "system" fn DirectInputCreateEx(hinst: u64, version: u32, iid: u64, out: u64, outer: u64) -> u32 {
    factory::direct_input_create_ex(hinst, version, iid, out, outer)
}

/// `HRESULT DllCanUnloadNow(void)`.
pub extern "system" fn DllCanUnloadNow() -> u32 {
    base::can_unload_now()
}

/// `HRESULT DllGetClassObject(REFCLSID, REFIID, LPVOID *)`:
/// CLSID_DirectInput and CLSID_DirectInputDevice.
pub extern "system" fn DllGetClassObject(clsid: u64, iid: u64, out: u64) -> u32 {
    factory::get_class_object(clsid, iid, out, &[(CLSID_DIRECTINPUT, Kind::Di), (CLSID_DIRECTINPUTDEVICE, Kind::Dev)])
}
