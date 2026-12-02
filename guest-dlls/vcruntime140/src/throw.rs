//! `_CxxThrowException` and `__CxxFrameHandler3` (M8b Task 14, D165).

use crt::cxxeh::fh3::FuncInfo;
use crt::cxxeh::{self, Image};
use guest_common::ptr::{addr_of, read_u32, read_u64};
use nt_types::layout::{dispatcher_context as dcx, exception_record as er};

use vcruntime_eh::eh::{Guest, bad, handle};
use vcruntime_eh::{FAST_FAIL_FATAL_APP_EXIT, fast_fail};

use crate::imports;
use crate::state::Vcr;

/// `EXCEPTION_DISPOSITION __CxxFrameHandler3(EXCEPTION_RECORD *, void *EstablisherFrame,
/// CONTEXT *, DISPATCHER_CONTEXT *)`: the FH3 frame handler (D165).
#[unsafe(no_mangle)]
pub extern "system" fn __CxxFrameHandler3(record: u64, frame: u64, context: u64, dc: u64) -> u32 {
    let mem = Guest::<Vcr>::new(record, context);
    let image = Image::from_headers(&mem, read_u64(dc + dcx::IMAGE_BASE as u64)).unwrap_or_else(bad);
    let rva = read_u32(read_u64(dc + dcx::HANDLER_DATA as u64));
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
    let mut r = [0u64; er::SIZE / 8];
    r[0] = cxxeh::CXX_CODE as u64 | (er::NONCONTINUABLE as u64) << 32;
    r[er::NUMBER_PARAMETERS / 8] = cxxeh::CXX_PARAMETERS as u64;
    for (i, v) in [cxxeh::MAGIC_FIRST, object, info, base].into_iter().enumerate() {
        r[er::INFORMATION / 8 + i] = v;
    }
    imports::RtlRaiseException(addr_of(&mut r));
    fast_fail(FAST_FAIL_FATAL_APP_EXIT)
}
