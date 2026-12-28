//! Synchronization (M6, D1445): events, mutexes and semaphores (named ones in the
//! session's namespace, D75), waitable timers (M9 Task 08, D253), waits,
//! sleeping, condition variables, one-time initialization, address waits
//! and barriers. The SRW locks, the wakes and the SLists are forwarders to
//! ntdll (`exports.def`), as on Windows.

use guest_common::fastsync;
use nt_types::NtStatus;
use nt_types::abi::{BuffPtr, ObjectAttributes, RtlCriticalSection, SecurityAttributes, UnicodeString};
use nt_types::sync::{MAXIMUM_WAIT_OBJECTS, event, mutant, semaphore, timer, wait_type};

use crate::answer::{
    self, BAD_PATHNAME, FILENAME_EXCED_RANGE, GEN_FAILURE, R, TIMEOUT, Win32, boolean, check, given, of_status, or,
    or_null,
};
use crate::base;
use crate::handle::Handle;
use crate::namespace::{self, Held};
use crate::nt::{self, OBJ_INHERIT, Param, Timeout, imports as ntdll};
use crate::ptr::{self, FnPtr, GuestPtr, GuestSlice};
use crate::text::{Char, Text, Units, with_room};

/// Wait results.
pub const WAIT_TIMEOUT: u32 = 258;
pub const WAIT_IO_COMPLETION: u32 = 0xC0;
pub const WAIT_FAILED: u32 = u32::MAX;

/// `OBJ_OPENIF`.
const OBJ_OPENIF: u32 = 0x80;

/// A wait's status as the Win32 result: the index, `WAIT_ABANDONED_0 +
/// i`, `WAIT_TIMEOUT`, or `WAIT_FAILED` with the last error set.
fn wait_result(s: NtStatus) -> u32 {
    match s.to_raw() {
        n @ (0..=0x3F | 0x80..=0xBF | WAIT_TIMEOUT | WAIT_IO_COMPLETION) => n,
        _ => or(Err(of_status(s)), WAIT_FAILED),
    }
}

/// The handle a wait or `SignalObjectAndWait` uses: the std pseudo-handles
/// (`STD_INPUT_HANDLE` and friends, as `DWORD`s) stand for the std handles.
fn real(h: Handle) -> Handle {
    match h.wide() as u32 {
        v @ 0xFFFF_FFF4..=0xFFFF_FFF6 if matches!(h.wide() >> 32, 0 | 0xFFFF_FFFF) => {
            base::std_handle_slot(v).map_or(h, |slot| Handle::from_wide(nt_types::wide(slot.read())))
        }
        _ => h,
    }
}

// ------------------------------------------------------------ names

/// `\BaseNamedObjects\` and the session's directory (D75).
const GLOBAL: &str = "\\BaseNamedObjects\\";
const SESSION: &str = "\\Sessions\\1\\BaseNamedObjects\\";
/// Where a name with such a start is; the case of the letters counts: `LOCAL\x` is not
/// `Local\x` on Windows (D536). `Session\0` is the directory of `Global` (native
/// run 52289337856), and 1 the only session there is.
const PLACES: [(&str, &str); 4] =
    [("Global\\", GLOBAL), ("Local\\", SESSION), ("Session\\0\\", GLOBAL), ("Session\\1\\", SESSION)];

/// A named object's NT name.
struct ObjectName {
    path: Units,
    /// The private namespace it is in (D1300).
    space: Option<Held>,
}

impl ObjectName {
    /// The NT name for the Win32 name `name` (`Global\x`, `Local\x` or
    /// `x`, or `alias\x` for a private namespace's alias, D1300). A name that starts
    /// with a backslash is `ERROR_BAD_PATHNAME` (native run 52289337856).
    fn new(name: &[u16]) -> R<ObjectName> {
        let starts =
            |with: &str| with.len() <= name.len() && with.bytes().map(u16::from).eq(name[..with.len()].iter().copied());
        let place = PLACES.iter().find(|(start, _)| starts(start));
        let (directory, rest, space) = match place {
            Some((start, directory)) => (*directory, &name[start.len()..], None),
            None => match namespace::of_name(name) {
                Some((space, rest)) => ("", rest, Some(space)),
                None => (SESSION, name, None),
            },
        };
        if rest.first() == Some(&u16::from(b'\\')) {
            return Err(BAD_PATHNAME);
        }
        let units = directory.len() + rest.len();
        if units > 0x7FFE {
            return Err(FILENAME_EXCED_RANGE);
        }
        let mut path = with_room(units)?;
        path.extend(directory.bytes().map(u16::from));
        path.extend_from_slice(rest);
        Ok(ObjectName { path, space })
    }

    /// Its name in a namespace, which may be none.
    fn is_empty(&self) -> bool {
        self.path.is_empty()
    }

    /// Call `f` with the attributes that name the object, for it to find or make.
    /// The case of the letters counts, as on Windows (D536).
    fn call(&self, attributes: u32, f: impl FnOnce(GuestPtr<ObjectAttributes>) -> NtStatus) -> NtStatus {
        let mut path = UnicodeString::counted(BuffPtr::of(&self.path), self.path.len());
        let mut oa = ObjectAttributes::new(GuestPtr::of(&mut path).addr(), attributes);
        if let Some(space) = &self.space {
            oa.root_directory = nt_types::narrow(space.handle().wide());
        }
        f(GuestPtr::of(&mut oa))
    }
}

/// Create or open an object, named or not (`create` gets the place for the handle and the
/// attributes): the handle, with the last error `ERROR_ALREADY_EXISTS` if the name
/// existed and 0 if not.
pub(crate) fn create_named<T: Char>(
    name: GuestPtr<T>,
    security: GuestPtr<SecurityAttributes>,
    create: impl FnOnce(GuestPtr<Handle>, GuestPtr<ObjectAttributes>) -> NtStatus,
) -> R<Handle> {
    let attributes = nt::inherit(security);
    let name = match Text::optional(name)? {
        Some(name) if !name.units().is_empty() => Some(ObjectName::new(name.units())?),
        _ => None,
    };
    let mut h = Handle::NULL;
    let at = GuestPtr::of(&mut h);
    let s = match name.filter(|name| !name.is_empty()) {
        Some(name) => name.call(attributes | OBJ_OPENIF, |oa| create(at, oa)),
        None if attributes != 0 => create(at, GuestPtr::of(&mut ObjectAttributes::new(0, attributes))),
        None => create(at, GuestPtr::null()),
    };
    if s == NtStatus::OBJECT_NAME_EXISTS {
        answer::set_last(Win32::ALREADY_EXISTS);
        return Ok(h);
    }
    check(s)?;
    answer::set_last(Win32::SUCCESS);
    Ok(h)
}

/// Open a named object. None is `ERROR_INVALID_PARAMETER`, an empty name
/// `ERROR_INVALID_HANDLE` (native run 52289337856, of an event).
pub(crate) fn open_named<T: Char>(
    name: GuestPtr<T>,
    inherit: u32,
    open: impl FnOnce(GuestPtr<Handle>, GuestPtr<ObjectAttributes>) -> NtStatus,
) -> R<Handle> {
    let name = Text::new(given(name)?)?;
    if name.units().is_empty() {
        return Err(Win32::INVALID_HANDLE);
    }
    let mut h = Handle::NULL;
    let attributes = if inherit != 0 { OBJ_INHERIT } else { 0 };
    let s = ObjectName::new(name.units())?.call(attributes, |oa| open(GuestPtr::of(&mut h), oa));
    check(s)?;
    Ok(h)
}

// ------------------------------------------------------------ events

/// `CREATE_EVENT_MANUAL_RESET`, `CREATE_EVENT_INITIAL_SET`.
const CREATE_EVENT_MANUAL_RESET: u32 = 1;
const CREATE_EVENT_INITIAL_SET: u32 = 2;

fn create_event<T: Char>(
    security: GuestPtr<SecurityAttributes>,
    name: GuestPtr<T>,
    flags: u32,
    access: u32,
) -> R<Handle> {
    if flags & !(CREATE_EVENT_MANUAL_RESET | CREATE_EVENT_INITIAL_SET) != 0 {
        return Err(Win32::INVALID_PARAMETER);
    }
    let kind = if flags & CREATE_EVENT_MANUAL_RESET != 0 { event::NOTIFICATION } else { event::SYNCHRONIZATION };
    let set = u8::from(flags & CREATE_EVENT_INITIAL_SET != 0);
    create_named(name, security, |h, oa| ntdll::NtCreateEvent(h, access, oa, kind, set))
}

/// `HANDLE CreateEventExW(LPSECURITY_ATTRIBUTES lpEventAttributes, LPCWSTR lpName,
/// DWORD dwFlags, DWORD dwDesiredAccess)`
#[unsafe(no_mangle)]
pub extern "system" fn CreateEventExW(
    security: GuestPtr<SecurityAttributes>,
    name: GuestPtr<u16>,
    flags: u32,
    access: u32,
) -> Handle {
    or_null(create_event(security, name, flags, access))
}

/// `HANDLE CreateEventExA(LPSECURITY_ATTRIBUTES lpEventAttributes, LPCSTR lpName,
/// DWORD dwFlags, DWORD dwDesiredAccess)`
#[unsafe(no_mangle)]
pub extern "system" fn CreateEventExA(
    security: GuestPtr<SecurityAttributes>,
    name: GuestPtr<u8>,
    flags: u32,
    access: u32,
) -> Handle {
    or_null(create_event(security, name, flags, access))
}

fn event_flags(manual: u32, set: u32) -> u32 {
    (if manual != 0 { CREATE_EVENT_MANUAL_RESET } else { 0 }) | if set != 0 { CREATE_EVENT_INITIAL_SET } else { 0 }
}

/// `HANDLE CreateEventW(LPSECURITY_ATTRIBUTES lpEventAttributes, BOOL bManualReset,
/// BOOL bInitialState, LPCWSTR lpName)`
#[unsafe(no_mangle)]
pub extern "system" fn CreateEventW(
    security: GuestPtr<SecurityAttributes>,
    manual: u32,
    set: u32,
    name: GuestPtr<u16>,
) -> Handle {
    or_null(create_event(security, name, event_flags(manual, set), event::ALL_ACCESS))
}

/// `HANDLE CreateEventA(LPSECURITY_ATTRIBUTES lpEventAttributes, BOOL bManualReset,
/// BOOL bInitialState, LPCSTR lpName)`
#[unsafe(no_mangle)]
pub extern "system" fn CreateEventA(
    security: GuestPtr<SecurityAttributes>,
    manual: u32,
    set: u32,
    name: GuestPtr<u8>,
) -> Handle {
    or_null(create_event(security, name, event_flags(manual, set), event::ALL_ACCESS))
}

/// `HANDLE OpenEventW(DWORD dwDesiredAccess, BOOL bInheritHandle, LPCWSTR lpName)`
#[unsafe(no_mangle)]
pub extern "system" fn OpenEventW(access: u32, inherit: u32, name: GuestPtr<u16>) -> Handle {
    or_null(open_named(name, inherit, |h, oa| ntdll::NtOpenEvent(h, access, oa)))
}

/// `HANDLE OpenEventA(DWORD dwDesiredAccess, BOOL bInheritHandle, LPCSTR lpName)`
#[unsafe(no_mangle)]
pub extern "system" fn OpenEventA(access: u32, inherit: u32, name: GuestPtr<u8>) -> Handle {
    or_null(open_named(name, inherit, |h, oa| ntdll::NtOpenEvent(h, access, oa)))
}

/// `BOOL SetEvent(HANDLE hEvent)`
#[unsafe(no_mangle)]
pub extern "system" fn SetEvent(event: Handle) -> u32 {
    // A fast event nobody waits for: one CAS, no gateway call (D421).
    if fastsync::set_event(event.wide()).is_some() {
        return 1;
    }
    boolean(check(ntdll::NtSetEvent(event, GuestPtr::null())))
}

/// `BOOL ResetEvent(HANDLE hEvent)`
#[unsafe(no_mangle)]
pub extern "system" fn ResetEvent(event: Handle) -> u32 {
    if fastsync::reset_event(event.wide()).is_some() {
        return 1;
    }
    boolean(check(ntdll::NtResetEvent(event, GuestPtr::null())))
}

/// `BOOL PulseEvent(HANDLE hEvent)`
#[unsafe(no_mangle)]
pub extern "system" fn PulseEvent(event: Handle) -> u32 {
    boolean(check(ntdll::NtPulseEvent(event, GuestPtr::null())))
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
pub extern "system" fn CreateWaitableTimerExW(
    security: GuestPtr<SecurityAttributes>,
    name: GuestPtr<u16>,
    flags: u32,
    access: u32,
) -> Handle {
    if flags & !(CREATE_WAITABLE_TIMER_MANUAL_RESET | CREATE_WAITABLE_TIMER_HIGH_RESOLUTION) != 0 {
        return or_null(Err(Win32::INVALID_PARAMETER));
    }
    let manual = flags & CREATE_WAITABLE_TIMER_MANUAL_RESET != 0;
    or_null(if flags & CREATE_WAITABLE_TIMER_HIGH_RESOLUTION != 0 && name.is_null() {
        // NtCreateTimer2's attributes: high resolution, bit 31 for manual reset.
        let attributes = 4 | if manual { 0x8000_0000 } else { 0 };
        create_named(name, security, |h, oa| ntdll::NtCreateTimer2(h, GuestPtr::null(), oa, attributes, access))
    } else {
        let kind = if manual { timer::NOTIFICATION } else { timer::SYNCHRONIZATION };
        create_named(name, security, |h, oa| ntdll::NtCreateTimer(h, access, oa, kind))
    })
}

/// `HANDLE CreateWaitableTimerW(LPSECURITY_ATTRIBUTES lpTimerAttributes,
/// BOOL bManualReset, LPCWSTR lpTimerName)`
#[unsafe(no_mangle)]
pub extern "system" fn CreateWaitableTimerW(
    security: GuestPtr<SecurityAttributes>,
    manual: u32,
    name: GuestPtr<u16>,
) -> Handle {
    let flags = if manual != 0 { CREATE_WAITABLE_TIMER_MANUAL_RESET } else { 0 };
    CreateWaitableTimerExW(security, name, flags, timer::ALL_ACCESS)
}

/// `HANDLE OpenWaitableTimerW(DWORD dwDesiredAccess, BOOL bInheritHandle,
/// LPCWSTR lpTimerName)`
#[unsafe(no_mangle)]
pub extern "system" fn OpenWaitableTimerW(access: u32, inherit: u32, name: GuestPtr<u16>) -> Handle {
    or_null(open_named(name, inherit, |h, oa| ntdll::NtOpenTimer(h, access, oa)))
}

/// `PTIMERAPCROUTINE`: the argument and the time the timer was due, in halves.
pub type TimerRoutine = extern "system" fn(Param, u32, u32);

/// Set a timer. No time is `ERROR_INVALID_PARAMETER` (native run 52289337856, of
/// `SetWaitableTimer`). An ignored resume
/// still sets the timer, with the last error `ERROR_NOT_SUPPORTED`, as the
/// documentation of `fResume` says (D253).
fn set_timer(
    timer: Handle,
    due: GuestPtr<i64>,
    period: i32,
    routine: FnPtr<TimerRoutine>,
    argument: Param,
    resume: bool,
) -> R<()> {
    // Read here: a bad place faults, as on Windows (run B28).
    let mut due = given(due)?.read();
    let s =
        ntdll::NtSetTimer(timer, GuestPtr::of(&mut due), routine, argument, u8::from(resume), period, GuestPtr::null());
    if s == NtStatus::TIMER_RESUME_IGNORED {
        answer::set_last(Win32::NOT_SUPPORTED);
        return Ok(());
    }
    check(s)
}

/// `BOOL SetWaitableTimer(HANDLE hTimer, const LARGE_INTEGER *lpDueTime,
/// LONG lPeriod, PTIMERAPCROUTINE pfnCompletionRoutine, LPVOID
/// lpArgToCompletionRoutine, BOOL fResume)`: the completion routine is
/// `NtSetTimer`'s APC routine (the same arguments), run on this thread at its
/// next alertable wait.
#[unsafe(no_mangle)]
pub extern "system" fn SetWaitableTimer(
    timer: Handle,
    due: GuestPtr<i64>,
    period: i32,
    routine: FnPtr<TimerRoutine>,
    argument: Param,
    resume: u32,
) -> u32 {
    boolean(set_timer(timer, due, period, routine, argument, resume != 0))
}

/// `REASON_CONTEXT`, which nothing here reads.
pub enum ReasonContext {}

/// `BOOL SetWaitableTimerEx(HANDLE hTimer, const LARGE_INTEGER *lpDueTime,
/// LONG lPeriod, PTIMERAPCROUTINE pfnCompletionRoutine, LPVOID
/// lpArgToCompletionRoutine, PREASON_CONTEXT WakeContext, ULONG
/// TolerableDelay)`: `SetWaitableTimer` without a resume. The wake context
/// (a reason to wake the system) and the tolerable delay (coalescing) are
/// accepted and ignored: minwine never wakes the host, and fires every timer
/// at its due time (D253).
#[unsafe(no_mangle)]
pub extern "system" fn SetWaitableTimerEx(
    timer: Handle,
    due: GuestPtr<i64>,
    period: i32,
    routine: FnPtr<TimerRoutine>,
    argument: Param,
    _wake_context: GuestPtr<ReasonContext>,
    _tolerable_delay: u32,
) -> u32 {
    boolean(set_timer(timer, due, period, routine, argument, false))
}

/// `BOOL CancelWaitableTimer(HANDLE hTimer)`: the signal state stays as it is;
/// a completion routine not yet run is cancelled.
#[unsafe(no_mangle)]
pub extern "system" fn CancelWaitableTimer(timer: Handle) -> u32 {
    boolean(check(ntdll::NtCancelTimer(timer, GuestPtr::null())))
}

// ------------------------------------------------------------ mutexes

/// `CREATE_MUTEX_INITIAL_OWNER`.
const CREATE_MUTEX_INITIAL_OWNER: u32 = 1;

fn create_mutex<T: Char>(
    security: GuestPtr<SecurityAttributes>,
    name: GuestPtr<T>,
    flags: u32,
    access: u32,
) -> R<Handle> {
    if flags & !CREATE_MUTEX_INITIAL_OWNER != 0 {
        return Err(Win32::INVALID_PARAMETER);
    }
    let owned = u8::from(flags & CREATE_MUTEX_INITIAL_OWNER != 0);
    create_named(name, security, |h, oa| ntdll::NtCreateMutant(h, access, oa, owned))
}

/// `HANDLE CreateMutexExW(LPSECURITY_ATTRIBUTES lpMutexAttributes, LPCWSTR lpName,
/// DWORD dwFlags, DWORD dwDesiredAccess)`
#[unsafe(no_mangle)]
pub extern "system" fn CreateMutexExW(
    security: GuestPtr<SecurityAttributes>,
    name: GuestPtr<u16>,
    flags: u32,
    access: u32,
) -> Handle {
    or_null(create_mutex(security, name, flags, access))
}

/// `HANDLE CreateMutexExA(LPSECURITY_ATTRIBUTES lpMutexAttributes, LPCSTR lpName,
/// DWORD dwFlags, DWORD dwDesiredAccess)`
#[unsafe(no_mangle)]
pub extern "system" fn CreateMutexExA(
    security: GuestPtr<SecurityAttributes>,
    name: GuestPtr<u8>,
    flags: u32,
    access: u32,
) -> Handle {
    or_null(create_mutex(security, name, flags, access))
}

fn mutex_flags(owned: u32) -> u32 {
    if owned != 0 { CREATE_MUTEX_INITIAL_OWNER } else { 0 }
}

/// `HANDLE CreateMutexW(LPSECURITY_ATTRIBUTES lpMutexAttributes, BOOL bInitialOwner,
/// LPCWSTR lpName)`
#[unsafe(no_mangle)]
pub extern "system" fn CreateMutexW(security: GuestPtr<SecurityAttributes>, owned: u32, name: GuestPtr<u16>) -> Handle {
    or_null(create_mutex(security, name, mutex_flags(owned), mutant::ALL_ACCESS))
}

/// `HANDLE CreateMutexA(LPSECURITY_ATTRIBUTES lpMutexAttributes, BOOL bInitialOwner,
/// LPCSTR lpName)`
#[unsafe(no_mangle)]
pub extern "system" fn CreateMutexA(security: GuestPtr<SecurityAttributes>, owned: u32, name: GuestPtr<u8>) -> Handle {
    or_null(create_mutex(security, name, mutex_flags(owned), mutant::ALL_ACCESS))
}

/// `HANDLE OpenMutexW(DWORD dwDesiredAccess, BOOL bInheritHandle, LPCWSTR lpName)`
#[unsafe(no_mangle)]
pub extern "system" fn OpenMutexW(access: u32, inherit: u32, name: GuestPtr<u16>) -> Handle {
    or_null(open_named(name, inherit, |h, oa| ntdll::NtOpenMutant(h, access, oa)))
}

/// `HANDLE OpenMutexA(DWORD dwDesiredAccess, BOOL bInheritHandle, LPCSTR lpName)`
#[unsafe(no_mangle)]
pub extern "system" fn OpenMutexA(access: u32, inherit: u32, name: GuestPtr<u8>) -> Handle {
    or_null(open_named(name, inherit, |h, oa| ntdll::NtOpenMutant(h, access, oa)))
}

/// `BOOL ReleaseMutex(HANDLE hMutex)`
#[unsafe(no_mangle)]
pub extern "system" fn ReleaseMutex(mutex: Handle) -> u32 {
    boolean(check(ntdll::NtReleaseMutant(mutex, GuestPtr::null())))
}

// ------------------------------------------------------------ semaphores

fn create_semaphore<T: Char>(
    security: GuestPtr<SecurityAttributes>,
    initial: i32,
    most: i32,
    name: GuestPtr<T>,
    flags: u32,
    access: u32,
) -> R<Handle> {
    if flags != 0 {
        return Err(Win32::INVALID_PARAMETER);
    }
    create_named(name, security, |h, oa| ntdll::NtCreateSemaphore(h, access, oa, initial, most))
}

/// `HANDLE CreateSemaphoreExW(LPSECURITY_ATTRIBUTES lpSemaphoreAttributes, LONG lInitialCount,
/// LONG lMaximumCount, LPCWSTR lpName, DWORD dwFlags, DWORD dwDesiredAccess)`
#[unsafe(no_mangle)]
pub extern "system" fn CreateSemaphoreExW(
    security: GuestPtr<SecurityAttributes>,
    initial: i32,
    most: i32,
    name: GuestPtr<u16>,
    flags: u32,
    access: u32,
) -> Handle {
    or_null(create_semaphore(security, initial, most, name, flags, access))
}

/// `HANDLE CreateSemaphoreExA(LPSECURITY_ATTRIBUTES lpSemaphoreAttributes, LONG lInitialCount,
/// LONG lMaximumCount, LPCSTR lpName, DWORD dwFlags, DWORD dwDesiredAccess)`
#[unsafe(no_mangle)]
pub extern "system" fn CreateSemaphoreExA(
    security: GuestPtr<SecurityAttributes>,
    initial: i32,
    most: i32,
    name: GuestPtr<u8>,
    flags: u32,
    access: u32,
) -> Handle {
    or_null(create_semaphore(security, initial, most, name, flags, access))
}

/// `HANDLE CreateSemaphoreW(LPSECURITY_ATTRIBUTES lpSemaphoreAttributes, LONG lInitialCount,
/// LONG lMaximumCount, LPCWSTR lpName)`
#[unsafe(no_mangle)]
pub extern "system" fn CreateSemaphoreW(
    security: GuestPtr<SecurityAttributes>,
    initial: i32,
    most: i32,
    name: GuestPtr<u16>,
) -> Handle {
    or_null(create_semaphore(security, initial, most, name, 0, semaphore::ALL_ACCESS))
}

/// `HANDLE CreateSemaphoreA(LPSECURITY_ATTRIBUTES lpSemaphoreAttributes, LONG lInitialCount,
/// LONG lMaximumCount, LPCSTR lpName)`
#[unsafe(no_mangle)]
pub extern "system" fn CreateSemaphoreA(
    security: GuestPtr<SecurityAttributes>,
    initial: i32,
    most: i32,
    name: GuestPtr<u8>,
) -> Handle {
    or_null(create_semaphore(security, initial, most, name, 0, semaphore::ALL_ACCESS))
}

/// `HANDLE OpenSemaphoreW(DWORD dwDesiredAccess, BOOL bInheritHandle, LPCWSTR lpName)`
#[unsafe(no_mangle)]
pub extern "system" fn OpenSemaphoreW(access: u32, inherit: u32, name: GuestPtr<u16>) -> Handle {
    or_null(open_named(name, inherit, |h, oa| ntdll::NtOpenSemaphore(h, access, oa)))
}

/// `HANDLE OpenSemaphoreA(DWORD dwDesiredAccess, BOOL bInheritHandle, LPCSTR lpName)`
#[unsafe(no_mangle)]
pub extern "system" fn OpenSemaphoreA(access: u32, inherit: u32, name: GuestPtr<u8>) -> Handle {
    or_null(open_named(name, inherit, |h, oa| ntdll::NtOpenSemaphore(h, access, oa)))
}

/// `BOOL ReleaseSemaphore(HANDLE hSemaphore, LONG lReleaseCount, LPLONG lpPreviousCount)`
#[unsafe(no_mangle)]
pub extern "system" fn ReleaseSemaphore(semaphore: Handle, count: i32, previous: GuestPtr<i32>) -> u32 {
    // Only without a previous-count pointer: the kernel probes one before
    // it changes anything, which the gateway does (D421).
    if previous.is_null()
        && let Some(released) = fastsync::release_semaphore(semaphore.wide(), count)
    {
        return boolean(released.map(|_| ()).map_err(of_status));
    }
    boolean(check(ntdll::NtReleaseSemaphore(semaphore, count, previous)))
}

// ------------------------------------------------------------ waits

/// A signalled fast object, or a zero timeout on an unsignalled one,
/// without the gateway (D421).
fn wait_fast(objects: &[Handle], ms: u32) -> Option<u32> {
    let mut wide = [0u64; MAXIMUM_WAIT_OBJECTS];
    let wide = &mut wide[..objects.len()];
    wide.iter_mut().zip(objects).for_each(|(to, h)| *to = h.wide());
    // A wait that would block first watches the word for a moment (D422).
    if ms == 0 { fastsync::wait_any(wide, true) } else { fastsync::wait_any_or_spin(wide) }
}

/// `DWORD WaitForSingleObjectEx(HANDLE hHandle, DWORD dwMilliseconds, BOOL bAlertable)`
#[unsafe(no_mangle)]
pub extern "system" fn WaitForSingleObjectEx(object: Handle, ms: u32, alertable: u32) -> u32 {
    // Alertable waits always take the gateway (D421).
    if alertable == 0 {
        let wide = [real(object).wide()];
        let fast = if ms == 0 { fastsync::wait_any(&wide, true) } else { fastsync::wait_any_or_spin(&wide) };
        if let Some(r) = fast {
            return r;
        }
    }
    wait_result(ntdll::NtWaitForSingleObject(real(object), u8::from(alertable != 0), Timeout::new(ms).arg()))
}

/// `DWORD WaitForSingleObject(HANDLE hHandle, DWORD dwMilliseconds)`
#[unsafe(no_mangle)]
pub extern "system" fn WaitForSingleObject(object: Handle, ms: u32) -> u32 {
    WaitForSingleObjectEx(object, ms, 0)
}

/// `DWORD WaitForMultipleObjectsEx(DWORD nCount, const HANDLE *lpHandles, BOOL bWaitAll,
/// DWORD dwMilliseconds, BOOL bAlertable)`
#[unsafe(no_mangle)]
pub extern "system" fn WaitForMultipleObjectsEx(
    count: u32,
    objects: GuestPtr<Handle>,
    all: u32,
    ms: u32,
    alertable: u32,
) -> u32 {
    if count == 0 || count as usize > MAXIMUM_WAIT_OBJECTS {
        return or(Err(Win32::INVALID_PARAMETER), WAIT_FAILED);
    }
    let mut list = [Handle::NULL; MAXIMUM_WAIT_OBJECTS];
    let list = &mut list[..count as usize];
    GuestSlice::new(objects, list.len()).read_into(list);
    list.iter_mut().for_each(|h| *h = real(*h));
    // Wait-any over fast objects only (D421); wait-all and alertable waits
    // take the gateway.
    if all == 0
        && alertable == 0
        && let Some(r) = wait_fast(list, ms)
    {
        return r;
    }
    let kind = if all != 0 { wait_type::WAIT_ALL } else { wait_type::WAIT_ANY };
    let mut timeout = Timeout::new(ms);
    let list = ptr::start_of(list);
    wait_result(ntdll::NtWaitForMultipleObjects(count, list, kind, u8::from(alertable != 0), timeout.arg()))
}

/// `DWORD WaitForMultipleObjects(DWORD nCount, const HANDLE *lpHandles, BOOL bWaitAll,
/// DWORD dwMilliseconds)`
#[unsafe(no_mangle)]
pub extern "system" fn WaitForMultipleObjects(count: u32, objects: GuestPtr<Handle>, all: u32, ms: u32) -> u32 {
    WaitForMultipleObjectsEx(count, objects, all, ms, 0)
}

/// `DWORD SignalObjectAndWait(HANDLE hObjectToSignal, HANDLE hObjectToWaitOn,
/// DWORD dwMilliseconds, BOOL bAlertable)`
#[unsafe(no_mangle)]
pub extern "system" fn SignalObjectAndWait(signal: Handle, wait: Handle, ms: u32, alertable: u32) -> u32 {
    let mut timeout = Timeout::new(ms);
    let alertable = u8::from(alertable != 0);
    wait_result(ntdll::NtSignalAndWaitForSingleObject(real(signal), real(wait), alertable, timeout.arg()))
}

/// `DWORD SleepEx(DWORD dwMilliseconds, BOOL bAlertable)`: 0, or
/// `WAIT_IO_COMPLETION` when an alertable sleep ran user APCs (D245).
#[unsafe(no_mangle)]
pub extern "system" fn SleepEx(ms: u32, alertable: u32) -> u32 {
    const INFINITE: u32 = u32::MAX;
    let mut interval = if ms == INFINITE { i64::MIN } else { nt::from_now(ms) };
    let s = ntdll::NtDelayExecution(u8::from(alertable != 0), GuestPtr::of(&mut interval));
    if s == NtStatus::USER_APC { WAIT_IO_COMPLETION } else { 0 }
}

/// `void Sleep(DWORD dwMilliseconds)`
#[unsafe(no_mangle)]
pub extern "system" fn Sleep(ms: u32) {
    SleepEx(ms, 0);
}

/// `BOOL SwitchToThread(void)`
#[unsafe(no_mangle)]
pub extern "system" fn SwitchToThread() -> u32 {
    u32::from(ntdll::NtYieldExecution() != NtStatus::NO_YIELD_PERFORMED)
}

// ------------------------------------------------------------ critical sections

// `InitializeCriticalSection`, `EnterCriticalSection` and the other void or
// BOOLEAN forms are forwarders to ntdll (`exports.def`). These two return a
// BOOL, where the Rtl functions return an NTSTATUS, so they wrap them (D178).

/// `BOOL InitializeCriticalSectionAndSpinCount(LPCRITICAL_SECTION, DWORD)`:
/// "always succeeds and returns a nonzero value" from Windows Vista on
/// (Microsoft Learn).
#[unsafe(no_mangle)]
pub extern "system" fn InitializeCriticalSectionAndSpinCount(section: GuestPtr<RtlCriticalSection>, spin: u32) -> u32 {
    boolean(check(ntdll::RtlInitializeCriticalSectionAndSpinCount(section, spin)))
}

/// `BOOL InitializeCriticalSectionEx(LPCRITICAL_SECTION, DWORD SpinCount,
/// DWORD Flags)`: nonzero on success, zero with the last error on failure.
#[unsafe(no_mangle)]
pub extern "system" fn InitializeCriticalSectionEx(
    section: GuestPtr<RtlCriticalSection>,
    spin: u32,
    flags: u32,
) -> u32 {
    boolean(check(ntdll::RtlInitializeCriticalSectionEx(section, spin, flags)))
}

// ------------------------------------------------------------ condition variables

/// `CONDITION_VARIABLE`, `SRWLOCK`, `INIT_ONCE` and `SYNCHRONIZATION_BARRIER`, which only
/// ntdll looks into.
pub enum ConditionVariable {}
pub enum SrwLock {}
pub enum InitOnce {}
pub enum Barrier {}

/// `PINIT_ONCE_FN`: the once, the parameter and the place for the context.
pub type InitRoutine = extern "system" fn(GuestPtr<InitOnce>, Param, GuestPtr<Param>) -> u32;

/// A sleep's status: `ERROR_TIMEOUT` on time-out.
fn slept(s: NtStatus) -> R<()> {
    if s == NtStatus::TIMEOUT { Err(TIMEOUT) } else { check(s) }
}

/// `BOOL SleepConditionVariableCS(PCONDITION_VARIABLE ConditionVariable,
/// PCRITICAL_SECTION CriticalSection, DWORD dwMilliseconds)`
#[unsafe(no_mangle)]
pub extern "system" fn SleepConditionVariableCS(
    variable: GuestPtr<ConditionVariable>,
    section: GuestPtr<RtlCriticalSection>,
    ms: u32,
) -> u32 {
    boolean(slept(ntdll::RtlSleepConditionVariableCS(variable, section, Timeout::new(ms).arg())))
}

/// `BOOL SleepConditionVariableSRW(PCONDITION_VARIABLE ConditionVariable, PSRWLOCK SRWLock,
/// DWORD dwMilliseconds, ULONG Flags)`
#[unsafe(no_mangle)]
pub extern "system" fn SleepConditionVariableSRW(
    variable: GuestPtr<ConditionVariable>,
    lock: GuestPtr<SrwLock>,
    ms: u32,
    flags: u32,
) -> u32 {
    boolean(slept(ntdll::RtlSleepConditionVariableSRW(variable, lock, Timeout::new(ms).arg(), flags)))
}

// ------------------------------------------------------------ one-time initialization

/// `STATUS_UNSUCCESSFUL`, which a once that is not in the state asked for gives, is
/// `ERROR_GEN_FAILURE` here.
fn once(s: NtStatus) -> R<()> {
    if s == NtStatus::UNSUCCESSFUL { Err(GEN_FAILURE) } else { check(s) }
}

/// `BOOL InitOnceBeginInitialize(LPINIT_ONCE lpInitOnce, DWORD dwFlags, PBOOL fPending,
/// LPVOID *lpContext)`. A bad `fPending` is met after the once has begun, as on
/// Windows (native run 52289337856).
#[unsafe(no_mangle)]
pub extern "system" fn InitOnceBeginInitialize(
    at: GuestPtr<InitOnce>,
    flags: u32,
    pending: GuestPtr<u32>,
    context: GuestPtr<Param>,
) -> u32 {
    let s = ntdll::RtlRunOnceBeginInitialize(at, flags, context);
    boolean(once(s).map(|()| pending.write(u32::from(s == NtStatus::PENDING))))
}

/// `BOOL InitOnceComplete(LPINIT_ONCE lpInitOnce, DWORD dwFlags, LPVOID lpContext)`
#[unsafe(no_mangle)]
pub extern "system" fn InitOnceComplete(at: GuestPtr<InitOnce>, flags: u32, context: Param) -> u32 {
    boolean(once(ntdll::RtlRunOnceComplete(at, flags, context)))
}

/// `BOOL InitOnceExecuteOnce(PINIT_ONCE InitOnce, PINIT_ONCE_FN InitFn, PVOID Parameter,
/// LPVOID *Context)`
#[unsafe(no_mangle)]
pub extern "system" fn InitOnceExecuteOnce(
    at: GuestPtr<InitOnce>,
    init: FnPtr<InitRoutine>,
    parameter: Param,
    context: GuestPtr<Param>,
) -> u32 {
    u32::from(ntdll::RtlRunOnceExecuteOnce(at, init, parameter, context) == NtStatus::SUCCESS)
}

// ------------------------------------------------------------ address waits and barriers

/// `BOOL WaitOnAddress(volatile VOID *Address, PVOID CompareAddress, SIZE_T AddressSize,
/// DWORD dwMilliseconds)`
#[unsafe(no_mangle)]
pub extern "system" fn WaitOnAddress(at: GuestPtr<u8>, compare: GuestPtr<u8>, size: usize, ms: u32) -> u32 {
    boolean(slept(ntdll::RtlWaitOnAddress(at, compare, size, Timeout::new(ms).arg())))
}

/// `BOOL InitializeSynchronizationBarrier(LPSYNCHRONIZATION_BARRIER lpBarrier,
/// LONG lTotalThreads, LONG lSpinCount)`: -1 is the system's own spin count, less is
/// no count (native run 52289337856).
#[unsafe(no_mangle)]
pub extern "system" fn InitializeSynchronizationBarrier(barrier: GuestPtr<Barrier>, threads: i32, spin: i32) -> u32 {
    if threads < 1 || spin < -1 {
        return boolean(Err(Win32::INVALID_PARAMETER));
    }
    boolean(check(ntdll::RtlInitBarrier(barrier, threads as u32, spin as u32)))
}

/// `SYNCHRONIZATION_BARRIER_FLAGS_SPIN_ONLY`, `_BLOCK_ONLY` and `_NO_DELETE`.
const BARRIER_FLAGS: u32 = 1 | 2 | 4;

/// `BOOL EnterSynchronizationBarrier(LPSYNCHRONIZATION_BARRIER lpBarrier, DWORD dwFlags)`:
/// TRUE for the last thread to arrive. Another flag raises `STATUS_INVALID_PARAMETER`
/// (native run 52289337856).
#[unsafe(no_mangle)]
pub extern "system" fn EnterSynchronizationBarrier(barrier: GuestPtr<Barrier>, flags: u32) -> u32 {
    if flags & !BARRIER_FLAGS != 0 {
        ntdll::RtlRaiseStatus(NtStatus::INVALID_PARAMETER);
    }
    u32::from(ntdll::RtlBarrier(barrier, flags))
}

/// `BOOL DeleteSynchronizationBarrier(LPSYNCHRONIZATION_BARRIER lpBarrier)`: nothing is
/// left to wait for: a thread that has been let through does not look at the barrier
/// again.
#[unsafe(no_mangle)]
pub extern "system" fn DeleteSynchronizationBarrier(_barrier: GuestPtr<Barrier>) -> u32 {
    1
}
