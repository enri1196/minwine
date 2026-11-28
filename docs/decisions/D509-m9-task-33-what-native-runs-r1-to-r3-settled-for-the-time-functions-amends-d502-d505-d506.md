# D509. M9 Task 33: what native runs r1 to r3 settled for the time functions (amends D502, D505, D506)

- **Status:** active
- **Recorded:** 2026-11-28
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

**Decision.** The "to check" points of D502 and D505 that the three native
runs settle are settled as below. Where Windows agrees with minwine's
choice, the point is closed. Where Windows differs, minwine now answers as
Windows does: `crates/winmm`, `guest-dlls/winmm`, their host tests and the
fixture `m9_winmm` follow. The changes are six: `timeGetSystemTime(NULL)`
answers `TIMERR_STRUCT`; `timeBeginPeriod`/`timeEndPeriod` accept every
value from 1 up; `timeSetEvent` accepts a NULL function and SET with PULSE;
`timeKillEvent` answers `TIMERR_NOCANDO` for an event that does not exist
and `TIMERR_NOERROR` for ID 0; an overdue periodic event catches up, one
run per missed deadline; and IDs take Windows' shape. This is Task 33's
slice 3, taken by the agent within the task's instructions and D503 ("each
answer to check against the probe"); the user's rule that native evidence
outranks documentation-based guesses (2026-11-28) decides each difference.

**The evidence** (filed unedited, read, never edited):
- r1: run 46173802511, `windows-2025` (Windows Server 2025 Datacenter 24H2,
  10.0.26100.33828), no audio device: `m9_winmm_probe` in
  `docs/m9-evidence/task33-winmm-probe-r1-windows/`.
- r2: run 46174330441, `audio=scream`, no endpoint:
  `docs/m9-evidence/task33-winmm-probe-r2-windows/`.
- r3: run 46177838678, `audio=scream`, no endpoint, from commit bc7b81f:
  the probe in `docs/m9-evidence/task33-winmm-probe-r3-windows/` and
  `m9_winmm` itself in its native mode (D506 item 3) in
  `docs/m9-evidence/task33-winmm-r3-windows/m9_winmm/` (exit 17, its
  `differs` lines cited below as "r3 `differs <family> <what>`").
- The probe's time lines are identical in the three runs except measured
  times. A line is cited as "r1 `<name>`".

Microsoft Learn pages re-read on 2026-11-28: timeBeginPeriod and
timeGetSystemTime (timeapi.h, updated 2024-02-22), timeSetEvent
(dd757634, archived, updated 2021-12-02) and timeKillEvent (dd757630,
archived, updated 2021-12-02).

**1. Settled: Windows agrees.**
- *mmsystemGetVersion* is `0x030A` (r1 `mmsystem-version 0x30a`).
- *timeGetDevCaps*: `{1, 1000000}` with 8, 12 or 16 bytes, `TIMERR_NOCANDO`
  with 0, 4 or 7 bytes, the structure untouched, and for NULL
  (`timecaps-*`); r3's `caps: ok`.
- *timeGetSystemTime* with 12 or 16 bytes writes `TIME_MS` whatever
  `wType` held, with a value between two `timeGetTime` reads; below 12
  bytes `TIMERR_STRUCT` (129) with the structure untouched
  (`systime-<size>-<type>`).
- *Period counts*: 0 is `TIMERR_NOCANDO` for begin and end (`period-begin-0
  97`, `period-end-0 97`); each value has its own count (`period-begin-5-a`
  to `period-end-5-c`); an end with no begin left and an end never begun
  are `TIMERR_NOCANDO` (`period-end-1-unmatched 97`, `period-end-7-never
  97`): D505 item 7's choice holds. The resolution follows the smallest held
  value and returns to 156,250 when none is held (`period-resolution-after-
  begin-1 ... 10000`, `held-2-10 ... 20000`, `held-10 ... 100000`,
  `held-none ... 156250`), and a value coarser than 15.625 ms changes
  nothing (`held-16 ... 156250`), which D345's clamp already gives.
- *timeGetTime* has `GetTickCount`'s base within a tick (`clock-rel-*
  tgt-tick=` between -7 and 2 ms over the runs), never goes back
  (`clock-tgt-backwards 0`), and with `timeBeginPeriod(1)` steps by 1 ms
  (`clock-steps-tgt-period1 301 1 1`). Without a period Windows' steps are
  1 to 3 ms (`clock-steps-tgt-noperiod 165 1 3`, 162, 173): finer than the
  page's "five milliseconds or more", coarser than minwine's 1 ms always,
  which D502 item 3 keeps (do better where possible). Windows' value lags
  its interrupt time by 5 to 14 ms (`tgt-interrupt=`); minwine's is the
  interrupt time itself (D502 item 3), a kept difference no program can
  rely on. r3's `clock: ok`.
- *timeSetEvent's arguments*: a delay of 0 or past 1,000,000 ms is NULL, 1
  and 1,000,000 are accepted (`event-bad-delay*`); `uResolution` 0 and
  1,000,000 are accepted (`event-bad-res0`, `-res-big`) and a resolution of
  50 does not change a 10 ms cadence (`event-res50-mean-period 10.5`, 9.5);
  the unknown bits 0x4, 0x200 and 0x8000 give NULL (`event-bad-flag-*`); an
  EVENT_SET handle that is NULL or bogus is accepted
  (`event-bad-event-set-null`, `-bogus`).
- *The callback*: `uMsg` 0, `dw1` and `dw2` 0, the user data and the ID as
  given, on a thread that is not the caller's, at priority 15
  (`THREAD_PRIORITY_TIME_CRITICAL`) (`event-callback-*`); a 20 ms one-shot
  fires once after 20 ms (`event-oneshot`); periodic events of 10 ms keep
  their period (`event-periodic 51`, `-mean-period 10.0`).
- *One thread*: every callback of every event runs on one thread, the same
  for one-shot and periodic events, never two at once
  (`event-periodic-thread same`, `-thread-vs-oneshot same`, `event-two-*`);
  the process has one more thread while events run and still after the
  last kill and at the end (`event-threads-during 1`, `-after-kill 1`,
  `-end 1`): D505 item 3's thread that never ends.
- *Events*: EVENT_SET sets a manual-reset event once and an auto-reset one
  every period (`event-set-manual id wait=0 after=0`,
  `-auto-periodic-wakes-200ms 21`); EVENT_PULSE releases the waiter and
  leaves the event reset (`event-pulse id waiter=0 after=258`); r3's
  `event: ok`.
- *Kills*: with `TIME_KILL_SYNCHRONOUS`, a kill from another thread waits
  for the running callback (`event-kill-sync 0 waited=yes took=63.0
  later-calls=0`); without it, the kill returns at once
  (`event-kill-async 0 waited=no took=0.0 later-calls=0`), and in both no
  callback runs afterwards; a kill from the callback itself answers
  `TIMERR_NOERROR` and does not wait, with or without the flag
  (`event-kill-self-async 0 calls=3`, `-sync 0 calls=3`); r3's `kill-sync:
  ok`. A fired one-shot event no longer exists (`event-oneshot-kill-after-
  fire` is an error).

**2. Changed: timeGetSystemTime with NULL (amends D505 item 6).** A NULL
`pmmt` with a full size answers `TIMERR_STRUCT` (129), not
`TIMERR_NOCANDO` (r1 `systime-null 129`, r3 `differs systime null got 129
want 97`). So any NULL pointer or size below 12 is `TIMERR_STRUCT`.

**3. Changed: the values timeBeginPeriod and timeEndPeriod accept (amends
D502 item 2 and D505 items 5 and 7).** Windows accepts every value from 1,
past `wPeriodMax`: `period-begin-max+1 0`, `period-end-max+1 0`,
`period-begin-ffffffff 0`, `period-end-ffffffff 0` (r3 `differs period
begin-max+1 got 0 want 97` and the two lines after it), although both
pages document `TIMERR_NOCANDO` "if the resolution specified in uPeriod is
out of range". Only 0 is refused. A value past 1,000,000 has its own count,
as every value: the probe always ends what it began, so whether Windows
matches an end of such a value without a begin, or counts it with another
value, is **to check** (the probe asks it in the next run, D510 item 8).
Its resolution request saturates (`min(period × 10,000, u32::MAX)`, D505
item 5) and D345 clamps it to 156,250, which changes nothing, as on
Windows. 64 distinct values at once and the logged refusal stay (D505).

**4. Changed: timeSetEvent's NULL function and SET with PULSE (amends D505
item 4).**
- A NULL `lpTimeProc` with `TIME_CALLBACK_FUNCTION` is accepted (r1
  `event-bad-null-proc id kill=0`, r3 `differs bad null-function got 1
  want 0`). What Windows does when such an event fires is not observed (the
  probe kills it at once; calling address 0 would end the probe). minwine
  keeps the event, with its period and kills, and calls nothing when it
  fires; **to check** only if a run can survive the call.
- `TIME_CALLBACK_EVENT_SET | TIME_CALLBACK_EVENT_PULSE` is accepted (r1
  `event-bad-set-and-pulse id kill=0`, r3 `differs bad set-and-pulse got 1
  want 0`). Which one Windows does is not observed; minwine sets the event
  (the first flag in the page's table), **to check** (the probe's next run
  prints it, D510 item 8).

**5. Changed: timeKillEvent's answers (amends D502 item 1 and D505 item
3).** An ID that is not an event answers `TIMERR_NOCANDO` (97), not the
documented `MMSYSERR_INVALPARAM` (11): a bogus ID, a second kill, a
one-shot event after it fired and an event after it killed itself (r1
`event-kill-bogus 97`, `event-kill-twice 97`, `event-oneshot-kill-after-
fire 97`, `event-kill-self-*-again 97`; r3 `differs bad kill-bogus`, `bad
kill-b-twice`, `oneshot kill-after-fire` and the four `kill-self
*-again` lines, each `got 97 want 11`). ID 0, which is never an event,
answers `TIMERR_NOERROR` (r1 `event-kill-zero 0`, r3 `differs bad kill-0
got 0 want 11`) and does nothing.

**6. Changed: an overdue periodic event catches up (amends D502 item 1 and
D505 item 3).** A 10 ms event whose first callback takes 45 ms gets four
callbacks back to back when that callback returns, then the next one at
the following grid point, and all 30 in 300 ms (r1 `event-overdue-intervals
45.1 0.0 0.0 0.0 5.0 10.0 ...`, r2 `46.0 0.0 0.0 0.0 4.0 ...`, r3 the
same; `event-overdue-calls-300ms 30`). The deadlines at 20, 30, 40 and 50
ms after the set, missed while the first callback ran until about 55 ms,
each run once at once, and the 60 ms one at 60 ms. r3's `m9_winmm` shows
the same from the fixture's side: `differs overdue then-grid got -39 want
1` and `differs overdue grid-phase got 60 want 1` mean its third callback
ran 3.9 ms before the first grid point after the slow callback, 6.0 ms into
the period, that is right after the slow callback, as one of the catch-up
runs. So D253's one-run rule is not winmm's: when a periodic event is
taken, its next deadline is its deadline plus the period, always; a
deadline already past is due at once and is taken again, in deadline
order with the other events. Missed deadlines are never dropped and the
grid never drifts. How many runs Windows catches up after a long stall
(minutes, a suspended process) is not observed; minwine runs every one.

**7. Changed: the IDs' shape (amends D505 item 3).** Two events set one
after the other get IDs 17 apart, and an event set after the kill of the
one before it an ID 16 after it (r1 `event-id-delta-two 17`,
`event-id-delta-after-kill 16`; the same in r2 and r3). minwine's IDs are
now `serial × 16 + (slot mod 16)`: a serial that grows by one at each set
(28 bits, wrapping) and the index of the table slot the event takes (the
lowest free one), which gives both deltas. IDs stay non-zero and never
repeat an ID still in the table. That Windows' low four bits are a slot,
and whether Windows also holds at most 16 events, are **to check**; the
table keeps 256 slots (D505 item 3). Programs never see more than the
differences.

**8. The first deadline (r3 `differs periodic before-first-deadline got 1
want 0`).** In the fixture's `periodic` family one callback of a 2 ms
event ran more than 0.5 ms before its first deadline, measured from a QPC
read taken before `timeSetEvent`; the probe's first callback of a 10 ms
event came after 9.1 ms in r3 (`event-periodic-first-delay`, 10.1 in r1).
Windows' deadlines appear to be whole milliseconds of a clock that lags
the interrupt time (item 1), so a first run can come up to about a
millisecond early. minwine keeps its deadlines in 100 ns interrupt time and
never runs early (D502 item 1); a program cannot rely on the early run. The
fixture's check stays strict under minwine and allows 1.5 ms natively.

**9. The fixture (amends D506 items 2 and 3).** `m9_winmm` checks the
changed answers (items 2 to 7) as Windows gives them, and its `overdue`
family now checks the catch-up: the deadlines missed while the slow
callback ran each get one callback within 3 ms after it returned, the
next callback comes at the next grid point, and at least 25 callbacks come
in 300 ms. Its header names r3 and says which checks are Windows' observed
answers. The case gains no `native-windows` profile yet: r3 ran the
fixture as it was before this entry (exit 17); the next native run of the
changed fixture is what the case can name (D506 item 4).

**Still to check:** an end of a value past 1,000,000 without a begin; what
fires for a NULL function and for SET with PULSE; the catch-up after a long
stall; whether Windows holds at most 16 events; everything the probe has
not asked.

**Rules out.**
- Dropping missed deadlines of a periodic event (D253's one-run rule) in
  winmm.
- `MMSYSERR_INVALPARAM` from `timeKillEvent`, or `TIMERR_NOCANDO` for a
  period past `wPeriodMax`, against r1 to r3.
- Calling address 0 for a NULL function.
- Making minwine's timers early, or its `timeGetTime` lag, to look like
  Windows' jitter.
