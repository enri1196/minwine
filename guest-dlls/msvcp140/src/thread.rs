//! The thread helpers of `xthreads.h` (D169): `_Thrd_join`, `_Thrd_id`,
//! `_Mtx_lock`, `_Mtx_unlock` and `_Cnd_do_broadcast_at_thread_exit`, over
//! the `_Thrd_t` and `_Mtx_internal_imp_t` layouts of
//! `__msvc_threads_core.hpp`; and (D773) the in-place mutex and condition
//! variable functions, `_Thrd_detach`/`_sleep`/`_yield`, and the clocks
//! of `xtimec.h` that a third-party SDK's and a third-party library's DLLs import.

use core::ffi::c_void;
use core::sync::atomic::{AtomicU32, Ordering};

use guest_common::field;
use guest_common::ptr::teb_read_u32;
use guest_common::sync::SpinLock;
use nt_types::abi::{GroupAffinity, ProcessorRelationship, Teb, ThreadBasicInformation};

use crate::alloc::{self, HeapBlock};
use crate::imports;
use crate::layout::{
    Cnd, ConditionVariable, CsStorage, InitOnce, Mtx, Obj, RunOnce, SrwLock, Thrd, ThreadStart, Timespec64,
};
use crate::ptr::{Function, GuestPtr};

/// `_Thrd_result`.
const SUCCESS: i32 = 0;
const NOMEM: i32 = 1;
const TIMEDOUT: i32 = 2;
const BUSY: i32 = 3;
const ERROR: i32 = 4;
/// `_Mtx_recursive`.
const RECURSIVE: i32 = 0x100;
/// `_Mtx_internal_imp_t::_Thread_id` of a mutex that no thread has.
const NO_THREAD: u32 = u32::MAX;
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
pub extern "C" fn _Thrd_join(thr: GuestPtr<Thrd>, res: GuestPtr<u32>) -> i32 {
    let handle = field!(thr, Thrd.hnd).read();
    if imports::NtWaitForSingleObject(handle, 0, GuestPtr::null()) != 0 {
        return ERROR;
    }
    if !res.is_null() {
        let mut tbi = ThreadBasicInformation::default();
        let len = size_of::<ThreadBasicInformation>() as u32;
        let info = GuestPtr::of(&mut tbi);
        if imports::NtQueryInformationThread(handle, THREAD_BASIC_INFORMATION, info, len, GuestPtr::null()) != 0 {
            return ERROR;
        }
        res.write(tbi.exit_status);
    }
    imports::NtClose(handle);
    SUCCESS
}

/// A `_Mtx_t`. Its lock, the storage's SRW lock, guards the count. The owner
/// is also read by threads that do not have the lock, to compare it with
/// themselves, so every access to it is atomic (D1349).
impl Obj<Mtx> {
    /// The SRW lock in the mutex's critical-section storage.
    fn srw(self) -> GuestPtr<SrwLock> {
        field!(field!(*self, Mtx.cs), CsStorage.srw_lock)
    }

    /// Has the calling thread locked it?
    fn is_mine(self) -> bool {
        field!(*self, Mtx.thread_id).load_relaxed() == _Thrd_id()
    }

    /// The calling thread just took the SRW lock: it has the mutex once.
    fn own(self) {
        field!(*self, Mtx.thread_id).store_relaxed(_Thrd_id());
        field!(*self, Mtx.count).write(1);
    }

    /// The owner locks it again: one more level of a recursive mutex, and
    /// `_Busy` for a plain one.
    fn lock_again(self) -> i32 {
        if field!(*self, Mtx.type_).read() & RECURSIVE == 0 {
            return BUSY;
        }
        let count = field!(*self, Mtx.count);
        count.write(count.read().wrapping_add(1));
        SUCCESS
    }

    /// The owner takes one level back; the last releases the lock.
    fn unlock(self) {
        let count = field!(*self, Mtx.count).read().wrapping_sub(1);
        field!(*self, Mtx.count).write(count);
        if count == 0 {
            field!(*self, Mtx.thread_id).store_relaxed(NO_THREAD);
            imports::RtlReleaseSRWLockExclusive(self.srw());
        }
    }
}

/// `_Thrd_result _Mtx_lock(_Mtx_t)`: the owner of a recursive mutex
/// counts one more level; the owner of a plain one gets `_Busy`, which the
/// inlined `lock()` reports as `resource_deadlock_would_occur`.
#[cfg_attr(not(target_arch = "x86"), unsafe(no_mangle))]
pub extern "C" fn _Mtx_lock(m: Obj<Mtx>) -> i32 {
    if m.is_mine() {
        return m.lock_again();
    }
    imports::RtlAcquireSRWLockExclusive(m.srw());
    m.own();
    SUCCESS
}

/// `_Thrd_result _Mtx_unlock(_Mtx_t)`: one level less; the last releases
/// the lock. It always succeeds (`xthreads.h`).
#[cfg_attr(not(target_arch = "x86"), unsafe(no_mangle))]
pub extern "C" fn _Mtx_unlock(m: Obj<Mtx>) -> i32 {
    m.unlock();
    SUCCESS
}

/// `void _Cnd_do_broadcast_at_thread_exit(void)`: for each registration
/// of the calling thread (D906, `_Cnd_register_at_thread_exit`), set its
/// flag to 1, unlock its mutex and broadcast its condition variable, then
/// forget it. The table's lock is not held for that: the registration is
/// taken out first (D1349).
#[cfg_attr(not(target_arch = "x86"), unsafe(no_mangle))]
pub extern "C" fn _Cnd_do_broadcast_at_thread_exit() {
    let me = _Thrd_id();
    while let Some(r) = AT_EXIT.with(|table| table.iter_mut().find_map(|e| e.take_if(|r| r.thread == me))) {
        if !r.flag.is_null() {
            r.flag.write(1);
        }
        r.mutex.unlock();
        r.cond.wake_all();
    }
}

// ------------------------------------------------------------ D773

/// `void _Mtx_init_in_situ(_Mtx_t mtx, int type)`: the mutex built in the
/// caller's storage (`std::mutex`'s constructor): a free SRW lock, no
/// owner, the type kept.
#[cfg_attr(not(target_arch = "x86"), unsafe(no_mangle))]
pub extern "C" fn _Mtx_init_in_situ(m: Obj<Mtx>, type_: i32) {
    field!(field!(*m, Mtx.cs), CsStorage.unused).write(0);
    field!(field!(*m, Mtx.cs), CsStorage.srw_lock).write(SrwLock::FREE);
    field!(*m, Mtx.thread_id).store_relaxed(NO_THREAD);
    field!(*m, Mtx.type_).write(type_);
    field!(*m, Mtx.count).write(0);
}

/// `void _Mtx_destroy_in_situ(_Mtx_t mtx)`: an SRW lock holds nothing to
/// free.
#[cfg_attr(not(target_arch = "x86"), unsafe(no_mangle))]
pub extern "C" fn _Mtx_destroy_in_situ(_m: Obj<Mtx>) {}

/// `int _Mtx_current_owns(_Mtx_t mtx)`: the calling thread holds it.
#[cfg_attr(not(target_arch = "x86"), unsafe(no_mangle))]
pub extern "C" fn _Mtx_current_owns(m: Obj<Mtx>) -> i32 {
    i32::from(m.is_mine() && field!(*m, Mtx.count).read() != 0)
}

/// `_Thrd_result _Mtx_trylock(_Mtx_t mtx)`: as `_Mtx_lock`, but a lock
/// another thread holds is `_Busy` at once.
#[cfg_attr(not(target_arch = "x86"), unsafe(no_mangle))]
pub extern "C" fn _Mtx_trylock(m: Obj<Mtx>) -> i32 {
    if m.is_mine() {
        return m.lock_again();
    }
    if imports::RtlTryAcquireSRWLockExclusive(m.srw()) == 0 {
        return BUSY;
    }
    m.own();
    SUCCESS
}

/// A `_Cnd_t`.
impl Obj<Cnd> {
    fn cv(self) -> GuestPtr<ConditionVariable> {
        field!(*self, Cnd.cv)
    }

    fn wake_all(self) {
        imports::RtlWakeAllConditionVariable(self.cv());
    }

    /// Wait, releasing `m` (which the caller holds once) for the wait: the
    /// mutex's owner is cleared before and restored after, as the STL's
    /// `_Mtx_clear_owner`/`_Mtx_reset_owner` do. `timeout` is a relative
    /// time (100 ns units, negative); without one the wait has no end.
    fn wait(self, m: Obj<Mtx>, timeout: Option<i64>) -> u32 {
        field!(*m, Mtx.thread_id).store_relaxed(NO_THREAD);
        field!(*m, Mtx.count).write(0);
        let mut timeout = timeout;
        let at = timeout.as_mut().map_or(GuestPtr::null(), GuestPtr::of);
        let status = imports::RtlSleepConditionVariableSRW(self.cv(), m.srw(), at, 0);
        m.own();
        status
    }
}

/// `void _Cnd_init_in_situ(_Cnd_t cond)`: a condition variable built in
/// the caller's storage, with no waiter.
#[cfg_attr(not(target_arch = "x86"), unsafe(no_mangle))]
pub extern "C" fn _Cnd_init_in_situ(c: Obj<Cnd>) {
    field!(*c, Cnd.unused).write(0);
    field!(*c, Cnd.cv).write(ConditionVariable::FREE);
}

/// `void _Cnd_destroy_in_situ(_Cnd_t cond)`: nothing to free.
#[cfg_attr(not(target_arch = "x86"), unsafe(no_mangle))]
pub extern "C" fn _Cnd_destroy_in_situ(_c: Obj<Cnd>) {}

/// `_Thrd_result _Cnd_wait(_Cnd_t cond, _Mtx_t mtx)`.
#[cfg_attr(not(target_arch = "x86"), unsafe(no_mangle))]
pub extern "C" fn _Cnd_wait(c: Obj<Cnd>, m: Obj<Mtx>) -> i32 {
    c.wait(m, None);
    SUCCESS
}

/// 100 ns intervals from 1601 to 1970 (`_Epoch` of `xtime.cpp`).
const EPOCH: i64 = 0x019D_B1DE_D53E_8000;

/// Now, as `_timespec64`'s count of 100 ns units since 1970 UTC.
fn now_ticks() -> i64 {
    imports::RtlGetSystemTimePrecise() - EPOCH
}

/// `xt`'s time in 100 ns units since 1970, saturated.
fn ticks_of(xt: GuestPtr<Timespec64>) -> i64 {
    let (sec, nsec) = (field!(xt, Timespec64.tv_sec).read(), field!(xt, Timespec64.tv_nsec).read());
    sec.saturating_mul(10_000_000).saturating_add(i64::from(nsec) / 100)
}

/// `_Thrd_result _Cnd_timedwait(_Cnd_t cond, _Mtx_t mtx, const
/// _timespec64 *target)`: wait until `target` (UTC, since 1970) at the
/// latest; `_Timedout` once it has passed.
#[cfg_attr(not(target_arch = "x86"), unsafe(no_mangle))]
pub extern "C" fn _Cnd_timedwait(c: Obj<Cnd>, m: Obj<Mtx>, target: GuestPtr<Timespec64>) -> i32 {
    const STATUS_TIMEOUT: u32 = 0x102;
    let left = ticks_of(target).saturating_sub(now_ticks()).max(0);
    if c.wait(m, Some(-left)) == STATUS_TIMEOUT {
        return TIMEDOUT;
    }
    SUCCESS
}

/// `_Thrd_result _Cnd_signal(_Cnd_t cond)`.
#[cfg_attr(not(target_arch = "x86"), unsafe(no_mangle))]
pub extern "C" fn _Cnd_signal(c: Obj<Cnd>) -> i32 {
    imports::RtlWakeConditionVariable(c.cv());
    SUCCESS
}

/// `_Thrd_result _Cnd_broadcast(_Cnd_t cond)`.
#[cfg_attr(not(target_arch = "x86"), unsafe(no_mangle))]
pub extern "C" fn _Cnd_broadcast(c: Obj<Cnd>) -> i32 {
    c.wake_all();
    SUCCESS
}

/// `_Thrd_result _Thrd_detach(_Thrd_t thr)`: close the thread's handle;
/// `_Error` if that fails. The 16-byte `_Thrd_t` arrives by reference.
#[cfg_attr(not(target_arch = "x86"), unsafe(no_mangle))]
pub extern "C" fn _Thrd_detach(thr: GuestPtr<Thrd>) -> i32 {
    if imports::NtClose(field!(thr, Thrd.hnd).read()) == 0 { SUCCESS } else { ERROR }
}

/// `void _Thrd_sleep(const _timespec64 *xt)`: sleep until `xt` (UTC, since
/// 1970) has passed.
#[cfg_attr(not(target_arch = "x86"), unsafe(no_mangle))]
pub extern "C" fn _Thrd_sleep(xt: GuestPtr<Timespec64>) {
    let target = ticks_of(xt);
    loop {
        let left = target.saturating_sub(now_ticks());
        if left <= 0 {
            return;
        }
        let mut relative = -left;
        imports::NtDelayExecution(0, GuestPtr::of(&mut relative));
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
    imports::RtlQueryPerformanceCounter(GuestPtr::of(&mut v));
    v
}

/// `long long _Query_perf_frequency(void)`: `QueryPerformanceFrequency`.
#[cfg_attr(not(target_arch = "x86"), unsafe(no_mangle))]
pub extern "C" fn _Query_perf_frequency() -> i64 {
    let mut v = 0i64;
    imports::RtlQueryPerformanceFrequency(GuestPtr::of(&mut v));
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

/// A registration of `_Cnd_register_at_thread_exit`.
#[derive(Clone, Copy)]
struct AtExit {
    thread: u32,
    cond: Obj<Cnd>,
    mutex: Obj<Mtx>,
    flag: GuestPtr<i32>,
}

static AT_EXIT: SpinLock<[Option<AtExit>; 64]> = SpinLock::new([None; 64]);

/// `void _Cnd_register_at_thread_exit(_Cnd_t cond, _Mtx_t mtx, int *p)`:
/// remember that the calling thread's exit must set `*p` to 1, unlock
/// `mtx` and broadcast `cond` (`notify_all_at_thread_exit`, the
/// `promise::set_*_at_thread_exit` family). Sixty-four registrations at
/// once at most; one more fails fast with `STATUS_NOT_IMPLEMENTED`.
#[cfg_attr(not(target_arch = "x86"), unsafe(no_mangle))]
pub extern "C" fn _Cnd_register_at_thread_exit(cond: Obj<Cnd>, mutex: Obj<Mtx>, flag: GuestPtr<i32>) {
    let new = AtExit { thread: _Thrd_id(), cond, mutex, flag };
    let kept = AT_EXIT.with(|table| table.iter_mut().find(|e| e.is_none()).map(|e| *e = Some(new)));
    if kept.is_none() {
        guest_common::rt::fail_fast(nt_types::NtStatus::NOT_IMPLEMENTED);
    }
}

/// `void _Cnd_unregister_at_thread_exit(_Mtx_t mtx)`: forget every
/// registration of `mtx`, whichever thread made it.
#[cfg_attr(not(target_arch = "x86"), unsafe(no_mangle))]
pub extern "C" fn _Cnd_unregister_at_thread_exit(m: Obj<Mtx>) {
    AT_EXIT.with(|table| {
        for e in table {
            e.take_if(|r| r.mutex == m);
        }
    });
}

/// `int _Execute_once(once_flag &flag, int (__stdcall *callback)(void *,
/// void *, void **), void *pv)`: `InitOnceExecuteOnce(&flag._Opaque,
/// callback, pv, NULL)`, nonzero on success (the STL's `xonce.cpp`).
#[cfg_attr(
    not(target_arch = "x86"),
    unsafe(export_name = "?_Execute_once@std@@YAHAEAUonce_flag@1@P6AHPEAX1PEAPEAX@Z1@Z")
)]
pub extern "C" fn execute_once(flag: GuestPtr<RunOnce>, callback: Function<InitOnce>, pv: GuestPtr<c_void>) -> i32 {
    i32::from(imports::RtlRunOnceExecuteOnce(flag, callback, pv, GuestPtr::null()) == 0)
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
pub extern "C" fn _Mtx_init(out: GuestPtr<Obj<Mtx>>, type_: i32) -> i32 {
    out.write(Obj::null());
    let Some(m) = alloc::zeroed_object::<Mtx>() else { return NOMEM };
    _Mtx_init_in_situ(m, type_);
    out.write(m);
    SUCCESS
}

/// `void _Mtx_destroy(_Mtx_t mtx)`: free a mutex `_Mtx_init` made; null is
/// nothing to do.
#[cfg_attr(not(target_arch = "x86"), unsafe(no_mangle))]
pub extern "C" fn _Mtx_destroy(m: Obj<Mtx>) {
    if !m.is_null() {
        _Mtx_destroy_in_situ(m);
        alloc::free(*m);
    }
}

/// `_Thrd_result _Cnd_init(_Cnd_t *cond)`: a zeroed heap condition
/// variable, built in place, into `*cond` (null first); `_Nomem` without
/// memory.
#[cfg_attr(not(target_arch = "x86"), unsafe(no_mangle))]
pub extern "C" fn _Cnd_init(out: GuestPtr<Obj<Cnd>>) -> i32 {
    out.write(Obj::null());
    let Some(c) = alloc::zeroed_object::<Cnd>() else { return NOMEM };
    _Cnd_init_in_situ(c);
    out.write(c);
    SUCCESS
}

/// `void _Cnd_destroy(_Cnd_t cond)`: free a condition variable `_Cnd_init`
/// made; null is nothing to do.
#[cfg_attr(not(target_arch = "x86"), unsafe(no_mangle))]
pub extern "C" fn _Cnd_destroy(c: Obj<Cnd>) {
    alloc::free(*c);
}

/// `_Thrd_result _Thrd_start(_Thrd_t *thr, unsigned (__stdcall *func)(void
/// *), void *arg)`: ucrtbase's `_beginthreadex(NULL, 0, func, arg, 0,
/// &thr->_Id)`, its handle into `thr->_Hnd`; `_Error` if there is none.
#[cfg_attr(not(target_arch = "x86"), unsafe(no_mangle))]
pub extern "C" fn _Thrd_start(thr: GuestPtr<Thrd>, func: Function<ThreadStart>, arg: GuestPtr<c_void>) -> i32 {
    let hnd = imports::_beginthreadex(GuestPtr::null(), 0, func, arg, 0, field!(thr, Thrd.id));
    field!(thr, Thrd.hnd).write(hnd);
    if hnd.is_null() { ERROR } else { SUCCESS }
}

/// `RelationProcessorPackage`.
const RELATION_PROCESSOR_PACKAGE: u32 = 3;
/// `ERROR_INSUFFICIENT_BUFFER`.
const ERROR_INSUFFICIENT_BUFFER: u32 = 122;

/// The logical processors the `SYSTEM_LOGICAL_PROCESSOR_INFORMATION_EX`
/// records in the `len` bytes at `buf` name: the bits of every group mask of
/// every package (`PROCESSOR_RELATIONSHIP`, whose `GROUP_AFFINITY` array
/// starts at its first mask and holds `GroupCount` entries within `Size`).
fn count_processors(buf: GuestPtr<u8>, len: u32) -> u32 {
    let head = core::mem::offset_of!(ProcessorRelationship, mask);
    let entry = size_of::<GroupAffinity>();
    let mut n = 0u32;
    let mut at = 0usize;
    while at + head <= len as usize {
        let rec = buf.add(at).cast::<ProcessorRelationship>();
        let size = field!(rec, ProcessorRelationship.size).read() as usize;
        let groups = usize::from(field!(rec, ProcessorRelationship.group_count).read());
        let masks = field!(rec, ProcessorRelationship.mask).cast::<GroupAffinity>();
        for g in 0..groups {
            if head + entry * (g + 1) > size {
                break;
            }
            n += field!(masks.add(g), GroupAffinity.mask).read().count_ones();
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
    /// The packages' records into the `len` bytes at `buf`; the processors
    /// they name, or `None` with the length they need in `len`.
    fn query(buf: GuestPtr<u8>, len: &mut u32) -> Option<u32> {
        let done = imports::GetLogicalProcessorInformationEx(RELATION_PROCESSOR_PACKAGE, buf.cast(), GuestPtr::of(len));
        (done != 0).then(|| count_processors(buf, *len))
    }

    let mut local = [0u64; 32];
    let mut len = size_of_val(&local) as u32;
    if let Some(n) = query(GuestPtr::of(&mut local).cast(), &mut len) {
        return n;
    }
    loop {
        if imports::RtlGetLastWin32Error() != ERROR_INSUFFICIENT_BUFFER {
            return 0;
        }
        let Some(buf) = HeapBlock::new(u64::from(len)) else { return 0 };
        if let Some(n) = query(GuestPtr::new(buf.addr()), &mut len) {
            return n;
        }
    }
}
