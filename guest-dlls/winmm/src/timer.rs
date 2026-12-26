//! `timeSetEvent`, `timeKillEvent` and the winmm timer thread (D502 item 1,
//! D505 items 2 to 4, D509).
//!
//! One thread per process, started by the first `timeSetEvent`, waits on a
//! high-resolution waitable timer armed at the earliest deadline and on a
//! command event, and runs every due event, one at a time, without the
//! table's lock. A synchronous kill waits on [`DONE`], the count of
//! finished runs, which the thread raises under the lock and wakes.

use core::sync::atomic::{AtomicU32, Ordering};
use nt_types::Ptr;

use guest_common::atomic::Atomic;
use mm::timer::{self as tm, Action, Fire, Kill, Table};

use crate::imports::{self as k, RwLock};
use crate::ptr::{GuestFn, GuestPtr};
use crate::{Handle, base, f};

/// `LPTIMECALLBACK` (`timeapi.h`): the event's ID, 0, its `dwUser`, 0 and 0.
type TimeProc = extern "system" fn(id: u32, msg: u32, user: Ptr, dw1: Ptr, dw2: Ptr);

/// The events.
static TABLE: RwLock<Table> = RwLock::new(Table::new());
/// Runs finished: a synchronous kill waits for it to move.
static DONE: AtomicU32 = AtomicU32::new(0);

/// The thread's objects, the command event and the timer (NULL until made),
/// and its id.
static COMMAND: Atomic<Handle> = Atomic::zero();
static TIMER: Atomic<Handle> = Atomic::zero();
static THREAD_ID: AtomicU32 = AtomicU32::new(0);
/// Held while the thread is started.
static STARTING: RwLock<()> = RwLock::new(());

const INFINITE: u32 = u32::MAX;
const CREATE_SUSPENDED: u32 = 0x4;
const THREAD_PRIORITY_TIME_CRITICAL: i32 = 15;
const CREATE_WAITABLE_TIMER_HIGH_RESOLUTION: u32 = 0x2;
const TIMER_ALL_ACCESS: u32 = 0x1F_0003;

/// Start the timer thread once: its event and timer made here, on the
/// caller's thread, the thread created suspended, raised to
/// `THREAD_PRIORITY_TIME_CRITICAL` and resumed, never waited for (a call
/// from a DllMain must not wait on the loader lock). False when any part
/// failed; the next call tries again.
fn ensure_thread() -> bool {
    if THREAD_ID.load(Ordering::Acquire) != 0 {
        return true;
    }
    let _starting = STARTING.write();
    THREAD_ID.load(Ordering::Acquire) != 0 || start()
}

fn start() -> bool {
    if COMMAND.load().is_null() {
        let ev = Handle::from_wide(k::CreateEventW(0, 0, 0, 0));
        if ev.is_null() {
            return failed();
        }
        COMMAND.store(ev);
    }
    if TIMER.load().is_null() {
        let t = k::CreateWaitableTimerExW(0, 0, CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, TIMER_ALL_ACCESS);
        let t = Handle::from_wide(t);
        if t.is_null() {
            return failed();
        }
        TIMER.store(t);
    }
    let mut tid = 0u32;
    let h = Handle::from_wide(k::CreateThread(0, 0, f!(thread), 0, CREATE_SUSPENDED, GuestPtr::of(&mut tid)));
    if h.is_null() {
        return failed();
    }
    base::pin(f!(thread));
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
    let ev = COMMAND.load();
    if !ev.is_null() {
        k::SetEvent(ev);
    }
}

/// `timeSetEvent(uDelay, uResolution, lpTimeProc, dwUser, fuEvent)`: the
/// event's ID, or 0 (NULL). `proc` is a function or an event, as `flags`
/// says.
pub fn set_event(delay: u32, resolution: u32, proc: u64, user: u64, flags: u32) -> u32 {
    let Some(spec) = tm::spec(delay, resolution, proc, user, flags) else { return 0 };
    if !ensure_thread() {
        return 0;
    }
    let id = TABLE.write().set(spec, base::now());
    match id {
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
    let (kill, seen) = {
        let mut table = TABLE.write();
        (table.kill(id, on_thread), DONE.load(Ordering::Acquire))
    };
    match kill {
        Kill::Invalid => return kill.code(),
        Kill::Done => {}
        Kill::Wait => {
            // The run in progress finishes, and raises DONE, after this.
            while DONE.load(Ordering::Acquire) == seen {
                base::wait_on(&DONE, seen);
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
            GuestFn::<TimeProc>::new(proc).call((f.id, 0, nt_types::narrow(user), 0, 0));
        }
        Action::SetEvent(h) => {
            k::SetEvent(Handle::from_wide(h));
        }
        Action::PulseEvent(h) => {
            k::PulseEvent(Handle::from_wide(h));
        }
        // A NULL function: never a call to address 0 (D509 item 4).
        Action::Nothing => {}
    }
}

/// The timer thread (D505 item 3).
extern "system" fn thread(_param: Ptr) -> u32 {
    let command = COMMAND.load();
    let timer = TIMER.load();
    loop {
        let now = base::now();
        let (fire, next) = {
            let mut table = TABLE.write();
            match table.take_due(now) {
                Some(f) => (Some(f), None),
                None => (None, table.next_deadline()),
            }
        };
        if let Some(f) = fire {
            run(f);
            {
                let mut table = TABLE.write();
                table.finish(f.id);
                DONE.fetch_add(1, Ordering::AcqRel);
            }
            base::wake_all(&DONE);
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
fn wait_until(command: Handle, timer: Handle, deadline: u64, now: u64) {
    let left = deadline.saturating_sub(now).max(1);
    let mut due = -(left.min(i64::MAX as u64) as i64);
    if k::SetWaitableTimer(timer, GuestPtr::of(&mut due), 0, 0, 0, 0) != 0 {
        let mut handles = [command, timer];
        k::WaitForMultipleObjects(2, GuestPtr::of(&mut handles).cast(), 0, INFINITE);
    } else {
        let ms = left.div_ceil(mm::time::TICKS_PER_MS).min(u64::from(INFINITE - 1)) as u32;
        k::WaitForSingleObject(command, ms);
    }
}
