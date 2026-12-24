//! vcruntime140's thread exception block (D168, D690) and `terminate`:
//! a [`ThreadExceptionBlock`] (the current exception record, its context,
//! and the head of the catch-record chain) in an FLS slot allocated at
//! process attach. [`Vcr`] gives them to the shared glue; vcruntime140_1's
//! runtime reaches this block through `__current_exception`.

use core::mem::size_of;
use core::sync::atomic::{AtomicU32, Ordering};
use nt_types::Ptr;

use crt::abi::ThreadExceptionBlock;
use guest_common::field;
use guest_common::ptr::{GuestPtr, addr_of};

use vcruntime_eh::{FAST_FAIL_FATAL_APP_EXIT, Runtime, fast_fail};

use crate::imports::{self, HeapBlock};

/// The FLS slot of the thread's exception block (D168): the current
/// exception record, its context, the head of the catch-record chain.
static FLS: AtomicU32 = AtomicU32::new(u32::MAX);
/// The block's heap size, which a heap walk shows (D688 rule 3).
const BLOCK: u64 = size_of::<ThreadExceptionBlock>() as u64;
const _: () = assert!(BLOCK == 40);

/// The FLS callback: free the thread's block (`block`'s).
extern "system" fn free_block(block: Ptr) {
    let block = nt_types::wide(block);
    drop(HeapBlock::from_raw(block));
}

/// At process attach: allocate the FLS slot.
pub(crate) fn attach() -> bool {
    let mut index = 0u32;
    let callback = free_block as extern "system" fn(Ptr) as usize as u64;
    if imports::RtlFlsAlloc(callback, addr_of(&mut index)) != 0 {
        return false;
    }
    FLS.store(index, Ordering::Release);
    true
}

/// The calling thread's block, allocated on first use.
pub(crate) fn block() -> u64 {
    let index = FLS.load(Ordering::Acquire);
    let mut b: Ptr = 0;
    if index == u32::MAX || imports::RtlFlsGetValue(index, addr_of(&mut b)) != 0 {
        fast_fail(FAST_FAIL_FATAL_APP_EXIT);
    }
    if b == 0 {
        let Some(new) = HeapBlock::new_zeroed(BLOCK) else { fast_fail(FAST_FAIL_FATAL_APP_EXIT) };
        if imports::RtlFlsSetValue(index, new.addr()) != 0 {
            fast_fail(FAST_FAIL_FATAL_APP_EXIT);
        }
        // The FLS slot's until `free_block`.
        return new.into_raw();
    }
    nt_types::wide(b)
}

/// `terminate()` (ucrtbase, D104).
pub(crate) fn terminate() -> ! {
    imports::terminate();
    fast_fail(FAST_FAIL_FATAL_APP_EXIT)
}

/// vcruntime140's runtime for the shared glue.
pub struct Vcr;

impl Runtime for Vcr {
    fn block() -> u64 {
        block()
    }
    fn terminate() -> ! {
        terminate()
    }
    #[cfg(target_arch = "x86")]
    fn rtl_unwind(frame: u32, record: u32) {
        imports::RtlUnwind(frame.into(), 0, record.into(), 0)
    }
    #[cfg(not(target_arch = "x86"))]
    fn rtl_unwind_ex(frame: u64, target_ip: u64, record: u64, retval: u64, context: u64, history: u64) {
        imports::RtlUnwindEx(frame, target_ip, record, retval, context, history)
    }
    #[cfg(not(target_arch = "x86"))]
    fn rtl_pc_to_file_header(pc: u64, base: u64) -> u64 {
        imports::RtlPcToFileHeader(pc, base)
    }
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
    field!(GuestPtr::<ThreadExceptionBlock>::new(block()), ThreadExceptionBlock.context).addr()
}

/// `unexpected_handler set_unexpected(unexpected_handler func)` (D791):
/// the calling thread's handler (Learn `set_unexpected`: in a
/// multithreaded environment each thread keeps its own), the previous one
/// returned. Nothing here calls it: MSVC never calls `unexpected` for a
/// dynamic exception specification (Learn), and `unexpected` itself is not
/// exported.
#[unsafe(no_mangle)]
pub extern "C" fn set_unexpected(func: Ptr) -> u64 {
    let func = nt_types::wide(func);
    let slot = field!(GuestPtr::<ThreadExceptionBlock>::new(block()), ThreadExceptionBlock.unexpected);
    let old = slot.read();
    slot.write(func);
    old
}

/// The thread's [`ThreadExceptionBlock::unwinding`] count.
fn unwinding() -> u64 {
    field!(GuestPtr::<ThreadExceptionBlock>::new(block()), ThreadExceptionBlock.unwinding).read()
}

/// `int __uncaught_exceptions(void)` (D796): `std::uncaught_exceptions()`,
/// "the number of uncaught exceptions" (Learn). Counted while a frame's
/// unwind actions (destructors, cleanup funclets) run for a thrown C++
/// exception, which is when an exception between its throw and its
/// handler can run program code (vcruntime-eh `handle`); inferred,
/// Microsoft's counter is not observed.
#[unsafe(no_mangle)]
pub extern "C" fn __uncaught_exceptions() -> i32 {
    unwinding().min(i32::MAX as u64) as i32
}

/// `bool __uncaught_exception(void)` (D796): `__uncaught_exceptions() != 0`,
/// what msvcp140's `std::uncaught_exception()` returns.
#[unsafe(no_mangle)]
pub extern "C" fn __uncaught_exception() -> u8 {
    u8::from(unwinding() != 0)
}
