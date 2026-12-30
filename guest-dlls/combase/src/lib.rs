//! Our combase.dll (M9 Task 21, D318 to D322, D1480, D1481): the COM runtime.
//! Apartments and initialization (`apt`), contexts and message filters
//! (`context`), activation (`activate`), calls between apartments and waits
//! (`call`), marshaling (`marshal`, `stub`, `proxy`, `ftm`, `security`), the
//! HGLOBAL stream (`stream`), CoTaskMem (`memory`), GUID text and ProgIDs
//! (`guid`), PROPVARIANTs, error objects and the Windows Runtime's two
//! functions that say there is none (`winrt`). ole32 forwards to it; oleaut32
//! builds on it.

#![no_std]
#![allow(non_snake_case)]

extern crate alloc;

use nt_types::Ptr;

mod activate;
mod apt;
mod base;
mod bstr;
mod call;
mod context;
mod errorinfo;
mod ftm;
mod guid;
mod handle;
mod imports;
mod marshal;
mod memory;
mod propvariant;
mod proxy;
mod ptr;
mod security;
mod small;
mod stream;
mod stub;
mod winrt;

guest_common::explicit_allocators_only!();

#[cfg(windows)]
core::arch::global_asm!(include_str!(concat!(env!("OUT_DIR"), "/forwarders.s")));

const DLL_PROCESS_ATTACH: u32 = 1;
const DLL_THREAD_DETACH: u32 = 3;

extern "system" fn dll_main(_instance: Ptr, reason: u32, _reserved: Ptr) -> u32 {
    match reason {
        DLL_PROCESS_ATTACH => u32::from(base::init_tls() && apt::init()),
        DLL_THREAD_DETACH => {
            apt::thread_detach();
            1
        }
        _ => 1,
    }
}

guest_common::dll_entry!(dll_main);
