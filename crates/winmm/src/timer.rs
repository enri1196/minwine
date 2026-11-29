//! `timeSetEvent` and `timeKillEvent`: the argument checks and the timer
//! table the winmm timer thread serves (D502 item 1, D505 items 3 and 4,
//! as native runs r1 to r3 settled them, D509).
//!
//! Times are interrupt time (100 ns from process start, D53), 64 bits, so
//! no deadline wraps; programs see DWORD milliseconds (`time`). The table
//! never runs anything: the guest DLL takes a due event, runs it without
//! the table's lock, and reports it finished.

use crate::code::{TIMERR_NOCANDO, TIMERR_NOERROR};
use crate::time::{TICKS_PER_MS, in_range};

/// Events set at once.
pub const MAX_EVENTS: usize = 256;

/// An ID's serial: the upper 28 bits (D509 item 7).
pub const ID_SERIAL_MASK: u32 = 0x0FFF_FFFF;

/// `TIME_PERIODIC` (`TIME_ONESHOT` is 0).
pub const TIME_PERIODIC: u32 = 0x0001;
/// `TIME_CALLBACK_EVENT_SET`.
pub const TIME_CALLBACK_EVENT_SET: u32 = 0x0010;
/// `TIME_CALLBACK_EVENT_PULSE`.
pub const TIME_CALLBACK_EVENT_PULSE: u32 = 0x0020;
/// `TIME_KILL_SYNCHRONOUS`.
pub const TIME_KILL_SYNCHRONOUS: u32 = 0x0100;
/// Every `fuEvent` bit `timeSetEvent` knows.
pub const KNOWN_FLAGS: u32 =
    TIME_PERIODIC | TIME_CALLBACK_EVENT_SET | TIME_CALLBACK_EVENT_PULSE | TIME_KILL_SYNCHRONOUS;

/// A deadline that never comes: a one-shot event already taken.
const NONE: u64 = u64::MAX;

/// A real deadline: saturated arithmetic stops just below [`NONE`].
fn deadline(t: u64) -> u64 {
    t.min(NONE - 1)
}

/// What a due event does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    /// `lpTimeProc(uTimerID, 0, dwUser, 0, 0)`.
    Function { proc: u64, user: u64 },
    /// `SetEvent(handle)`.
    SetEvent(u64),
    /// `PulseEvent(handle)`.
    PulseEvent(u64),
    /// A NULL `TIME_CALLBACK_FUNCTION`: Windows accepts the event (r1
    /// `event-bad-null-proc`); what it does when it fires is not observed,
    /// and minwine calls nothing (D509 item 4).
    Nothing,
}

/// A checked `timeSetEvent` request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Spec {
    /// The delay, and a periodic event's period, in 100 ns units.
    pub delay: u64,
    pub periodic: bool,
    pub action: Action,
    /// `TIME_KILL_SYNCHRONOUS`.
    pub kill_sync: bool,
}

/// `timeSetEvent(uDelay, uResolution, lpTimeProc, dwUser, fuEvent)`'s
/// arguments, or `None` for a NULL return: a delay outside
/// `timeGetDevCaps`' range (documented) or an unknown bit (native runs r1
/// to r3 `event-bad-*`). Windows accepts a NULL function and SET with
/// PULSE (D509 item 4): the first calls nothing, the second sets the event
/// (which one Windows does is to check). `uResolution` changes nothing
/// (D502; r1 `event-res50-*`).
pub fn spec(delay_ms: u32, _resolution: u32, proc: u64, user: u64, flags: u32) -> Option<Spec> {
    if !in_range(delay_ms) || flags & !KNOWN_FLAGS != 0 {
        return None;
    }
    let action = if flags & TIME_CALLBACK_EVENT_SET != 0 {
        Action::SetEvent(proc)
    } else if flags & TIME_CALLBACK_EVENT_PULSE != 0 {
        Action::PulseEvent(proc)
    } else if proc == 0 {
        Action::Nothing
    } else {
        Action::Function { proc, user }
    };
    Some(Spec {
        delay: u64::from(delay_ms) * TICKS_PER_MS,
        periodic: flags & TIME_PERIODIC != 0,
        action,
        kill_sync: flags & TIME_KILL_SYNCHRONOUS != 0,
    })
}

#[derive(Clone, Copy, Debug)]
struct Slot {
    id: u32,
    /// [`NONE`] for a one-shot event already taken.
    deadline: u64,
    /// 0 for a one-shot event.
    period: u64,
    action: Action,
    kill_sync: bool,
    /// The order of the sets: earlier first at equal deadlines.
    order: u64,
}

/// A due event, taken by the timer thread.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Fire {
    pub id: u32,
    pub action: Action,
}

/// What `timeKillEvent` does after the table's answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kill {
    /// No such event: `TIMERR_NOCANDO`, not the documented
    /// `MMSYSERR_INVALPARAM` (native runs r1 to r3, D509 item 5).
    Invalid,
    /// Removed, or ID 0, which Windows answers with success and which is
    /// never an event (r1 `event-kill-zero 0`): `TIMERR_NOERROR` at once.
    Done,
    /// Removed while its callback runs on the timer thread, with
    /// `TIME_KILL_SYNCHRONOUS`, killed from another thread: wait for that
    /// run to finish, then `TIMERR_NOERROR`.
    Wait,
}

impl Kill {
    /// The `MMRESULT`, after any wait.
    pub fn code(self) -> u32 {
        match self {
            Kill::Invalid => TIMERR_NOCANDO,
            Kill::Done | Kill::Wait => TIMERR_NOERROR,
        }
    }
}

/// The process's timer events.
#[derive(Clone, Debug)]
pub struct Table {
    slots: [Option<Slot>; MAX_EVENTS],
    /// The serial of the next set: an ID's upper 28 bits (D509 item 7).
    next_serial: u32,
    next_order: u64,
    /// The event whose run the timer thread took and has not finished.
    running: Option<u32>,
}

impl Default for Table {
    fn default() -> Self {
        Self::new()
    }
}

impl Table {
    pub const fn new() -> Table {
        Table { slots: [None; MAX_EVENTS], next_serial: 1, next_order: 0, running: None }
    }

    /// Events set and not killed or finished.
    pub fn len(&self) -> usize {
        self.slots.iter().flatten().count()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Is `id` an event of the table?
    pub fn contains(&self, id: u32) -> bool {
        self.slots.iter().flatten().any(|s| s.id == id)
    }

    /// The event whose run is in progress.
    pub fn running(&self) -> Option<u32> {
        self.running
    }

    /// A new ID for the event taking `slot`: `serial × 16 + (slot mod
    /// 16)`, the serial growing by one at each set (28 bits, wrapping), so
    /// two events set in turn are 17 apart and an event set in the slot of
    /// one just killed 16 after it, as Windows' are (native runs r1 to r3
    /// `event-id-delta-*`, D509 item 7). Not 0, not one in the table; the
    /// table holds at most [`MAX_EVENTS`], so this ends.
    fn fresh_id(&mut self, slot: usize) -> u32 {
        loop {
            let id = (self.next_serial << 4) | (slot as u32 & 0xF);
            self.next_serial = self.next_serial.wrapping_add(1) & ID_SERIAL_MASK;
            if id != 0 && !self.contains(id) {
                return id;
            }
        }
    }

    /// `timeSetEvent` at interrupt time `now`: the event's ID, or `None`
    /// when [`MAX_EVENTS`] are set.
    pub fn set(&mut self, spec: Spec, now: u64) -> Option<u32> {
        let free = self.slots.iter().position(Option::is_none)?;
        let id = self.fresh_id(free);
        let order = self.next_order;
        self.next_order += 1;
        self.slots[free] = Some(Slot {
            id,
            deadline: deadline(now.saturating_add(spec.delay)),
            period: if spec.periodic { spec.delay } else { 0 },
            action: spec.action,
            kill_sync: spec.kill_sync,
            order,
        });
        Some(id)
    }

    /// The earliest deadline, if an event has one: when the timer thread
    /// must wake.
    pub fn next_deadline(&self) -> Option<u64> {
        self.slots.iter().flatten().map(|s| s.deadline).filter(|&d| d != NONE).min()
    }

    /// Take the due event with the earliest deadline (the earlier set at
    /// equal deadlines) at `now`, and mark its run in progress. A periodic
    /// event's next deadline is this one plus the period, never "now plus
    /// the period", so its grid never drifts, and a deadline missed while a
    /// callback ran is still due: it runs at once, one run per missed
    /// deadline, as Windows catches up (native runs r1 to r3
    /// `event-overdue-*`, D509 item 6). A one-shot event keeps its slot,
    /// with no deadline, until [`Table::finish`].
    pub fn take_due(&mut self, now: u64) -> Option<Fire> {
        let slot = self
            .slots
            .iter_mut()
            .flatten()
            .filter(|s| s.deadline != NONE && s.deadline <= now)
            .min_by_key(|s| (s.deadline, s.order))?;
        slot.deadline = if slot.period == 0 { NONE } else { deadline(slot.deadline.saturating_add(slot.period)) };
        self.running = Some(slot.id);
        Some(Fire { id: slot.id, action: slot.action })
    }

    /// The run of `id` returned: a one-shot event goes (unless a kill
    /// removed it already).
    pub fn finish(&mut self, id: u32) {
        if self.running == Some(id) {
            self.running = None;
        }
        for s in self.slots.iter_mut() {
            if s.is_some_and(|e| e.id == id && e.period == 0) {
                *s = None;
            }
        }
    }

    /// `timeKillEvent(id)`, called on the timer thread or not: the event is
    /// removed, so no run of it starts afterwards.
    pub fn kill(&mut self, id: u32, on_timer_thread: bool) -> Kill {
        if id == 0 {
            return Kill::Done;
        }
        let Some(at) = self.slots.iter().position(|s| s.is_some_and(|e| e.id == id)) else {
            return Kill::Invalid;
        };
        let slot = self.slots[at].take();
        let sync = slot.is_some_and(|s| s.kill_sync);
        if self.running == Some(id) && sync && !on_timer_thread { Kill::Wait } else { Kill::Done }
    }
}

#[cfg(test)]
impl Table {
    /// A table whose next serial is `serial`: the wrap without 2^28 sets.
    pub(crate) fn with_next_serial(serial: u32) -> Table {
        let mut t = Table::new();
        t.next_serial = serial;
        t
    }

    /// Move the serial of a table that holds events.
    pub(crate) fn restart_serial_at(&mut self, serial: u32) {
        self.next_serial = serial;
    }
}
