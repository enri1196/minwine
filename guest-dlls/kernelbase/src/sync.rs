//! Synchronization (M6): events, mutexes and semaphores (named ones in the
//! session's namespace, D75), waitable timers (M9 Task 08, D253), waits,
//! sleeping, condition variables, one-time initialization, address waits
//! and barriers. The SRW locks, the wakes and the SLists are forwarders to
//! ntdll (`exports.def`), as on Windows.

use guest_common::fastsync;
use guest_common::ptr::{self, GuestPtr, addr_of};
use nt_types::NtStatus;
use nt_types::sync::{event, mutant, semaphore, timer};

use crate::base::{self, BuffPtr, FALSE, OBJ_INHERIT, ObjectAttributes, TRUE, UnicodeString, Wide, err};
use crate::imports::{self, HeapBlock};
use nt_types::{Ptr, SPtr};

/// `INFINITE`.
pub const INFINITE: u32 = u32::MAX;
/// Wait results.
pub const WAIT_TIMEOUT: u32 = 258;
pub const WAIT_IO_COMPLETION: u32 = 0xC0;
pub const WAIT_FAILED: u32 = u32::MAX;
const ERROR_TIMEOUT: u32 = 1460;
const ERROR_GEN_FAILURE: u32 = 31;

/// `OBJ_OPENIF`.
const OBJ_OPENIF: u32 = 0x80;

/// An NT timeout for `ms` milliseconds: the `LARGE_INTEGER` in `li`, or
/// NULL for `INFINITE`.
pub(crate) fn timeout(ms: u32, li: &mut i64) -> u64 {
    if ms == INFINITE {
        return 0;
    }
    *li = -(ms as i64) * 10_000;
    addr_of(li)
}

/// A wait's status as the Win32 result: the index, `WAIT_ABANDONED_0 +
/// i`, `WAIT_TIMEOUT`, or `WAIT_FAILED` with the last error set.
fn wait_result(s: u32) -> u32 {
    match s {
        0..=0x3F | 0x80..=0xBF | WAIT_TIMEOUT | WAIT_IO_COMPLETION => s,
        _ => {
            base::nt_error(s);
            WAIT_FAILED
        }
    }
}

/// The handle a wait or `SignalObjectAndWait` uses: the std pseudo-handles
/// (`STD_INPUT_HANDLE` and friends, as `DWORD`s) stand for the std handles.
fn real_handle(h: u64) -> u64 {
    match h as u32 {
        v @ 0xFFFF_FFF4..=0xFFFF_FFF6 if h >> 32 == 0 || h >> 32 == 0xFFFF_FFFF => {
            base::std_handle_slot(v).map_or(h, |slot| nt_types::wide(slot.read()))
        }
        _ => h,
    }
}

// ------------------------------------------------------------ names

/// `\BaseNamedObjects\` and the session's directory (D75).
const GLOBAL: &str = "\\BaseNamedObjects\\";
const SESSION: &str = "\\Sessions\\1\\BaseNamedObjects\\";

/// A named object's NT name, on the process heap.
struct ObjectName {
    /// Holds the name `us` points at.
    _block: HeapBlock,
    us: UnicodeString,
    /// The private namespace it is in (D1300), or 0.
    root: u64,
}

/// Does the UTF-16 string at `s` start with the ASCII `prefix`, in exactly
/// that case? `LOCAL\x` is not `Local\x` on Windows (D536).
fn has_prefix(s: u64, n: usize, prefix: &str) -> bool {
    prefix.len() <= n && prefix.bytes().enumerate().all(|(i, b)| GuestPtr::<u16>::new(s).add(i).read() == b as u16)
}

impl ObjectName {
    /// The NT name for the Win32 name at `name` (`Global\x`, `Local\x` or
    /// `x`, or `alias\x` for a private namespace's alias, D1300); `None` for
    /// no name. `Err` is a Win32 error.
    fn new(name: u64) -> Result<Option<ObjectName>, u32> {
        if name == 0 {
            return Ok(None);
        }
        let n = ptr::wcslen(name);
        if n == 0 {
            return Ok(None);
        }
        let (dir, skip, root) = if has_prefix(name, n, "Global\\") {
            (GLOBAL, 7, 0)
        } else if has_prefix(name, n, "Local\\") {
            (SESSION, 6, 0)
        } else if let Some((root, skip)) = crate::namespace::root_of(name, n) {
            ("", skip, root)
        } else {
            (SESSION, 0, 0)
        };
        let units = dir.len() + n - skip;
        if units > 0x7FFE {
            return Err(err::FILENAME_EXCED_RANGE);
        }
        let block = HeapBlock::new(2 * units as u64).ok_or(err::NOT_ENOUGH_MEMORY)?;
        for (i, b) in dir.bytes().enumerate() {
            GuestPtr::<u16>::new(block.addr()).add(i).write(b as u16);
        }
        ptr::copy(block.addr() + 2 * dir.len() as u64, name + 2 * skip as u64, 2 * (n - skip) as u64);
        let us = UnicodeString::counted(BuffPtr::new(block.addr()), units);
        Ok(Some(ObjectName { _block: block, us, root }))
    }
}

/// Create or open a named object (`create` gets the object attributes):
/// the handle, with the last error `ERROR_ALREADY_EXISTS` if the name
/// existed, or NULL with the error set.
pub(crate) fn create_named(name: u64, attributes: u32, create: impl FnOnce(u64, u64) -> u32) -> u64 {
    let mut n = match ObjectName::new(name) {
        Ok(n) => n,
        Err(e) => {
            base::set_error(e);
            return 0;
        }
    };
    let mut h = 0u64;
    let s = match n.as_mut() {
        Some(n) => {
            // Case-sensitive, as on Windows (D536).
            let mut oa = ObjectAttributes::new(addr_of(&mut n.us), attributes | OBJ_OPENIF);
            oa.root_directory = nt_types::narrow(n.root);
            create(addr_of(&mut h), addr_of(&mut oa))
        }
        None if attributes != 0 => {
            let mut empty = UnicodeString::default();
            let mut oa = ObjectAttributes::new(addr_of(&mut empty), attributes);
            oa.object_name = 0;
            create(addr_of(&mut h), addr_of(&mut oa))
        }
        None => create(addr_of(&mut h), 0),
    };
    if s == NtStatus::OBJECT_NAME_EXISTS.to_raw() {
        base::set_error(err::ALREADY_EXISTS);
        return h;
    }
    if s != 0 {
        base::nt_error(s);
        return 0;
    }
    base::set_error(err::SUCCESS);
    h
}

/// Open a named object.
pub(crate) fn open_named(name: u64, inherit_handle: u32, open: impl FnOnce(u64, u64) -> u32) -> u64 {
    if name == 0 {
        base::set_error(err::INVALID_PARAMETER);
        return 0;
    }
    let mut n = match ObjectName::new(name) {
        Ok(Some(n)) => n,
        Ok(None) => {
            base::set_error(err::INVALID_NAME);
            return 0;
        }
        Err(e) => {
            base::set_error(e);
            return 0;
        }
    };
    // Case-sensitive, as on Windows (D536).
    let attributes = if inherit_handle != 0 { OBJ_INHERIT } else { 0 };
    let mut oa = ObjectAttributes::new(addr_of(&mut n.us), attributes);
    oa.root_directory = nt_types::narrow(n.root);
    let mut h = 0u64;
    let s = open(addr_of(&mut h), addr_of(&mut oa));
    if s != 0 {
        base::nt_error(s);
        return 0;
    }
    h
}

/// Run `f` on the UTF-16 copy of the ANSI name at `name` (NULL stays
/// NULL).
pub(crate) fn with_wide(name: u64, f: impl FnOnce(u64) -> u64) -> u64 {
    match Wide::from_ansi(name) {
        Some(w) => f(w.ptr()),
        None => {
            base::set_error(err::NOT_ENOUGH_MEMORY);
            0
        }
    }
}

// ------------------------------------------------------------ events

/// `CREATE_EVENT_MANUAL_RESET`, `CREATE_EVENT_INITIAL_SET`.
const CREATE_EVENT_MANUAL_RESET: u32 = 1;
const CREATE_EVENT_INITIAL_SET: u32 = 2;

/// `HANDLE CreateEventExW(LPSECURITY_ATTRIBUTES lpEventAttributes, LPCWSTR lpName,
/// DWORD dwFlags, DWORD dwDesiredAccess)`
#[unsafe(no_mangle)]
pub extern "system" fn CreateEventExW(sa: Ptr, name: Ptr, flags: u32, access: u32) -> u64 {
    let sa = nt_types::wide(sa);
    let name = nt_types::wide(name);
    if flags & !(CREATE_EVENT_MANUAL_RESET | CREATE_EVENT_INITIAL_SET) != 0 {
        base::set_error(err::INVALID_PARAMETER);
        return 0;
    }
    let ty = if flags & CREATE_EVENT_MANUAL_RESET != 0 { event::NOTIFICATION } else { event::SYNCHRONIZATION };
    let initial = (flags & CREATE_EVENT_INITIAL_SET != 0) as u8;
    create_named(name, base::inherit(sa), |h, oa| imports::NtCreateEvent(h, access, oa, ty, initial))
}

/// `HANDLE CreateEventExA(LPSECURITY_ATTRIBUTES lpEventAttributes, LPCSTR lpName,
/// DWORD dwFlags, DWORD dwDesiredAccess)`
#[unsafe(no_mangle)]
pub extern "system" fn CreateEventExA(sa: Ptr, name: Ptr, flags: u32, access: u32) -> u64 {
    let sa = nt_types::wide(sa);
    let name = nt_types::wide(name);
    with_wide(name, |w| CreateEventExW(nt_types::narrow(sa), nt_types::narrow(w), flags, access))
}

fn event_flags(manual: u32, initial: u32) -> u32 {
    (if manual != 0 { CREATE_EVENT_MANUAL_RESET } else { 0 }) | if initial != 0 { CREATE_EVENT_INITIAL_SET } else { 0 }
}

/// `HANDLE CreateEventW(LPSECURITY_ATTRIBUTES lpEventAttributes, BOOL bManualReset,
/// BOOL bInitialState, LPCWSTR lpName)`
#[unsafe(no_mangle)]
pub extern "system" fn CreateEventW(sa: Ptr, manual: u32, initial: u32, name: Ptr) -> u64 {
    let sa = nt_types::wide(sa);
    let name = nt_types::wide(name);
    CreateEventExW(nt_types::narrow(sa), nt_types::narrow(name), event_flags(manual, initial), event::ALL_ACCESS)
}

/// `HANDLE CreateEventA(LPSECURITY_ATTRIBUTES lpEventAttributes, BOOL bManualReset,
/// BOOL bInitialState, LPCSTR lpName)`
#[unsafe(no_mangle)]
pub extern "system" fn CreateEventA(sa: Ptr, manual: u32, initial: u32, name: Ptr) -> u64 {
    let sa = nt_types::wide(sa);
    let name = nt_types::wide(name);
    CreateEventExA(nt_types::narrow(sa), nt_types::narrow(name), event_flags(manual, initial), event::ALL_ACCESS)
}

/// `HANDLE OpenEventW(DWORD dwDesiredAccess, BOOL bInheritHandle, LPCWSTR lpName)`
#[unsafe(no_mangle)]
pub extern "system" fn OpenEventW(access: u32, inherit_handle: u32, name: Ptr) -> u64 {
    let name = nt_types::wide(name);
    open_named(name, inherit_handle, |h, oa| imports::NtOpenEvent(h, access, oa))
}

/// `HANDLE OpenEventA(DWORD dwDesiredAccess, BOOL bInheritHandle, LPCSTR lpName)`
#[unsafe(no_mangle)]
pub extern "system" fn OpenEventA(access: u32, inherit_handle: u32, name: Ptr) -> u64 {
    let name = nt_types::wide(name);
    if name == 0 {
        base::set_error(err::INVALID_PARAMETER);
        return 0;
    }
    with_wide(name, |w| OpenEventW(access, inherit_handle, nt_types::narrow(w)))
}

/// `BOOL SetEvent(HANDLE hEvent)`
#[unsafe(no_mangle)]
pub extern "system" fn SetEvent(h: SPtr) -> u32 {
    let h = nt_types::wide_s(h);
    // A fast event nobody waits for: one CAS, no gateway call (D421).
    if fastsync::set_event(h).is_some() {
        return TRUE;
    }
    base::bool_of(imports::NtSetEvent(h, 0))
}

/// `BOOL ResetEvent(HANDLE hEvent)`
#[unsafe(no_mangle)]
pub extern "system" fn ResetEvent(h: SPtr) -> u32 {
    let h = nt_types::wide_s(h);
    if fastsync::reset_event(h).is_some() {
        return TRUE;
    }
    base::bool_of(imports::NtResetEvent(h, 0))
}

/// `BOOL PulseEvent(HANDLE hEvent)`
#[unsafe(no_mangle)]
pub extern "system" fn PulseEvent(h: SPtr) -> u32 {
    let h = nt_types::wide_s(h);
    base::bool_of(imports::NtPulseEvent(h, 0))
}

// ------------------------------------------------------------ waitable timers

/// `CREATE_WAITABLE_TIMER_MANUAL_RESET`, `CREATE_WAITABLE_TIMER_HIGH_RESOLUTION`.
const CREATE_WAITABLE_TIMER_MANUAL_RESET: u32 = 1;
const CREATE_WAITABLE_TIMER_HIGH_RESOLUTION: u32 = 2;

/// `HANDLE CreateWaitableTimerExW(LPSECURITY_ATTRIBUTES lpTimerAttributes,
/// LPCWSTR lpTimerName, DWORD dwFlags, DWORD dwDesiredAccess)`: a manual-reset
/// timer is a notification timer, else a synchronization timer (D253).
/// `CREATE_WAITABLE_TIMER_HIGH_RESOLUTION` makes an unnamed timer an
/// `IRTimer` through `NtCreateTimer2`, as Windows does (Task 08 follow-up
/// timer probe run r1, t2-high-resolution-type; D345); a named one stays a
/// timer (not observed). Every timer here has the host timer's resolution.
#[unsafe(no_mangle)]
pub extern "system" fn CreateWaitableTimerExW(sa: Ptr, name: Ptr, flags: u32, access: u32) -> u64 {
    let sa = nt_types::wide(sa);
    let name = nt_types::wide(name);
    if flags & !(CREATE_WAITABLE_TIMER_MANUAL_RESET | CREATE_WAITABLE_TIMER_HIGH_RESOLUTION) != 0 {
        base::set_error(err::INVALID_PARAMETER);
        return 0;
    }
    let manual = flags & CREATE_WAITABLE_TIMER_MANUAL_RESET != 0;
    if flags & CREATE_WAITABLE_TIMER_HIGH_RESOLUTION != 0 && name == 0 {
        // NtCreateTimer2's attributes: high resolution, bit 31 for manual reset.
        let attributes = 4 | if manual { 0x8000_0000 } else { 0 };
        return create_named(0, base::inherit(sa), |h, oa| imports::NtCreateTimer2(h, 0, oa, attributes, access));
    }
    let ty = if manual { timer::NOTIFICATION } else { timer::SYNCHRONIZATION };
    create_named(name, base::inherit(sa), |h, oa| imports::NtCreateTimer(h, access, oa, ty))
}

/// `HANDLE CreateWaitableTimerW(LPSECURITY_ATTRIBUTES lpTimerAttributes,
/// BOOL bManualReset, LPCWSTR lpTimerName)`
#[unsafe(no_mangle)]
pub extern "system" fn CreateWaitableTimerW(sa: Ptr, manual: u32, name: Ptr) -> u64 {
    let sa = nt_types::wide(sa);
    let name = nt_types::wide(name);
    let flags = if manual != 0 { CREATE_WAITABLE_TIMER_MANUAL_RESET } else { 0 };
    CreateWaitableTimerExW(nt_types::narrow(sa), nt_types::narrow(name), flags, timer::ALL_ACCESS)
}

/// `HANDLE OpenWaitableTimerW(DWORD dwDesiredAccess, BOOL bInheritHandle,
/// LPCWSTR lpTimerName)`
#[unsafe(no_mangle)]
pub extern "system" fn OpenWaitableTimerW(access: u32, inherit_handle: u32, name: Ptr) -> u64 {
    let name = nt_types::wide(name);
    open_named(name, inherit_handle, |h, oa| imports::NtOpenTimer(h, access, oa))
}

/// `NtSetTimer`'s status as `SetWaitableTimer`'s result: an ignored resume
/// still sets the timer, with the last error `ERROR_NOT_SUPPORTED`, as the
/// documentation of `fResume` says (D253).
fn set_timer_result(s: u32) -> u32 {
    if s == NtStatus::TIMER_RESUME_IGNORED.to_raw() {
        base::set_error(err::NOT_SUPPORTED);
        return TRUE;
    }
    base::bool_of(s)
}

/// `BOOL SetWaitableTimer(HANDLE hTimer, const LARGE_INTEGER *lpDueTime,
/// LONG lPeriod, PTIMERAPCROUTINE pfnCompletionRoutine, LPVOID
/// lpArgToCompletionRoutine, BOOL fResume)`: the completion routine is
/// `NtSetTimer`'s APC routine (the same arguments), run on this thread at its
/// next alertable wait.
#[unsafe(no_mangle)]
pub extern "system" fn SetWaitableTimer(
    h: SPtr,
    due: Ptr,
    period: i32,
    routine: Ptr,
    argument: Ptr,
    resume: u32,
) -> u32 {
    let h = nt_types::wide_s(h);
    let due = nt_types::wide(due);
    let routine = nt_types::wide(routine);
    let argument = nt_types::wide(argument);
    set_timer_result(imports::NtSetTimer(h, due, routine, argument, (resume != 0) as u8, period, 0))
}

/// `BOOL SetWaitableTimerEx(HANDLE hTimer, const LARGE_INTEGER *lpDueTime,
/// LONG lPeriod, PTIMERAPCROUTINE pfnCompletionRoutine, LPVOID
/// lpArgToCompletionRoutine, PREASON_CONTEXT WakeContext, ULONG
/// TolerableDelay)`: `SetWaitableTimer` without a resume. The wake context
/// (a reason to wake the system) and the tolerable delay (coalescing) are
/// accepted and ignored: minwine never wakes the host, and fires every timer
/// at its due time (D253).
#[unsafe(no_mangle)]
pub extern "system" fn SetWaitableTimerEx(
    h: SPtr,
    due: Ptr,
    period: i32,
    routine: Ptr,
    argument: Ptr,
    _wake_context: Ptr,
    _tolerable_delay: u32,
) -> u32 {
    let h = nt_types::wide_s(h);
    let due = nt_types::wide(due);
    let routine = nt_types::wide(routine);
    let argument = nt_types::wide(argument);
    let _wake_context = nt_types::wide(_wake_context);
    set_timer_result(imports::NtSetTimer(h, due, routine, argument, 0, period, 0))
}

/// `BOOL CancelWaitableTimer(HANDLE hTimer)`: the signal state stays as it is;
/// a completion routine not yet run is cancelled.
#[unsafe(no_mangle)]
pub extern "system" fn CancelWaitableTimer(h: SPtr) -> u32 {
    let h = nt_types::wide_s(h);
    base::bool_of(imports::NtCancelTimer(h, 0))
}

// ------------------------------------------------------------ mutexes

/// `CREATE_MUTEX_INITIAL_OWNER`.
const CREATE_MUTEX_INITIAL_OWNER: u32 = 1;

/// `HANDLE CreateMutexExW(LPSECURITY_ATTRIBUTES lpMutexAttributes, LPCWSTR lpName,
/// DWORD dwFlags, DWORD dwDesiredAccess)`
#[unsafe(no_mangle)]
pub extern "system" fn CreateMutexExW(sa: Ptr, name: Ptr, flags: u32, access: u32) -> u64 {
    let sa = nt_types::wide(sa);
    let name = nt_types::wide(name);
    if flags & !CREATE_MUTEX_INITIAL_OWNER != 0 {
        base::set_error(err::INVALID_PARAMETER);
        return 0;
    }
    let owner = (flags & CREATE_MUTEX_INITIAL_OWNER != 0) as u8;
    create_named(name, base::inherit(sa), |h, oa| imports::NtCreateMutant(h, access, oa, owner))
}

/// `HANDLE CreateMutexExA(LPSECURITY_ATTRIBUTES lpMutexAttributes, LPCSTR lpName,
/// DWORD dwFlags, DWORD dwDesiredAccess)`
#[unsafe(no_mangle)]
pub extern "system" fn CreateMutexExA(sa: Ptr, name: Ptr, flags: u32, access: u32) -> u64 {
    let sa = nt_types::wide(sa);
    let name = nt_types::wide(name);
    with_wide(name, |w| CreateMutexExW(nt_types::narrow(sa), nt_types::narrow(w), flags, access))
}

/// `HANDLE CreateMutexW(LPSECURITY_ATTRIBUTES lpMutexAttributes, BOOL bInitialOwner,
/// LPCWSTR lpName)`
#[unsafe(no_mangle)]
pub extern "system" fn CreateMutexW(sa: Ptr, owner: u32, name: Ptr) -> u64 {
    let sa = nt_types::wide(sa);
    let name = nt_types::wide(name);
    let flags = if owner != 0 { CREATE_MUTEX_INITIAL_OWNER } else { 0 };
    CreateMutexExW(nt_types::narrow(sa), nt_types::narrow(name), flags, mutant::ALL_ACCESS)
}

/// `HANDLE CreateMutexA(LPSECURITY_ATTRIBUTES lpMutexAttributes, BOOL bInitialOwner,
/// LPCSTR lpName)`
#[unsafe(no_mangle)]
pub extern "system" fn CreateMutexA(sa: Ptr, owner: u32, name: Ptr) -> u64 {
    let sa = nt_types::wide(sa);
    let name = nt_types::wide(name);
    with_wide(name, |w| CreateMutexW(nt_types::narrow(sa), owner, nt_types::narrow(w)))
}

/// `HANDLE OpenMutexW(DWORD dwDesiredAccess, BOOL bInheritHandle, LPCWSTR lpName)`
#[unsafe(no_mangle)]
pub extern "system" fn OpenMutexW(access: u32, inherit_handle: u32, name: Ptr) -> u64 {
    let name = nt_types::wide(name);
    open_named(name, inherit_handle, |h, oa| imports::NtOpenMutant(h, access, oa))
}

/// `HANDLE OpenMutexA(DWORD dwDesiredAccess, BOOL bInheritHandle, LPCSTR lpName)`
#[unsafe(no_mangle)]
pub extern "system" fn OpenMutexA(access: u32, inherit_handle: u32, name: Ptr) -> u64 {
    let name = nt_types::wide(name);
    if name == 0 {
        base::set_error(err::INVALID_PARAMETER);
        return 0;
    }
    with_wide(name, |w| OpenMutexW(access, inherit_handle, nt_types::narrow(w)))
}

/// `BOOL ReleaseMutex(HANDLE hMutex)`
#[unsafe(no_mangle)]
pub extern "system" fn ReleaseMutex(h: SPtr) -> u32 {
    let h = nt_types::wide_s(h);
    base::bool_of(imports::NtReleaseMutant(h, 0))
}

// ------------------------------------------------------------ semaphores

/// `HANDLE CreateSemaphoreExW(LPSECURITY_ATTRIBUTES lpSemaphoreAttributes, LONG lInitialCount,
/// LONG lMaximumCount, LPCWSTR lpName, DWORD dwFlags, DWORD dwDesiredAccess)`
#[unsafe(no_mangle)]
pub extern "system" fn CreateSemaphoreExW(
    sa: Ptr,
    initial: i32,
    maximum: i32,
    name: Ptr,
    flags: u32,
    access: u32,
) -> u64 {
    let sa = nt_types::wide(sa);
    let name = nt_types::wide(name);
    if flags != 0 {
        base::set_error(err::INVALID_PARAMETER);
        return 0;
    }
    create_named(name, base::inherit(sa), |h, oa| imports::NtCreateSemaphore(h, access, oa, initial, maximum))
}

/// `HANDLE CreateSemaphoreExA(LPSECURITY_ATTRIBUTES lpSemaphoreAttributes, LONG lInitialCount,
/// LONG lMaximumCount, LPCSTR lpName, DWORD dwFlags, DWORD dwDesiredAccess)`
#[unsafe(no_mangle)]
pub extern "system" fn CreateSemaphoreExA(
    sa: Ptr,
    initial: i32,
    maximum: i32,
    name: Ptr,
    flags: u32,
    access: u32,
) -> u64 {
    let sa = nt_types::wide(sa);
    let name = nt_types::wide(name);
    with_wide(name, |w| CreateSemaphoreExW(nt_types::narrow(sa), initial, maximum, nt_types::narrow(w), flags, access))
}

/// `HANDLE CreateSemaphoreW(LPSECURITY_ATTRIBUTES lpSemaphoreAttributes, LONG lInitialCount,
/// LONG lMaximumCount, LPCWSTR lpName)`
#[unsafe(no_mangle)]
pub extern "system" fn CreateSemaphoreW(sa: Ptr, initial: i32, maximum: i32, name: Ptr) -> u64 {
    let sa = nt_types::wide(sa);
    let name = nt_types::wide(name);
    CreateSemaphoreExW(nt_types::narrow(sa), initial, maximum, nt_types::narrow(name), 0, semaphore::ALL_ACCESS)
}

/// `HANDLE CreateSemaphoreA(LPSECURITY_ATTRIBUTES lpSemaphoreAttributes, LONG lInitialCount,
/// LONG lMaximumCount, LPCSTR lpName)`
#[unsafe(no_mangle)]
pub extern "system" fn CreateSemaphoreA(sa: Ptr, initial: i32, maximum: i32, name: Ptr) -> u64 {
    let sa = nt_types::wide(sa);
    let name = nt_types::wide(name);
    CreateSemaphoreExA(nt_types::narrow(sa), initial, maximum, nt_types::narrow(name), 0, semaphore::ALL_ACCESS)
}

/// `HANDLE OpenSemaphoreW(DWORD dwDesiredAccess, BOOL bInheritHandle, LPCWSTR lpName)`
#[unsafe(no_mangle)]
pub extern "system" fn OpenSemaphoreW(access: u32, inherit_handle: u32, name: Ptr) -> u64 {
    let name = nt_types::wide(name);
    open_named(name, inherit_handle, |h, oa| imports::NtOpenSemaphore(h, access, oa))
}

/// `HANDLE OpenSemaphoreA(DWORD dwDesiredAccess, BOOL bInheritHandle, LPCSTR lpName)`
#[unsafe(no_mangle)]
pub extern "system" fn OpenSemaphoreA(access: u32, inherit_handle: u32, name: Ptr) -> u64 {
    let name = nt_types::wide(name);
    if name == 0 {
        base::set_error(err::INVALID_PARAMETER);
        return 0;
    }
    with_wide(name, |w| OpenSemaphoreW(access, inherit_handle, nt_types::narrow(w)))
}

/// `BOOL ReleaseSemaphore(HANDLE hSemaphore, LONG lReleaseCount, LPLONG lpPreviousCount)`
#[unsafe(no_mangle)]
pub extern "system" fn ReleaseSemaphore(h: SPtr, count: i32, previous: Ptr) -> u32 {
    let h = nt_types::wide_s(h);
    let previous = nt_types::wide(previous);
    // Only without a previous-count pointer: the kernel probes one before
    // it changes anything, which the gateway does (D421).
    if previous == 0
        && let Some(r) = fastsync::release_semaphore(h, count)
    {
        return base::bool_of(r.map_or_else(NtStatus::to_raw, |_| 0));
    }
    base::bool_of(imports::NtReleaseSemaphore(h, count, previous))
}

// ------------------------------------------------------------ waits

/// `DWORD WaitForSingleObjectEx(HANDLE hHandle, DWORD dwMilliseconds, BOOL bAlertable)`
#[unsafe(no_mangle)]
pub extern "system" fn WaitForSingleObjectEx(h: SPtr, ms: u32, alertable: u32) -> u32 {
    let h = nt_types::wide_s(h);
    // A signalled fast object, or a zero timeout on an unsignalled one,
    // without the gateway; alertable waits always take it (D421).
    if alertable == 0 {
        let hs = [real_handle(h)];
        // A wait that would block first watches the word for a moment (D422).
        let fast = if ms == 0 { fastsync::wait_any(&hs, true) } else { fastsync::wait_any_or_spin(&hs) };
        if let Some(r) = fast {
            return r;
        }
    }
    let mut li = 0i64;
    let t = timeout(ms, &mut li);
    wait_result(imports::NtWaitForSingleObject(real_handle(h), (alertable != 0) as u8, t))
}

/// `DWORD WaitForSingleObject(HANDLE hHandle, DWORD dwMilliseconds)`
#[unsafe(no_mangle)]
pub extern "system" fn WaitForSingleObject(h: SPtr, ms: u32) -> u32 {
    let h = nt_types::wide_s(h);
    WaitForSingleObjectEx(nt_types::narrow(h), ms, FALSE)
}

/// `DWORD WaitForMultipleObjectsEx(DWORD nCount, const HANDLE *lpHandles, BOOL bWaitAll,
/// DWORD dwMilliseconds, BOOL bAlertable)`
#[unsafe(no_mangle)]
pub extern "system" fn WaitForMultipleObjectsEx(count: u32, handles: Ptr, all: u32, ms: u32, alertable: u32) -> u32 {
    let handles = nt_types::wide(handles);
    let n = nt_types::sync::MAXIMUM_WAIT_OBJECTS;
    if count == 0 || count as usize > n {
        base::set_error(err::INVALID_PARAMETER);
        return WAIT_FAILED;
    }
    let mut list = [0u64; nt_types::sync::MAXIMUM_WAIT_OBJECTS];
    for (i, slot) in list.iter_mut().take(count as usize).enumerate() {
        *slot = real_handle(nt_types::wide_s(GuestPtr::<nt_types::SPtr>::new(handles).add(i).read()));
    }
    // Wait-any over fast objects only (D421); wait-all and alertable waits
    // take the gateway.
    if all == 0 && alertable == 0 {
        let hs = &list[..count as usize];
        let fast = if ms == 0 { fastsync::wait_any(hs, true) } else { fastsync::wait_any_or_spin(hs) };
        if let Some(r) = fast {
            return r;
        }
    }
    let mut li = 0i64;
    let t = timeout(ms, &mut li);
    let ty = if all != 0 { nt_types::sync::wait_type::WAIT_ALL } else { nt_types::sync::wait_type::WAIT_ANY };
    // The call's array is of `HANDLE`s: 4 bytes each in a 32-bit process.
    let mut handles = [0 as Ptr; nt_types::sync::MAXIMUM_WAIT_OBJECTS];
    for (d, s) in handles.iter_mut().zip(&list[..count as usize]) {
        *d = nt_types::narrow(*s);
    }
    wait_result(imports::NtWaitForMultipleObjects(count, addr_of(&mut handles), ty, (alertable != 0) as u8, t))
}

/// `DWORD WaitForMultipleObjects(DWORD nCount, const HANDLE *lpHandles, BOOL bWaitAll,
/// DWORD dwMilliseconds)`
#[unsafe(no_mangle)]
pub extern "system" fn WaitForMultipleObjects(count: u32, handles: Ptr, all: u32, ms: u32) -> u32 {
    let handles = nt_types::wide(handles);
    WaitForMultipleObjectsEx(count, nt_types::narrow(handles), all, ms, FALSE)
}

/// `DWORD SignalObjectAndWait(HANDLE hObjectToSignal, HANDLE hObjectToWaitOn,
/// DWORD dwMilliseconds, BOOL bAlertable)`
#[unsafe(no_mangle)]
pub extern "system" fn SignalObjectAndWait(signal: SPtr, wait: SPtr, ms: u32, alertable: u32) -> u32 {
    let signal = nt_types::wide_s(signal);
    let wait = nt_types::wide_s(wait);
    let mut li = 0i64;
    let t = timeout(ms, &mut li);
    let s = imports::NtSignalAndWaitForSingleObject(real_handle(signal), real_handle(wait), (alertable != 0) as u8, t);
    wait_result(s)
}

/// `DWORD SleepEx(DWORD dwMilliseconds, BOOL bAlertable)`: 0, or
/// `WAIT_IO_COMPLETION` when an alertable sleep ran user APCs (D245).
#[unsafe(no_mangle)]
pub extern "system" fn SleepEx(ms: u32, alertable: u32) -> u32 {
    let mut li = if ms == INFINITE { i64::MIN } else { -(ms as i64) * 10_000 };
    let s = imports::NtDelayExecution((alertable != 0) as u8, addr_of(&mut li));
    if s == NtStatus::USER_APC.to_raw() { WAIT_IO_COMPLETION } else { 0 }
}

/// `void Sleep(DWORD dwMilliseconds)`
#[unsafe(no_mangle)]
pub extern "system" fn Sleep(ms: u32) {
    SleepEx(ms, FALSE);
}

/// `BOOL SwitchToThread(void)`
#[unsafe(no_mangle)]
pub extern "system" fn SwitchToThread() -> u32 {
    (imports::NtYieldExecution() != NtStatus::NO_YIELD_PERFORMED.to_raw()) as u32
}

// ------------------------------------------------------------ critical sections

// `InitializeCriticalSection`, `EnterCriticalSection` and the other void or
// BOOLEAN forms are forwarders to ntdll (`exports.def`). These two return a
// BOOL, where the Rtl functions return an NTSTATUS, so they wrap them (D178).

/// `BOOL InitializeCriticalSectionAndSpinCount(LPCRITICAL_SECTION, DWORD)`:
/// "always succeeds and returns a nonzero value" from Windows Vista on
/// (Microsoft Learn).
#[unsafe(no_mangle)]
pub extern "system" fn InitializeCriticalSectionAndSpinCount(cs: Ptr, spin: u32) -> u32 {
    let cs = nt_types::wide(cs);
    base::bool_of(imports::RtlInitializeCriticalSectionAndSpinCount(cs, spin))
}

/// `BOOL InitializeCriticalSectionEx(LPCRITICAL_SECTION, DWORD SpinCount,
/// DWORD Flags)`: nonzero on success, zero with the last error on failure.
#[unsafe(no_mangle)]
pub extern "system" fn InitializeCriticalSectionEx(cs: Ptr, spin: u32, flags: u32) -> u32 {
    let cs = nt_types::wide(cs);
    base::bool_of(imports::RtlInitializeCriticalSectionEx(cs, spin, flags))
}

// ------------------------------------------------------------ condition variables

/// A sleep's status as a BOOL: `ERROR_TIMEOUT` on time-out.
fn sleep_result(s: u32) -> u32 {
    if s == NtStatus::TIMEOUT.to_raw() {
        base::set_error(ERROR_TIMEOUT);
        return FALSE;
    }
    base::bool_of(s)
}

/// `BOOL SleepConditionVariableCS(PCONDITION_VARIABLE ConditionVariable,
/// PCRITICAL_SECTION CriticalSection, DWORD dwMilliseconds)`
#[unsafe(no_mangle)]
pub extern "system" fn SleepConditionVariableCS(cv: Ptr, cs: Ptr, ms: u32) -> u32 {
    let cv = nt_types::wide(cv);
    let cs = nt_types::wide(cs);
    let mut li = 0i64;
    let t = timeout(ms, &mut li);
    sleep_result(imports::RtlSleepConditionVariableCS(cv, cs, t))
}

/// `BOOL SleepConditionVariableSRW(PCONDITION_VARIABLE ConditionVariable, PSRWLOCK SRWLock,
/// DWORD dwMilliseconds, ULONG Flags)`
#[unsafe(no_mangle)]
pub extern "system" fn SleepConditionVariableSRW(cv: Ptr, lock: Ptr, ms: u32, flags: u32) -> u32 {
    let cv = nt_types::wide(cv);
    let lock = nt_types::wide(lock);
    let mut li = 0i64;
    let t = timeout(ms, &mut li);
    sleep_result(imports::RtlSleepConditionVariableSRW(cv, lock, t, flags))
}

// ------------------------------------------------------------ one-time initialization

/// `BOOL InitOnceBeginInitialize(LPINIT_ONCE lpInitOnce, DWORD dwFlags, PBOOL fPending,
/// LPVOID *lpContext)`
#[unsafe(no_mangle)]
pub extern "system" fn InitOnceBeginInitialize(once: Ptr, flags: u32, pending: Ptr, context: Ptr) -> u32 {
    let once = nt_types::wide(once);
    let pending = nt_types::wide(pending);
    let context = nt_types::wide(context);
    let s = imports::RtlRunOnceBeginInitialize(once, flags, context);
    if s == NtStatus::UNSUCCESSFUL.to_raw() {
        base::set_error(ERROR_GEN_FAILURE);
        return FALSE;
    }
    if (s as i32) < 0 {
        base::nt_error(s);
        return FALSE;
    }
    ptr::write_u32(pending, (s == NtStatus::PENDING.to_raw()) as u32);
    TRUE
}

/// `BOOL InitOnceComplete(LPINIT_ONCE lpInitOnce, DWORD dwFlags, LPVOID lpContext)`
#[unsafe(no_mangle)]
pub extern "system" fn InitOnceComplete(once: Ptr, flags: u32, context: Ptr) -> u32 {
    let once = nt_types::wide(once);
    let context = nt_types::wide(context);
    let s = imports::RtlRunOnceComplete(once, flags, context);
    if s == NtStatus::UNSUCCESSFUL.to_raw() {
        base::set_error(ERROR_GEN_FAILURE);
        return FALSE;
    }
    base::bool_of(s)
}

/// `BOOL InitOnceExecuteOnce(PINIT_ONCE InitOnce, PINIT_ONCE_FN InitFn, PVOID Parameter,
/// LPVOID *Context)`
#[unsafe(no_mangle)]
pub extern "system" fn InitOnceExecuteOnce(once: Ptr, init: Ptr, param: Ptr, context: Ptr) -> u32 {
    let once = nt_types::wide(once);
    let init = nt_types::wide(init);
    let param = nt_types::wide(param);
    let context = nt_types::wide(context);
    (imports::RtlRunOnceExecuteOnce(once, init, param, context) == 0) as u32
}

// ------------------------------------------------------------ address waits and barriers

/// `BOOL WaitOnAddress(volatile VOID *Address, PVOID CompareAddress, SIZE_T AddressSize,
/// DWORD dwMilliseconds)`
#[unsafe(no_mangle)]
pub extern "system" fn WaitOnAddress(address: Ptr, compare: Ptr, size: Ptr, ms: u32) -> u32 {
    let address = nt_types::wide(address);
    let compare = nt_types::wide(compare);
    let size = nt_types::wide(size);
    let mut li = 0i64;
    let t = timeout(ms, &mut li);
    sleep_result(imports::RtlWaitOnAddress(address, compare, size, t))
}

/// `BOOL InitializeSynchronizationBarrier(LPSYNCHRONIZATION_BARRIER lpBarrier,
/// LONG lTotalThreads, LONG lSpinCount)`
#[unsafe(no_mangle)]
pub extern "system" fn InitializeSynchronizationBarrier(barrier: Ptr, total: i32, spin: i32) -> u32 {
    let barrier = nt_types::wide(barrier);
    if total < 1 {
        base::set_error(err::INVALID_PARAMETER);
        return FALSE;
    }
    base::bool_of(imports::RtlInitBarrier(barrier, total as u32, spin as u32))
}

/// `BOOL EnterSynchronizationBarrier(LPSYNCHRONIZATION_BARRIER lpBarrier, DWORD dwFlags)`:
/// TRUE for the last thread to arrive.
#[unsafe(no_mangle)]
pub extern "system" fn EnterSynchronizationBarrier(barrier: Ptr, flags: u32) -> u32 {
    let barrier = nt_types::wide(barrier);
    imports::RtlBarrier(barrier, flags) as u32
}

/// `BOOL DeleteSynchronizationBarrier(LPSYNCHRONIZATION_BARRIER lpBarrier)`
#[unsafe(no_mangle)]
pub extern "system" fn DeleteSynchronizationBarrier(_barrier: Ptr) -> u32 {
    let _barrier = nt_types::wide(_barrier);
    TRUE
}
