//! `_beginthreadex`, `_beginthread` and their ends (D104, D178).
//!
//! A thread is created through a CRT start routine that receives a
//! process-heap block with the user's function and argument. The per-thread
//! data needs no setup here: its FLS block is made on first use and freed
//! by the slot's callback when the thread ends, for every thread. The start
//! routine calls the user function and ends the thread with `_endthreadex`
//! (`_beginthreadex`) or `_endthread` (`_beginthread`), which closes the
//! thread's handle, as Microsoft documents ("_beginthread, _beginthreadex").

use guest_common::ptr;

use crate::errno::{self, EINVAL};
use crate::imports::{CloseHandle, CreateThread, ExitThread, GetLastError, ResumeThread};
use crate::{heap, invalid, lowio};

/// `CREATE_SUSPENDED`.
const CREATE_SUSPENDED: u32 = 0x4;
/// The start block: the function, its argument and, for `_beginthread`,
/// the thread's handle (0 for `_beginthreadex`), freed by the start routine.
const FUNC: u64 = 0;
const ARG: u64 = 8;
const HANDLE: u64 = 16;
const BLOCK: u64 = 24;

/// A start block for `func` and `arg`, or 0 with `ENOMEM`.
fn new_block(func: u64, arg: u64) -> u64 {
    let b = heap::alloc(BLOCK, true);
    if b != 0 {
        ptr::write_u64(b + FUNC, func);
        ptr::write_u64(b + ARG, arg);
    }
    b
}

extern "system" fn start_ex(block: u64) -> u32 {
    let (func, arg) = (ptr::read_u64(block + FUNC), ptr::read_u64(block + ARG));
    heap::release(block);
    // `unsigned (__stdcall *)(void *)`: on x64 one convention.
    let code = ptr::call1(func, arg) as u32;
    _endthreadex(code)
}

extern "system" fn start_plain(block: u64) -> u32 {
    let (func, arg, h) = (ptr::read_u64(block + FUNC), ptr::read_u64(block + ARG), ptr::read_u64(block + HANDLE));
    heap::release(block);
    ptr::write_u64(errno::ptd() + errno::field::THREAD_HANDLE, h);
    ptr::call1(func, arg);
    _endthread()
}

/// `uintptr_t _beginthreadex(void *security, unsigned stack_size,
/// unsigned (__stdcall *start)(void *), void *arglist, unsigned initflag,
/// unsigned *thrdaddr)`: the thread's handle, or 0 with `errno` (and
/// `_doserrno`) set.
#[unsafe(no_mangle)]
pub extern "C" fn _beginthreadex(
    security: u64,
    stack_size: u32,
    start: u64,
    arg: u64,
    initflag: u32,
    thrdaddr: u64,
) -> u64 {
    if start == 0 {
        return invalid::fail(0);
    }
    let block = new_block(start, arg);
    if block == 0 {
        return 0;
    }
    let h = CreateThread(security, u64::from(stack_size), start_ex as *const () as u64, block, initflag, thrdaddr);
    if h == 0 {
        lowio::set_os_error(GetLastError());
        heap::release(block);
    }
    h
}

/// `void _endthreadex(unsigned retval)`
#[unsafe(no_mangle)]
pub extern "C" fn _endthreadex(code: u32) -> ! {
    ExitThread(code)
}

/// `uintptr_t _beginthread(void (__cdecl *start)(void *), unsigned
/// stack_size, void *arglist)`: the thread's handle, or `-1L` with `errno`
/// set. The handle is closed when the thread ends, so it may already be
/// invalid when this returns, as Microsoft documents.
#[unsafe(no_mangle)]
pub extern "C" fn _beginthread(start: u64, stack_size: u32, arg: u64) -> u64 {
    if start == 0 {
        invalid::parameter();
        errno::set(EINVAL);
        return u64::MAX;
    }
    let block = new_block(start, arg);
    if block == 0 {
        return u64::MAX;
    }
    let h = CreateThread(0, u64::from(stack_size), start_plain as *const () as u64, block, CREATE_SUSPENDED, 0);
    if h == 0 {
        lowio::set_os_error(GetLastError());
        heap::release(block);
        return u64::MAX;
    }
    ptr::write_u64(block + HANDLE, h);
    if ResumeThread(h) == u32::MAX {
        // Not started: nothing else holds the block or the handle.
        lowio::set_os_error(GetLastError());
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
    let slot = errno::ptd() + errno::field::THREAD_HANDLE;
    let h = ptr::read_u64(slot);
    if h != 0 {
        ptr::write_u64(slot, 0);
        CloseHandle(h);
    }
    ExitThread(0)
}
