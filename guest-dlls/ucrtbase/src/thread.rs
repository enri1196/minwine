//! `_beginthreadex`, `_beginthread` and their ends (D104, D178).
//!
//! The threads are `crt_text::thread`'s (D1329).
//! The `_o_` twins report their own failures in the OS CRT state (D154,
//! D887); the thread itself runs the same start routine. The plain
//! `_endthread` and `_endthreadex` close a `_beginthread` thread's handle
//! (either `_beginthread`'s); `_o__endthread` and `_o__endthreadex` never
//! close it (D891, native run r2 `endthread-*`).

use crt_text::thread::{beginthread_in, beginthreadex_in, end_thread};
use nt_types::Ptr;

use crate::errno::State;

/// `uintptr_t _beginthreadex(void *security, unsigned stack_size,
/// unsigned (__stdcall *start)(void *), void *arglist, unsigned initflag,
/// unsigned *thrdaddr)`: the thread's handle, or 0 with `errno` (and
/// `_doserrno`) set.
#[unsafe(no_mangle)]
pub extern "C" fn _beginthreadex(
    security: Ptr,
    stack_size: u32,
    start: Ptr,
    arg: Ptr,
    initflag: u32,
    thrdaddr: Ptr,
) -> u64 {
    let security = nt_types::wide(security);
    let start = nt_types::wide(start);
    let arg = nt_types::wide(arg);
    let thrdaddr = nt_types::wide(thrdaddr);
    beginthreadex_in(State::App, security, stack_size, start, arg, initflag, thrdaddr)
}

/// `_beginthreadex`'s OS-mode twin (D154, D887).
#[unsafe(no_mangle)]
pub extern "C" fn _o__beginthreadex(
    security: Ptr,
    stack_size: u32,
    start: Ptr,
    arg: Ptr,
    initflag: u32,
    thrdaddr: Ptr,
) -> u64 {
    let security = nt_types::wide(security);
    let start = nt_types::wide(start);
    let arg = nt_types::wide(arg);
    let thrdaddr = nt_types::wide(thrdaddr);
    beginthreadex_in(State::Os, security, stack_size, start, arg, initflag, thrdaddr)
}

/// `unsigned long __threadid(void)` (D1271, `_threadid` of `stddef.h`):
/// `GetCurrentThreadId()`.
#[unsafe(no_mangle)]
pub extern "C" fn __threadid() -> u32 {
    crate::imports::GetCurrentThreadId()
}

/// `uintptr_t __threadhandle(void)` (D1271, `_threadhandle` of `stddef.h`):
/// `GetCurrentThread()`, the pseudo-handle -2.
#[unsafe(no_mangle)]
pub extern "C" fn __threadhandle() -> u64 {
    -2i64 as u64
}

/// `void _endthreadex(unsigned retval)`: closes a `_beginthread` thread's
/// handle too (D891, r2 `endthread-bt-plain-endx handle-closed=yes`).
#[unsafe(no_mangle)]
pub extern "C" fn _endthreadex(code: u32) -> ! {
    end_thread::<State>(code, true)
}

/// `_endthreadex`'s OS-mode twin: ends the thread with `code` and leaves
/// every handle open (D891, r2 `endthread-bt-twin-endx handle-closed=no`).
#[unsafe(no_mangle)]
pub extern "C" fn _o__endthreadex(code: u32) -> ! {
    end_thread::<State>(code, false)
}

/// `uintptr_t _beginthread(void (__cdecl *start)(void *), unsigned
/// stack_size, void *arglist)`: the thread's handle, or `-1L` with `errno`
/// set. The handle is closed when the thread ends, so it may already be
/// invalid when this returns, as Microsoft documents.
#[unsafe(no_mangle)]
pub extern "C" fn _beginthread(start: Ptr, stack_size: u32, arg: Ptr) -> u64 {
    let start = nt_types::wide(start);
    let arg = nt_types::wide(arg);
    beginthread_in(State::App, start, stack_size, arg)
}

/// `_beginthread`'s OS-mode twin (D154, D887).
#[unsafe(no_mangle)]
pub extern "C" fn _o__beginthread(start: Ptr, stack_size: u32, arg: Ptr) -> u64 {
    let start = nt_types::wide(start);
    let arg = nt_types::wide(arg);
    beginthread_in(State::Os, start, stack_size, arg)
}

/// `void _endthread(void)`: for a thread `_beginthread` made, its handle is
/// closed first. Called from another kind of thread it just ends the thread.
#[unsafe(no_mangle)]
pub extern "C" fn _endthread() -> ! {
    end_thread::<State>(0, true)
}

/// `_endthread`'s OS-mode twin: ends the thread with code 0 and leaves its
/// handle open, for a thread either `_beginthread` made too (D891, r2
/// `endthread-bt-twin-end`, `endthread-obt-twin-end`: handle-closed=no).
#[unsafe(no_mangle)]
pub extern "C" fn _o__endthread() -> ! {
    end_thread::<State>(0, false)
}
