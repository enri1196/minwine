//! The thread helpers of `xthreads.h` (D169): `_Thrd_join`, `_Thrd_id`,
//! `_Mtx_lock`, `_Mtx_unlock` and `_Cnd_do_broadcast_at_thread_exit`, over
//! the `_Thrd_t` and `_Mtx_internal_imp_t` layouts of
//! `__msvc_threads_core.hpp`.

use guest_common::ptr::{addr_of, read_u32, read_u64, teb, write_u32};

use crate::imports;
use crate::layout::{mtx, read_i32};

/// `_Thrd_result`.
const SUCCESS: i32 = 0;
const BUSY: i32 = 3;
const ERROR: i32 = 4;
/// `_Mtx_recursive`.
const RECURSIVE: u32 = 0x100;
/// `ThreadBasicInformation`; `THREAD_BASIC_INFORMATION` is 48 bytes and
/// starts with `ExitStatus`.
const THREAD_BASIC_INFORMATION: u32 = 0;

/// `_Thrd_id_t _Thrd_id(void)`: the calling thread's id
/// (`TEB.ClientId.UniqueThread`).
#[unsafe(no_mangle)]
pub extern "C" fn _Thrd_id() -> u32 {
    read_u64(teb() + 0x48) as u32
}

/// `_Thrd_result _Thrd_join(_Thrd_t thr, int *res)`: wait for the thread,
/// store its exit code if `res` is not null, and close its handle. The
/// 16-byte `_Thrd_t` arrives by reference (Win64).
#[unsafe(no_mangle)]
pub extern "C" fn _Thrd_join(thr: u64, res: u64) -> i32 {
    let handle = read_u64(thr);
    if imports::NtWaitForSingleObject(handle, 0, 0) != 0 {
        return ERROR;
    }
    if res != 0 {
        let mut tbi = [0u64; 6];
        if imports::NtQueryInformationThread(handle, THREAD_BASIC_INFORMATION, addr_of(&mut tbi), 48, 0) != 0 {
            return ERROR;
        }
        write_u32(res, tbi[0] as u32);
    }
    imports::NtClose(handle);
    SUCCESS
}

/// `_Thrd_result _Mtx_lock(_Mtx_t)`: the owner of a recursive mutex
/// counts one more level; the owner of a plain one gets `_Busy`, which the
/// inlined `lock()` reports as `resource_deadlock_would_occur`.
#[unsafe(no_mangle)]
pub extern "C" fn _Mtx_lock(m: u64) -> i32 {
    let me = _Thrd_id() as i32;
    if read_i32(m + mtx::THREAD_ID) == me {
        if read_u32(m + mtx::TYPE) & RECURSIVE == 0 {
            return BUSY;
        }
        write_u32(m + mtx::COUNT, read_u32(m + mtx::COUNT).wrapping_add(1));
        return SUCCESS;
    }
    imports::RtlAcquireSRWLockExclusive(m + mtx::SRW);
    write_u32(m + mtx::THREAD_ID, me as u32);
    write_u32(m + mtx::COUNT, 1);
    SUCCESS
}

/// `_Thrd_result _Mtx_unlock(_Mtx_t)`: one level less; the last releases
/// the lock. It always succeeds (`xthreads.h`).
#[unsafe(no_mangle)]
pub extern "C" fn _Mtx_unlock(m: u64) -> i32 {
    let count = read_u32(m + mtx::COUNT).wrapping_sub(1);
    write_u32(m + mtx::COUNT, count);
    if count == 0 {
        write_u32(m + mtx::THREAD_ID, u32::MAX);
        imports::RtlReleaseSRWLockExclusive(m + mtx::SRW);
    }
    SUCCESS
}

/// `void _Cnd_do_broadcast_at_thread_exit(void)`: wake the condition
/// variables registered for this thread's exit. Registration
/// (`_Cnd_register_at_thread_exit`) is not one of our exports, so none can
/// be registered and there is nothing to do (D169).
#[unsafe(no_mangle)]
pub extern "C" fn _Cnd_do_broadcast_at_thread_exit() {}
