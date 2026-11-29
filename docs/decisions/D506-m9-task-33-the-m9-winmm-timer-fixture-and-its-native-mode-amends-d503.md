# D506. M9 Task 33: the m9_winmm timer fixture and its native mode (amends D503)

- **Status:** active
- **Recorded:** 2026-11-28
- **Milestone:** M9
- **Amended by:** D509
- **Superseded by:** —

**Decision.** Slice 2 adds the self-checking guest program
`tests/guest-progs/m9_winmm.c` and its case `m9_winmm` (`oracle = no`,
profile `no-display`), SDL-free, for the time functions as D502 and D505
decide them. `m9_winmm` is the name `docs/m9-validation-matrix.md` §7 gives
Task 33's fixture; it now names the timer fixture, and the waveOut tone
fixture of the waveOut slices gets its own name and its `audio-loopback`
case then (the matrix row says so). The program also has a native mode, as
D496 item 2 gave the WASAPI fixtures, and joins the probe's native runs.
Taken by the agent within slice 2's brief.

**1. Why self-checking.** Wine's winmm is not Windows' and is not what
D502 and D505 decided (its timer thread, its answers for the points marked
"to check"), and the probe (D503) has not run. So the program checks only
what Microsoft documents and what D502 and D505 decided, and its header
says which checks are which. No goldens.

**2. The program.** It imports kernel32 and winmm statically (`// link:
winmm`: the static import exercises D505 item 1's replacement of the
stand-in) and ntdll's `NtQueryTimerResolution` and combase at run time. It
prints `<family>: ok` or `FAIL <family> <detail>`, then `m9 winmm: pass`
or `fail`; the exit code is the number of failures (at most 255). It prints
no ID, handle, thread id or time, only relations. Families:
- `version`: `mmsystemGetVersion` (D505 item 6).
- `caps`: `timeGetDevCaps` with sizes 8, 16 (the bytes past 8 untouched),
  4 and 0, and a NULL pointer (D505 item 6).
- `systime`: `timeGetSystemTime` with 12 bytes (`TIME_MS`, a value between
  two `timeGetTime` reads), 11 bytes and NULL (D505 item 6).
- `clock`: `timeGetTime` within 50 ms of `GetTickCount` (the same base,
  D53, D502 item 3), with the same 200 ms elapsed as QPC within 20 ms; at
  1 ms precision without a period (at least 50 distinct values in 100 ms of
  calls and a smallest step of 1); never backwards over 1 s of calls in
  DWORD arithmetic. Under minwine only, it is also within 2 ms of QPC's
  milliseconds (D53, D109: one counter).
- `period`: begin and end of 0, 1 and the range's ends, an unmatched end,
  an end never begun, nested counts of 5, 2 and 10 held together, and
  out-of-range values (D502 item 2, D505 items 5 and 7). Under minwine only,
  `NtQueryTimerResolution`'s current value follows the smallest held period
  (10,000 for 1 ms, 156,250 with none, D345).
- `oneshot`: a 50 ms event fires once, not before 40 ms, on a thread that
  is not the caller's (documented: "runs in its own thread"), with its ID,
  `uMsg` 0, the user data, `dw1` and `dw2` 0, at
  `THREAD_PRIORITY_TIME_CRITICAL`, and is gone after it fired (D505 item 3).
- `periodic`: 500 callbacks of a 2 ms event, all on one thread, which is
  the one-shot's thread; no drift: measured from the first deadline, 75%
  of the callbacks or more fall within one half of the period. On the grid
  they gather where the wake latency puts them; a timer that re-arms at
  "now plus the period" drifts by that latency every period and spreads
  over the whole period within 500 periods (with the takes re-armed that
  way, the check failed with 262 of 500; Task 33's record, slice 2).
  Half of the callbacks or more come within the time 500 periods take,
  plus 20 ms.
- `two`: two periodic events' callbacks run on one thread, never at once.
- `event`: `TIME_CALLBACK_EVENT_SET` one-shot on a manual-reset event (it
  stays set), periodic on an auto-reset event (at least 3 wakes in 300 ms),
  `TIME_CALLBACK_EVENT_PULSE` releases a waiting thread and leaves the event
  reset (documented: SetEvent and PulseEvent; the PulseEvent page, re-read
  on 2026-11-28, releases "all waiting threads that can be released
  immediately" of a manual-reset event and then resets it, and calls the
  function unreliable for a thread momentarily out of its wait, so the
  waiter is in its wait 50 ms before the 100 ms event is set).
- `kill-self`: a one-shot and a periodic event kill themselves from their
  callbacks (`TIMERR_NOERROR`, no later callback, then
  `MMSYSERR_INVALPARAM`), with and without `TIME_KILL_SYNCHRONOUS`, without
  deadlock (D502 item 1).
- `kill-sync`: a callback that runs 100 ms is killed while it runs: with
  `TIME_KILL_SYNCHRONOUS` the kill returns after it finished (documented:
  no event after the kill), without the flag at once (D502 item 1, D505
  item 3); neither starts a callback afterwards.
- `overdue`: a 10 ms event whose first callback takes 45 ms gets one
  callback at once after it, never a burst, and then the grid again (D253's
  rule, D505 item 3).
- `bad`: delays 0 and 1,000,001 and the flag bits D505 item 4 refuses give
  NULL; 1,000,000 is accepted; `timeKillEvent` of 0, of a bogus ID and twice
  answers `MMSYSERR_INVALPARAM` (documented); IDs are non-zero, distinct and
  not reused after a kill (D505 item 3).

Timing bounds are generous (callbacks within 2 s, a run of 4 s or so,
`timeout-seconds = 60`); they check behaviour, not latency.

**3. Native mode.** As D496 item 2: the program runs on Windows when
combase lacks minwine's private `minwine_com_set_pump`, prints `observe
native yes` first, skips the checks marked "minwine only" above, and prints
every failed check on its own `differs <family> <what> got <x> want <y>`
line: natively a failure is the evidence of a difference between Windows
and a D502 or D505 choice, settled by a new entry. Under minwine nothing
changes.

**4. The runs (amends D503 item 2).** `m9_winmm` joins the probe in the
prepared runs: r1 (`audio=none`; the program needs no audio device), the
pin run and r2 each add it to `programs`. Its output is filed unedited
under `docs/m9-evidence/task33-winmm-r<N>-windows/`, the run number Task
32's folders use. Its case names that folder with `windows-evidence` and
the `native-windows` profile only once a run is filed. The commands in
Task 33's execution record are updated; the workflow is not changed.

**Rules out.**
- Goldens from Wine for the time functions.
- A check of a "to check" point presented as Windows' behaviour.
- Timing bounds tight enough to fail on a loaded CI host.
