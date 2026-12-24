//! msftedit.dll (D1144): RichEdit 4.1's class, `RICHEDIT50W`, on the window
//! procedure riched20.dll has for its own classes.

#![no_std]
#![allow(non_snake_case)]

#[allow(dead_code)]
mod imports;

use core::mem::size_of;
use guest_common::ptr;
use imports as im;
use nt_types::Ptr;
use nt_types::abi::WndClassExW;

#[cfg(windows)]
core::arch::global_asm!(include_str!(concat!(env!("OUT_DIR"), "/forwarders.s")));

// The entry `re_RichEditANSIWndProc` (`guest_build::import_entries`).
#[cfg(windows)]
core::arch::global_asm!(include_str!(concat!(env!("OUT_DIR"), "/entries.s")));

guest_common::dll_entry!(dll_main);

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
        let riched20 = nt_types::narrow(im::GetModuleHandleW(RICHED20.as_ptr() as u64));
        let mut wc = WndClassExW {
            cb_size: size_of::<WndClassExW>() as u32,
            // CS_GLOBALCLASS | CS_DBLCLKS.
            style: 0x4008,
            wnd_proc: nt_types::narrow(im::GetProcAddress(
                nt_types::wide(riched20),
                c"RichEditANSIWndProc".as_ptr() as u64,
            )),
            wnd_extra: 16,
            instance,
            cursor: nt_types::narrow(im::LoadCursorW(0, 32513)),
            class_name: nt_types::narrow(CLASS.as_ptr() as u64),
            ..WndClassExW::default()
        };
        im::RegisterClassExW(ptr::addr_of(&mut wc));
    } else if reason == DLL_PROCESS_DETACH && nt_types::wide(reserved) == 0 {
        im::UnregisterClassW(CLASS.as_ptr() as u64, nt_types::wide(instance));
    }
    1
}
