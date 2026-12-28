//! msftedit.dll (D1144): RichEdit 4.1's class, `RICHEDIT50W`, on the window
//! procedure riched20.dll has for its own classes.

#![no_std]
#![allow(non_snake_case)]

#[allow(dead_code)]
mod imports;

use core::mem::size_of;
use guest_common::handle::HModule;
use guest_common::handle_types;
use guest_common::hwnd::Hwnd;
use guest_common::message::{LParam, LResult, WParam};
use guest_common::ptr::{FnPtr, GuestPtr, start_of};
use imports as im;
use nt_types::Ptr;
use nt_types::abi::WndClassExW;

#[cfg(windows)]
core::arch::global_asm!(include_str!(concat!(env!("OUT_DIR"), "/forwarders.s")));

// The entry `re_RichEditANSIWndProc` (`guest_build::import_entries`).
#[cfg(windows)]
core::arch::global_asm!(include_str!(concat!(env!("OUT_DIR"), "/entries.s")));

guest_common::dll_entry!(dll_main);

/// A window procedure.
type WindowProc = extern "system" fn(Hwnd, u32, WParam, LParam) -> LResult;

handle_types! {
    /// An `HCURSOR`.
    HCursor;
}

/// `IDC_IBEAM`, a number in the place of a name.
const IDC_IBEAM: GuestPtr<u16> = GuestPtr::new(32513);
const DLL_PROCESS_DETACH: u32 = 0;
const DLL_PROCESS_ATTACH: u32 = 1;
/// "RICHEDIT50W".
const CLASS: [u16; 12] = [82, 73, 67, 72, 69, 68, 73, 84, 53, 48, 87, 0];
/// "riched20.dll".
const RICHED20: [u16; 13] = [114, 105, 99, 104, 101, 100, 50, 48, 46, 100, 108, 108, 0];

extern "system" fn dll_main(instance: Ptr, reason: u32, reserved: Ptr) -> u32 {
    if reason == DLL_PROCESS_ATTACH {
        // The procedure itself, not the entry above: user32 knows a RichEdit
        // by its procedure, and the two DLLs have one.
        let riched20 = im::GetModuleHandleW(start_of(&RICHED20));
        let procedure = im::GetProcAddress(riched20, start_of(c"RichEditANSIWndProc".to_bytes_with_nul()));
        let mut class = WndClassExW {
            cb_size: size_of::<WndClassExW>() as u32,
            // CS_GLOBALCLASS | CS_DBLCLKS.
            style: 0x4008,
            wnd_proc: nt_types::narrow(procedure.addr()),
            wnd_extra: 16,
            instance,
            cursor: im::LoadCursorW(HModule::NULL, IDC_IBEAM).raw(),
            class_name: start_of(&CLASS).arg(),
            ..WndClassExW::default()
        };
        im::RegisterClassExW(GuestPtr::of(&mut class));
    } else if reason == DLL_PROCESS_DETACH && reserved == 0 {
        im::UnregisterClassW(start_of(&CLASS), HModule::from_wide(nt_types::wide(instance)));
    }
    1
}
