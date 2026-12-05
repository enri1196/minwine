# D253. M9 Task 08: waitable timers are engine events, driven by one runtime scheduler on timerfd

- **Status:** active
- **Recorded:** 2026-11-11
- **Milestone:** M9
- **Amended by:** D254, D722
- **Superseded by:** —

**Scope of this decision.** Task 08's first slice: NT timer objects
(`NtCreateTimer`, `NtOpenTimer`, `NtSetTimer`, `NtCancelTimer`), the Win32
waitable timers over them (`CreateWaitableTimerExW`, `OpenWaitableTimerW`,
`SetWaitableTimer`, `SetWaitableTimerEx`, `CancelWaitableTimer`), and the
scheduler that fires them. Not in this slice, recorded as Task 08's remaining
work: the ANSI variants, `NtQueryTimer`, `NtSetTimer2`/`NtSetTimerEx`/
`NtCreateTimer2` (the POST rows), timer queues (`CreateTimerQueue*`), moving
the threadpool's timers onto the scheduler, and `timeBeginPeriod`.

**Object model.** A timer is a `SyncKind::Timer` object of the NT layer: an
engine event whose signal state is the timer's. A notification timer
(`CreateWaitableTimer` with `CREATE_WAITABLE_TIMER_MANUAL_RESET`) is a manual-
reset event; a synchronization timer is an auto-reset event (D243). Waits,
handles, names and access checks are the event's. The timer's own state (the
set generation, the clock, the due time, the period, the APC) lives beside the
event in its handle record. Timer names follow the event rules (OBJECT_NAME_
COLLISION, `OBJ_OPENIF`).

**Firing.** One scheduler in the runtime (`crates/runtime/src/timers.rs`, a
host thread started on the first timer set) owns two timerfds, one per clock,
and an eventfd that wakes it when a timer is set or cancelled. A relative due
time (negative, 100 ns units) is a monotonic deadline (`CLOCK_MONOTONIC`); an
absolute one (positive, system time since 1601) is a realtime deadline
(`CLOCK_REALTIME`, armed with `TFD_TIMER_ABSTIME`, so a clock step moves it).
Each timerfd is armed to the earliest deadline the NT layer holds for its
clock; when one expires, the scheduler asks the NT layer to fire the due
timers. The NT layer keeps a deadline heap; an entry is valid only while its
timer's set generation is the one it was pushed with (lazy deletion), so a
cancelled, reset or closed timer cannot fire stale. Only the runtime touches a
descriptor; the NT layer holds no host time source, and its tests drive
`fire_due` with explicit times. No privileged wake-alarm clock is used.

**Signal and callback.** At expiry the timer is signalled (its event is set),
and if it has an APC routine the routine is queued as a user APC to the thread
that set the timer (D245), delivered at that thread's next alertable wait
(D249). The APC's arguments are the context, then the low and high 32 bits of
the UTC time of the signal (FILETIME form). A periodic timer that is overdue
by several periods signals once and is re-armed for the next period after now:
one signal and one callback per expiry, never one per missed period.

**Set and cancel (choices).** `NtSetTimer` starts a new generation, cancelling
any earlier set, and resets the timer's signal state (documented for manual-
reset timers: it stays signalled until SetWaitableTimer resets it; for
synchronization timers the documentation is silent, and the same rule is
taken, unverified natively). `NtCancelTimer` starts a new generation and does
not change the signal state (documented). `NtSetTimer`'s `ResumeTimer` is
accepted and has no effect (no power management here). `PreviousState` and
`CurrentState` report whether the timer was armed.

**Choices not observed natively (unverified until a Windows run):** the reset
of the signal state by `NtSetTimer` for synchronization timers; the coalescing
of missed periods; the APC time arguments (the time of the signal, the
documented FILETIME value, taken at delivery); what `SetWaitableTimer` returns
for a due time in the past (signalled at once).

**Rules out.** A host thread per timer; a host clock read in the NT layer; an
APC or signal raised from a thread other than the scheduler or the NT call
that sets the timer; a privileged clock (`CLOCK_BOOTTIME_ALARM`).

**Evidence required later.** A native Windows run of a new fixture (`m9_timer`:
relative and absolute due times, periods, cancel and reset races, the APC
arguments and thread, the two signal semantics) before the native-windows
profile gains a `windows-evidence` line. Until then the fixture runs under
minwine only, with the `native-windows` profile listed but not claimed.

**Settled during implementation (2026-11-11, before this entry was first
committed).** Five points the paragraphs above leave open or state
differently, each unverified natively and listed with the choices above:
- `PreviousState` (`NtSetTimer`) and `CurrentState` (`NtCancelTimer`) report
  the timer's signal state (`NtSetTimer`: before the set resets it;
  `NtCancelTimer`: after the cancel, which leaves it unchanged), not whether
  the timer was armed. The "State" of a timer is its signal state in
  `TIMER_BASIC_INFORMATION.TimerState`, and the ReactOS sources, read for
  behaviour, read the signal state in both calls.
- `ResumeTimer` TRUE returns `STATUS_TIMER_RESUME_IGNORED` (an informational
  status: the timer is set). `SetWaitableTimer` then succeeds with the last
  error `ERROR_NOT_SUPPORTED`, which is what its documentation says for
  `fResume` on a system that cannot resume. minwine never wakes the host.
- A periodic timer's later expiries are monotonic deadlines (the period after
  the expiry that was due), whatever clock its first due time used: a clock
  step moves an absolute first due time, never the period.
- If the thread that set a timer with an APC routine has ended when the timer
  expires, the timer is cancelled without being signalled (documented for
  `SetWaitableTimer`: the timer is cancelled when the thread that set it with a
  completion routine terminates, and its state stays as it was). Closing the
  timer's last handle cancels it too: the deadline heap holds no reference.
- `fire_due` takes the monotonic reading and the realtime reading as an NT
  system time; the realtime reading is also the APC's time argument.
