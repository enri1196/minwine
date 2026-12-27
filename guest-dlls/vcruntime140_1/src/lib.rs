//! Our vcruntime140_1.dll (plan M8b Task 14, D165, D166, D168): the FH4
//! frame handler `__CxxFrameHandler4` that MSVC's `/d2FH4` code names.
//!
//! The glue and its assembly are the `vcruntime_eh` crate vcruntime140
//! shares (D682 item 5); the tables are decoded by `crt::cxxeh::fh4`. The
//! thread exception block is vcruntime140's, reached through its public
//! `__current_exception` (D166, D168); `terminate` is its
//! `__std_terminate`. Exceptions are thrown by vcruntime140's
//! `_CxxThrowException`.

#![no_std]

#[allow(non_snake_case)]
mod imports;

use core::ffi::c_void;

use crt::abi::ThreadExceptionBlock;
use crt::cxxeh::fh4::FuncInfo4;
use guest_common::handle::HModule;
use guest_common::ptr::GuestPtr;
use nt_types::abi::{Context, DispatcherContext, ExceptionRecord};
use vcruntime_eh::eh::{self, Dispatch, Format, Guest};
use vcruntime_eh::{Code, Disposition, FAST_FAIL_FATAL_APP_EXIT, Runtime, StackFrame, UnwindHistoryTable, fast_fail};

/// The runtime for the shared glue: the thread block and `terminate` are
/// vcruntime140's, through its exports.
struct Vcr1;

impl Runtime for Vcr1 {
    /// The current exception's place is the block's first word.
    fn block() -> GuestPtr<ThreadExceptionBlock> {
        const _: () = assert!(core::mem::offset_of!(ThreadExceptionBlock, current) == 0);
        imports::__current_exception().cast()
    }
    fn terminate() -> ! {
        imports::__std_terminate();
        fast_fail(FAST_FAIL_FATAL_APP_EXIT)
    }
    fn copy_failed() -> ! {
        imports::abort();
        fast_fail(FAST_FAIL_FATAL_APP_EXIT)
    }
    fn rtl_unwind_ex(
        frame: GuestPtr<StackFrame>,
        target_ip: GuestPtr<Code>,
        record: GuestPtr<ExceptionRecord>,
        return_value: u64,
        context: GuestPtr<Context>,
        history: GuestPtr<UnwindHistoryTable>,
    ) {
        imports::RtlUnwindEx(frame, target_ip, record, return_value, context, history)
    }
    fn rtl_pc_to_file_header(address: GuestPtr<c_void>, base: GuestPtr<HModule>) -> HModule {
        imports::RtlPcToFileHeader(address, base)
    }
}

// The guarded caller and the catch callback, over this DLL's runtime.
vcruntime_eh::assembly!(Vcr1);

/// `EXCEPTION_DISPOSITION __CxxFrameHandler4(EXCEPTION_RECORD *, void *EstablisherFrame,
/// CONTEXT *, DISPATCHER_CONTEXT *)`: the FH4 frame handler (D165). The
/// handler data is the RVA of a FuncInfo4; its IP map and continuations
/// count from the start of the frame's function entry.
#[unsafe(no_mangle)]
pub extern "system" fn __CxxFrameHandler4(
    record: GuestPtr<ExceptionRecord>,
    frame: GuestPtr<StackFrame>,
    context: GuestPtr<Context>,
    dispatcher: GuestPtr<DispatcherContext>,
) -> Disposition {
    let d = Dispatch::new(record, frame, context, dispatcher);
    let mem = Guest::<Vcr1>::new(d.exception, d.context);
    let image = d.image(&mem);
    let start = d.function_start(&image);
    let fi = FuncInfo4::read(&mem, image, d.tables(), start).unwrap_or_else(vcruntime_eh::bad);
    eh::handle::<Vcr1, _>(&fi, image, &d, Format::Fh4)
}

// No process state: the entry point only returns TRUE.
guest_common::dll_entry!();
