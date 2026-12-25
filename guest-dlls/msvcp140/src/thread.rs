//! The thread helpers of `xthreads.h` (D169): `_Thrd_join`, `_Thrd_id`,
//! `_Mtx_lock`, `_Mtx_unlock` and `_Cnd_do_broadcast_at_thread_exit`, over
//! the `_Thrd_t` and `_Mtx_internal_imp_t` layouts of
//! `__msvc_threads_core.hpp`; and (D773) the in-place mutex and condition
//! variable functions, `_Thrd_detach`/`_sleep`/`_yield`, and the clocks
//! of `xtimec.h` that a third-party SDK's and a third-party library's DLLs import.

use core::sync::atomic::{AtomicU32, Ordering};

use guest_common::field;
use guest_common::ptr::{GuestPtr, addr_of, teb_read_u32, write_ptr, write_u32};
use nt_types::abi::{GroupAffinity, ProcessorRelationship, Teb, ThreadBasicInformation};
use nt_types::wide;

use crate::imports;
use crate::layout::{Cnd, CsStorage, Mtx, Slot, Thrd, Timespec64};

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
#[cfg_attr(not(target_arch = "x86"), unsafe(no_mangle))]
pub extern "C" fn _Thrd_id() -> u32 {
    teb_read_u32(core::mem::offset_of!(Teb, client_id) + core::mem::offset_of!(nt_types::abi::ClientId, unique_thread))
}

/// `_Thrd_result _Thrd_join(_Thrd_t thr, int *res)`: wait for the thread,
/// store its exit code if `res` is not null, and close its handle. The
/// 16-byte `_Thrd_t` arrives by reference (Win64).
#[cfg_attr(not(target_arch = "x86"), unsafe(no_mangle))]
pub extern "C" fn _Thrd_join(thr: u64, res: u64) -> i32 {
    let handle = field!(GuestPtr::<Thrd>::new(thr), Thrd.hnd).get();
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
#[cfg_attr(not(target_arch = "x86"), unsafe(no_mangle))]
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
#[cfg_attr(not(target_arch = "x86"), unsafe(no_mangle))]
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

/// `void _Cnd_do_broadcast_at_thread_exit(void)`: for each registration
/// of the calling thread (D906, `_Cnd_register_at_thread_exit`), set its
/// flag to 1, unlock its mutex and broadcast its condition variable, then
/// forget it.
#[cfg_attr(not(target_arch = "x86"), unsafe(no_mangle))]
pub extern "C" fn _Cnd_do_broadcast_at_thread_exit() {
    let me = u64::from(_Thrd_id());
    at_exit::lock();
    for e in &at_exit::TABLE {
        if e[0].load(Ordering::Relaxed) == me && e[1].load(Ordering::Relaxed) != 0 {
            let (c, m, res) =
                (e[1].load(Ordering::Relaxed), e[2].load(Ordering::Relaxed), e[3].load(Ordering::Relaxed));
            for w in e {
                w.store(0, Ordering::Relaxed);
            }
            if res != 0 {
                write_u32(res, 1);
            }
            _Mtx_unlock(m);
            _Cnd_broadcast(c);
        }
    }
    at_exit::unlock();
}

// ------------------------------------------------------------ D773

/// `void _Mtx_init_in_situ(_Mtx_t mtx, int type)`: the mutex built in the
/// caller's storage (`std::mutex`'s constructor): a free SRW lock, no
/// owner, the type kept.
#[cfg_attr(not(target_arch = "x86"), unsafe(no_mangle))]
pub extern "C" fn _Mtx_init_in_situ(m: u64, type_: i32) {
    let m = GuestPtr::<Mtx>::new(m);
    field!(field!(m, Mtx.cs), CsStorage.unused).put(0);
    field!(field!(m, Mtx.cs), CsStorage.srw_lock).put(0);
    field!(m, Mtx.thread_id).write(-1);
    field!(m, Mtx.type_).write(type_);
    field!(m, Mtx.count).write(0);
}

/// `void _Mtx_destroy_in_situ(_Mtx_t mtx)`: an SRW lock holds nothing to
/// free.
#[cfg_attr(not(target_arch = "x86"), unsafe(no_mangle))]
pub extern "C" fn _Mtx_destroy_in_situ(_m: u64) {}

/// `int _Mtx_current_owns(_Mtx_t mtx)`: the calling thread holds it.
#[cfg_attr(not(target_arch = "x86"), unsafe(no_mangle))]
pub extern "C" fn _Mtx_current_owns(m: u64) -> i32 {
    let m = GuestPtr::<Mtx>::new(m);
    i32::from(field!(m, Mtx.count).read() != 0 && field!(m, Mtx.thread_id).read() == _Thrd_id() as i32)
}

/// `_Thrd_result _Mtx_trylock(_Mtx_t mtx)`: as `_Mtx_lock`, but a lock
/// another thread holds is `_Busy` at once.
#[cfg_attr(not(target_arch = "x86"), unsafe(no_mangle))]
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
#[cfg_attr(not(target_arch = "x86"), unsafe(no_mangle))]
pub extern "C" fn _Cnd_init_in_situ(c: u64) {
    let c = GuestPtr::<Cnd>::new(c);
    field!(c, Cnd.unused).put(0);
    field!(c, Cnd.cv).put(0);
}

/// `void _Cnd_destroy_in_situ(_Cnd_t cond)`: nothing to free.
#[cfg_attr(not(target_arch = "x86"), unsafe(no_mangle))]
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
#[cfg_attr(not(target_arch = "x86"), unsafe(no_mangle))]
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
#[cfg_attr(not(target_arch = "x86"), unsafe(no_mangle))]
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
#[cfg_attr(not(target_arch = "x86"), unsafe(no_mangle))]
pub extern "C" fn _Cnd_signal(c: u64) -> i32 {
    imports::RtlWakeConditionVariable(cv(c));
    SUCCESS
}

/// `_Thrd_result _Cnd_broadcast(_Cnd_t cond)`.
#[cfg_attr(not(target_arch = "x86"), unsafe(no_mangle))]
pub extern "C" fn _Cnd_broadcast(c: u64) -> i32 {
    imports::RtlWakeAllConditionVariable(cv(c));
    SUCCESS
}

/// `_Thrd_result _Thrd_detach(_Thrd_t thr)`: close the thread's handle;
/// `_Error` if that fails. The 16-byte `_Thrd_t` arrives by reference.
#[cfg_attr(not(target_arch = "x86"), unsafe(no_mangle))]
pub extern "C" fn _Thrd_detach(thr: u64) -> i32 {
    let handle = field!(GuestPtr::<Thrd>::new(thr), Thrd.hnd).get();
    if imports::NtClose(handle) == 0 { SUCCESS } else { ERROR }
}

/// `void _Thrd_sleep(const _timespec64 *xt)`: sleep until `xt` (UTC, since
/// 1970) has passed.
#[cfg_attr(not(target_arch = "x86"), unsafe(no_mangle))]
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
#[cfg_attr(not(target_arch = "x86"), unsafe(no_mangle))]
pub extern "C" fn _Thrd_yield() {
    imports::NtYieldExecution();
}

/// `long long _Query_perf_counter(void)`: `QueryPerformanceCounter`.
#[cfg_attr(not(target_arch = "x86"), unsafe(no_mangle))]
pub extern "C" fn _Query_perf_counter() -> i64 {
    let mut v = 0i64;
    imports::RtlQueryPerformanceCounter(addr_of(&mut v));
    v
}

/// `long long _Query_perf_frequency(void)`: `QueryPerformanceFrequency`.
#[cfg_attr(not(target_arch = "x86"), unsafe(no_mangle))]
pub extern "C" fn _Query_perf_frequency() -> i64 {
    let mut v = 0i64;
    imports::RtlQueryPerformanceFrequency(addr_of(&mut v));
    v
}

/// `long long _Xtime_get_ticks(void)`: the system time in 100 ns units
/// since 1970 UTC (`GetSystemTimePreciseAsFileTime` less `_Epoch`).
#[cfg_attr(not(target_arch = "x86"), unsafe(no_mangle))]
pub extern "C" fn _Xtime_get_ticks() -> i64 {
    now_ticks()
}

/// `[[noreturn]] void _Throw_C_error(int code)`: a `_Thrd_result` failure
/// as `system_error`, through `_Throw_Cpp_error`: `_Nomem` and
/// `_Timedout` as `resource_unavailable_try_again`, `_Busy` as
/// `device_or_resource_busy`, `_Error` as `invalid_argument`.
#[cfg_attr(not(target_arch = "x86"), unsafe(export_name = "?_Throw_C_error@std@@YAXH@Z"))]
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

// ------------------------------------------------------------ D906

/// The registrations of `_Cnd_register_at_thread_exit`: (thread id,
/// condition variable, mutex, flag) per slot, a zero condition variable
/// for a free one, behind a spin lock.
mod at_exit {
    use core::sync::atomic::{AtomicBool, AtomicU64, Ordering};

    pub const SLOTS: usize = 64;
    pub static TABLE: [[AtomicU64; 4]; SLOTS] = [const { [const { AtomicU64::new(0) }; 4] }; SLOTS];
    static LOCK: AtomicBool = AtomicBool::new(false);

    pub fn lock() {
        guest_common::sync::no_stop_enter();
        while LOCK.swap(true, Ordering::Acquire) {
            core::hint::spin_loop();
        }
    }

    pub fn unlock() {
        LOCK.store(false, Ordering::Release);
        guest_common::sync::no_stop_leave();
    }
}

/// `void _Cnd_register_at_thread_exit(_Cnd_t cond, _Mtx_t mtx, int *p)`:
/// remember that the calling thread's exit must set `*p` to 1, unlock
/// `mtx` and broadcast `cond` (`notify_all_at_thread_exit`, the
/// `promise::set_*_at_thread_exit` family). Sixty-four registrations at
/// once at most; one more fails fast with `STATUS_NOT_IMPLEMENTED`.
#[cfg_attr(not(target_arch = "x86"), unsafe(no_mangle))]
pub extern "C" fn _Cnd_register_at_thread_exit(c: u64, m: u64, p: u64) {
    let me = u64::from(_Thrd_id());
    at_exit::lock();
    let Some(e) = at_exit::TABLE.iter().find(|e| e[1].load(Ordering::Relaxed) == 0) else {
        at_exit::unlock();
        guest_common::rt::fail_fast(nt_types::NtStatus::NOT_IMPLEMENTED)
    };
    e[0].store(me, Ordering::Relaxed);
    e[2].store(m, Ordering::Relaxed);
    e[3].store(p, Ordering::Relaxed);
    e[1].store(c, Ordering::Relaxed);
    at_exit::unlock();
}

/// `void _Cnd_unregister_at_thread_exit(_Mtx_t mtx)`: forget every
/// registration of `mtx`, whichever thread made it.
#[cfg_attr(not(target_arch = "x86"), unsafe(no_mangle))]
pub extern "C" fn _Cnd_unregister_at_thread_exit(m: u64) {
    at_exit::lock();
    for e in &at_exit::TABLE {
        if e[1].load(Ordering::Relaxed) != 0 && e[2].load(Ordering::Relaxed) == m {
            for w in e {
                w.store(0, Ordering::Relaxed);
            }
        }
    }
    at_exit::unlock();
}

/// `int _Execute_once(once_flag &flag, int (__stdcall *callback)(void *,
/// void *, void **), void *pv)`: `InitOnceExecuteOnce(&flag._Opaque,
/// callback, pv, NULL)`, nonzero on success (the STL's `xonce.cpp`).
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?_Execute_once@std@@YAHAEAUonce_flag@1@P6AHPEAX1PEAPEAX@Z1@Z")
)]
pub extern "C" fn execute_once(flag: u64, callback: u64, pv: u64) -> i32 {
    i32::from(imports::RtlRunOnceExecuteOnce(flag, callback, pv, 0) == 0)
}

/// The flag of `_Lock_shared_ptr_spin_lock`.
static SHARED_PTR_FLAG: AtomicU32 = AtomicU32::new(0);

/// `void _Lock_shared_ptr_spin_lock(void)`: the process-wide spin lock of
/// the atomic `shared_ptr` functions: exchange the flag to 1 until it was
/// 0, reading it while it is held.
#[cfg_attr(not(target_arch = "x86"), unsafe(no_mangle))]
pub extern "C" fn _Lock_shared_ptr_spin_lock() {
    while SHARED_PTR_FLAG.swap(1, Ordering::Acquire) != 0 {
        while SHARED_PTR_FLAG.load(Ordering::Relaxed) != 0 {
            core::hint::spin_loop();
        }
    }
}

/// `void _Unlock_shared_ptr_spin_lock(void)`.
#[cfg_attr(not(target_arch = "x86"), unsafe(no_mangle))]
pub extern "C" fn _Unlock_shared_ptr_spin_lock() {
    SHARED_PTR_FLAG.store(0, Ordering::Release);
}

// ------------------------------------------------------------ D911

/// `_Thrd_result _Mtx_init(_Mtx_t *mtx, int type)`: a zeroed heap mutex,
/// built in place, into `*mtx` (null first); `_Nomem` without memory.
#[cfg_attr(not(target_arch = "x86"), unsafe(no_mangle))]
pub extern "C" fn _Mtx_init(out: u64, type_: i32) -> i32 {
    write_ptr(out, 0);
    let m = wide(crate::imports::malloc(size_of::<Mtx>() as u64));
    if m == 0 {
        return NOMEM;
    }
    guest_common::ptr::fill(m, size_of::<Mtx>() as u64, 0);
    _Mtx_init_in_situ(m, type_);
    write_ptr(out, m);
    SUCCESS
}

/// `void _Mtx_destroy(_Mtx_t mtx)`: free a mutex `_Mtx_init` made; null is
/// nothing to do.
#[cfg_attr(not(target_arch = "x86"), unsafe(no_mangle))]
pub extern "C" fn _Mtx_destroy(m: u64) {
    if m != 0 {
        _Mtx_destroy_in_situ(m);
        crate::imports::free(m);
    }
}

/// `_Thrd_result _Cnd_init(_Cnd_t *cond)`: a zeroed heap condition
/// variable, built in place, into `*cond` (null first); `_Nomem` without
/// memory.
#[cfg_attr(not(target_arch = "x86"), unsafe(no_mangle))]
pub extern "C" fn _Cnd_init(out: u64) -> i32 {
    write_ptr(out, 0);
    let c = wide(crate::imports::malloc(size_of::<Cnd>() as u64));
    if c == 0 {
        return NOMEM;
    }
    guest_common::ptr::fill(c, size_of::<Cnd>() as u64, 0);
    _Cnd_init_in_situ(c);
    write_ptr(out, c);
    SUCCESS
}

/// `void _Cnd_destroy(_Cnd_t cond)`: free a condition variable `_Cnd_init`
/// made; null is nothing to do.
#[cfg_attr(not(target_arch = "x86"), unsafe(no_mangle))]
pub extern "C" fn _Cnd_destroy(c: u64) {
    if c != 0 {
        crate::imports::free(c);
    }
}

/// `_Thrd_result _Thrd_start(_Thrd_t *thr, unsigned (__stdcall *func)(void
/// *), void *arg)`: ucrtbase's `_beginthreadex(NULL, 0, func, arg, 0,
/// &thr->_Id)`, its handle into `thr->_Hnd`; `_Error` if there is none.
#[cfg_attr(not(target_arch = "x86"), unsafe(no_mangle))]
pub extern "C" fn _Thrd_start(thr: u64, func: u64, arg: u64) -> i32 {
    let t = GuestPtr::<Thrd>::new(thr);
    let h = wide(crate::imports::_beginthreadex(0, 0, func, arg, 0, field!(t, Thrd.id).addr()));
    field!(t, Thrd.hnd).put(h);
    if h == 0 { ERROR } else { SUCCESS }
}

/// `RelationProcessorPackage`.
const RELATION_PROCESSOR_PACKAGE: u32 = 3;
/// `ERROR_INSUFFICIENT_BUFFER`.
const ERROR_INSUFFICIENT_BUFFER: u32 = 122;

/// The logical processors the `SYSTEM_LOGICAL_PROCESSOR_INFORMATION_EX`
/// records in `[buf, buf + len)` name: the bits of every group mask of
/// every package (`PROCESSOR_RELATIONSHIP`, whose `GROUP_AFFINITY` array
/// starts at its first mask and holds `GroupCount` entries within `Size`).
fn count_processors(buf: u64, len: u64) -> u32 {
    let head = core::mem::offset_of!(ProcessorRelationship, mask) as u64;
    let entry = size_of::<GroupAffinity>() as u64;
    let mut n = 0u32;
    let mut at = 0u64;
    while at + head <= len {
        let rec = GuestPtr::<ProcessorRelationship>::new(buf + at);
        let size = u64::from(field!(rec, ProcessorRelationship.size).read());
        let groups = u64::from(field!(rec, ProcessorRelationship.group_count).read());
        let masks = GuestPtr::<GroupAffinity>::new(field!(rec, ProcessorRelationship.mask).addr());
        for g in 0..groups {
            if head + entry * (g + 1) > size {
                break;
            }
            n += field!(masks.add(g as usize), GroupAffinity.mask).read().count_ones();
        }
        if size == 0 {
            break;
        }
        at += size;
    }
    n
}

/// `unsigned int _Thrd_hardware_concurrency(void)`: the logical processors
/// of every processor package, from `GetLogicalProcessorInformationEx`; 0
/// if it fails or there is no memory for its answer.
#[cfg_attr(not(target_arch = "x86"), unsafe(no_mangle))]
pub extern "C" fn _Thrd_hardware_concurrency() -> u32 {
    let mut local = [0u64; 32];
    let mut len = size_of_val(&local) as u32;
    if imports::GetLogicalProcessorInformationEx(RELATION_PROCESSOR_PACKAGE, addr_of(&mut local), addr_of(&mut len))
        != 0
    {
        return count_processors(addr_of(&mut local), u64::from(len));
    }
    loop {
        if imports::RtlGetLastWin32Error() != ERROR_INSUFFICIENT_BUFFER {
            return 0;
        }
        let buf = wide(imports::malloc(u64::from(len)));
        if buf == 0 {
            return 0;
        }
        if imports::GetLogicalProcessorInformationEx(RELATION_PROCESSOR_PACKAGE, buf, addr_of(&mut len)) != 0 {
            let n = count_processors(buf, u64::from(len));
            imports::free(buf);
            return n;
        }
        imports::free(buf);
    }
}
