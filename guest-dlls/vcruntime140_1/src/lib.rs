//! Our vcruntime140_1.dll (plan M8b Task 14, D165, D166, D168): the FH4
//! frame handler `__CxxFrameHandler4` that MSVC's `/d2FH4` code names.
//!
//! The glue (`eh`) and its assembly (`ptr`) are vcruntime140's own files,
//! compiled here as well; the tables are decoded by `crt::cxxeh::fh4`. The
//! thread exception block is vcruntime140's, reached through its public
//! `__current_exception` (D166, D168); `terminate` is its
//! `__std_terminate`. Exceptions are thrown by vcruntime140's
//! `_CxxThrowException`.

#![no_std]

// The callback and guard functions are called only from the assembly,
// which is Windows-only.
#[cfg_attr(not(windows), allow(dead_code))]
#[path = "../../vcruntime140/src/eh.rs"]
mod eh;
#[allow(non_snake_case)]
mod imports;
#[path = "../../vcruntime140/src/ptr.rs"]
mod ptr;

/// The thread block and `terminate` (vcruntime140's, through its exports).
mod state {
    use crate::imports;
    use crate::ptr::{FAST_FAIL_FATAL_APP_EXIT, fast_fail};

    pub(crate) fn block() -> u64 {
        imports::__current_exception()
    }

    pub(crate) fn terminate() -> ! {
        imports::__std_terminate();
        fast_fail(FAST_FAIL_FATAL_APP_EXIT)
    }
}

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
    let mem = eh::Guest::new(record, context);
    let image = Image::from_headers(&mem, read_u64(dc + dcx::IMAGE_BASE as u64)).unwrap_or_else(eh::bad);
    let rva = read_u32(read_u64(dc + dcx::HANDLER_DATA as u64));
    let start = image.base + read_u32(read_u64(dc + dcx::FUNCTION_ENTRY as u64)) as u64;
    let fi = FuncInfo4::read(&mem, image, rva, start).unwrap_or_else(eh::bad);
    eh::handle(&fi, image, record, frame, context, dc, 4)
}

// No process state: the entry point only returns TRUE.
guest_common::dll_entry!();
