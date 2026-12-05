# Task 44 input: the timer scheduler on the io_uring reactor, second run

**Status: inputs only, no results yet.** At the user's request (2026-12-05),
this re-measures `task44-item3-timers-on-reactor/` (2026-11-17) on current
`master`, and adds a count of NT-layer lock contention. The count tests the
first run's unexplained result: reads 17 to 19% faster under timer load.
These are measurements for row 11 of `docs/m9-kernel-evaluation.md`. No
decision is made here, and Task 44 stays `[TODO]`.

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

The workloads are the first run's `bench_timer_*.c` (in
`../task44-item3-timers-on-reactor/`) and `bench_iocp_read.c`.

## Why a second session

The first session's cloud environment could not fetch the pinned SDL3 and
FAudio archives: GitHub refused the archive path. FAudio 26.11 has no other
allowed source, and the runtime does not link without it. The user chose to
run the measurement in a session on another environment rather than link a
substitute FAudio.
