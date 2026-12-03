//! Our vcruntime140_1.dll (plan M8b Task 14, D165, D166, D168): the FH4
//! frame handler `__CxxFrameHandler4` that MSVC's `/d2FH4` code names.
//!
//! The glue and its assembly are the `vcruntime_eh` crate vcruntime140
//! shares (D674 item 5); the tables are decoded by `crt::cxxeh::fh4`. The
//! thread exception block is vcruntime140's, reached through its public
//! `__current_exception` (D166, D168); `terminate` is its
//! `__std_terminate`. Exceptions are thrown by vcruntime140's
//! `_CxxThrowException`.

#![no_std]

#[allow(non_snake_case)]
mod imports;

use vcruntime_eh::eh::{self, Guest};
use vcruntime_eh::{FAST_FAIL_FATAL_APP_EXIT, Runtime, fast_fail};

/// The runtime for the shared glue: the thread block and `terminate` are
/// vcruntime140's, through its exports.
struct Vcr1;

impl Runtime for Vcr1 {
    fn block() -> u64 {
        imports::__current_exception()
    }
    fn terminate() -> ! {
        imports::__std_terminate();
        fast_fail(FAST_FAIL_FATAL_APP_EXIT)
    }
    fn rtl_unwind_ex(frame: u64, target_ip: u64, record: u64, retval: u64, context: u64, history: u64) {
        imports::RtlUnwindEx(frame, target_ip, record, retval, context, history)
    }
    fn rtl_pc_to_file_header(pc: u64, base: u64) -> u64 {
        imports::RtlPcToFileHeader(pc, base)
    }
}

// The guarded caller and the catch callback, over this DLL's runtime.
vcruntime_eh::assembly!(Vcr1);

use crt::cxxeh::Image;
use crt::cxxeh::fh4::FuncInfo4;
use guest_common::ptr::{read_u32, read_u64};
use nt_types::layout::dispatcher_context as dcx;

/// `EXCEPTION_DISPOSITION __CxxFrameHandler4(EXCEPTION_RECORD *, void *EstablisherFrame,
/// CONTEXT *, DISPATCHER_CONTEXT *)`: the FH4 frame handler (D165). The
/// handler data is the RVA of a FuncInfo4; its IP map and continuations
/// count from the start of the frame's function entry.
#[unsafe(no_mangle)]
pub extern "system" fn __CxxFrameHandler4(record: u64, frame: u64, context: u64, dc: u64) -> u32 {
    let mem = Guest::<Vcr1>::new(record, context);
    let image = Image::from_headers(&mem, read_u64(dc + dcx::IMAGE_BASE as u64)).unwrap_or_else(eh::bad);
    let rva = read_u32(read_u64(dc + dcx::HANDLER_DATA as u64));
    let start = image.base + read_u32(read_u64(dc + dcx::FUNCTION_ENTRY as u64)) as u64;
    let fi = FuncInfo4::read(&mem, image, rva, start).unwrap_or_else(eh::bad);
    eh::handle::<Vcr1, _>(&fi, image, record, frame, context, dc, 4)
}

// No process state: the entry point only returns TRUE.
guest_common::dll_entry!();
