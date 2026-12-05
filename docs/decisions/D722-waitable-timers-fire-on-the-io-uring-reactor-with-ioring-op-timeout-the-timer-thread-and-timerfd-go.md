# D722. Waitable timers fire on the io_uring reactor with IORING_OP_TIMEOUT; the timer thread and timerfd go (amends D218, D253, D254, D257)

- **Status:** active
- **Recorded:** 2026-12-05
- **Milestone:** M9
- **Amended by:** D723
- **Superseded by:** —

**Decision.** The process's io_uring reactor (D257, thread `minwine-io`) fires the
waitable timers and the host timer sinks (D253, D254). It keeps one
`IORING_OP_TIMEOUT` armed per clock: an absolute monotonic one
(`IORING_TIMEOUT_ABS`) for relative due times and periods, and an absolute
realtime one (`IORING_TIMEOUT_ABS | IORING_TIMEOUT_REALTIME`) for absolute
due times. When one expires, the reactor runs D253's firing pass under the
NT-layer lock. The `minwine-timers` thread, `sys::timer::TimerSet` and its two
timerfds and eventfd are removed, with no fallback: a process that cannot
create the ring cannot set a timer, and `NtSetTimer` fails with
`STATUS_NOT_SUPPORTED`, as asynchronous file I/O already does (D257). timerfd
is no longer a required building block (D218).

The user made this call on 2026-12-05, ahead of Task 44, which is still
`[TODO]` behind Task 43. Their reasons: the measurements show no regression
from the move and some gains, and it concentrates the runtime's host waiting
in io_uring, so the runtime uses fewer kinds of descriptors. The measurements
are row 11 of `docs/m9-kernel-evaluation.md`,
`docs/m9-evidence/task44-item3-timers-on-reactor/` (2026-11-17) and
`docs/m9-evidence/task44-item3-timers-on-reactor-r2/` (2026-12-05).

**What stays.** D253's object model, signal and APC rules, generations,
deadline heaps and lazy deletion are unchanged. So is the pass:
`fire_due(mono, real)`, then `timer_deadlines()`, under the NT-layer lock,
with D254's sinks and D277's family-timer watch. D254's sink interface and
D502's winmm thread are unchanged. Only the host side that waits for the
deadlines changes.

**Arming.**
- `user_data` takes a new reactor kind for timer timeouts. It carries the
  clock and a generation counted per clock. ASYNC_CANCEL entries aimed at
  timeouts get a second new kind.
- A timeout is submitted with completion count 0, so it is a pure timer. Its
  expiry completes with `-ETIME`.
- After each pass, the reactor compares each clock's earliest deadline with
  the timeout armed for that clock:
  - If nothing is armed, or the deadline is earlier, it cancels the armed
    timeout (`IORING_OP_ASYNC_CANCEL` on its `user_data`) and submits a new
    one with the next generation.
  - If the deadline is later, or there is none, the armed timeout stays. Its
    expiry runs a pass that fires nothing and re-arms. That costs one lock
    acquisition. Re-arming on every later deadline would cost two submissions
    and two completions.
- A completion of an older generation, or `-ECANCELED`, is stale and ignored.
- `IORING_OP_TIMEOUT_REMOVE` with `IORING_TIMEOUT_UPDATE` would re-arm in
  place. It is not used, because it would add a required opcode. TIMEOUT and
  ASYNC_CANCEL are already required (D257).

**When a pass runs.**
- When the armed timeout of the current generation expires.
- When a set has asked for one. `NtSetTimer`, `NtSetTimer2`,
  `set_sink_timer` and `start_family_timers` change the NT layer first, then
  set a pending flag. They write the reactor's eventfd only when the flag was
  clear, so a burst of sets costs one wake. The reactor clears the flag
  before it takes the lock for the pass, so a set that lands during the pass
  wakes it again.
- `NtCancelTimer`, `NtCancelTimer2` and `cancel_sink_timer` do not wake the
  reactor. A cancel only removes a deadline, and the armed timeout covers
  what remains.
- The setter does not compare its deadline with the armed one to skip the
  wake. Family timers (D277) and the orphan watch make that comparison more
  than a field read. A later measurement may add it.

**Ring room.**
- The data path's room check keeps slots for the timer operations, as it does
  for the wake poll: per clock, the armed timeout, its cancel and the new
  timeout, so six slots.
- Timer operations never wait in the backlog. A ring full of pending reads
  does not delay arming a timer.
- The reactor's own internal timers (held requests, retries) stay on the
  wait's relative timeout, unchanged.

**Start and stop.**
- The reactor starts lazily, as before (D257). The first timer set or family
  timer start creates it if the first asynchronous request has not.
- A process with timers and no asynchronous I/O now runs `minwine-io` in
  place of `minwine-timers`. That is still one runtime thread.
- At wind-down the reactor cancels its armed timeouts. It does not wait out a
  far deadline.

**Disabled ring.**
- When the ring is unavailable (`MINWINE_IO_URING=off`,
  `kernel.io_uring_disabled`, a refused `io_uring_setup`, or a missing
  opcode, as D257 lists), `NtSetTimer` and `NtSetTimer2` fail before
  changing anything, with `STATUS_NOT_SUPPORTED` in place of D253's
  `STATUS_INSUFFICIENT_RESOURCES`. `set_sink_timer` returns that status too.
- The first failure logs the reason once, through the reactor's existing
  message. That message now names both asynchronous file I/O and waitable
  timers.
- `NtCreateTimer` still succeeds, so the failure appears at the first set.
- A child that inherits armed family timers on such a host refuses its
  bootstrap, as it does today when the scheduler cannot start (D278).
- D218 already makes this host profile unsupported. A program that ignores a
  failed `SetWaitableTimer` and then waits on the timer waits forever there.
  This is accepted, and is the cost of having no fallback.

**The realtime clock.**
- An absolute `IORING_TIMEOUT_REALTIME` timeout is an absolute
  `CLOCK_REALTIME` hrtimer in the kernel, the same as a timerfd armed with
  `TFD_TIMER_ABSTIME`. So a clock step moves the deadline as before (D253).
- This is argued from the kernel's code, not tested. Stepping the realtime
  clock needs `CAP_SYS_TIME`, and a time namespace cannot offset
  `CLOCK_REALTIME`.
- The tests fire an absolute due time on the realtime timeout.
- Neither kind of timer is subject to timer slack, so D391 is unaffected.

**Amends.**
- D253: its "Firing" paragraph. The scheduler is now the reactor, not a
  thread with timerfds, and a set does not always wake it.
- D254: the sinks fire on the reactor's thread.
- D257: the sentence that keeps the waitable-timer scheduler's own `poll`
  loop, and the "Disabled ring" paragraph, which now covers timers too.
- D218: timerfd leaves the required building blocks, which are now pidfd,
  eventfd and inotify.
  - The capability check `timerfd.create` (R5 in
    `docs/m9-validation-matrix.md`) becomes `io_uring.timeout`: an absolute
    timeout armed on each clock completes with `-ETIME`. Like D218's other
    probes, it checks a working operation.
  - `sys::timer` keeps the clock readings (`monotonic_ns`, `realtime_ns`)
    and loses the timerfd code.

**Rules out.**
- A fallback timer thread, and any second timer path beside the reactor.
- timerfd in the runtime.
- Folding monotonic deadlines into the reactor's wait timeout. That would be
  a second mechanism beside the realtime timeout, for no measured gain.
- A host thread per timer.

**Evidence required before the PR merges.** Put it in
`docs/m9-evidence/d722-timers-on-the-reactor/`:
- unit tests for the arming rules above;
- the timer and io_uring conformance cases: `m9_timer`, `m9_timer_probe`,
  `m9_timerqueue`, `m9_winmm`, `m9_winmm_nodevice`, `m9_uring*` and
  `m9_iocp_pending`;
- interleaved benchmarks of the old code against the new, on the first run's
  workloads plus one where the reactor carries I/O (pipe reads, which D392
  leaves on the ring):
  - timer lateness while the reactor carries I/O;
  - the throughput of that I/O under timer load.
