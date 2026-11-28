# D425. Address-wait wakers alert through the runtime again (amends D423) (M9)

- **Status:** active
- **Recorded:** 2026-11-23
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

ntdll's `RtlWakeAddressSingle` and `RtlWakeAddressAll` (and the SRW locks,
condition variables, critical sections and thread pool built on them) alert
the threads they wake with `NtAlertThreadByThreadId` again, as before D423.
They no longer try to set `ALERTED` on the target's arena word first. The
rest of D423 stays: the arena alert words, the runtime's alert and wait on
them, and the waiter's `take_alert` before `NtWaitForAlertByThreadId`. The
user made this call on 2026-11-23, after the measurements below.

**Why.** On the reference PC (Ryzen 7 9800X3D, 16 threads), D423 made
`threadpool-work` slower and nothing faster
(`docs/m9-evidence/thread-alert-wakers/`, ns per operation, medians of
interleaved rounds):

- Master before and after D423's merge (50 rounds): 509 → 531.
  `srw-contention` and `critical-section-contention` did not move. A run
  executed about 8% more user-mode instructions.
- Master with D424 too, with each half of D423's guest change turned off
  (40 rounds): as merged 519; the waker's attempt off 505; the waiter's
  `take_alert` off 523; both off 510. The whole cost is the waker's
  attempt.
- Why it costs: in `threadpool-work`, about 99% of the alerts that reach the
  runtime are for a thread that is already asleep (a temporary counter in
  the runtime's alert: about 34,600 of 35,000 with the waker's attempt off).
  So the attempt almost never saves the call, and every wake pays for it
  before making the call anyway.
- Measured and left out: starting the waker's attempt with a CAS on the
  guessed word instead of a read, so that a failed attempt takes the cache
  line exclusive once for the runtime's own CAS. 518 against 518: the cost
  is not that extra fetch of the line.

**What it rules out.** A guest-side alert to a thread that is not asleep
comes back only with a workload where wakes often find their thread awake
and that gets faster with it; none of the benchmark set does
(`event-ping-pong` uses events, and the lock workloads did not move either
way).

`nt_types::fastsync::alert` and `guest_common::fastsync::alert_thread` are
removed with their only caller. `docs/abi.md` ("Alert word") says who sets
`ALERTED` now.
