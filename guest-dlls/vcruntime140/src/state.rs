//! vcruntime140's thread exception block (D168, D690) and `terminate`:
//! a [`ThreadExceptionBlock`] (the current exception record, its context,
//! and the head of the catch-record chain) in an FLS slot allocated at
//! process attach. [`Vcr`] gives them to the shared glue; vcruntime140_1's
//! runtime reaches this block through `__current_exception`.

use core::mem::size_of;
use core::sync::atomic::{AtomicU32, Ordering};

use crt::abi::ThreadExceptionBlock;
use guest_common::ptr::{FnPtr, GuestPtr};
use nt_types::abi::ExceptionRecord;

use vcruntime_eh::state::{ThreadState, UnexpectedHandler};
use vcruntime_eh::{Context, FAST_FAIL_FATAL_APP_EXIT, Runtime, fast_fail};

use crate::imports::{self, HeapBlock};

/// The FLS slot of the thread's exception block (D168), [`NO_SLOT`] while the
/// DLL has none.
static SLOT: AtomicU32 = AtomicU32::new(NO_SLOT);
const NO_SLOT: u32 = u32::MAX;
/// The block's heap size, which a heap walk shows (D688 rule 3).
const BLOCK: u64 = size_of::<ThreadExceptionBlock>() as u64;
const _: () = assert!(BLOCK == 40);

/// `PFLS_CALLBACK_FUNCTION`, of the slot's own values.
pub type FreeBlock = extern "system" fn(GuestPtr<ThreadExceptionBlock>);

/// The FLS callback: free the thread's block (`block`'s).
extern "system" fn free_block(block: GuestPtr<ThreadExceptionBlock>) {
    drop(HeapBlock::from_raw(block.addr()));
}

/// At process attach: allocate the FLS slot.
pub(crate) fn attach() -> bool {
    let mut slot = NO_SLOT;
    if imports::RtlFlsAlloc(FnPtr::of(free_block as FreeBlock), GuestPtr::of(&mut slot)) != 0 {
        return false;
    }
    SLOT.store(slot, Ordering::Release);
    true
}

/// When the DLL is unloaded: give the slot back, and with it every thread's
/// block. A thread that ends later would call [`free_block`] where the DLL no
/// longer is (D1460).
pub(crate) fn detach() {
    let slot = SLOT.swap(NO_SLOT, Ordering::AcqRel);
    if slot != NO_SLOT {
        imports::RtlFlsFree(slot);
    }
}

/// `terminate()` (ucrtbase, D104).
pub(crate) fn terminate() -> ! {
    imports::terminate();
    fast_fail(FAST_FAIL_FATAL_APP_EXIT)
}

/// vcruntime140's runtime for the shared glue.
pub struct Vcr;

impl Runtime for Vcr {
    /// Allocated on the thread's first use.
    fn block() -> GuestPtr<ThreadExceptionBlock> {
        let slot = SLOT.load(Ordering::Acquire);
        let mut block = GuestPtr::null();
        if slot == NO_SLOT || imports::RtlFlsGetValue(slot, GuestPtr::of(&mut block)) != 0 {
            fast_fail(FAST_FAIL_FATAL_APP_EXIT);
        }
        if !block.is_null() {
            return block;
        }
        let Some(new) = HeapBlock::new_zeroed(BLOCK) else { fast_fail(FAST_FAIL_FATAL_APP_EXIT) };
        if imports::RtlFlsSetValue(slot, GuestPtr::new(new.addr())) != 0 {
            fast_fail(FAST_FAIL_FATAL_APP_EXIT);
        }
        // The FLS slot's until `free_block`.
        GuestPtr::new(new.into_raw())
    }
    fn terminate() -> ! {
        terminate()
    }
    fn copy_failed() -> ! {
        imports::abort();
        fast_fail(FAST_FAIL_FATAL_APP_EXIT)
    }
    #[cfg(target_arch = "x86")]
    fn rtl_unwind(frame: GuestPtr<vcruntime_eh::eh32::Registration>, record: GuestPtr<ExceptionRecord>) {
        imports::RtlUnwind(frame, GuestPtr::null(), record, 0)
    }
    #[cfg(not(target_arch = "x86"))]
    fn rtl_unwind_ex(
        frame: GuestPtr<vcruntime_eh::StackFrame>,
        target_ip: GuestPtr<vcruntime_eh::Code>,
        record: GuestPtr<ExceptionRecord>,
        return_value: u64,
        context: GuestPtr<Context>,
        history: GuestPtr<vcruntime_eh::UnwindHistoryTable>,
    ) {
        imports::RtlUnwindEx(frame, target_ip, record, return_value, context, history)
    }
    #[cfg(not(target_arch = "x86"))]
    fn rtl_pc_to_file_header(
        address: GuestPtr<core::ffi::c_void>,
        base: GuestPtr<guest_common::handle::HModule>,
    ) -> guest_common::handle::HModule {
        imports::RtlPcToFileHeader(address, base)
    }
}

fn state() -> ThreadState {
    ThreadState::of::<Vcr>()
}

/// `int *__current_exception(void)` (D168): the address of the thread's
/// current exception record pointer.
#[unsafe(no_mangle)]
pub extern "C" fn __current_exception() -> GuestPtr<GuestPtr<ExceptionRecord>> {
    state().current_slot()
}

/// `int *__current_exception_context(void)`: the address of its context
/// pointer.
#[unsafe(no_mangle)]
pub extern "C" fn __current_exception_context() -> GuestPtr<GuestPtr<Context>> {
    state().context_slot()
}

/// `unexpected_handler set_unexpected(unexpected_handler func)` (D791):
/// the calling thread's handler (Learn `set_unexpected`: in a
/// multithreaded environment each thread keeps its own), the previous one
/// returned. Nothing here calls it: MSVC never calls `unexpected` for a
/// dynamic exception specification (Learn), and `unexpected` itself is not
/// exported.
#[unsafe(no_mangle)]
pub extern "C" fn set_unexpected(handler: FnPtr<UnexpectedHandler>) -> FnPtr<UnexpectedHandler> {
    state().replace_unexpected(handler)
}

/// `int __uncaught_exceptions(void)` (D796): `std::uncaught_exceptions()`,
/// "the number of uncaught exceptions" (Learn). Counted while a frame's
/// unwind actions (destructors, cleanup funclets) run, whatever the exception
/// (vcruntime-eh `handle`), as Microsoft's does (native runs L1, C1 and C2,
/// D1462).
#[unsafe(no_mangle)]
pub extern "C" fn __uncaught_exceptions() -> i32 {
    state().uncaught().min(i32::MAX as u64) as i32
}

/// `bool __uncaught_exception(void)` (D796): `__uncaught_exceptions() != 0`,
/// what msvcp140's `std::uncaught_exception()` returns.
#[unsafe(no_mangle)]
pub extern "C" fn __uncaught_exception() -> bool {
    state().uncaught() != 0
}
