//! `_CxxThrowException` and `__CxxFrameHandler3` (M8b Task 14, D165).

use crt::cxxeh::fh3::FuncInfo;
use crt::cxxeh::{self, Image};
use guest_common::field;
use guest_common::ptr::{GuestPtr, addr_of, read_u32};
use nt_types::abi::{DispatcherContext, ExceptionRecord};
use nt_types::layout::exception_record as er;

use vcruntime_eh::eh::{Guest, bad, handle};
use vcruntime_eh::{FAST_FAIL_FATAL_APP_EXIT, fast_fail};

use crate::imports;
use crate::state::Vcr;

/// `EXCEPTION_DISPOSITION __CxxFrameHandler3(EXCEPTION_RECORD *, void *EstablisherFrame,
/// CONTEXT *, DISPATCHER_CONTEXT *)`: the FH3 frame handler (D165).
#[unsafe(no_mangle)]
pub extern "system" fn __CxxFrameHandler3(record: u64, frame: u64, context: u64, dc: u64) -> u32 {
    let mem = Guest::<Vcr>::new(record, context);
    let d = GuestPtr::<DispatcherContext>::new(dc);
    let image = Image::from_headers(&mem, field!(d, DispatcherContext.image_base).read()).unwrap_or_else(bad);
    let rva = read_u32(field!(d, DispatcherContext.handler_data).read());
    let fi = FuncInfo::read(&mem, image, rva).unwrap_or_else(bad);
    handle::<Vcr, _>(&fi, image, record, frame, context, dc, 3)
}

/// `void _CxxThrowException(void *object, _ThrowInfo *info)`: raise the C++
/// exception (D165); `(NULL, NULL)` is `throw;`.
#[unsafe(no_mangle)]
pub extern "system" fn _CxxThrowException(object: u64, info: u64) -> ! {
    let mut base = 0u64;
    if info != 0 {
        imports::RtlPcToFileHeader(info, addr_of(&mut base));
    }
    let mut r = ExceptionRecord {
        exception_code: cxxeh::CXX_CODE,
        exception_flags: er::NONCONTINUABLE,
        number_parameters: cxxeh::CXX_PARAMETERS,
        ..ExceptionRecord::default()
    };
    r.exception_information[..4].copy_from_slice(&[cxxeh::MAGIC_FIRST, object, info, base]);
    imports::RtlRaiseException(addr_of(&mut r));
    fast_fail(FAST_FAIL_FATAL_APP_EXIT)
}
