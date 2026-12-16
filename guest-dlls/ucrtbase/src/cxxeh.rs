//! ucrtbase's own C++ exception functions and the name undecorator (D913):
//! `_CxxThrowException`, `__CxxFrameHandler3`, `__uncaught_exception`,
//! `__unDName` and `__unDNameEx`, which Microsoft's ucrtbase exports beside
//! vcruntime140's (the `api-ms-win-crt-private` set). Windows' ucrtbase
//! keeps its own copies and imports no vcruntime140, so these are ucrtbase's
//! own instances of the glue vcruntime140 uses (`vcruntime_eh`, D165, D168)
//! over the engine in `crt::cxxeh`, with the thread's exception block in
//! ucrtbase's per-thread data ([`crate::errno::cxx_block`]). The two DLLs'
//! exceptions share the ABI (the record, `_ThrowInfo`, the function tables),
//! so either's handler catches the other's throw; a `throw;` finds the
//! current exception of the handler that caught it.

use crt::abi::ThreadExceptionBlock;
use crt::cxxeh::fh3::FuncInfo;
use crt::cxxeh::{self, Image};
use guest_common::field;
use guest_common::ptr::{GuestPtr, addr_of, read_u32};
use nt_types::abi::{DispatcherContext, ExceptionRecord};

use vcruntime_eh::eh::{Guest, bad, handle};
use vcruntime_eh::{FAST_FAIL_FATAL_APP_EXIT, Runtime, fast_fail};

use crate::imports;

/// ucrtbase's runtime for the shared glue.
pub struct Ucrt;

impl Runtime for Ucrt {
    fn block() -> u64 {
        crate::errno::cxx_block()
    }
    fn terminate() -> ! {
        crate::exit::terminate()
    }
    fn rtl_unwind_ex(frame: u64, target_ip: u64, record: u64, retval: u64, context: u64, history: u64) {
        imports::RtlUnwindEx(frame, target_ip, record, retval, context, history)
    }
    fn rtl_pc_to_file_header(pc: u64, base: u64) -> u64 {
        imports::RtlPcToFileHeader(pc, base)
    }
}

/// `EXCEPTION_DISPOSITION __CxxFrameHandler3(EXCEPTION_RECORD *, void
/// *EstablisherFrame, CONTEXT *, DISPATCHER_CONTEXT *)`: the FH3 frame
/// handler (D165), ucrtbase's instance (D913).
#[unsafe(no_mangle)]
pub extern "system" fn __CxxFrameHandler3(record: u64, frame: u64, context: u64, dc: u64) -> u32 {
    let mem = Guest::<Ucrt>::new(record, context);
    let d = GuestPtr::<DispatcherContext>::new(dc);
    let image = Image::from_headers(&mem, field!(d, DispatcherContext.image_base).read()).unwrap_or_else(bad);
    let rva = read_u32(field!(d, DispatcherContext.handler_data).read());
    let fi = FuncInfo::read(&mem, image, rva).unwrap_or_else(bad);
    handle::<Ucrt, _>(&fi, image, record, frame, context, dc, 3)
}

/// `void _CxxThrowException(void *object, _ThrowInfo *info)`: raise the
/// C++ exception (D165); `(NULL, NULL)` is `throw;`.
#[unsafe(no_mangle)]
pub extern "system" fn _CxxThrowException(object: u64, info: u64) -> ! {
    let mut base = 0u64;
    if info != 0 {
        imports::RtlPcToFileHeader(info, addr_of(&mut base));
    }
    let mut r = ExceptionRecord {
        exception_code: cxxeh::CXX_CODE,
        exception_flags: ExceptionRecord::NONCONTINUABLE,
        number_parameters: cxxeh::CXX_PARAMETERS,
        ..ExceptionRecord::default()
    };
    r.exception_information[..4].copy_from_slice(&[cxxeh::MAGIC_FIRST, object, info, base]);
    imports::RtlRaiseException(addr_of(&mut r));
    fast_fail(FAST_FAIL_FATAL_APP_EXIT)
}

/// `bool __uncaught_exception(void)` (D913): whether frames' unwind actions
/// run on this thread for a C++ exception ucrtbase's handler is
/// dispatching, as vcruntime140's (D796) counts its own.
#[unsafe(no_mangle)]
pub extern "C" fn __uncaught_exception() -> u8 {
    let unwinding =
        field!(GuestPtr::<ThreadExceptionBlock>::new(crate::errno::cxx_block()), ThreadExceptionBlock.unwinding);
    u8::from(unwinding.read() != 0)
}

/// The decorated name at `mangled`, at most [`MAX_NAME`] bytes.
const MAX_NAME: usize = 1024;

/// `char *__unDName(char *buffer, const char *mangled, int buflen,
/// malloc_func_t memget, free_func_t memfree, unsigned short flags)`
/// (D913): `crt::cxxeh::undname::symbol`'s text of `mangled`. A NULL
/// `buffer` gets a block of the text's length and its NUL from `memget`;
/// a given buffer holds at most `buflen - 1` bytes and a NUL. NULL for a
/// name outside the grammar the undecorator reads, an unsupported flag,
/// a NULL `mangled` or `memget`, or a failed allocation (inferred: the
/// failure answers are not observed).
#[unsafe(no_mangle)]
pub extern "C" fn __unDName(buffer: u64, mangled: u64, buflen: i32, memget: u64, _memfree: u64, flags: u16) -> u64 {
    undname(buffer, mangled, buflen, memget, u32::from(flags))
}

/// `char *__unDNameEx(char *buffer, const char *mangled, int buflen,
/// malloc_func_t memget, free_func_t memfree, char *(*GetParameter)(long),
/// unsigned long flags)` (D913): [`__unDName`] with 32-bit flags. The
/// template-parameter callback is not called: the grammar read has no
/// parameter placeholders.
#[unsafe(no_mangle)]
pub extern "C" fn __unDNameEx(
    buffer: u64,
    mangled: u64,
    buflen: i32,
    memget: u64,
    _memfree: u64,
    _get_parameter: u64,
    flags: u32,
) -> u64 {
    undname(buffer, mangled, buflen, memget, flags)
}

fn undname(buffer: u64, mangled: u64, buflen: i32, memget: u64, flags: u32) -> u64 {
    if mangled == 0 || memget == 0 {
        return 0;
    }
    let mut name = [0u8; MAX_NAME];
    let src = GuestPtr::<u8>::new(mangled);
    let mut n = 0;
    loop {
        let c = src.add(n).read();
        if c == 0 {
            break;
        }
        if n == MAX_NAME {
            return 0;
        }
        name[n] = c;
        n += 1;
    }
    let mut text = [0u8; crt::cxxeh::undname::SYMBOL_CAP];
    let Some(len) = crt::cxxeh::undname::symbol(&name[..n], flags, &mut text) else { return 0 };
    let (out, room) = if buffer == 0 {
        // `void *(*memget)(size_t)`.
        let p = guest_common::ptr::call1(memget, len as u64 + 1);
        if p == 0 {
            return 0;
        }
        (p, len)
    } else {
        if buflen <= 0 {
            return 0;
        }
        (buffer, len.min(buflen as usize - 1))
    };
    let dst = GuestPtr::<u8>::new(out);
    for (i, &c) in text[..room].iter().enumerate() {
        dst.add(i).write(c);
    }
    dst.add(room).write(0);
    out
}
