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

use core::ffi::c_void;

use guest_common::handle::Handle;
use guest_common::ptr::{FnPtr, GuestPtr};
use nt_types::abi::SecurityAttributes;

use crate::block::Block;
use crate::imports::{CloseHandle, CreateThread, ExitThread, GetLastError, HeapBlock, ResumeThread, ThreadProc};
use crate::invalid;
use crate::runtime::Runtime;

/// What `_beginthreadex` runs: `unsigned (__stdcall *)(void *)`.
pub type StartEx = extern "system" fn(GuestPtr<c_void>) -> u32;
/// What `_beginthread` runs: `void (__cdecl *)(void *)`.
pub type Start = extern "C" fn(GuestPtr<c_void>);

/// `CREATE_SUSPENDED`.
const CREATE_SUSPENDED: u32 = 0x4;

/// What a new thread's start routine is given in a process-heap block, which it
/// frees: the function, its argument and, for `_beginthread`, the thread's handle.
#[repr(C)]
pub struct ThreadStart<F> {
    func: FnPtr<F>,
    arg: GuestPtr<c_void>,
    handle: Handle,
}

impl<F> Clone for ThreadStart<F> {
    fn clone(&self) -> ThreadStart<F> {
        *self
    }
}

impl<F> Copy for ThreadStart<F> {}

/// Take the start block at `block`: a process-heap block, whichever runtime made
/// it.
fn started<F>(block: GuestPtr<c_void>) -> ThreadStart<F> {
    let start = block.cast::<ThreadStart<F>>().read();
    drop(HeapBlock::from_raw(block.addr()));
    start
}

extern "system" fn start_ex<R: Runtime>(block: GuestPtr<c_void>) -> u32 {
    let start = started::<StartEx>(block);
    let code = start.func.get().map_or(0, |f| f.call((start.arg,)));
    end_thread::<R>(code, true)
}

extern "system" fn start_plain<R: Runtime>(block: GuestPtr<c_void>) -> u32 {
    let start = started::<Start>(block);
    R::thread_handle().write(start.handle);
    if let Some(f) = start.func.get() {
        f.call((start.arg,));
    }
    end_thread::<R>(0, true)
}

/// -1, the failure of `_beginthread`.
const FAILED: Handle = Handle::from_wide(u64::MAX);

/// `_beginthreadex` in `st`: the thread's handle, or 0 with `errno` (and
/// `_doserrno`) set.
pub fn beginthreadex_in<R: Runtime>(
    st: R,
    security: GuestPtr<SecurityAttributes>,
    stack_size: u32,
    func: FnPtr<StartEx>,
    arg: GuestPtr<c_void>,
    initflag: u32,
    thrdaddr: GuestPtr<u32>,
) -> Handle {
    if func.is_null() {
        // msvcrt's failure is `_beginthread`'s -1 (native run 52106714478, D1418).
        return invalid::fail_in(st, if R::LEGACY { FAILED } else { Handle::NULL });
    }
    let Some(block) = Block::new(st, 1) else { return Handle::NULL };
    block.ptr().write(ThreadStart { func, arg, handle: Handle::NULL });
    let start = ThreadProc::of(start_ex::<R>);
    let h = CreateThread(security, stack_size as usize, start, block.ptr().cast(), initflag, thrdaddr);
    if h.is_null() {
        st.os_error(GetLastError());
        return h;
    }
    // The thread's from here.
    block.into_raw();
    h
}

/// `_beginthread` in `st`: the thread's handle, or -1 with `errno` set. The
/// handle is closed when the thread ends.
pub fn beginthread_in<R: Runtime>(st: R, func: FnPtr<Start>, stack_size: u32, arg: GuestPtr<c_void>) -> Handle {
    if func.is_null() {
        return invalid::fail_in(st, FAILED);
    }
    let Some(block) = Block::new(st, 1) else { return FAILED };
    let start = ThreadProc::of(start_plain::<R>);
    let parameter = block.ptr().cast();
    let h = CreateThread(GuestPtr::null(), stack_size as usize, start, parameter, CREATE_SUSPENDED, GuestPtr::null());
    if h.is_null() {
        st.os_error(GetLastError());
        return FAILED;
    }
    block.ptr().write(ThreadStart { func, arg, handle: h });
    if ResumeThread(h) == u32::MAX {
        // Not started: nothing else holds the block or the handle.
        st.os_error(GetLastError());
        CloseHandle(h);
        return FAILED;
    }
    // The thread's from here.
    block.into_raw();
    h
}

/// The end of the calling thread with `code`; `close` closes the handle of
/// a thread `_beginthread` (or its twin) made first, as the plain functions
/// do. Called from another kind of thread it just ends the thread (r2
/// `endthread-btx-*`, `endthread-ct-*`: nothing closed).
pub fn end_thread<R: Runtime>(code: u32, close: bool) -> ! {
    let slot = R::thread_handle();
    let h = slot.read();
    if close && !h.is_null() {
        slot.write(Handle::NULL);
        CloseHandle(h);
    }
    ExitThread(code)
}
