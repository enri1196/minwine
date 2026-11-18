# Task 44 input: the timer scheduler's poll loop on the io_uring reactor

Measured 2026-11-17 on `feat/full_io_uring` (`56f4dd0`), at the user's request
("it is worth getting some numbers for 3 and 4"). This is item 3 of the
io_uring follow-ups that D360 left open. These are measurements only. No
decision has been made, and the prototype is not in the tree.

## What was compared

The timer scheduler (D253, `crates/runtime/src/timers.rs`) is one host thread,
`minwine-timers`. It waits in `poll` on a monotonic timerfd, a realtime
timerfd and a wake eventfd. Each pass does three things:

1. takes the NT-layer lock;
2. fires what is due and reads the next deadlines;
3. re-arms both timerfds.

Only waitable timers (`NtSetTimer`) use it today. Sink timers (D254) have no
user yet.

The prototype (`prototype.patch`, applied to `56f4dd0`) keeps the timerfds and
the pass unchanged and moves the wait onto the reactor:

- The three descriptors are one-shot reactor polls (`Reactor::poll`,
  `IORING_OP_POLL_ADD`).
- When a poll fires, its sink drains the descriptor, runs the same pass and
  polls again.
- `MINWINE_TIMERS_ON_REACTOR=1` selects it. The process then has no
  `minwine-timers` thread (checked from `/proc/<pid>/task/*/comm`: `guest-main`,
  `guest-thread-16`, `minwine`, `minwine-clock`, `minwine-io`).

Both modes run in the same release binary. `interleave_env.py` alternates
them for 10 rounds and reports medians.

## Workloads

The three guest programs are in this folder (`bench_timer_*.c`). To run them,
build them from `tests/guest-progs/`.

- `waitable-timer-1ms`: a synchronization timer is set 1 ms out and waited
  for, 500 times. The program reports the time per operation and the
  lateness past 1 ms (median, p99, maximum, in µs).
- `waitable-timer-1ms-io`: the same, while a second thread keeps one
  overlapped 4 KiB read in flight on the reactor (`MWIOREADS` counts the
  reads completed).
- `timer-set-cancel`: `SetWaitableTimer` 10 s out, then `CancelWaitableTimer`,
  20,000 times. Each call wakes the scheduler.
- `iocp-read` (r2 only, the existing workload): a control that sets no timer,
  so both modes run the same code there.

## Results

Host: AMD Ryzen 7 9800X3D (16 threads), Linux 7.3.4-1-cachyos. Medians of 10
alternating runs; r1 and r2 are two separate runs (`r1.txt`, `r2.txt`).

| workload | metric | separate thread r1 / r2 | on the reactor r1 / r2 |
|---|---|---|---|
| `timer-set-cancel` | ns per set + cancel | 561 / 564 | 467 / 465 |
| `waitable-timer-1ms` | µs per operation | 1,005.6 / 1,005.5 | 1,006.2 / 1,005.7 |
| | lateness p50 / p99 µs | 4 / 17.5, 4 / 17.5 | 4 / 20, 4 / 19 |
| `waitable-timer-1ms-io` | µs per operation | 1,006.7 / 1,006.4 | 1,011.5 / 1,011.6 |
| | lateness p50 / p99 µs | 5 / 18.5, 4 / 19 | 13 / 17.5, 13 / 20 |
| | reads completed meanwhile | 183,019 / 177,137 | 213,939 / 211,710 |
| `iocp-read` (control) | ns per read | — / 2,928 | — / 2,769 |

Maximum lateness ranges from 20 to 822 µs in both modes, with no pattern
between them.

**Reading the numbers.**

- **Set + cancel: 17% cheaper, but not because of the reactor.** A
  temporary pass counter (`MINWINE_TIMER_PASSES`, not in the patch) showed the
  difference. For the 40,000 wakes of `timer-set-cancel`, the separate thread
  ran about 15,000 passes, and the reactor about 8,000.
  - The reactor merges more wakes into one pass. Between draining the eventfd
    and its next `POLL_ADD`, more wakes pile up.
  - Each pass takes the NT-layer lock that the calling thread needs.
  - A separate thread that merged wakes the same way would get the same gain.
    It is not an effect of sharing the thread.
- **An idle 1 ms timer: no difference.** The median lateness is 4 µs in both
  modes, and p99 is within 2 µs.
- **Under I/O load, the timer is about 8 µs later on the reactor.** The
  median lateness rises from 4–5 µs to 13 µs, the same in every run: the
  expiry waits for the reactor's current batch of completions. Against a
  1 ms period, this is 1%.
- **Under timer load, I/O throughput is 17–19% higher on the reactor.** The
  read ranges do not overlap (209k–217k against 165k–193k), while the
  control's are within 5% of each other and do overlap.
  - Both modes ran the same 1,000 passes, so the gain is not from merged
    passes.
  - The cause is not established. The likely one: a separate pass holds the
    NT-layer lock while the reactor publishes completions, and on the reactor
    the two never compete for it. `perf` here sees only the launcher, not the
    guest process, so this was not checked.
- **One thread fewer per process** that sets a timer.

## What a production version would need

- It must fall back to the thread when the ring is disabled or failed
  (`MINWINE_IO_URING=off`). The prototype does not: its polls fail, and no
  timer fires.
- It has to be shut down with the reactor. The prototype's polls hold the
  timer set until the reactor stops.
- It could replace the timerfds with `IORING_OP_TIMEOUT` (absolute, with
  `IORING_TIMEOUT_REALTIME` for the realtime heap). That was not measured.
  It would save the two `timerfd_settime` calls per pass and the descriptors.
- Merging wakes into fewer passes, the cause of the set + cancel gain, is
  available to either design.

## Files

- `prototype.patch`: the change measured, plus the pass counter used once.
- `bench_timer_1ms.c`, `bench_timer_1ms_io.c`, `bench_timer_set.c`: the
  workloads (MWBENCH protocol 1, with `MWTIMER` and `MWIOREADS` lines).
- `interleave_env.py`: the runner (`python3 -I interleave_env.py 10
  target/release/minwine target/guest/system32 sep=MINWINE_TIMERS_ON_REACTOR=0
  ring=MINWINE_TIMERS_ON_REACTOR=1 <exes>`).
- `r1.txt`, `r2.txt`: the two runs' output.
