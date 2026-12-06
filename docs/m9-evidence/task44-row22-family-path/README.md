# Task 44 row 22: the family path's wait/signal cost against the local path

Measured on 2026-12-06 for row 22 of `docs/m9-kernel-evaluation.md`. D272
left "the cost of the family path relative to the local one (a benchmark is
Task 44's if it matters)". The user asked for the benchmark on 2026-12-06.
These are measurements only. Nothing in the engine, the arena or the runtime
changed.

## Workloads

Two new common workloads (`tests/bench/manifest.txt`, `tests/bench/README.md`),
each shaped as `event-ping-pong` (`tests/guest-progs/bench_event.c`): 20,000
round trips of `SetEvent(ping)` then `WaitForSingleObject(pong, INFINITE)`,
with the partner doing the reverse. Every wait must return `WAIT_OBJECT_0` or
the program fails; the count of round trips is the checksum.

| workload | program | objects | under minwine |
|---|---|---|---|
| `event-ping-pong` (existing, the local path) | `bench_event.c` | two unnamed auto-reset events, two threads | process-local engine objects with the guest fast path (D421, D422) |
| `event-ping-pong-process` | `bench_event_process.c` | two unnamed auto-reset events with inheritable handles; the program starts its own exe (`answer <ping> <pong>`), which inherits them | promoted to the prefix region when exported to the child (D272); both processes wait on the family path |
| `event-ping-pong-named` | `bench_event_named.c` | two named auto-reset events (names carry the pid, must be new), two threads | a named event is a region object from its creation (D273, D537, `waits.rs` `create`); the family path without a second process |

`event-ping-pong-process` times only the loop: the child signals `pong` once
when it is ready, and the parent waits for that (or the child's exit) before
the timed batch. The child exits with the number of round trips it answered,
and the parent checks that this equals its own count (`bench_reap`).

A same-process variant was added because promotion is not needed to reach
the family path: every root process joins the prefix's object region at
start (`runtime::nt_layer` calls `join_prefix`, D537), and every named
event, mutex and semaphore is created there. This also means the existing
`named-object-open-local` opens region objects, not engine objects.

## Commands and exit codes

Host: AMD Ryzen 7 9800X3D (8 cores, 16 threads), Linux 7.3.6-3-cachyos,
governor `performance`, EPP `performance`, boost on; load average 0.98
before, 0.97 after (`load.txt`); nothing else heavy ran. Revision `7392dcbc`
with this slice's uncommitted changes (the two programs, the manifest and
README rows, the ready count in `xtask/src/bench.rs`); no runtime code
differs from `7392dcbc`.

1. `cargo xtask guest-progs`: exit 0.
2. `cargo xtask bench --check`: exit 0 (35 workloads).
3. A trial, `cargo xtask bench --engines minwine,wine,proton --warmups 0 --samples 1 event-ping-pong event-ping-pong-process event-ping-pong-named`:
   exit 0 (protocol check only, not filed).
4. **The run:** `timeout 3000 cargo xtask bench --engines minwine,wine,proton --warmups 5 --samples 30 event-ping-pong event-ping-pong-process event-ping-pong-named`:
   exit 0. The harness builds the release CLI and release guest DLLs, runs
   each workload once per engine per round in a rotating order (interleaved),
   and discards the 5 warmup rounds. Files: `metadata.txt`, `samples.tsv`,
   `summary.tsv`, `report.md`, `final-conditions.txt`, `bench.log`. The
   launch logs stayed in the local run directory
   `target/bench/7392dcbc5d01-dirty/cachyos-pc/1796574547372890210-248483/`.
5. **A probe for the local gateway path** (not a manifest workload):
   `probe_event_alertable.c` is `event-ping-pong` with
   `WaitForSingleObjectEx(.., TRUE)`. Under minwine an alertable wait never
   takes the guest fast path (D421), so the round trip goes through the
   gateway and the process's own engine: the local path without D421. Built
   outside the tree with the guest-progs flags
   (`x86_64-w64-mingw32-clang -O1 -Wall -Werror -e entry -Wl,--subsystem,console -nostdlib -lkernel32 -ffreestanding -fno-builtin -I tests/guest-progs`).
   `probe_interleave.sh` ran it with the three workloads' release exes under
   the same release `minwine`, 35 interleaved rounds (5 warmups), its own
   prefix: exit 0, every launch exit 0 (`probe-samples.txt`;
   `summarize_probe.py probe-samples.txt` gives `probe-summary.txt`).
6. **Profile:** `perf record -F 20000 -e cycles:u` over 10 launches of each
   of `bench_event_named.exe`, `bench_event_process.exe` and the probe (exit
   0 each); `perf report --sort comm,dso,symbol --percent-limit 1.2` in
   `perf-flat.txt`. Context switches from `getrusage(RUSAGE_CHILDREN)` around
   3 launches of each (`rusage.py`, `rusage.txt`). `strace` is not installed
   and `perf` tracepoints are refused (`perf_event_paranoid` 2), so system
   calls were not counted one by one.
7. Wine's synchronization backend: a `wine` launch of
   `bench_event_process.exe` in the run's Wine prefix left 175 descriptors of
   `/dev/ntsync` open in `wineserver`, so the host Wine 11.23 uses ntsync.
   Proton's backend was not checked.

## Results: ns per round trip, 30 samples per engine and workload

From `summary.tsv` (median, IQR, p95, min to max):

| workload | minwine | wine 11.23 | GE-Proton11-7 |
|---|---|---|---|
| `event-ping-pong` (local) | 121.0 (5.8), p95 127.8, 108.1 to 130.6 | 2,037.9 (370.3), p95 2,356.9 | 2,045.0 (270.1), p95 2,272.1 |
| `event-ping-pong-process` (family, two processes) | 637.8 (7.9), p95 650.1, 620.9 to 741.0 | 1,815.8 (361.4), p95 2,130.5 | 1,776.9 (211.9), p95 2,013.9 |
| `event-ping-pong-named` (family, one process) | 763.4 (21.5), p95 808.3, 738.4 to 883.3 | 1,918.3 (240.9), p95 2,173.7 | 2,116.0 (304.9), p95 2,505.7 |

The probe run (`probe-summary.txt`, minwine only, same protocol):

| workload | median | IQR | p95 |
|---|---:|---:|---:|
| `event-ping-pong` | 123.9 | 5.3 | 131.2 |
| `event-ping-pong-process` | 638.6 | 6.9 | 649.9 |
| `event-ping-pong-named` | 707.6 | 12.3 | 741.4 |
| probe: local, alertable waits (gateway, no D421) | 380.3 | 22.4 | 418.8 |

**Ratios under minwine.**
- Family against the local fast path: 5.3 (process) and 6.3 (named) in the
  harness run; 5.2 and 5.7 in the probe run.
- Family against the local gateway path (the probe): 1.7 (process) and 1.9
  (named).
- No heavy tail: the family p95 is within 2% (process) and 6% (named) of its
  median, IQR 1 to 3%.

**Against Wine and Proton.** Wine and Proton have one path for both cases
(ntsync objects for Wine). minwine's family round trip is 2.8 times faster
than Wine's and Proton's cross-process one, and 2.5 to 2.8 times faster for
the named variant. Their two-process run is not slower than their one-process
run.

## Why the family path costs more (from the profile and the code)

What was measured:
- **Nobody sleeps.** 30 to 82 voluntary context switches per launch of the
  family workloads, 10 to 16 for the local ones, against 20,000 round trips
  and including process start (`rusage.txt`). Both sides catch the partner's change while they
  poll (D600: a family waiter polls 2 µs before it sleeps). The 250 ms sleep
  cap and the futex wake of a poke are therefore not on this path.
- **The local fast path makes no gateway call** when the partner's change
  arrives during the guest's spin (D421, D422): two `lock cmpxchg` per round
  trip. That is the 121 ns.
- **Every family `SetEvent` and wait crosses the gateway** (D421 excludes
  family objects): `gateway::InProcessGateway::run`, `Runtime::gw_call` and
  `Runtime::dispatch` are about 20% of each family profile. The local gateway
  path (the probe) pays the same crossings and costs 380 ns, so the gateway
  accounts for about 260 of the 517 ns between the local fast path and the
  two-process family path.

What the remaining 260 ns (process) to 330 ns (named) of the probe run are,
inferred from the profile and the code (not measured term by term):
- **The arena lock.** `Family::lock` takes the robust, process-shared
  pthread mutex with `pthread_mutex_timedlock` and reads `CLOCK_REALTIME`
  first, on every lock (`sys::shm::mutex_lock_for`, D537's held-too-long
  report). `__vdso_clock_gettime` is 3 to 5% of each family profile.
  glibc's timed robust lock and its unlock (`__pthread_mutex_clocklock_common`,
  `__pthread_mutex_unlock_full`; offsets resolved at the end of
  `perf-flat.txt`) are about 13% of the two-process profile and at least 5%
  of the one-process profile (above the 1.2% cut).
  A robust mutex does not spin: under contention glibc goes to the futex
  at once, which matches the family workloads' 4 to 10 ms of system time per
  launch against 0 to 2 ms for the probe (`rusage.txt`).
- **Two locks per wait.** A family wait takes the arena lock and then its
  engine lock, registers a waiter slot (a linear scan) and its object bit,
  releases both, polls, and takes both again to test and take (D272).
- **One process is slower than two.** In `event-ping-pong-named` both threads
  also share one engine, whose `std` mutex shows contention
  (`Mutex::lock_contended`, 3% of the named profile, absent from the
  two-process one); two processes have an engine each.

Nothing here is a Linux facility that Task 44 evaluates: `futex_waitv`
(row 17) would change sleeping waits, and none sleep here.
