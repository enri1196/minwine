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

const DLL_PROCESS_ATTACH: u32 = 1;

extern "system" fn dll_main(_instance: u64, reason: u32, _reserved: u64) -> u32 {
    if reason == DLL_PROCESS_ATTACH { u32::from(dinput_core::init()) } else { 1 }
}

guest_common::dll_entry!(dll_main);

/// Export `name` at its `exports.def` ordinal: each export is an assembly
/// label that jumps to the Rust function, which guest-build's
/// `-export:name,@N` directive exports (as xinput1_4's and oleaut32's,
/// D321).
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

export! { DirectInput8Create, DllCanUnloadNow, DllGetClassObject }

/// `HRESULT DirectInput8Create(HINSTANCE hinst, DWORD dwVersion, REFIID
/// riidltf, LPVOID *ppvOut, LPUNKNOWN punkOuter)` (D460).
pub extern "system" fn DirectInput8Create(hinst: u64, version: u32, iid: u64, out: u64, outer: u64) -> u32 {
    factory::direct_input8_create(hinst, version, iid, out, outer)
}

/// `HRESULT DllCanUnloadNow(void)`.
pub extern "system" fn DllCanUnloadNow() -> u32 {
    base::can_unload_now()
}

/// `HRESULT DllGetClassObject(REFCLSID, REFIID, LPVOID *)`:
/// CLSID_DirectInput8 and CLSID_DirectInputDevice8.
pub extern "system" fn DllGetClassObject(clsid: u64, iid: u64, out: u64) -> u32 {
    factory::get_class_object(
        clsid,
        iid,
        out,
        &[(CLSID_DIRECTINPUT8, Kind::Di8), (CLSID_DIRECTINPUTDEVICE8, Kind::Dev8)],
    )
}
