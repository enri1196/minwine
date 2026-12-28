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

use core::ffi::c_void;

use crt::abi::{ThreadExceptionBlock, ThrowInfo};
#[cfg(not(target_arch = "x86"))]
use guest_common::handle::HModule;
use guest_common::ptr::{FnPtr, GuestPtr, write_bytes};
use nt_types::abi::ExceptionRecord;

use vcruntime_eh::Runtime;

use crate::imports;

/// ucrtbase's runtime for the shared glue.
pub struct Ucrt;

impl Runtime for Ucrt {
    fn block() -> GuestPtr<ThreadExceptionBlock> {
        crate::errno::cxx_block()
    }
    fn terminate() -> ! {
        crate::exit::terminate()
    }
    fn copy_failed() -> ! {
        crate::exit::abort()
    }
    fn se_translator() -> FnPtr<vcruntime_eh::SeTranslator> {
        crate::cxxstate::se_translator()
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
        context: GuestPtr<vcruntime_eh::Context>,
        history: GuestPtr<vcruntime_eh::UnwindHistoryTable>,
    ) {
        imports::RtlUnwindEx(frame, target_ip, record, return_value, context, history)
    }
    #[cfg(not(target_arch = "x86"))]
    fn rtl_pc_to_file_header(address: GuestPtr<c_void>, base: GuestPtr<HModule>) -> HModule {
        imports::RtlPcToFileHeader(address, base)
    }
}

/// `EXCEPTION_DISPOSITION __CxxFrameHandler3(EXCEPTION_RECORD *, void
/// *EstablisherFrame, CONTEXT *, DISPATCHER_CONTEXT *)`: the FH3 frame
/// handler (D165), ucrtbase's instance (D913). The x86 one is assembly
/// (`vcruntime_eh::assembly!`, D1150).
#[cfg(not(target_arch = "x86"))]
#[unsafe(no_mangle)]
pub extern "system" fn __CxxFrameHandler3(
    record: GuestPtr<ExceptionRecord>,
    frame: GuestPtr<vcruntime_eh::StackFrame>,
    context: GuestPtr<vcruntime_eh::Context>,
    dispatcher: GuestPtr<nt_types::abi::DispatcherContext>,
) -> vcruntime_eh::Disposition {
    use vcruntime_eh::eh::{Dispatch, frame_handler3};
    frame_handler3::<Ucrt>(&Dispatch::new(record, frame, context, dispatcher))
}

/// `void _CxxThrowException(void *object, _ThrowInfo *info)`: raise the
/// C++ exception (D165); `(NULL, NULL)` is `throw;`.
#[unsafe(no_mangle)]
pub extern "system" fn _CxxThrowException(object: GuestPtr<c_void>, info: GuestPtr<ThrowInfo>) -> ! {
    vcruntime_eh::throw::<Ucrt>(object, info, imports::RtlRaiseException)
}

/// `void __stdcall __CxxLongjmpUnwind(_JUMP_BUFFER *)` (D1150): what
/// `longjmp` calls for a function with C++ exception handling.
#[cfg(target_arch = "x86")]
#[unsafe(no_mangle)]
pub extern "system" fn __CxxLongjmpUnwind(buffer: GuestPtr<vcruntime_eh::eh32::JumpBuffer>) {
    vcruntime_eh::eh32::longjmp_unwind::<Ucrt>(buffer);
}

/// `bool __uncaught_exception(void)` (D913): whether frames' unwind actions
/// run on this thread for a C++ exception ucrtbase's handler is
/// dispatching, as vcruntime140's (D796) counts its own.
#[unsafe(no_mangle)]
pub extern "C" fn __uncaught_exception() -> u8 {
    u8::from(crate::cxxstate::state().uncaught() != 0)
}

/// The decorated name at `mangled`, at most [`MAX_NAME`] bytes.
const MAX_NAME: usize = 1024;

/// `malloc_func_t` and `free_func_t` (`undname.h`): the caller's heap.
pub type MemGet = extern "C" fn(usize) -> GuestPtr<u8>;
pub type MemFree = extern "C" fn(GuestPtr<u8>);
/// `char *(*GetParameter)(long)`: the text of a template's parameter.
pub type GetParameter = extern "C" fn(i32) -> GuestPtr<u8>;

/// `char *__unDName(char *buffer, const char *mangled, int buflen,
/// malloc_func_t memget, free_func_t memfree, unsigned short flags)`
/// (D913): see [`undname`].
#[unsafe(no_mangle)]
pub extern "C" fn __unDName(
    buffer: GuestPtr<u8>,
    mangled: GuestPtr<u8>,
    buflen: i32,
    memget: FnPtr<MemGet>,
    _memfree: FnPtr<MemFree>,
    flags: u16,
) -> GuestPtr<u8> {
    undname(buffer, mangled, buflen, memget, u32::from(flags))
}

/// `char *__unDNameEx(char *buffer, const char *mangled, int buflen,
/// malloc_func_t memget, free_func_t memfree, char *(*GetParameter)(long),
/// unsigned long flags)` (D913): [`__unDName`] with 32-bit flags. The
/// template-parameter callback is not called: the grammar read has no
/// parameter placeholders.
#[unsafe(no_mangle)]
pub extern "C" fn __unDNameEx(
    buffer: GuestPtr<u8>,
    mangled: GuestPtr<u8>,
    buflen: i32,
    memget: FnPtr<MemGet>,
    _memfree: FnPtr<MemFree>,
    _get_parameter: FnPtr<GetParameter>,
    flags: u32,
) -> GuestPtr<u8> {
    undname(buffer, mangled, buflen, memget, flags)
}

/// `crt::cxxeh::undname::symbol`'s text of `mangled`. A NULL `buffer` gets a
/// block of the text's length and its NUL from `memget`; a given buffer holds
/// at most `buflen - 1` bytes and a NUL. NULL for a name outside the grammar
/// the undecorator reads, an unsupported flag, a NULL `mangled` or `memget`,
/// or a failed allocation (inferred: the failure answers are not observed).
fn undname(
    buffer: GuestPtr<u8>,
    mangled: GuestPtr<u8>,
    buflen: i32,
    memget: FnPtr<MemGet>,
    flags: u32,
) -> GuestPtr<u8> {
    let Some(memget) = memget.get() else { return GuestPtr::null() };
    if mangled.is_null() {
        return GuestPtr::null();
    }
    let mut name = [0u8; MAX_NAME];
    let mut n = 0;
    loop {
        let c = mangled.add(n).read();
        if c == 0 {
            break;
        }
        if n == MAX_NAME {
            return GuestPtr::null();
        }
        name[n] = c;
        n += 1;
    }
    let mut text = [0u8; crt::cxxeh::undname::SYMBOL_CAP];
    let Some(len) = crt::cxxeh::undname::symbol(&name[..n], flags, &mut text) else { return GuestPtr::null() };
    let (out, room) = if buffer.is_null() {
        (memget.call((len + 1,)), len)
    } else if buflen > 0 {
        (buffer, len.min(buflen as usize - 1))
    } else {
        return GuestPtr::null();
    };
    if out.is_null() {
        return out;
    }
    write_bytes(out, &text[..room]);
    out.add(room).write(0);
    out
}
