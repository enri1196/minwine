# D820. God of War (2018)'s wider frame-time spread was D819's debug guest DLLs, and a wait trace diagnostic (amends D819)

- **Status:** active
- **Recorded:** 2026-12-11
- **Milestone:** M10
- **Amended by:** —
- **Superseded by:** —

**Decision.** D819 measured God of War (2018)'s idle main menu at a p95 of
6.989 ms under minwine against 6.469 ms under Proton. That spread came
from the run's guest DLLs, not from minwine's waits or timers. All 57
minwine-built DLLs in that run's System32 were debug builds.

- **The runner:** `cargo xtask targets run` builds only the host engine in
  the requested profile. It uses whatever `target/guest/system32` holds
  (docs/m9-target-runs.md, D741). An earlier `cargo xtask steam-check` or
  `cargo xtask guest-dlls` build had left debug DLLs there.
- **Remeasured with release guest DLLs:**
  - p95 is 6.533 ms against Proton's 6.469 ms;
  - p99 is 6.774 ms against 6.731 ms;
  - the frame-time deviation is 0.217 ms against 0.153 ms;
  - the mean is still 6.250 ms;
  - system CPU is 22.4 % against Proton's 23.7 %.
- **No wait or timer code changes.** The game's frame limiter is a
  user-mode busy wait on `QueryPerformanceCounter`. No timed OS wait
  paces its frames.
- **What is added:** the diagnostic that showed this,
  `MINWINE_TRACE_WAITS` (docs/abi.md, "M10 wait trace").
- **What remains:** most of the remaining gap is on the Vulkan call path.
  See "What remains" below.

## The diagnostic

`MINWINE_TRACE_WAITS=<file>` in minwine's host environment
(`crates/runtime/src/wait_trace.rs`) traces the gate calls that wait,
sleep, yield or set timers.

**What a record holds:**

- the kind, the guest thread, and the requested timeout or due time;
- the time from the gate's entry to its return, on the monotonic clock.

**The lateness histograms (5 µs bins), per (kind, thread, rounded
request):**

| Call | Lateness measured |
|---|---|
| delay or timed-out wait | elapsed less the request |
| wait a timer ended | elapsed less the time to the timer's expiry |
| wait another thread ended | from that thread's alert or signal to the return |

**The rest of the output:**

- the scheduling hints and names `NtSetInformationThread` sets;
- each guest thread's host thread id;
- an optional raw log of the first records of a window.

**Cost:**

- Off, the gate pays one `OnceLock` load per call. The bench below is
  unchanged.
- On, every traced call takes one lock. The raw log's rewrites add their
  own pauses, so a traced run's frame times are not evidence.

## Observed: the traced runs

Each traced run was one launch of the D819 menu workload with
`MINWINE_TRACE_WAITS_FROM=120`, `_FOR=60`, and release guest DLLs.
The runs:

- `20261211T140811Z`
- `20261211T142002Z`
- `20261211T143133Z`, whose numbers are below.

All are local, under `target/targets-run/god-of-war-2018/`.

**What paces the frame: no timed OS wait.**

- There is no `Sleep(0)`, no `NtYieldExecution`, and no waitable-timer
  wait per frame.
- No `NtSetTimerResolution` call was made in the window.

**Main thread 256:**

- It runs at 98.8 % of a core (`/proc/<pid>/task/*/schedstat`).
- The static disassembly of `GoW.exe` shows the limiter: it takes the
  target from the cap, then spins with `pause` and
  `QueryPerformanceCounter` until the target passes.
- Its signal to the render-submit thread (320) comes every 6250.3 µs on
  average, with a deviation of 98.6 µs.

**Per-frame wakes, from the alert or signal to the return:**

| Thread | Wait | p50 | p99 |
|---|---|---|---|
| 320 (render submit) | `NtWaitForSingleObject` | 10 µs | 15 µs |
| dxvk-cs, dxvk-frame | `NtWaitForAlertByThreadId` | 5 µs | 10 µs |
| dxvk-submit, dxvk-descriptor | `NtWaitForAlertByThreadId` | 5 µs | 5 µs |

**The job workers (272 to 292):** semaphore waits, about 2,400 releases
per second.

- p50 is 5 µs and p99 is 215 to 230 µs.
- The tail does not correlate with the frame intervals: r = 0.01 against the
  largest worker wake per frame.

**Sleeps:**

- Thread 372 sleeps 4 ms about 245 times per second. It is late by
  53.5 µs on average (p50 55 µs, p99 140 µs). That is D391's 50 µs
  slack, since no 1 ms resolution request is held. It is off the frame
  path.
- Thread 264 sleeps 500 ms and is late by 55 µs.

**Waitable timers:** used only by short helpers.

- A due time of −100 or −1000 (10 µs or 100 µs), then a wait with no
  timeout.
- 29 timer waits in the window.

**Scheduling:**

- Run-queue wait is 0.04 to 0.34 ms per second per thread, so preemption
  does not explain the spread.
- The game sets thread priorities and two ideal processors. D75 records
  these and does not apply them, and the run-queue numbers give no reason
  to change that.

**Where the frame-to-frame variance is:** 320's wake to the moment
dxvk-cs goes idle after the present.

- This span takes 3740 µs on average, with a deviation of 179 µs.
- The frame-to-frame change in it has a deviation of 222 µs, while the
  limiter's own interval varies by 98.6 µs.

So the variance is CPU work on the critical path after the limiter, not
the wake-ups.

## The cause, shown

| Run (`target/targets-run/god-of-war-2018/`) | Guest DLLs | median | p95 | p99 | 1% low | stdev | CPU |
|---|---|---|---|---|---|---|---|
| Proton, `20261211T130407Z-proton`, m1..m5 (D819) | Proton's | 6.248 | 6.469 | 6.731 | 6.903 | 0.153 | 23.6 to 23.8 % |
| `20261211T132625Z-minwine`, m1..m5 (D819) | debug | 6.243 | 6.989 | 7.330 | 7.529 | 0.435 | 28.6 to 28.8 % |
| `20261211T153858Z-minwine`, m1 (the same debug DLLs, put back) | debug | 6.242 | 6.977 | 7.319 | 7.540 | 0.425 | 29.1 % |
| `20261211T150337Z-minwine`, m1..m5 (this decision's real case) | release | 6.311 | 6.533 | 6.774 | 6.894 | 0.217 | 22.3 to 22.7 % |

Frame times are in ms; CPU is MangoHud's system CPU load.

**How the debug builds were identified:**

- D819's `system32.sha256sums` lists 67 files.
- 57 of them are byte-for-byte equal to the debug outputs in
  `guest-dlls/target/x86_64-pc-windows-gnu/debug/`, built at 12:31 local
  time.
- The other 10 are equal in every run: DXVK's and vkd3d-proton's DLLs,
  and D735's three absent-DLL images.

**The reproduction:**

- Those 57 files were copied back for one launch (`20261211T153858Z`). It
  reproduced D819's numbers to within 0.012 ms.
- `cargo xtask guest-dlls --release` then restored the release set. Its
  hashes are equal to `20261211T150337Z`'s.

## Windows' documented behaviour, checked against the trace

None of these needed a change. The game relies on none of them per
frame.

- **SetWaitableTimer**
  (learn.microsoft.com/windows/win32/api/synchapi/nf-synchapi-setwaitabletimer):
  - `lpDueTime` is in 100 ns units, and a negative value is relative;
  - "The actual timer accuracy depends on the capability of your
    hardware";
  - `timeBeginPeriod` changes the resolution.
  - The trace shows only one-shot helpers.
- **timeBeginPeriod**
  (learn.microsoft.com/windows/win32/api/timeapi/nf-timeapi-timebeginperiod):
  - from Windows 10 version 2004 the request is per process;
  - it does not improve `QueryPerformanceCounter`.
  - "Wait Functions and Time-out Intervals"
    (learn.microsoft.com/windows/win32/sync/wait-functions) ties a
    time-out's accuracy to the system clock's resolution.
  - No request was made in the window. Thread 372's 4 ms sleeps end about
    55 µs late, well inside one system clock tick.
- **Sleep and SwitchToThread**
  (learn.microsoft.com/windows/win32/api/synchapi/nf-synchapi-sleep,
  learn.microsoft.com/windows/win32/api/processthreadsapi/nf-processthreadsapi-switchtothread):
  - `Sleep(0)` gives up the rest of the time slice to a ready thread;
  - `SwitchToThread` yields only on the current processor.
  - Neither appears in the window.
- **QueryPerformanceCounter**
  (learn.microsoft.com/windows/win32/sysinfo/acquiring-high-resolution-time-stamps):
  - read from the TSC with no system call, in tens to hundreds of cycles;
  - minwine's is user-mode, about 14 ns a call (D109, the `qpc` bench
    below).
  - The limiter's spin depends on it, and it matches.
- **Scheduling Priorities**
  (learn.microsoft.com/windows/win32/procthread/scheduling-priorities):
  - the highest-priority ready thread runs;
  - the game's +1 and +2 threads would preempt on Windows.
  - On this host no thread waits in the run queue long enough for that to
    matter, so D75 stands.

**Inferred, not observed:** that bare-metal Windows paces this menu with
the same busy-wait limiter. The limiter is in `GoW.exe`'s own code, so
this is likely. No native run has measured it.

## What remains

With release guest DLLs, minwine's p95 and p99 are within 1 % of Proton's.
The deviation is 0.217 ms against 0.153 ms. The median is 6.311 ms against
6.248 ms, a left-skewed distribution with the mean still 6.250 ms.

**Where dxvk-cs's user time goes.** `perf record -e cycles:u` sampled
dxvk-cs for 20 s in run `20261211T152855Z`, with the trace on:

| Code | Share of dxvk-cs's user cycles |
|---|---|
| the minwine binary (the Vulkan gate call path) | 56.6 % |
| guest code (DXVK and the game) | 28.5 % |
| radv | 9.4 % |
| libc | 5.4 % |

**Within minwine's 56.6 %:**

| Function | Share |
|---|---|
| `gate_entry` | 12.0 % |
| `minwine_guest_copy` (the argument block) | 9.0 % |
| `dispatch_nr` and `dispatch` | 10.6 % |
| `Engine::raw` | 5.6 % |
| `runtime::vulkan::call` | 4.5 % |
| the default SipHash of `Registry`'s handle maps | 3.0 % |
| `Registry::resolve` | 2.1 % |
| the guest-access reads and writes | 4.2 % |

**Why this matters:**

- Every `vkCmd*` DXVK records is one gate call through this path.
- dxvk-cs's work sits between the limiter and the present, so its time
  and its variance reach the frame times.
- Cutting this path is a Vulkan design matter (D754), outside the waits
  and timers. It is left for a follow-up.

**The runner:**

- It still takes System32 as it finds it. D819's mix-up can happen again.
- Building the guest DLLs in the engine's profile before a run, or
  refusing a debug set for a release run, would change D741's documented
  behaviour. That is the user's call.

**A native Windows probe** on bare metal, the same menu, 160 fps cap:

- PresentMon frame times (p95, p99, deviation);
- the main thread's limiter spin, from ETW CSwitch and ReadyThread events;
- whether anything in the process requests a finer timer resolution
  (`timeBeginPeriod`, `NtSetTimerResolution`);
- the time from the render thread's wake to the present.

These would set Windows' own spread for this workload. Without them,
Proton is the only reference.

## Bench (`cargo xtask bench --engines minwine --samples 25`)

ns per op, median (IQR). "Before" is the tree before the trace, "after"
is with it, off.

| Workload | Before | After |
|---|---|---|
| qpc | 13.808 (0.047) | 13.841 (0.071) |
| event-ping-pong | 122.565 (7.195) | 122.470 (8.330) |
| wait-multiple | 32.256 (0.201) | 32.279 (0.170) |
| sleep-1ms | 1,050,295.8 (253.2) | 1,050,198.2 (386.4) |

## Files

- **The diagnostic:**
  - `crates/runtime/src/wait_trace.rs`;
  - `crates/runtime/src/dispatch.rs` (`dispatch` hands traced calls to
    it, and the rest of the old body is `dispatch_nr`);
  - `crates/runtime/src/lib.rs`;
  - `crates/nt-layer/src/lib.rs` (`thread_id_of`).
- **Documentation:**
  - `docs/abi.md`, "M10 wait trace (D820)";
  - `crates/cli/src/main.rs`, the help text.
- **Evidence:** `docs/m10-evidence/god-of-war-2018-frametimes/`:
  - `compare-minwine-d820-over-proton.txt`;
  - `minwine-d820-frametimes.tsv`;
  - the README's D820 section.
