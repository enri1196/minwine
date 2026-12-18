//! Our combase.dll (M9 Task 21, D318 to D321): the COM runtime. Apartments
//! and initialization (`apt`), CoTaskMem (`memory`), GUID text and ProgIDs
//! (`guid`), activation (`activate`), cross-apartment calls and waits
//! (`call`), standard marshaling of the D320 subset (`marshal`), the
//! HGLOBAL stream (`stream`) and error objects (`errorinfo`). ole32
//! forwards to it; oleaut32 builds on it.

#![no_std]
#![allow(non_snake_case)]

// rtl links md-5 (D971), whose dependencies link `alloc` in the guest
// workspace's build: a global allocator that never allocates (D682 item 3).
guest_common::explicit_allocators_only!();

mod activate;
mod apt;
/// `f!(function)`: a function's guest address, for a vtable or a thread.
pub(crate) use guest_common::fn_addr as f;

mod base;
mod call;
mod errorinfo;
mod guid;
mod imports;
mod marshal;
mod memory;
mod propvariant;
mod ptr;
mod stream;

#[cfg(windows)]
core::arch::global_asm!(include_str!(concat!(env!("OUT_DIR"), "/forwarders.s")));

const DLL_PROCESS_ATTACH: u32 = 1;
const DLL_THREAD_DETACH: u32 = 3;

extern "system" fn dll_main(_instance: u64, reason: u32, _reserved: u64) -> u32 {
    match reason {
        DLL_PROCESS_ATTACH => u32::from(
            base::init_tls() && memory::init() && apt::init() && marshal::init() && stream::init() && errorinfo::init(),
        ),
        DLL_THREAD_DETACH => {
            apt::thread_detach();
            1
        }
        _ => 1,
    }
}

guest_common::dll_entry!(dll_main);
