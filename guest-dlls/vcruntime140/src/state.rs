//! vcruntime140's thread exception block (D168) and `terminate`: the
//! current exception record, its context, and the head of the catch-record
//! chain, in an FLS slot allocated at process attach. vcruntime140_1 has
//! its own `state` module, which reaches this block through
//! `__current_exception`.

use core::sync::atomic::{AtomicU32, Ordering};

use guest_common::ptr::{addr_of, read_u64};
use nt_types::layout::{peb, teb};

use crate::imports;
use crate::ptr::{FAST_FAIL_FATAL_APP_EXIT, fast_fail};

/// The FLS slot of the thread's exception block (D168): the current
/// exception record, its context, the head of the catch-record chain.
static FLS: AtomicU32 = AtomicU32::new(u32::MAX);
const BLOCK: u64 = 24;
const HEAP_ZERO_MEMORY: u32 = 8;

fn process_heap() -> u64 {
    read_u64(read_u64(guest_common::ptr::teb() + teb::PEB as u64) + peb::PROCESS_HEAP as u64)
}

/// The FLS callback: free the thread's block.
extern "system" fn free_block(block: u64) {
    if block != 0 {
        imports::RtlFreeHeap(process_heap(), 0, block);
    }
}

/// At process attach: allocate the FLS slot.
pub(crate) fn attach() -> bool {
    let mut index = 0u32;
    let callback = free_block as extern "system" fn(u64) as usize as u64;
    if imports::RtlFlsAlloc(callback, addr_of(&mut index)) != 0 {
        return false;
    }
    FLS.store(index, Ordering::Release);
    true
}

/// The calling thread's block, allocated on first use.
pub(crate) fn block() -> u64 {
    let index = FLS.load(Ordering::Acquire);
    let mut b = 0u64;
    if index == u32::MAX || imports::RtlFlsGetValue(index, addr_of(&mut b)) != 0 {
        fast_fail(FAST_FAIL_FATAL_APP_EXIT);
    }
    if b == 0 {
        b = imports::RtlAllocateHeap(process_heap(), HEAP_ZERO_MEMORY, BLOCK);
        if b == 0 || imports::RtlFlsSetValue(index, b) != 0 {
            fast_fail(FAST_FAIL_FATAL_APP_EXIT);
        }
    }
    b
}

/// `terminate()` (ucrtbase, D104).
pub(crate) fn terminate() -> ! {
    imports::terminate();
    fast_fail(FAST_FAIL_FATAL_APP_EXIT)
}

/// `int *__current_exception(void)` (D168): the address of the thread's
/// current exception record pointer.
#[unsafe(no_mangle)]
pub extern "C" fn __current_exception() -> u64 {
    block()
}

/// `int *__current_exception_context(void)`: the address of its context
/// pointer.
#[unsafe(no_mangle)]
pub extern "C" fn __current_exception_context() -> u64 {
    block() + 8
}
