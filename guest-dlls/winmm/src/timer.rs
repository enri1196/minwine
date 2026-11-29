//! `timeSetEvent`, `timeKillEvent` and the winmm timer thread (D502 item 1,
//! D505 items 2 to 4, D509).
//!
//! One thread per process, started by the first `timeSetEvent`, waits on a
//! high-resolution waitable timer armed at the earliest deadline and on a
//! command event, and runs every due event, one at a time, without the
//! table's lock. A synchronous kill waits on [`DONE`], the count of
//! finished runs, which the thread raises under the lock and wakes.

use core::sync::atomic::{AtomicU32, AtomicU64, Ordering};

use mm::timer::{self as tm, Action, Fire, Kill, Table};

use crate::base;
use crate::imports as k;
use crate::ptr::{self, call5};

/// The table's heap block (made at attach) and its SRW lock.
static TABLE: AtomicU64 = AtomicU64::new(0);
static TABLE_LOCK: AtomicU64 = AtomicU64::new(0);
/// Runs finished: a synchronous kill waits for it to move.
static DONE: AtomicU32 = AtomicU32::new(0);

/// The thread's objects: the command event and the timer (0 until made),
/// its id, and the SRW lock that starts it once.
static COMMAND: AtomicU64 = AtomicU64::new(0);
static TIMER: AtomicU64 = AtomicU64::new(0);
static THREAD_ID: AtomicU32 = AtomicU32::new(0);
static START_LOCK: AtomicU64 = AtomicU64::new(0);

const INFINITE: u32 = u32::MAX;
const CREATE_SUSPENDED: u32 = 0x4;
const THREAD_PRIORITY_TIME_CRITICAL: i32 = 15;
const CREATE_WAITABLE_TIMER_HIGH_RESOLUTION: u32 = 0x2;
const TIMER_ALL_ACCESS: u32 = 0x1F_0003;
/// `GET_MODULE_HANDLE_EX_FLAG_PIN | GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS`.
const PIN_FROM_ADDRESS: u32 = 0x1 | 0x4;

/// Make the table (at attach); false without memory.
pub fn init() -> bool {
    base::make(&TABLE, Table::new())
}

fn with<R>(f: impl FnOnce(&mut Table) -> R) -> R {
    base::with(&TABLE_LOCK, &TABLE, f)
}

/// Start the timer thread once: its event and timer made here, on the
/// caller's thread, the thread created suspended, raised to
/// `THREAD_PRIORITY_TIME_CRITICAL` and resumed, never waited for (a call
/// from a DllMain must not wait on the loader lock). False when any part
/// failed; the next call tries again.
fn ensure_thread() -> bool {
    if THREAD_ID.load(Ordering::Acquire) != 0 {
        return true;
    }
    k::RtlAcquireSRWLockExclusive(base::addr(&START_LOCK));
    let ok = THREAD_ID.load(Ordering::Acquire) != 0 || start();
    k::RtlReleaseSRWLockExclusive(base::addr(&START_LOCK));
    ok
}

fn start() -> bool {
    if COMMAND.load(Ordering::Acquire) == 0 {
        let ev = k::CreateEventW(0, 0, 0, 0);
        if ev == 0 {
            return failed();
        }
        COMMAND.store(ev, Ordering::Release);
    }
    if TIMER.load(Ordering::Acquire) == 0 {
        let t = k::CreateWaitableTimerExW(0, 0, CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, TIMER_ALL_ACCESS);
        if t == 0 {
            return failed();
        }
        TIMER.store(t, Ordering::Release);
    }
    let mut tid = 0u32;
    let h = k::CreateThread(0, 0, crate::f!(thread), 0, CREATE_SUSPENDED, ptr::addr_of(&mut tid));
    if h == 0 {
        return failed();
    }
    // Code that may run on the thread cannot be unloaded (D505 item 3).
    let mut module = 0u64;
    k::GetModuleHandleExW(PIN_FROM_ADDRESS, crate::f!(thread), ptr::addr_of(&mut module));
    k::SetThreadPriority(h, THREAD_PRIORITY_TIME_CRITICAL);
    THREAD_ID.store(tid, Ordering::Release);
    k::ResumeThread(h);
    k::CloseHandle(h);
    true
}

fn failed() -> bool {
    base::once(4, &[b"winmm: the timer thread could not start; timeSetEvent refused (D505)"]);
    false
}

/// Wake the thread to look at the table again.
fn poke() {
    let ev = COMMAND.load(Ordering::Acquire);
    if ev != 0 {
        k::SetEvent(ev);
    }
}

/// `timeSetEvent(uDelay, uResolution, lpTimeProc, dwUser, fuEvent)`: the
/// event's ID, or 0 (NULL).
pub fn set_event(delay: u32, resolution: u32, proc: u64, user: u64, flags: u32) -> u32 {
    let Some(spec) = tm::spec(delay, resolution, proc, user, flags) else { return 0 };
    if !ensure_thread() {
        return 0;
    }
    match with(|t| t.set(spec, base::now())) {
        Some(id) => {
            poke();
            id
        }
        None => {
            base::once(1, &[b"winmm: 256 timer events are set; timeSetEvent refused (D505)"]);
            0
        }
    }
}

/// `timeKillEvent(uTimerID)`: `TIMERR_NOCANDO` for an ID that is not an
/// event, success for ID 0 (D509 item 5).
pub fn kill_event(id: u32) -> u32 {
    let on_thread = THREAD_ID.load(Ordering::Acquire) == k::GetCurrentThreadId();
    let (kill, seen) = with(|t| (t.kill(id, on_thread), DONE.load(Ordering::Acquire)));
    match kill {
        Kill::Invalid => return kill.code(),
        Kill::Done => {}
        Kill::Wait => {
            // The run in progress finishes, and raises DONE, after this.
            let mut v = seen;
            while DONE.load(Ordering::Acquire) == seen {
                k::RtlWaitOnAddress(base::addr(&DONE), ptr::addr_of(&mut v), 4, 0);
            }
        }
    }
    poke();
    kill.code()
}

/// Run one due event, without the lock.
fn run(f: Fire) {
    match f.action {
        Action::Function { proc, user } => {
            call5(proc, u64::from(f.id), 0, user, 0, 0);
        }
        Action::SetEvent(h) => {
            k::SetEvent(h);
        }
        Action::PulseEvent(h) => {
            k::PulseEvent(h);
        }
        // A NULL function: never a call to address 0 (D509 item 4).
        Action::Nothing => {}
    }
}

/// The timer thread (D505 item 3).
extern "system" fn thread(_param: u64) -> u32 {
    let command = COMMAND.load(Ordering::Acquire);
    let timer = TIMER.load(Ordering::Acquire);
    loop {
        let now = base::now();
        let (fire, next) = with(|t| match t.take_due(now) {
            Some(f) => (Some(f), None),
            None => (None, t.next_deadline()),
        });
        if let Some(f) = fire {
            run(f);
            with(|t| {
                t.finish(f.id);
                DONE.fetch_add(1, Ordering::AcqRel);
            });
            k::RtlWakeAddressAll(base::addr(&DONE));
            continue;
        }
        match next {
            Some(deadline) => wait_until(command, timer, deadline, now),
            None => {
                k::WaitForSingleObject(command, INFINITE);
            }
        }
    }
}

/// Wait for the command event or `deadline` (interrupt time), on the
/// high-resolution timer; if it cannot be armed, on the event with a
/// timeout rounded up to whole milliseconds.
fn wait_until(command: u64, timer: u64, deadline: u64, now: u64) {
    let left = deadline.saturating_sub(now).max(1);
    let mut due = -(left.min(i64::MAX as u64) as i64);
    if k::SetWaitableTimer(timer, ptr::addr_of(&mut due), 0, 0, 0, 0) != 0 {
        let handles = [command, timer];
        k::WaitForMultipleObjects(2, handles.as_ptr() as u64, 0, INFINITE);
    } else {
        let ms = left.div_ceil(mm::time::TICKS_PER_MS).min(u64::from(INFINITE - 1)) as u32;
        k::WaitForSingleObject(command, ms);
    }
}
