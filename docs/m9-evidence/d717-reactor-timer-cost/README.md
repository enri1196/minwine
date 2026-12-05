# D717 evidence: the cost of the reactor's timer path, step by step

Measured 2026-12-05, for PR #19. Six release builds, compared in interleaved
runs:

| build | commit | what it adds |
|---|---|---|
| `old` | `1d81234` (`origin/master`, the commit merged into the PR) | the `minwine-timers` thread with two timerfds and an eventfd |
| `n` | `d2c2406` | D716: the timers on the reactor |
| `p1` | `36c6e57` | item 1: one `io_uring_enter` per loop pass |
| `p12` | `a40b4b2` | item 2: timer expiries before the rest of a batch |
| `p123` | `f377804` | item 3: no wake for a set with a later deadline |
| `p1234` | `ce8a78b` | item 4: the wake is an 8-byte ring read |

**Result.**

- **On par in lateness and throughput:** yes. Every timing range overlaps
  `old` in both runs, on every timer and I/O workload.
- **Cheaper:** yes, in system calls, wakes and lock traffic. On the timer
  thread, a 1 ms timer iteration (one set, one expiry) costs 9.0 calls for
  `old` and 3.1 for `p1234`.
- **Set + cancel is 4.4 times faster:** 1,645 / 1,312 ns for `old`, 371 /
  358 ns for `p123`, with ranges far apart. The set of a 10 s timer no longer
  wakes the reactor, and the guest thread no longer meets a held NT-layer
  lock.
- **Not cheaper:** context switches per expiry (two per iteration in every
  build: one for the set's pass, one for the expiry) and CPU time on the
  timer thread (38 to 43 µs per iteration in every build).

## Host

- Intel Xeon Processor @ 2.30GHz, KVM guest (a shared cloud VM), `nproc` 4.
- Linux 6.18.44-fc-v1252, below D216's 7.3 minimum. The ring and its opcodes
  worked.
- rustc 1.100.1. strace 6.8.
- The same noisy host as `../d716-timers-on-the-reactor/`: idle timer
  lateness is 60 to 90 µs at p50.

## Builds and workloads

- Each build: one worktree, `cargo build --release -p cli` with one shared
  target directory. Again with the r2 lock counter applied, uncommitted, for
  the lock run:
  - `gateway::lockstats` and its dump, from
    `../task44-item3-timers-on-reactor-r2/experiment.patch`;
  - it applied unchanged to all six commits.
- The pinned SDL 3.4.20 and FAudio 26.11. llvm-mingw 20261006.
- One set of guest DLLs and programs for all six: the PR's guest code is
  master's.
- Workloads:
  - `bench_timer_set.c`, `bench_timer_1ms.c`, `bench_timer_1ms_io.c` (the
    first run's, in `../task44-item3-timers-on-reactor/`);
  - `bench_timer_1ms_pipe.c` (`../d716-timers-on-the-reactor/`): every pipe
    read pends on the reactor;
  - `tests/guest-progs/bench_iocp_read.c`, the control.

## Commands

```
B=/home/user/bins  # the six builds, and each with -lk (the lock counter)
M="old=$B/old n=$B/n p1=$B/p1 p12=$B/p12 p123=$B/p123 p1234=$B/p1234"
W="bench_timer_set.exe bench_timer_1ms.exe bench_timer_1ms_io.exe bench_timer_1ms_pipe.exe bench_iocp_read.exe"  # in target/guest-progs/
python3 -I interleave_bin.py 10 target/guest/system32 $M -- $W   # r1.txt, then r2.txt
python3 -I cost.py proc 5 target/guest/system32 $M -- $W         # proc.txt
python3 -I cost.py proc 15 target/guest/system32 $M -- bench_timer_1ms.exe   # proc-1ms-15.txt
python3 -I cost.py strace target/guest/system32 <dir> $M -- $W   # strace.txt
python3 -I interleave_bin.py 3 target/guest/system32 old=$B/old-lk,MINWINE_LOCK_STATS=1 ... -- $W   # lockstats.txt
```

- The timing runs: 10 rounds each. The six builds rotate their order each
  round.
- **`/proc` sampling.** `cost.py proc` polls
  `/proc/<pid>/task/*/{comm,status,schedstat}` every 2 ms while a run lasts.
  It keeps each thread's last sample, at most 2 ms before the process ended.
  The workloads end right after their measured loop. It prints the medians
  over the rounds per operation: voluntary and involuntary context switches,
  and CPU time (`schedstat`'s run time).
- **System calls.** `cost.py strace` runs each workload once under
  `strace -f`. It names each thread from its `prctl(PR_SET_NAME)` and counts
  the calls per thread over the whole run, per operation. Thread and ring
  setup is counted too; it is under 0.1 call per operation. The traces were
  deleted after counting (a 20,000-iteration trace is large). `strace.txt`
  is the count.

## Results: timing (medians, r1 / r2)

| metric | old | n | p1 | p12 | p123 | p1234 |
|---|---|---|---|---|---|---|
| set+cancel ns | 1,645 / 1,312 | 1,259 / 1,289 | 1,334 / 1,533 | 1,207 / 1,248 | 371 / 358 | 387 / 409 |
| 1ms p50 µs | 74 / 76 | 77.5 / 86.5 | 77 / 75.5 | 77.5 / 74.5 | 74 / 69 | 71 / 70.5 |
| 1ms p99 µs | 170 / 202 | 210 / 188 | 174 / 192 | 194 / 175 | 178 / 173 | 172 / 187 |
| 1ms-io p50 µs | 82 / 67.5 | 75.5 / 66.5 | 76 / 69.5 | 78 / 69.5 | 71 / 74 | 81 / 71.5 |
| 1ms-io p99 µs | 258 / 185 | 203 / 179 | 189 / 204 | 217 / 178 | 193 / 202 | 204 / 186 |
| 1ms-io reads | 544,774 / 507,542 | 516,198 / 543,956 | 520,366 / 501,245 | 518,771 / 530,094 | 512,822 / 516,790 | 545,881 / 539,916 |
| 1ms-pipe p50 µs | 73 / 72.5 | 77 / 72.5 | 75 / 72.5 | 70 / 67.5 | 81 / 63.5 | 79 / 72 |
| 1ms-pipe p99 µs | 204 / 183 | 185 / 172 | 177 / 172 | 185 / 168 | 181 / 182 | 176 / 154 |
| 1ms-pipe reads | 8,028 / 7,770 | 7,997 / 8,312 | 7,688 / 7,918 | 8,154 / 7,974 | 7,440 / 8,281 | 7,850 / 8,127 |
| iocp-read ns | 1,217 / 1,206 | 1,227 / 1,249 | 1,226 / 1,216 | 1,425 / 1,214 | 1,278 / 1,215 | 1,230 / 1,231 |

- Set + cancel: `p123` and `p1234` range 342–502 ns. All the others range
  808–2,298 ns. Every other row overlaps across all six builds. The ranges
  are in `r1.txt` and `r2.txt`.

## Results: system calls on the timer thread, per iteration

The timer thread is `minwine-timers` for `old` and `minwine-io` otherwise.
Calls per iteration of the workload's loop:

| workload | old | n | p1 | p12 | p123 | p1234 |
|---|---|---|---|---|---|---|
| `waitable-timer-1ms` (1 set, 1 expiry) | 9.04 | 5.07 | 4.09 | 4.08 | 4.10 | 3.08 |
| `timer-set-cancel` (1 set, 1 cancel) | 2.07 | 0.01 | 0.01 | 0.01 | 0.00 | 0.00 |
| `waitable-timer-1ms-io`, timer thread | 9.96 | 5.99 | 4.95 | 4.99 | 4.96 | 4.00 |
| `waitable-timer-1ms-pipe`, `minwine-io` and `minwine-timers` | 14.88 + 13.50 | 17.90 | 16.78 | 15.04 | 14.66 | 11.26 |
| `waitable-timer-1ms-pipe`, the guest threads | 25.84 | 22.36 | 23.04 | 21.25 | 19.82 | 17.43 |

By call, `waitable-timer-1ms`:
- `old`: `timerfd_settime` 4, `ppoll` 2, `read` 2, `futex` 1.
- `n`: `io_uring_enter` 3, `read` 1, `futex` 1.
- `p1` to `p123`: `io_uring_enter` 2, `read` 1, `futex` 1.
- `p1234`: `io_uring_enter` 2, `futex` 1.

The one `futex` is the wake of the guest's waiting thread, in every build.
So:
- an expiry costs one `io_uring_enter`, against four calls (`ppoll`, `read`,
  two `timerfd_settime`);
- a set that needs a pass costs one, against four;
- a set with a later deadline, and a cancel, cost none. `timer-set-cancel`
  arms a 10 s timer and cancels it. In `old` its sets and cancels woke the
  thread for about half of the iterations.
- The setting thread pays too. In `timer-set-cancel`, `old`'s guest thread
  writes the timer eventfd twice per iteration, once for the set and once
  for the cancel (2.02 calls). From `n` on it makes 0.03: a cancel does not
  wake, and the sets' wakes merge.

The pipe workload's numbers include its reads, about 16 per iteration.

## Results: context switches and CPU time

From `proc.txt` (5 rounds) and `proc-1ms-15.txt` (15 rounds, `-1ms` only).
Medians per iteration:

| workload, thread | old | n | p1 | p12 | p123 | p1234 |
|---|---|---|---|---|---|---|
| `-1ms`, timer thread, voluntary switches | 2.00 | 2.00 | 2.00 | 2.00 | 2.00 | 2.00 |
| `-1ms`, timer thread, CPU µs (15 rounds) | 38.4 | 41.9 | 37.7 | 37.8 | 39.2 | 42.9 |
| `-1ms`, guest main thread, CPU µs (15 rounds) | 42.7 | 45.5 | 45.5 | 45.7 | 42.5 | 45.3 |
| `timer-set-cancel`, timer thread, voluntary switches | 0.002 | 0.068 | 0.052 | 0.047 | 0.000 | 0.000 |
| `timer-set-cancel`, timer thread, CPU µs | 1.24 | 0.41 | 0.47 | 0.42 | 0.01 | 0.01 |
| `timer-set-cancel`, guest main thread, CPU µs | 1.53 | 1.43 | 1.20 | 1.40 | 0.53 | 0.64 |

- Involuntary switches stay below 0.05 per iteration everywhere.
- The 5-round run showed the timer thread's CPU rising to 44.6 µs for
  `p1234`. The 15-round run on the same workload does not repeat it: every
  build lies between 37.7 and 42.9 µs. CPU per expiry is on par.

## Results: the NT-layer lock (`lockstats.txt`, 3 rounds)

Medians of acquisitions / contended acquisitions per run:

| workload, role | old | n | p1 | p12 | p123 | p1234 |
|---|---|---|---|---|---|---|
| `timer-set-cancel`, timer thread | 9,588 / 93 | 2,903 / 66 | 3,017 / 107 | 1,970 / 40 | 3 / 1 | 3 / 0 |
| `timer-set-cancel`, guest | 40,182 / 4,084 | 40,182 / 2,018 | 40,182 / 1,589 | 40,182 / 1,600 | 40,182 / 2 | 40,182 / 2 |
| `-1ms-io`, timer thread | 1,001 / 366 | 1,000 / 440 | 1,000 / 463 | 1,000 / 488 | 1,000 / 446 | 1,000 / 423 |
| `-1ms-pipe`, `minwine-io` | 8,164 / 191 | 8,695 / 255 | 8,468 / 259 | 9,014 / 316 | 9,629 / 251 | 9,593 / 228 |
| `-1ms-pipe`, `minwine-timers` | 1,001 / 407 | — | — | — | — | — |

## Answers, step by step

- **D716 (`n`)**
  - Against the timerfd thread, a 1 ms iteration goes from 9.0 to 5.1
    calls.
  - Set + cancel: the timer thread's passes and lock acquisitions fall to
    about a third (9,588 to 2,903). The wakes already merge.
  - Timing: on par.
- **Item 1 (`p1`)**
  - `io_uring_enter` per 1 ms iteration goes from 3 to 2: the submit before
    each wait is gone.
  - On the pipe workload, 5.30 to 3.62 per iteration.
  - Timing: unchanged.
- **Item 2 (`p12`)**
  - The calls are the same, as expected: the change is about order. The
    pipe workload's `io_uring_enter` count falls again (3.62 to 2.88),
    because a batch now takes the completions that arrive while it is
    published.
  - Timing: unchanged. The unit test shows the order;
    `a_timer_expiry_runs_its_pass_before_the_rest_of_a_batch` fails
    without it.
- **Item 3 (`p123`)**
  - The large step. `timer-set-cancel` goes from 1,207 to 371 ns.
  - The reactor no longer runs a pass for these sets: 3 lock acquisitions
    in all, and no switches.
  - The guest thread's contended acquisitions fall from about 1,600 to 2.
  - The 1 ms loop is unchanged: there the timer has always expired before
    the next set, so nothing is armed and the set has to wake the reactor.
- **Item 4 (`p1234`)**
  - The `read` after each wake goes (1.00 to 0 per 1 ms iteration, 4.10 to
    3.08 calls).
  - On the pipe workload the reactor's calls fall from 14.66 to 11.26, and
    its `futex` calls from 5.15 to 3.61.
  - No `iou-wrk` thread appears in any run: the read of the blocking
    eventfd is not handed to a kernel worker.

## Files

- `cost.py`: the `/proc` and strace counter.
- `interleave_bin.py`: the timing runner, as in `../d716-timers-on-the-reactor/`.
- `r1.txt`, `r2.txt`, `proc.txt`, `proc-1ms-15.txt`, `strace.txt`,
  `lockstats.txt`: the outputs, unedited.
