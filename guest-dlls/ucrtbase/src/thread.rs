//! `_beginthreadex`, `_beginthread` and their ends (D104, D178).
//!
//! A thread is created through a CRT start routine that receives a
//! process-heap block with the user's function and argument. The per-thread
//! data needs no setup here: its FLS block is made on first use and freed
//! by the slot's callback when the thread ends, for every thread. The start
//! routine calls the user function and ends the thread with `_endthreadex`
//! (`_beginthreadex`) or `_endthread` (`_beginthread`), which closes the
//! thread's handle, as Microsoft documents ("_beginthread, _beginthreadex").
//! The `_o_` twins report their own failures in the OS CRT state (D154,
//! D887); the thread itself runs the same start routine. The plain
//! `_endthread` and `_endthreadex` close a `_beginthread` thread's handle
//! (either `_beginthread`'s); `_o__endthread` and `_o__endthreadex` never
//! close it (D891, native run r2 `endthread-*`).

use guest_common::field;
use guest_common::ptr::{self, GuestPtr};
use nt_types::Ptr;

use crate::errno::{self, EINVAL, Ptd, State};
use crate::imports::{CloseHandle, CreateThread, ExitThread, GetLastError, ResumeThread};
use crate::{heap, invalid, lowio};

/// `CREATE_SUSPENDED`.
const CREATE_SUSPENDED: u32 = 0x4;
nt_types::abi_struct! {
    // Today's offsets (the former `FUNC`, `ARG`, `HANDLE` and `BLOCK`).
    #[layout(size = 24, no_padding)]
    /// The start block: the function, its argument and, for `_beginthread`,
    /// the thread's handle (0 for `_beginthreadex`), freed by the start routine.
    /// A zeroed 24-byte process-heap block (D688 rule 3).
    #[repr(C)]
    struct ThreadStart {
        func: u64 = 0,
        arg: u64 = 8,
        handle: u64 = 16,
    }
}

/// A start block for `func` and `arg`, or 0 with `ENOMEM` in `st`.
fn new_block(st: State, func: u64, arg: u64) -> u64 {
    let b = GuestPtr::<ThreadStart>::new(heap::alloc_in(st, size_of::<ThreadStart>() as u64, true));
    if !b.is_null() {
        field!(b, ThreadStart.func).write(func);
        field!(b, ThreadStart.arg).write(arg);
    }
    b.addr()
}

extern "system" fn start_ex(block: Ptr) -> u32 {
    let block = nt_types::wide(block);
    let b = GuestPtr::<ThreadStart>::new(block);
    let (func, arg) = (field!(b, ThreadStart.func).read(), field!(b, ThreadStart.arg).read());
    heap::release(block);
    // `unsigned (__stdcall *)(void *)`: on x64 one convention.
    let code = ptr::call1(func, arg) as u32;
    _endthreadex(code)
}

extern "system" fn start_plain(block: Ptr) -> u32 {
    let block = nt_types::wide(block);
    let b = GuestPtr::<ThreadStart>::new(block);
    let (func, arg, h) =
        (field!(b, ThreadStart.func).read(), field!(b, ThreadStart.arg).read(), field!(b, ThreadStart.handle).read());
    heap::release(block);
    field!(errno::ptd(), Ptd.thread_handle).write(h);
    ptr::cdecl::call1(func, arg);
    _endthread()
}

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

fn beginthreadex_in(
    st: State,
    security: u64,
    stack_size: u32,
    start: u64,
    arg: u64,
    initflag: u32,
    thrdaddr: u64,
) -> u64 {
    if start == 0 {
        return invalid::fail_in(st, 0);
    }
    let block = new_block(st, start, arg);
    if block == 0 {
        return 0;
    }
    let h = CreateThread(security, u64::from(stack_size), start_ex as *const () as u64, block, initflag, thrdaddr);
    if h == 0 {
        lowio::set_os_error_in(st, GetLastError());
        heap::release(block);
    }
    h
}

/// The end of the calling thread with `code`; `close` closes the handle of
/// a thread `_beginthread` (or its twin) made first, as the plain functions
/// do. Called from another kind of thread it just ends the thread (r2
/// `endthread-btx-*`, `endthread-ct-*`: nothing closed).
fn end_thread(code: u32, close: bool) -> ! {
    let slot = field!(errno::ptd(), Ptd.thread_handle);
    let h = slot.read();
    if close && h != 0 {
        slot.write(0);
        CloseHandle(h);
    }
    ExitThread(code)
}

/// `unsigned long __threadid(void)` (D1161, `_threadid` of `stddef.h`):
/// `GetCurrentThreadId()`.
#[unsafe(no_mangle)]
pub extern "C" fn __threadid() -> u32 {
    crate::imports::GetCurrentThreadId()
}

/// `uintptr_t __threadhandle(void)` (D1161, `_threadhandle` of `stddef.h`):
/// `GetCurrentThread()`, the pseudo-handle -2.
#[unsafe(no_mangle)]
pub extern "C" fn __threadhandle() -> u64 {
    -2i64 as u64
}

/// `void _endthreadex(unsigned retval)`: closes a `_beginthread` thread's
/// handle too (D891, r2 `endthread-bt-plain-endx handle-closed=yes`).
#[unsafe(no_mangle)]
pub extern "C" fn _endthreadex(code: u32) -> ! {
    end_thread(code, true)
}

/// `_endthreadex`'s OS-mode twin: ends the thread with `code` and leaves
/// every handle open (D891, r2 `endthread-bt-twin-endx handle-closed=no`).
#[unsafe(no_mangle)]
pub extern "C" fn _o__endthreadex(code: u32) -> ! {
    end_thread(code, false)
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

fn beginthread_in(st: State, start: u64, stack_size: u32, arg: u64) -> u64 {
    if start == 0 {
        invalid::parameter_for(st);
        errno::set_in(st, EINVAL);
        return u64::MAX;
    }
    let block = new_block(st, start, arg);
    if block == 0 {
        return u64::MAX;
    }
    let h = CreateThread(0, u64::from(stack_size), start_plain as *const () as u64, block, CREATE_SUSPENDED, 0);
    if h == 0 {
        lowio::set_os_error_in(st, GetLastError());
        heap::release(block);
        return u64::MAX;
    }
    field!(GuestPtr::<ThreadStart>::new(block), ThreadStart.handle).write(h);
    if ResumeThread(h) == u32::MAX {
        // Not started: nothing else holds the block or the handle.
        lowio::set_os_error_in(st, GetLastError());
        heap::release(block);
        CloseHandle(h);
        return u64::MAX;
    }
    h
}

/// `void _endthread(void)`: for a thread `_beginthread` made, its handle is
/// closed first. Called from another kind of thread it just ends the thread.
#[unsafe(no_mangle)]
pub extern "C" fn _endthread() -> ! {
    end_thread(0, true)
}

/// `_endthread`'s OS-mode twin: ends the thread with code 0 and leaves its
/// handle open, for a thread either `_beginthread` made too (D891, r2
/// `endthread-bt-twin-end`, `endthread-obt-twin-end`: handle-closed=no).
#[unsafe(no_mangle)]
pub extern "C" fn _o__endthread() -> ! {
    end_thread(0, false)
}
