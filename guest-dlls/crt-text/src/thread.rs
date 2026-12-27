//! Threads of the calling runtime: `_beginthreadex`, `_beginthread` and their
//! ends (D104, D178, D1329).
//!
//! A thread is created through a CRT start routine that receives a
//! process-heap block with the user's function and argument. The per-thread
//! data needs no setup here: its FLS block is made on first use and freed
//! by the slot's callback when the thread ends, for every thread. The start
//! routine calls the user function and ends the thread as `_endthreadex`
//! (`_beginthreadex`) or `_endthread` (`_beginthread`) does, which closes the
//! thread's handle, as Microsoft documents ("_beginthread, _beginthreadex").

use guest_common::field;
use guest_common::ptr::{self, GuestPtr};
use nt_types::Ptr;

use crate::imports::{CloseHandle, CreateThread, ExitThread, GetLastError, HeapBlock, ResumeThread};
use crate::invalid;
use crate::runtime::Runtime;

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
fn new_block(st: impl Runtime, func: u64, arg: u64) -> u64 {
    let b = GuestPtr::<ThreadStart>::new(st.alloc(size_of::<ThreadStart>() as u64, true));
    if !b.is_null() {
        field!(b, ThreadStart.func).write(func);
        field!(b, ThreadStart.arg).write(arg);
    }
    b.addr()
}

extern "system" fn start_ex<R: Runtime>(block: Ptr) -> u32 {
    let block = nt_types::wide(block);
    let b = GuestPtr::<ThreadStart>::new(block);
    let (func, arg) = (field!(b, ThreadStart.func).read(), field!(b, ThreadStart.arg).read());
    release(block);
    // `unsigned (__stdcall *)(void *)`: on x64 one convention.
    let code = ptr::call1(func, arg) as u32;
    end_thread::<R>(code, true)
}

extern "system" fn start_plain<R: Runtime>(block: Ptr) -> u32 {
    let block = nt_types::wide(block);
    let b = GuestPtr::<ThreadStart>::new(block);
    let (func, arg, h) =
        (field!(b, ThreadStart.func).read(), field!(b, ThreadStart.arg).read(), field!(b, ThreadStart.handle).read());
    release(block);
    R::thread_handle().write(h);
    ptr::cdecl::call1(func, arg);
    end_thread::<R>(0, true)
}

/// `_beginthreadex` in `st`: the thread's handle, or 0 with `errno` (and
/// `_doserrno`) set.
pub fn beginthreadex_in<R: Runtime>(
    st: R,
    security: u64,
    stack_size: u32,
    start: u64,
    arg: u64,
    initflag: u32,
    thrdaddr: u64,
) -> u64 {
    if start == 0 {
        // msvcrt's failure is `_beginthread`'s -1 (native run 52106714478, D1418).
        return invalid::fail_in(st, if R::LEGACY { u64::MAX } else { 0 });
    }
    let block = new_block(st, start, arg);
    if block == 0 {
        return 0;
    }
    let h = CreateThread(security, u64::from(stack_size), start_ex::<R> as *const () as u64, block, initflag, thrdaddr);
    if h == 0 {
        st.os_error(GetLastError());
        st.free(block);
    }
    h
}

/// `_beginthread` in `st`: the thread's handle, or -1 with `errno` set. The
/// handle is closed when the thread ends.
pub fn beginthread_in<R: Runtime>(st: R, start: u64, stack_size: u32, arg: u64) -> u64 {
    if start == 0 {
        return invalid::fail_in(st, u64::MAX);
    }
    let block = new_block(st, start, arg);
    if block == 0 {
        return u64::MAX;
    }
    let h = CreateThread(0, u64::from(stack_size), start_plain::<R> as *const () as u64, block, CREATE_SUSPENDED, 0);
    if h == 0 {
        st.os_error(GetLastError());
        st.free(block);
        return u64::MAX;
    }
    field!(GuestPtr::<ThreadStart>::new(block), ThreadStart.handle).write(h);
    if ResumeThread(h) == u32::MAX {
        // Not started: nothing else holds the block or the handle.
        st.os_error(GetLastError());
        st.free(block);
        CloseHandle(h);
        return u64::MAX;
    }
    h
}

/// The end of the calling thread with `code`; `close` closes the handle of
/// a thread `_beginthread` (or its twin) made first, as the plain functions
/// do. Called from another kind of thread it just ends the thread (r2
/// `endthread-btx-*`, `endthread-ct-*`: nothing closed).
pub fn end_thread<R: Runtime>(code: u32, close: bool) -> ! {
    let slot = R::thread_handle();
    let h = slot.read();
    if close && h != 0 {
        slot.write(0);
        CloseHandle(h);
    }
    ExitThread(code)
}

/// Give the start block back: a process-heap block, whichever runtime made it.
fn release(block: u64) {
    drop(HeapBlock::from_raw(block));
}
