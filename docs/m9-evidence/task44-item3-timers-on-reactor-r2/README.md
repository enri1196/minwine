# Task 44 input: the timer scheduler on the io_uring reactor, second run

**Status: measured 2026-12-05. Inconclusive for the move. The lock hypothesis
could not be tested, because the I/O workload no longer reaches the reactor.**
At the user's request (2026-12-05), this re-measures
`task44-item3-timers-on-reactor/` (2026-11-17) on current code, and adds a
count of NT-layer lock contention. These are measurements for row 11 of
`docs/m9-kernel-evaluation.md`. No decision is made here, and Task 44 stays
`[TODO]`.

## The main finding

On current code, the reads of `waitable-timer-1ms-io` never reach the
reactor. D392 (recorded 2026-11-20, three days after the first run) tries an
asynchronous regular-file read on the calling thread first, with
`preadv2(RWF_NOWAIT)`. The workload reads 4 KiB of a cached file, so every
read completes there.

- The `reactor` role took the NT-layer lock **0 times** in every mode and
  every round. The reads show up under `other`, the guest threads (about 2.1
  million acquisitions per run).
- So the first run's read gain (17 to 19%) cannot appear in this workload,
  and the run cannot say whether it came from lock contention.
- No environment setting turns D392 off without adding a delay.
  `MINWINE_IO_URING_HOLD_MS` also turns D392 off, but it accepts only 1 to
  60,000 ms. Testing the hypothesis needs a workload whose reads miss the
  page cache, or a temporary switch for D392. Neither is in this run.

## Host

- Intel Xeon Processor @ 2.30GHz, KVM guest (a shared cloud VM), `nproc` 4.
- Linux 6.18.44-fc-v1252. This is **below the 7.3 minimum of D216**. The
  io_uring reactor started and ran normally.
- rustc 1.100.1 (20ddd0171 2026-11-25).
- Commit `14d6893`, the branch `claude/gifted-lamport-jolffv`. Its code is
  identical to `69036f4`, the patch's base (`git diff 69036f4 HEAD` touches
  only `docs/`).
- This VM is noisy. Idle timer lateness is about 80 µs at p50 here, against
  4 µs on the first run's Ryzen 7 9800X3D. The numbers are not directly
  comparable with the first run.

## Build and the pinned dependencies

- CI's SDL3 packages and `xz-utils`, from Ubuntu's archive.
- llvm-mingw 20261006 (the CI pin),
  `llvm-mingw-20261006-ucrt-ubuntu-22.04-x86_64.tar.xz`, from the GitHub
  release. SHA-256
  `5f9c6ed95b2d4bdb2869a488c5fd5857fbdabcf288a0aa3eb1da43f6a08d8ab4`. The
  repository records no hash for it.
- SDL 3.4.20 and FAudio 26.11. This environment also refused GitHub's
  `archive/refs/tags/` URLs (HTTP 403 from the session's proxy), as in the
  first session. Anonymous git reads of the two public repositories are
  allowed. Each archive was rebuilt from its upstream tag:
  `git archive --format=tar --prefix=<dir>/ <tag> | gzip -n -6`.
  Both came out byte-identical to the pins:
  - SDL `release-3.4.20` (commit `f00dc919ca35`):
    `5cb56d4223a41283f3c2baf6f1263fba171692409ae405a50417a7c8e7e28deb`;
  - FAudio `26.11` (commit `0c4237580798`):
    `8fcd197678ad1ab5c95f0901c3770d8d76c1d8b1da819f6873db599807ad7d03`.

  `cargo xtask sdl-build` and `cargo xtask faudio-build` checked the hashes
  again ("verified ... and unpacked") and built them. No other version or
  source was used.
- `git apply experiment.patch` applied cleanly and compiled. **No fix was
  needed.**
- `cargo xtask guest-dlls --release`, `cargo xtask guest-progs` (with the
  first run's `bench_timer_*.c` copied into `tests/guest-progs/` for the
  run), and `cargo build --release -p cli`.

## Sanity check

`bench_timer_set.exe` and `bench_timer_1ms.exe` ran once per mode, with the
thread names sampled from `/proc/<pid>/task/*/comm` during the run:

- `MINWINE_TIMERS_ON_REACTOR=0`: `guest-main minwine minwine-clock
  minwine-timers`;
- `MINWINE_TIMERS_ON_REACTOR=1`: `guest-main minwine minwine-clock
  minwine-io`, with no `minwine-timers`.

Both modes fired the timers: `waitable-timer-1ms` printed 500 operations,
with `MWPASSES` 1001 (separate thread) and 1000 (reactor).

## Commands

```
python3 -I docs/m9-evidence/task44-item3-timers-on-reactor-r2/interleave_env2.py 10 target/release/minwine target/guest/system32 \
  sep=MINWINE_TIMERS_ON_REACTOR=0 ring=MINWINE_TIMERS_ON_REACTOR=1 \
  sep_lk=MINWINE_TIMERS_ON_REACTOR=0,MINWINE_LOCK_STATS=1 ring_lk=MINWINE_TIMERS_ON_REACTOR=1,MINWINE_LOCK_STATS=1 \
  -- target/guest-progs/bench_timer_set.exe target/guest-progs/bench_timer_1ms.exe target/guest-progs/bench_timer_1ms_io.exe target/guest-progs/bench_iocp_read.exe
```

Run twice, as r1 and r2. The output is in `r1.txt` and `r2.txt`, unedited.
`sep` and `ring` are the timing modes. `sep_lk` and `ring_lk` count lock
acquisitions, which adds work to each one.

## Results

Medians of 10 interleaved rounds, r1 / r2. The ranges (min to max) are in
the run files.

| workload | metric | `sep` | `ring` | `sep_lk` | `ring_lk` |
|---|---|---|---|---|---|
| `timer-set-cancel` | ns per set + cancel | 1,832 / 1,561 | 1,474 / 1,300 | 1,956 / 1,681 | 1,622 / 1,445 |
| | timer passes | | | 12,384 / 11,575 | 6,505 / 7,273 |
| | `other` contended / wait µs | | | 8,209 / 6,786; 3,971 / 3,153 | 5,453 / 5,104; 3,350 / 2,204 |
| `waitable-timer-1ms` | lateness p50 µs | 85 / 78.5 | 85 / 78 | 81.5 / 80.5 | 80 / 83.5 |
| | lateness p99 µs | 219 / 181.5 | 217.5 / 174.5 | 214 / 176.5 | 209.5 / 176.5 |
| `waitable-timer-1ms-io` | lateness p50 µs | 76.5 / 74.5 | 78.5 / 78 | 79.5 / 82 | 75.5 / 75 |
| | lateness p99 µs | 230 / 180 | 204 / 175.5 | 202.5 / 181.5 | 217.5 / 190 |
| | reads completed | 545,630 / 540,751 | 543,311 / 475,121 | 510,364 / 548,854 | 495,809 / 552,741 |
| | timer passes | | | 1,001 / 1,001 | 1,000 / 1,000 |
| | `reactor` acquired | | | 0 / 0 | 0 / 0 |
| | `timers` contended / wait µs | | | 326 / 343; 716 / 265 | 330 / 322; 325 / 330 |
| | `other` contended / wait µs | | | 1,962 / 2,148; 19,223 / 15,039 | 1,963 / 2,058; 17,101 / 15,291 |
| `iocp-read` (control) | ns per read | 1,296 / 1,711 | 1,356 / 1,741 | 1,727 / 1,752 | 1,323 / 1,616 |

## Answers

**1. Does `ring` still beat `sep`?**

- *Set + cancel:* the `ring` median is 20% / 17% lower (1,474 / 1,300
  against 1,832 / 1,561 ns), and the counting modes agree (17% / 14%). The
  ranges overlap widely (r1: 1,159–3,183 against 1,150–3,078 ns), so on this
  host the time alone is inconclusive. The pass counts repeat the first
  run's cause: the reactor ran about half as many passes (6,505 / 7,273
  against 12,384 / 11,575), because it merges wakes. The guest threads met
  a held lock less often on the reactor (5,453 / 5,104 against
  8,209 / 6,786 contended acquisitions).
- *Idle lateness:* no difference. p50 and p99 are within 1 to 7 µs between
  the modes, on a host whose lateness is about 80 µs at p50.
- *Lateness under I/O:* no difference. The first run's 8 µs extra delay on
  the reactor does not appear, as expected now that the reads do not run on
  the reactor.
- *Reads under timer load:* no gain. The ranges overlap completely (r1:
  `sep` 400,316–573,373, `ring` 451,272–564,011; r2: 406,683–593,809 against
  409,970–573,310). The first run's 17 to 19% gain does not reproduce, but
  this workload no longer exercises the reactor ("The main finding").
- The first run's host is different and much quieter. Its numbers are not
  directly comparable with these.

**2. Lock contention on `waitable-timer-1ms-io`.**

- `reactor` role: 0 acquisitions, 0 contended, 0 wait, in `sep_lk` and
  `ring_lk`, in both runs. The reads completed on the guest threads.
- The guest threads (`other`): about 2.0–2.2 million acquisitions, about
  2,000 contended, 15–19 ms of waiting per run. The two modes are within
  each other's range.
- The timer pass (`timers` role): about 320–340 contended acquisitions in
  both modes. The wait was 716 / 265 µs (separate thread) against
  325 / 330 µs (reactor), inside each other's range.
- Timer passes: 1,001 (separate thread) and 1,000 (reactor), as in the
  first run.
- Whether lock contention explains the first run's read gain: **not
  answered.** The reactor never took the lock in this workload, so there is
  no reactor contention to compare. The run shows only that, without the
  reactor in the read path, the two timer modes give the same read
  throughput.

**3. The `iocp-read` control.** The four modes stay within noise. The
medians are 1,296–1,752 ns, and every mode's range covers the others'
(about 1,240 to 2,070 ns, with single outliers of 3,926 and 6,098 ns in r1). The control
also reads a cached file, and its `reactor` count is 0 too.

## Files

- `experiment.patch`, against `69036f4`:
  - the first run's `prototype.patch`, unchanged except its pass printout;
  - a pass counter for both modes;
  - `gateway::lockstats`: with `MINWINE_LOCK_STATS` set, every acquisition
    of the NT-layer lock through the gateway is counted per thread role
    (`reactor` for `minwine-io`, `timers` for `minwine-timers` or a timer
    pass run on the reactor, `other` for everything else), with the
    contended acquisitions and their wait time. It prints
    `MWLOCK <role> acquired= contended= wait_ns=` and `MWPASSES` on stderr
    at process exit.
  - The patch is an experiment and is not for the tree. It uses `eprintln!`
    and has no fallback when the ring is off, like the first prototype.
- `interleave_env2.py`: the first run's `interleave_env.py`, extended to any
  number of modes, several variables per mode, and the `MWLOCK` and
  `MWPASSES` lines.
- `r1.txt`, `r2.txt`: the two runs' output.

The workloads are the first run's `bench_timer_*.c` (in
`../task44-item3-timers-on-reactor/`) and `bench_iocp_read.c`.
