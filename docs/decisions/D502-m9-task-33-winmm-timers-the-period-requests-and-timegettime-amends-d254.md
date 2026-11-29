# D502. M9 Task 33: winmm timers, the period requests and timeGetTime (amends D254)

- **Status:** active
- **Recorded:** 2026-11-28
- **Milestone:** M9
- **Amended by:** D505, D509
- **Superseded by:** —

**Decision.** winmm's multimedia timers run inside the guest, on one winmm
timer thread per process that waits on one Task 08 high-resolution timer
armed at the earliest deadline, with 64-bit deadlines and periods that do
not drift. `timeBeginPeriod`/`timeEndPeriod` count requests per period
value and hold `NtSetTimerResolution` at the smallest active period, per
process, with no claim of changing the host's resolution. `timeGetTime`
counts milliseconds from process start, like `GetTickCount` (D53), read at
1 ms precision from the precise counter. Taken on 2026-11-28 as the main
session's default for question Q4 of the slice 0 orientation, the
orientation's recommendation, which the user's answers left in place.
Details Windows shows but does not document are **to check** against the
probe (D503). This amends D254, which named its host timer sinks as the
interface for winmm: winmm does not use them.

**1. `timeSetEvent` and `timeKillEvent`.**
- *The thread.* The first `timeSetEvent` starts the winmm timer thread
  (`CreateThread`, D469) at `THREAD_PRIORITY_TIME_CRITICAL`, which Windows'
  callbacks are expected to see (**to check**, the probe's
  `event-callback-priority` line). It waits on a high-resolution waitable
  timer (`CreateWaitableTimerExW` with
  `CREATE_WAITABLE_TIMER_HIGH_RESOLUTION`, an IRTimer, D345) armed at the
  earliest deadline and on a command event; every callback of every timer
  runs on it, one at a time (**to check**, `event-thread-*`). Whether it
  ends when the last timer is killed is **to check**
  (`event-threads-after-kill`).
- *Deadlines.* Each event keeps a 64-bit deadline in interrupt time
  (100 ns, D53). A periodic event's next deadline is the previous deadline
  plus the period, never "now plus the period", so periods do not drift.
  An event whose deadlines were missed (a slow callback) runs once and
  moves to the first deadline after now, D253's overdue rule, unless the
  probe shows Windows catching up (**to check**, `event-overdue-*`).
- *Arguments.* `uDelay` outside `timeGetDevCaps`' range (Microsoft Learn:
  "If this value is not in the range of the minimum and maximum event
  delays supported by the timer, the function returns an error") and an
  unknown `fuEvent` bit return NULL. `uResolution` is taken and does not
  change the deadline. `TIME_CALLBACK_FUNCTION` calls `lpTimeProc(uTimerID,
  0, dwUser, 0, 0)` (the `uMsg`, `dw1` and `dw2` values **to check**);
  `TIME_CALLBACK_EVENT_SET` calls `SetEvent` and `TIME_CALLBACK_EVENT_PULSE`
  `PulseEvent` on the handle passed as `lpTimeProc`.
- *IDs* are non-zero and not reused while the process runs (their shape
  **to check**, `event-id-*`).
- *Kill.* `timeKillEvent` of an unknown ID is `MMSYSERR_INVALPARAM` (as
  documented). With `TIME_KILL_SYNCHRONOUS` it waits for a callback that is
  running on another thread, so no callback starts or runs after it
  returns ("prevents an event from occurring after the timeKillEvent
  function is called"); called from the callback itself it does not wait.
  Without the flag it returns at once; whether Windows waits anyway is
  **to check** (`event-kill-*`).

**2. `timeBeginPeriod` and `timeEndPeriod`.**
- A period outside `timeGetDevCaps`' `wPeriodMin` to `wPeriodMax` is
  `TIMERR_NOCANDO` (the range and the answer for 0 **to check**,
  `period-*`).
- Each value has its own count. `timeEndPeriod` of a value with no count
  is `TIMERR_NOCANDO` ("You must match each call to timeBeginPeriod with a
  call to timeEndPeriod, specifying the same minimum resolution").
- While any count is held, winmm holds one `NtSetTimerResolution` request
  at the smallest held period (milliseconds × 10,000) and releases it when
  the last count goes. So `timeBeginPeriod(1)` gives the guest's threads
  D391's 1 ns timer slack. The request is per process, as on Windows 10
  2004 and later; winmm claims no change of the host's or another
  process's timer resolution (D254, D345).

**3. `timeGetTime` and `timeGetSystemTime`.**
- `timeGetTime` is `RtlGetInterruptTimePrecise` (D109) divided by 10,000,
  truncated to a DWORD: milliseconds from process start, the base of
  `GetTickCount` and of interrupt time (D53), at 1 ms precision whether or
  not a period is held. Windows documents a default precision of "five
  milliseconds or more" that `timeBeginPeriod` refines; frame limiters
  rely on the refined value, and minwine gives it always (do better where
  possible). The step size Windows shows with and without
  `timeBeginPeriod(1)` is recorded (`clock-*`); **to check**.
- `timeGetSystemTime` writes `TIME_MS` with the same value; its size check
  is **to check**.
- DWORD wrap: programs see DWORD arithmetic; every deadline is 64-bit, so
  a delay across the 49.7-day wrap is correct. Host unit tests in
  `crates/winmm` cover it (a process cannot wait 49.7 days).

**4. `timeGetDevCaps`.** `wPeriodMin` 1 and `wPeriodMax` 1,000,000 are
expected; the values and the size check (`cbtc`) are **to check**.

**5. Amends D254.** D254 offered its host timer sinks (`set_sink_timer`)
to "window timers and winmm". A sink can only post or set an event, so
winmm would still need a guest thread to run the callback; a guest timer
thread over one high-resolution waitable timer needs no new ABI and is the
structure Windows has. D254's sinks stay for user32's window timers.

**Rules out.**
- A thread per timer, or a callback on the scheduler thread.
- Deadlines computed as "now plus the period".
- A host-wide or system-wide resolution change, or a claim of one.
- A `timeGetTime` on a base other than `GetTickCount`'s.
