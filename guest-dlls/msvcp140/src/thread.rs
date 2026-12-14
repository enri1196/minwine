//! The thread helpers of `xthreads.h` (D169): `_Thrd_join`, `_Thrd_id`,
//! `_Mtx_lock`, `_Mtx_unlock` and `_Cnd_do_broadcast_at_thread_exit`, over
//! the `_Thrd_t` and `_Mtx_internal_imp_t` layouts of
//! `__msvc_threads_core.hpp`; and (D773) the in-place mutex and condition
//! variable functions, `_Thrd_detach`/`_sleep`/`_yield`, and the clocks
//! of `xtimec.h` that a third-party SDK's and a third-party library's DLLs import.

use guest_common::field;
use guest_common::ptr::{GuestPtr, addr_of, teb_read_u32, write_u32};
use nt_types::abi::{Teb, ThreadBasicInformation};

use crate::imports;
use crate::layout::{Cnd, CsStorage, Mtx, Thrd, Timespec64};

/// `_Thrd_result`.
const SUCCESS: i32 = 0;
const NOMEM: i32 = 1;
const TIMEDOUT: i32 = 2;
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

// ------------------------------------------------------------ D773

/// `void _Mtx_init_in_situ(_Mtx_t mtx, int type)`: the mutex built in the
/// caller's storage (`std::mutex`'s constructor): a free SRW lock, no
/// owner, the type kept.
#[unsafe(no_mangle)]
pub extern "C" fn _Mtx_init_in_situ(m: u64, type_: i32) {
    let m = GuestPtr::<Mtx>::new(m);
    field!(field!(m, Mtx.cs), CsStorage.unused).write(0);
    field!(field!(m, Mtx.cs), CsStorage.srw_lock).write(0);
    field!(m, Mtx.thread_id).write(-1);
    field!(m, Mtx.type_).write(type_);
    field!(m, Mtx.count).write(0);
}

/// `void _Mtx_destroy_in_situ(_Mtx_t mtx)`: an SRW lock holds nothing to
/// free.
#[unsafe(no_mangle)]
pub extern "C" fn _Mtx_destroy_in_situ(_m: u64) {}

/// `int _Mtx_current_owns(_Mtx_t mtx)`: the calling thread holds it.
#[unsafe(no_mangle)]
pub extern "C" fn _Mtx_current_owns(m: u64) -> i32 {
    let m = GuestPtr::<Mtx>::new(m);
    i32::from(field!(m, Mtx.count).read() != 0 && field!(m, Mtx.thread_id).read() == _Thrd_id() as i32)
}

/// `_Thrd_result _Mtx_trylock(_Mtx_t mtx)`: as `_Mtx_lock`, but a lock
/// another thread holds is `_Busy` at once.
#[unsafe(no_mangle)]
pub extern "C" fn _Mtx_trylock(m: u64) -> i32 {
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
    if imports::RtlTryAcquireSRWLockExclusive(srw(m)) == 0 {
        return BUSY;
    }
    field!(m, Mtx.thread_id).write(me);
    field!(m, Mtx.count).write(1);
    SUCCESS
}

fn cv(c: u64) -> u64 {
    field!(GuestPtr::<Cnd>::new(c), Cnd.cv).addr()
}

/// `void _Cnd_init_in_situ(_Cnd_t cond)`: a condition variable built in
/// the caller's storage, with no waiter.
#[unsafe(no_mangle)]
pub extern "C" fn _Cnd_init_in_situ(c: u64) {
    let c = GuestPtr::<Cnd>::new(c);
    field!(c, Cnd.unused).write(0);
    field!(c, Cnd.cv).write(0);
}

/// `void _Cnd_destroy_in_situ(_Cnd_t cond)`: nothing to free.
#[unsafe(no_mangle)]
pub extern "C" fn _Cnd_destroy_in_situ(_c: u64) {}

/// Wait on `c`, releasing `m` (which the caller holds once) for the wait:
/// the mutex's owner is cleared before and restored after, as the STL's
/// `_Mtx_clear_owner`/`_Mtx_reset_owner` do. `timeout` is a relative
/// `LARGE_INTEGER` (100 ns units, negative) or 0 for none.
fn wait(c: u64, m: u64, timeout: u64) -> u32 {
    let mtx = GuestPtr::<Mtx>::new(m);
    field!(mtx, Mtx.thread_id).write(-1);
    field!(mtx, Mtx.count).write(0);
    let status = imports::RtlSleepConditionVariableSRW(cv(c), srw(mtx), timeout, 0);
    field!(mtx, Mtx.thread_id).write(_Thrd_id() as i32);
    field!(mtx, Mtx.count).write(1);
    status
}

/// `_Thrd_result _Cnd_wait(_Cnd_t cond, _Mtx_t mtx)`.
#[unsafe(no_mangle)]
pub extern "C" fn _Cnd_wait(c: u64, m: u64) -> i32 {
    wait(c, m, 0);
    SUCCESS
}

/// 100 ns intervals from 1601 to 1970 (`_Epoch` of `xtime.cpp`).
const EPOCH: i64 = 0x019D_B1DE_D53E_8000;

/// Now, as `_timespec64`'s count of 100 ns units since 1970 UTC.
fn now_ticks() -> i64 {
    imports::RtlGetSystemTimePrecise() - EPOCH
}

/// `xt`'s time in 100 ns units since 1970, saturated.
fn ticks_of(xt: u64) -> i64 {
    let t = GuestPtr::<Timespec64>::new(xt);
    let (sec, nsec) = (field!(t, Timespec64.tv_sec).read(), field!(t, Timespec64.tv_nsec).read());
    sec.saturating_mul(10_000_000).saturating_add(i64::from(nsec) / 100)
}

/// `_Thrd_result _Cnd_timedwait(_Cnd_t cond, _Mtx_t mtx, const
/// _timespec64 *target)`: wait until `target` (UTC, since 1970) at the
/// latest; `_Timedout` once it has passed.
#[unsafe(no_mangle)]
pub extern "C" fn _Cnd_timedwait(c: u64, m: u64, target: u64) -> i32 {
    let left = ticks_of(target).saturating_sub(now_ticks()).max(0);
    let mut relative = -left;
    const STATUS_TIMEOUT: u32 = 0x102;
    if wait(c, m, addr_of(&mut relative)) == STATUS_TIMEOUT {
        return TIMEDOUT;
    }
    SUCCESS
}

/// `_Thrd_result _Cnd_signal(_Cnd_t cond)`.
#[unsafe(no_mangle)]
pub extern "C" fn _Cnd_signal(c: u64) -> i32 {
    imports::RtlWakeConditionVariable(cv(c));
    SUCCESS
}

/// `_Thrd_result _Cnd_broadcast(_Cnd_t cond)`.
#[unsafe(no_mangle)]
pub extern "C" fn _Cnd_broadcast(c: u64) -> i32 {
    imports::RtlWakeAllConditionVariable(cv(c));
    SUCCESS
}

/// `_Thrd_result _Thrd_detach(_Thrd_t thr)`: close the thread's handle;
/// `_Error` if that fails. The 16-byte `_Thrd_t` arrives by reference.
#[unsafe(no_mangle)]
pub extern "C" fn _Thrd_detach(thr: u64) -> i32 {
    let handle = field!(GuestPtr::<Thrd>::new(thr), Thrd.hnd).read();
    if imports::NtClose(handle) == 0 { SUCCESS } else { ERROR }
}

/// `void _Thrd_sleep(const _timespec64 *xt)`: sleep until `xt` (UTC, since
/// 1970) has passed.
#[unsafe(no_mangle)]
pub extern "C" fn _Thrd_sleep(xt: u64) {
    let target = ticks_of(xt);
    loop {
        let left = target.saturating_sub(now_ticks());
        if left <= 0 {
            return;
        }
        let mut relative = -left;
        imports::NtDelayExecution(0, addr_of(&mut relative));
    }
}

/// `void _Thrd_yield(void)`: `SwitchToThread`.
#[unsafe(no_mangle)]
pub extern "C" fn _Thrd_yield() {
    imports::NtYieldExecution();
}

/// `long long _Query_perf_counter(void)`: `QueryPerformanceCounter`.
#[unsafe(no_mangle)]
pub extern "C" fn _Query_perf_counter() -> i64 {
    let mut v = 0i64;
    imports::RtlQueryPerformanceCounter(addr_of(&mut v));
    v
}

/// `long long _Query_perf_frequency(void)`: `QueryPerformanceFrequency`.
#[unsafe(no_mangle)]
pub extern "C" fn _Query_perf_frequency() -> i64 {
    let mut v = 0i64;
    imports::RtlQueryPerformanceFrequency(addr_of(&mut v));
    v
}

/// `long long _Xtime_get_ticks(void)`: the system time in 100 ns units
/// since 1970 UTC (`GetSystemTimePreciseAsFileTime` less `_Epoch`).
#[unsafe(no_mangle)]
pub extern "C" fn _Xtime_get_ticks() -> i64 {
    now_ticks()
}

/// `[[noreturn]] void _Throw_C_error(int code)`: a `_Thrd_result` failure
/// as `system_error`, through `_Throw_Cpp_error`: `_Nomem` and
/// `_Timedout` as `resource_unavailable_try_again`, `_Busy` as
/// `device_or_resource_busy`, `_Error` as `invalid_argument`.
#[unsafe(export_name = "?_Throw_C_error@std@@YAXH@Z")]
pub extern "C" fn throw_c_error(code: i32) -> ! {
    // `_Throw_Cpp_error`'s codes (`xthreads.h`).
    const DEVICE_OR_RESOURCE_BUSY: i32 = 0;
    const INVALID_ARGUMENT: i32 = 1;
    const RESOURCE_UNAVAILABLE_TRY_AGAIN: i32 = 6;
    match code {
        NOMEM | TIMEDOUT => crate::except::throw_cpp_error(RESOURCE_UNAVAILABLE_TRY_AGAIN),
        BUSY => crate::except::throw_cpp_error(DEVICE_OR_RESOURCE_BUSY),
        ERROR => crate::except::throw_cpp_error(INVALID_ARGUMENT),
        _ => guest_common::rt::fail_fast(nt_types::NtStatus::NOT_IMPLEMENTED),
    }
}
