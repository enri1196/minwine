# D722 evidence: the waitable timers on the io_uring reactor

Measured 2026-12-05, for the PR that implements D722. The old code is
`b14cd81` (the `minwine-timers` thread with its timerfds). The new code is
`3ce5d46` (one absolute `IORING_OP_TIMEOUT` per clock on the reactor). Each
was built as its own release binary, and both ran in interleaved rounds.

**Result: no measurable difference on this host, in either direction.** Every
old-against-new range overlaps, in both runs. The one large median gap
(set + cancel in r1) is gone in r2.

## Host

- Intel Xeon Processor @ 2.30GHz, KVM guest (a shared cloud VM), `nproc` 4.
- Linux 6.18.44-fc-v1252, below the 7.3 minimum of D216. The ring and every
  required opcode worked.
- rustc 1.100.1 (20ddd0171 2026-11-25).
- The same host as `../task44-item3-timers-on-reactor-r2/`. It is noisy:
  idle timer lateness is 60 to 90 µs at p50. A quieter host would be needed
  to see differences of a few µs.

## Builds

- Old: a worktree at `b14cd81`, `cargo build --release -p cli`.
- New: `3ce5d46` in the main tree, the same command.
- Both link the pinned SDL 3.4.20 and FAudio 26.11 built for the r2 run.
  Their archives were rebuilt from the upstream tags and matched the pinned
  SHA-256s (see the r2 README). llvm-mingw 20261006.
- The guest DLLs and programs are the same for both builds (no guest code
  changed). The workloads are the first run's `bench_timer_set.c`,
  `bench_timer_1ms.c` and `bench_timer_1ms_io.c`, `tests/guest-progs/bench_iocp_read.c`,
  and the new `bench_timer_1ms_pipe.c` here.

## The new workload: timers while the reactor carries I/O

`bench_timer_1ms_pipe.c` runs the 1 ms waitable-timer loop of
`bench_timer_1ms.c`. Meanwhile a reader thread keeps one overlapped 512-byte
read on the server end of an overlapped byte-type named pipe, and a writer
thread feeds the client end.

The first version let the writer run freely. It kept the pipe full, so
about 1,400 of 115,000 reads went through the reactor; the rest completed at
once on the calling thread. The writer now runs in lock step: it writes one
chunk only after a read has returned `ERROR_IO_PENDING`. Every read then
pends on the reactor.

## Do the reads reach the reactor? Yes

To check, both builds were rebuilt once more with the r2 lock counter
(`gateway::lockstats` and its dump from
`../task44-item3-timers-on-reactor-r2/experiment.patch`, nothing else). These
builds were not committed. The run is `lockstats.txt` (5 interleaved rounds,
`MINWINE_LOCK_STATS=1`). Medians:

| workload | build | reads | pended | `reactor` lock acquisitions | `timers` lock acquisitions |
|---|---|---|---|---|---|
| `waitable-timer-1ms-pipe` | old | 7,366 | 100% | 7,480 | 1,001 |
| `waitable-timer-1ms-pipe` | new | 7,894 | 100% | 8,994 | 0 |
| `waitable-timer-1ms-io` | old | 455,014 | — | 0 | 1,001 |
| `waitable-timer-1ms-io` | new | 458,203 | — | 1,000 | 0 |

- `MWIOPENDED` reports that every read of the pipe workload pended.
- In the old build, the reactor (`minwine-io`) took the NT-layer lock about
  once per read: it published each completion. In the new build it also ran
  the timer passes: about 1,000 more acquisitions, and none on a
  `minwine-timers` thread.
- The `waitable-timer-1ms-io` workload's cached file reads never reach the
  reactor (D392). Its reactor count in the new build is the timer passes
  alone. So that workload measures timers beside I/O, not on the I/O thread.
  The pipe workload is the one that measures D722's case.

## Commands

```
python3 -I docs/m9-evidence/d722-timers-on-the-reactor/interleave_bin.py 10 target/guest/system32 \
  old=/home/user/minwine-old/target/release/minwine new=target/release/minwine \
  -- target/guest-progs/bench_timer_set.exe target/guest-progs/bench_timer_1ms.exe \
     target/guest-progs/bench_timer_1ms_io.exe target/guest-progs/bench_timer_1ms_pipe.exe \
     target/guest-progs/bench_iocp_read.exe
```

It ran twice, as r1 and r2 (`r1.txt`, `r2.txt`). The lock-stats run used the
same runner with the two instrumented binaries and `MINWINE_LOCK_STATS=1`, on
the pipe and `-io` workloads, for 5 rounds (`lockstats.txt`). The output
files are unedited.

## Results

Medians of 10 interleaved rounds, r1 / r2. The ranges are in the run files.

| workload | metric | old | new |
|---|---|---|---|
| `timer-set-cancel` | ns per set + cancel | 2,282 / 1,216 | 1,309 / 1,230 |
| `waitable-timer-1ms` | lateness p50 µs | 83 / 63.5 | 87.5 / 71 |
| | lateness p99 µs | 240.5 / 176 | 241 / 165 |
| `waitable-timer-1ms-io` | lateness p50 µs | 79.5 / 67 | 73 / 71 |
| | lateness p99 µs | 288 / 192 | 225.5 / 173 |
| | reads completed | 535,151 / 529,364 | 505,073 / 556,943 |
| `waitable-timer-1ms-pipe` | lateness p50 µs | 80.5 / 73 | 84 / 77 |
| | lateness p99 µs | 229 / 185.5 | 251 / 195 |
| | reads completed (all pended) | 7,428 / 7,957 | 7,591 / 8,260 |
| `iocp-read` (control) | ns per read | 1,305 / 1,336 | 1,405 / 1,388 |

## Answers

- **Timer lateness while the reactor carries I/O** (`-pipe`): the new p50 is
  3.5 / 4 µs higher and the p99 22 / 9.5 µs higher. The ranges overlap
  fully: r1 p50 58–93 against 65–106 µs, r2 63–86 against 68–99 µs. On this
  host that is no measurable difference. The first run's Ryzen showed an
  8 µs delay on the reactor under I/O; a delay of that size would be hidden
  in this host's noise.
- **I/O throughput under timer load** (`-pipe`): no loss. The new medians
  are 2% / 4% higher, and the ranges overlap (r1 6,158–8,559 against
  6,449–8,866).
- **Set + cancel:** inconclusive. r1's new median is 43% lower, but r2's is
  1% higher, and the ranges overlap in both runs. The new design merges
  wakes by design (one wake per burst of sets, and no wake for a cancel).
  The unit test `a_burst_of_sets_asks_for_one_wake` shows the merging. This
  host's noise hides its effect on the time.
- **Idle lateness and cached-file I/O:** no difference.
- **Control** (`iocp-read`, no timer): the new medians are 4 to 8% higher,
  and the ranges overlap (1,239–2,007 against 1,241–2,188 ns). This is
  noise, as the r2 run showed for the same workload.
- **Threads:** a timer process runs `minwine-io` and no `minwine-timers`
  (the sanity runs and the `no_minwine_timers_thread_exists` test).

## Files

- `bench_timer_1ms_pipe.c`: the new workload. To run it, copy it to
  `tests/guest-progs/` and build with `cargo xtask guest-progs`.
- `interleave_bin.py`: the runner, one binary per mode.
- `r1.txt`, `r2.txt`, `lockstats.txt`: the runs' output.
