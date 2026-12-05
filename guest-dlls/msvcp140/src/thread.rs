//! The thread helpers of `xthreads.h` (D169): `_Thrd_join`, `_Thrd_id`,
//! `_Mtx_lock`, `_Mtx_unlock` and `_Cnd_do_broadcast_at_thread_exit`, over
//! the `_Thrd_t` and `_Mtx_internal_imp_t` layouts of
//! `__msvc_threads_core.hpp`.

use guest_common::field;
use guest_common::ptr::{GuestPtr, addr_of, teb_read_u32, write_u32};
use nt_types::abi::{Teb, ThreadBasicInformation};

use crate::imports;
use crate::layout::{CsStorage, Mtx, Thrd};

/// `_Thrd_result`.
const SUCCESS: i32 = 0;
const BUSY: i32 = 3;
const ERROR: i32 = 4;
/// `_Mtx_recursive`.
const RECURSIVE: i32 = 0x100;
/// `ThreadBasicInformation`.
const THREAD_BASIC_INFORMATION: u32 = 0;

/// `_Thrd_id_t _Thrd_id(void)`: the calling thread's id
/// (`TEB.ClientId.UniqueThread`, its low 32 bits).
#[unsafe(no_mangle)]
pub extern "C" fn _Thrd_id() -> u32 {
    teb_read_u32(core::mem::offset_of!(Teb, client_id) + core::mem::offset_of!(nt_types::abi::ClientId, unique_thread))
}

/// `_Thrd_result _Thrd_join(_Thrd_t thr, int *res)`: wait for the thread,
/// store its exit code if `res` is not null, and close its handle. The
/// 16-byte `_Thrd_t` arrives by reference (Win64).
#[unsafe(no_mangle)]
pub extern "C" fn _Thrd_join(thr: u64, res: u64) -> i32 {
    let handle = field!(GuestPtr::<Thrd>::new(thr), Thrd.hnd).read();
    if imports::NtWaitForSingleObject(handle, 0, 0) != 0 {
        return ERROR;
    }
    if res != 0 {
        let mut tbi = ThreadBasicInformation::default();
        let len = size_of::<ThreadBasicInformation>() as u32;
        if imports::NtQueryInformationThread(handle, THREAD_BASIC_INFORMATION, addr_of(&mut tbi), len, 0) != 0 {
            return ERROR;
        }
        write_u32(res, tbi.exit_status);
    }
    imports::NtClose(handle);
    SUCCESS
}

/// `_Thrd_result _Mtx_lock(_Mtx_t)`: the owner of a recursive mutex
/// counts one more level; the owner of a plain one gets `_Busy`, which the
/// inlined `lock()` reports as `resource_deadlock_would_occur`.
#[unsafe(no_mangle)]
pub extern "C" fn _Mtx_lock(m: u64) -> i32 {
    let m = GuestPtr::<Mtx>::new(m);
    let me = _Thrd_id() as i32;
    if field!(m, Mtx.thread_id).read() == me {
        if field!(m, Mtx.type_).read() & RECURSIVE == 0 {
            return BUSY;
        }
        let count = field!(m, Mtx.count);
        count.write(count.read().wrapping_add(1));
        return SUCCESS;
    }
    imports::RtlAcquireSRWLockExclusive(srw(m));
    field!(m, Mtx.thread_id).write(me);
    field!(m, Mtx.count).write(1);
    SUCCESS
}

/// The SRW lock in the mutex's critical-section storage.
fn srw(m: GuestPtr<Mtx>) -> u64 {
    field!(field!(m, Mtx.cs), CsStorage.srw_lock).addr()
}

/// `_Thrd_result _Mtx_unlock(_Mtx_t)`: one level less; the last releases
/// the lock. It always succeeds (`xthreads.h`).
#[unsafe(no_mangle)]
pub extern "C" fn _Mtx_unlock(m: u64) -> i32 {
    let m = GuestPtr::<Mtx>::new(m);
    let count = field!(m, Mtx.count).read().wrapping_sub(1);
    field!(m, Mtx.count).write(count);
    if count == 0 {
        field!(m, Mtx.thread_id).write(-1);
        imports::RtlReleaseSRWLockExclusive(srw(m));
    }
    SUCCESS
}

/// `void _Cnd_do_broadcast_at_thread_exit(void)`: wake the condition
/// variables registered for this thread's exit. Registration
/// (`_Cnd_register_at_thread_exit`) is not one of our exports, so none can
/// be registered and there is nothing to do (D169).
#[unsafe(no_mangle)]
pub extern "C" fn _Cnd_do_broadcast_at_thread_exit() {}
