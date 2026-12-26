# D505. M9 Task 33: winmm.dll, its layout, the timer thread and the time functions' answers (amends D502)

- **Status:** active
- **Recorded:** 2026-11-28
- **Milestone:** M9
- **Amended by:** D509, D510, D1189, D1338
- **Superseded by:** —

**Decision.** Slice 2 of Task 33 adds the guest DLL `winmm.dll` at the
preferred base `0x3FF8_1A00_0000` with eight exports by name:
`timeGetTime`, `timeGetSystemTime`, `timeGetDevCaps`, `timeBeginPeriod`,
`timeEndPeriod`, `timeSetEvent`, `timeKillEvent` and `mmsystemGetVersion`.
It imports ntdll and kernelbase only. Its logic is in a new host crate,
`crates/winmm`. D502's design holds; this entry adds the details D502 left
to the implementation and corrects what D502 read into Microsoft's pages,
which were re-read on 2026-11-28 for this entry (list below). Taken by the
agent within Task 33's instructions and slice 2's brief. Every point marked
**to check** waits for the probe (D503) and is minwine's choice until then.

**1. The DLL.**
- *Layout.* `guest-dlls/winmm`, as `guest-dlls/mmdevapi` is laid out (D479):
  `exports.def` by name, `build.rs` with the base and the imports, unsafe
  only in `ptr.rs` and `imports.rs`, a row in xtask's `GUEST_DLLS` and in
  `docs/abi.md`'s base table, and a section "M9 winmm.dll" there. Windows'
  ordinals wait for run r1 (`exports-winmm`), as mmdevapi's do. The guest
  package is `winmm-dll` with the library name `winmm` (so the DLL is
  `winmm.dll`): the host crate's package is `winmm`, and the guest
  workspace's lockfile cannot hold two path packages of one name; the
  guest DLL uses the host crate as `mm`.
- *Imports.* ntdll (`RtlAllocateHeap`, the SRW locks, `RtlWaitOnAddress`,
  `RtlWakeAddressAll`, `RtlGetInterruptTimePrecise`, `NtSetTimerResolution`)
  and kernelbase (`CreateThread`, `SetThreadPriority`, `CreateEventW`,
  `CreateWaitableTimerExW`, `SetWaitableTimer`, `WaitForMultipleObjects`,
  `SetEvent`, `PulseEvent`, `GetCurrentThreadId`, `GetModuleHandleExW`,
  `CloseHandle`, `GetProcessHeap`). combase, mmdevapi and user32 join the
  import direction only when the waveOut slices load them (D500 item 7, at
  run time).
- *How it replaces the known-DLL stand-in.* `docs/known-dlls.txt` keeps
  `winmm.dll`: the loader synthesizes a stand-in only when no `winmm.dll`
  is found in the application directory or System32, for a static import
  (`Modules::load_dll_inner`), as for user32 and advapi32, which are listed
  and shipped too. With the DLL in System32, a static import of one of the
  eight names binds to it; a static import of any other winmm name binds to
  the logging fail-closed thunk (`winmm.dll!<name>`, terminating with
  `STATUS_NOT_IMPLEMENTED` if called), exactly as every winmm import did
  before; `GetProcAddress` of another name returns NULL, as before. One
  thing changes: `LoadLibrary("winmm.dll")` now loads the DLL, where it
  failed with `STATUS_DLL_NOT_FOUND` ("LoadLibrary never synthesizes").
  No loader change is needed.
- *API sets.* The 10.0.19045 schema maps `api-ms-win-mm-time-l1-1-0` to
  kernel32.dll (`api/apiset.txt`), and Microsoft's pages list `Kernel32.dll`
  among the time functions' locations. minwine's kernel32 does not export
  them, so an import through that set still gets thunks. Not in this slice:
  no ledger row is owned for kernel32's time functions (the reference
  export list has none).

**2. State.** Two tables of `crates/winmm`, each in a heap block made at
process attach under its own SRW lock (the pattern of mmdevapi's session
table, D489): the timer events and the period counts. The timer table's
lock is never held during a callback, a `SetEvent`, a `PulseEvent` or a
wait. The
period lock is held across its `NtSetTimerResolution` call, so that two
threads' begin and end calls reach the NT call in the order their counts
changed.

**3. The timer thread (D502 item 1's details).**
- `timeSetEvent` makes the command event (auto-reset) and the timer
  (`CreateWaitableTimerExW(NULL, NULL,
  CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, TIMER_ALL_ACCESS)`, a
  synchronization timer) on the caller's thread the first time, then starts
  the thread with `CreateThread` and sets `THREAD_PRIORITY_TIME_CRITICAL`
  through the handle, without waiting for the thread to run (a call from a
  `DllMain` must not wait on the loader lock). If any of the three fails,
  `timeSetEvent` returns NULL and the next call tries again.
- The thread pins winmm (`GetModuleHandleExW` with
  `GET_MODULE_HANDLE_EX_FLAG_PIN`), as mmdevapi's workers do (D481): code
  that may run on it cannot be unloaded. It never ends; whether Windows'
  thread ends after the last kill is **to check**
  (`event-threads-after-kill`).
- Its loop: under the table's lock, read the interrupt time
  (`RtlGetInterruptTimePrecise`) and take the due event with the earliest
  deadline (ties in the order the events were set); release the lock, run
  it, take the lock again and finish it. When nothing is due, arm the timer
  with a relative due time (the earliest deadline less now, in 100 ns) and
  wait for the timer or the command event; with no event, wait for the
  command event alone. `timeSetEvent` and `timeKillEvent` set the command
  event. An early wake re-arms.
- *A run.* `TIME_CALLBACK_FUNCTION` calls `lpTimeProc(uTimerID, 0, dwUser,
  0, 0)` (the `TIMECALLBACK` of `mmiscapi2.h`: `DWORD_PTR` user data);
  `TIME_CALLBACK_EVENT_SET` calls `SetEvent` and
  `TIME_CALLBACK_EVENT_PULSE` `PulseEvent` on the handle given as
  `lpTimeProc`; a failure of either is ignored (the handle is the
  program's).
- *Overdue.* When a periodic event is taken, its next deadline is the first
  deadline after now on its grid (`first deadline + k × period`), never
  "now plus the period": a late wake or a slow callback gives one run, then
  the grid resumes (D253's rule; D502 item 1). This is decided at the take,
  before the callback runs, so a callback slower than the period is followed
  by one run at once and then the grid. Whether Windows catches up instead
  is **to check** (`event-overdue-*`).
- *A one-shot event* stays in the table, with no further deadline, until
  its callback returns; then it is removed. So `timeKillEvent` from inside
  its own callback answers `TIMERR_NOERROR`, and after the callback (or
  after it fired) `MMSYSERR_INVALPARAM`: it no longer exists. **To check**
  (`event-oneshot kill-after-fire`, `event-kill-self-*`).
- *Kill.* `timeKillEvent(id)` removes the event under the lock, so no run
  of it starts afterwards. If the event's callback is running on the timer
  thread, the event was set with `TIME_KILL_SYNCHRONOUS` and the caller is
  not the timer thread, it waits until that run finishes: the timer thread
  counts finished runs in a word it wakes with `RtlWakeAddressAll`, and the
  caller waits with `RtlWaitOnAddress` until the count passes the value it
  read under the lock. Without the flag, or on the timer thread, it returns
  at once. As on Windows, a synchronous kill that holds what the callback
  waits for deadlocks.
- *Table and IDs.* At most 256 events at once; one more answers NULL and
  logs `winmm: 256 timer events are set; timeSetEvent refused` once per
  process. IDs start at 1, grow by one, skip 0 and any ID still in the
  table on the 32-bit wrap, so an ID is not reused while the process could
  still hold it (D502). Windows' shape is **to check** (`event-id-*`).

**4. Argument answers (D502 item 1).**
- `uDelay` outside `[wPeriodMin, wPeriodMax]` (1 to 1,000,000), so also 0:
  NULL (documented: "the function returns an error").
- `fuEvent`: bits other than `TIME_PERIODIC`, `TIME_CALLBACK_EVENT_SET`,
  `TIME_CALLBACK_EVENT_PULSE` and `TIME_KILL_SYNCHRONOUS` give NULL; SET and
  PULSE together give NULL (the page: "may also include *one* of the
  following values"). **To check** (`event-bad-*`).
- A NULL `lpTimeProc` with `TIME_CALLBACK_FUNCTION`: NULL, so the timer
  thread never calls address 0 (fail visibly at the call that is wrong).
  With SET or PULSE, the handle is not checked when the event is set (a
  NULL or bogus handle is accepted and its SetEvent fails on each run).
  **To check** (`event-bad-null-proc`, `event-bad-event-set-*`).
- `uResolution` is accepted with any value and changes nothing (D502).

**5. Period requests (D502 item 2's details).**
- Counts are kept per value for at most 64 distinct values held at once;
  a 65th distinct value, or a count at `u32::MAX`, answers
  `TIMERR_NOCANDO` and logs once.
- The request is `NtSetTimerResolution(min(period × 10,000, u32::MAX),
  TRUE, &actual)` whenever the smallest held value changes, and
  `NtSetTimerResolution(0, FALSE, &actual)` when the last count goes. D345
  keeps one request per process, so a new smallest value replaces the
  earlier one.

**6. The other answers.**
- `timeGetDevCaps`: `ptc` NULL, or `cbtc` below `sizeof(TIMECAPS)` (8),
  `TIMERR_NOCANDO` (documented: "The ptc parameter is NULL, or the cbtc
  parameter is invalid"); otherwise `{1, 1000000}` in the first 8 bytes and
  `MMSYSERR_NOERROR`. A larger `cbtc` is accepted. **To check**
  (`timecaps-<size>`).
- `timeGetSystemTime`: `cbmmt` below `sizeof(MMTIME)` (12, `mmsyscom.h`)
  answers `TIMERR_STRUCT` (`TIMERR_BASE + 33`, the header's only time
  structure-size code), a NULL `pmmt` with a full size `TIMERR_NOCANDO`
  (as `timeGetDevCaps` documents for NULL), and otherwise `wType =
  TIME_MS`, `u.ms = timeGetTime()` and `TIMERR_NOERROR` (documented: "The
  system time is returned in the ms member"). **To check**
  (`systime-<size>-<type>`, `systime-null`).
- `mmsystemGetVersion`: `0x030A`, version 3.10, the version of the Windows
  3.1 multimedia extensions whose presence the page says the function was
  made to test. The value is not documented; **to check**
  (`mmsystem-version`).

**7. Pages re-read on 2026-11-28, and the corrections to D502.**
- `timeBeginPeriod` (learn.microsoft.com, timeapi.h, updated 2024-02-22):
  `TIMERR_NOCANDO` "if the resolution specified in uPeriod is out of
  range"; the matching remark D502 quotes. *Correction:* D502 item 2 calls
  the request "per process, as on Windows 10 2004 and later". The page says
  that since 2004 the call "no longer affects global timer resolution", but
  that "for processes which call this function, Windows uses the lowest
  value (that is, highest resolution) requested by any process". minwine
  gives a process its own request only (D345's difference, kept); and the
  Windows 11 rule for occluded or minimized windows is not followed.
- `timeEndPeriod` (same date): `TIMERR_NOCANDO` "if the resolution
  specified in uPeriod is out of range", and nothing else. *Correction:*
  D502 item 2 gave `TIMERR_NOCANDO` for an end with no matching begin and
  cited the "You must match each call" remark as if it settled that answer;
  the page documents no answer for it. The answer stays minwine's choice,
  **to check** (`period-end-unmatched`, `period-end-never`).
- `timeGetTime` (same date): the wrap at 2^32 ms, the advice to use
  differences, a default precision of "five milliseconds or more" that the
  period functions refine. As D502 read it.
- `timeGetSystemTime`, `timeGetDevCaps`, `TIMECAPS` (same date): as item 6.
  D502 item 4 marked the size check of `timeGetDevCaps` "to check": the page
  settles the NULL answer and leaves only what "invalid" means.
- `timeSetEvent` (previous-versions dd757634, archived): the delay range
  rule, "the multimedia timer runs in its own thread", the flag tables, NULL
  on failure, and `TIME_KILL_SYNCHRONOUS` "prevents an event from occurring
  after the timeKillEvent function is called". As D502 read it.
- `timeKillEvent` (dd757630): `MMSYSERR_INVALPARAM` "if the specified timer
  event does not exist". As D502 read it.
- `TimeProc` (dd757631): `uMsg`, `dw1` and `dw2` are "Reserved; do not use".
  D502's zero values are minwine's choice (still **to check**).
- `mmsystemGetVersion` (dd757342): deprecated; "returns the current version
  number of the Windows Multimedia Extensions software". No value.
- `MMTIME` (dd757347): `UINT wType` and a union whose largest member is
  8 bytes (12 bytes in all, `mmsyscom.h` packs it to 1).
- `CreateWaitableTimerExW` (synchapi.h, updated 2024-11-20):
  `CREATE_WAITABLE_TIMER_HIGH_RESOLUTION` (0x2) "for time-critical
  situations when short expiration delays on the order of a few
  milliseconds are unacceptable", Windows 10 1803 and later. As D345 and
  D502 use it.

**Rules out.**
- A static import of a winmm name the DLL does not export resolving to
  anything but the fail-closed thunk, or a stub export to avoid it.
- Waiting for the timer thread to start inside `timeSetEvent`.
- Calling a callback, `SetEvent` or `PulseEvent` with the table's lock held.
