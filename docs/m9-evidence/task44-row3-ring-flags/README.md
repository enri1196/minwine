# Task 44 row 3: `COOP_TASKRUN`, `SINGLE_ISSUER` and `DEFER_TASKRUN` on the reactor's ring

Measured on 2026-12-06 for row 3 of `docs/m9-kernel-evaluation.md` (Task 44,
slice 3). These are measurements only. The flag prototype (`prototype.patch`)
was applied while measuring and then reverted: `crates/sys` and
`crates/runtime` are at `bc11c07e`. What stays in the tree is a new common
workload, `iocp-pipes` (`tests/guest-progs/bench_iocp_pipes.c`, its manifest
and README rows, and the ready count in `xtask/src/bench.rs`).

**Result.** No flag changes any timing outside the noise, on any workload,
in two runs. `SINGLE_ISSUER` does not fit the ring as it is created today,
and `DEFER_TASKRUN` breaks one rule of D723. Details below.

## 1. The ring's issuer rules, from the code and the kernel

From the code (codegraph: `sys::uring::Ring::new`, `runtime::io::{make, start, push, Loop::run, Loop::enter, Loop::publish, Loop::wind_down}`):

- **The ring is created on a guest thread and used on another.** `make`
  runs on the first guest thread that needs the reactor (through `start`,
  from `Executor::ready`, `submit` or a timer set). It calls `Ring::new`
  there, which also registers the opcode probe, and then moves the `Ring`
  into the new `minwine-io` thread (`Loop::new(s, ring).run()`).
- **After that, one thread issues.** Only `Loop` holds the `Ring`. Every
  push, `io_uring_enter` (`Loop::enter`, `wind_down`) and reap is on
  `minwine-io`. Guest threads never touch the ring: they queue a `Command`
  under a mutex and write the eventfd (`push`), which is not a ring call.
- **Every reap follows an enter with `GETEVENTS`**, except in `publish`
  (D723 item 2), which re-reads the completion queue between completions
  without a system call so that a timer expiry that arrives mid-batch runs
  before the rest of the batch.
- The ring's descriptor is close-on-exec (`io_uring_install_fd` passes
  `O_CLOEXEC`), and a child process is started with `clone3` and a stub
  that makes only raw system calls before `execve`
  (`crates/sys/src/process.rs`), so no ring is used across a process
  boundary.

From the kernel (v7.3, `io_uring/io_uring.c`, `register.c`, `tctx.c`):

- With `IORING_SETUP_SINGLE_ISSUER` and without `IORING_SETUP_R_DISABLED`,
  `io_uring_create` makes the **creating** task the submitter
  (`ctx->submitter_task = get_task_struct(current)`).
  `__io_uring_add_tctx_node_from_submit` returns `-EEXIST` to any other
  task, and so does `io_uring_register`. With `R_DISABLED`,
  `IORING_REGISTER_ENABLE_RINGS` makes the enabling task the submitter.
- `DEFER_TASKRUN` needs `SINGLE_ISSUER`. Its task work runs only when the
  submitter enters with `IORING_ENTER_GETEVENTS` (io_uring_setup(2)).
- `COOP_TASKRUN` sets the ring's `notify_method` to `TWA_SIGNAL_NO_IPI`: task
  work no longer interrupts a running thread with an IPI, it runs at the
  thread's next kernel transition. `TASKRUN_FLAG` only adds the
  `IORING_SQ_TASKRUN` bit, for a program that reaps without entering. The
  reactor reaps after an enter, and in `publish` after the system calls it
  makes while publishing, so the bit would never be read; it was not
  measured.

**Checked by running it.** `SINGLE_ISSUER` set in `Ring::new` as is
(`MINWINE_RING_FLAGS=si-naive`): the reactor's first `io_uring_enter` fails
with `File exists (os error 17)`, the ring winds down and the program's
`ReadFile` fails (`si-naive.txt`). The prototype therefore creates a
single-issuer ring disabled and enables it at the start of `Loop::run`, on
`minwine-io` (`Ring::enable`, `prototype.patch`).

## 2. A workload where the reactor works

What the manifest's workloads put on the reactor, measured with `/proc`
sampling (`cost.py proc`, per-thread CPU time from `schedstat` and context
switches; `cost.txt`), µs of `minwine-io` CPU per operation:

| workload | `minwine-io` CPU per op | voluntary switches per op | reading |
|---|---:|---:|---|
| `pipe-stream` | 0.01 µs | 0.000 | not on the reactor: slice 1's guess was wrong |
| `pipe-ping-pong` | 0.00 µs | 0.000 | not on the reactor (answered within the 1 ms caller wait) |
| `iocp-read`, work directory on btrfs (the harness's) | — | — | not on the reactor: `RWF_NOWAIT` serves it on the calling thread (D392) |
| `iocp-read`, work directory on tmpfs | 1.9 µs of 3.0 µs | 0.99 | on the reactor: tmpfs refuses `RWF_NOWAIT` (`EOPNOTSUPP`, checked with `preadv2` on this host), so every read goes to the ring; one operation in flight |
| `waitable-timer-1ms-pipe` (D722's program) | 707 µs per 1 ms iteration | 368 | on the reactor, one read in flight in lock step |

None keeps many operations in flight, so a new common workload was added:

- **`iocp-pipes`** (`tests/guest-progs/bench_iocp_pipes.c`). Sixteen byte-type
  named pipes. Each server end is overlapped and bound to one completion
  port, and keeps one 512-byte read in flight. Worker threads take the
  packets from `GetQueuedCompletionStatus`, check every byte, issue the
  pipe's next read and only then write its next chunk, so every read pends
  and completes through the reactor (a named pipe read is a ring poll and a
  `read_now` on `minwine-io`, D284, D285). 65,536 chunks; the checksum is
  the chunks checked, and the program also checks each pipe's sent and
  received counts.
- **The worker count.** Run 1 used four workers; the tree has two, after
  this scaling run (`scale/`; `cost.txt` there; 10 timed rounds, 5 cost
  rounds; the variants are `bench_iocp_pipes.c` with `THREADS`, `PIPES` and
  `PER_PIPE (65536 / PIPES)` changed by `sed`, built as in step 6 of the
  commands):

| workers, pipes | ns per op (median) | `minwine-io` CPU per op | share of wall time on `minwine-io` | worker CPU per op, each | `minwine-io` sleeps per op |
|---|---:|---:|---:|---:|---:|
| 1, 16 | 2,484 | 1.66 µs | 67% | 2.45 µs (99%: the worker is the bottleneck) | 0.62 |
| **2, 16 (the tree)** | 2,114 | 1.80 µs | **85%** | 1.93 µs (91%) | 0.24 |
| 4, 16 | 2,366 | 1.77 µs | 75% | 1.62 µs | 0.42 |
| 8, 32 | 2,963 | 1.83 µs | 62% | 1.42 µs | 0.41 |
| 12, 64 | 3,330 | 1.96 µs | 59% | 1.09 µs | 0.38 |

- With two workers the reactor thread is the busiest thread, on CPU 85% of
  the run, and sleeps once per four completions. Its 1.8 µs per completion
  is a floor: the workload cannot go below about 1,800 ns per op without a
  cheaper reactor. More workers make the run slower, not the reactor busier:
  they contend for the port.
- **Where the reactor's time goes** (`ustime-iocp-pipes.txt`, `perf-flat.txt`):
  58% user, 42% system time (10 launches, `/proc/<pid>/task/<tid>/stat`).
  Of the user cycles (`perf record -e cycles:u`; kernel cycles are not
  visible at `perf_event_paranoid` 2): 28% `Mutex::lock_contended`
  (a contended `std` mutex, the NT-layer lock that publication takes
  against the workers), 13% `Loop::run`, then `sys::mm::lease`,
  `NamedEnd::settle`, `Engine::set_event`, `Sink::complete`, guest copies.
  The ring itself (`io_uring_enter`, the poll's task work) is inside the 42%
  system time with the socket reads, futex wakes and eventfd writes; it was
  not separated.
- Against Wine and Proton (`harness/`, the harness, 5 warmups, 30 samples):
  `iocp-pipes` 2,112 ns per op under minwine, 8,042 under Wine 11.23 (3.81
  times), 8,109 under GE-Proton11-7 (3.84 times).

## 3. Variants and runs

One prototype binary serves every variant (`prototype.patch`): its
`Ring::new` reads `MINWINE_RING_FLAGS`. The modes:

| mode | binary | setup flags |
|---|---|---|
| `head` | release build of `bc11c07e` (runtime code unchanged) | none |
| `none` | the prototype | none (the same flags as `head`, the prototype's code layout) |
| `coop` | the prototype | `COOP_TASKRUN` |
| `si` | the prototype | `SINGLE_ISSUER`, created `R_DISABLED`, enabled by `minwine-io` |
| `si-defer` | the prototype | `SINGLE_ISSUER | DEFER_TASKRUN`, created `R_DISABLED`, enabled by `minwine-io` |
| `si-naive` | the prototype | `SINGLE_ISSUER` as is: fails (step 1) |

One binary for four modes keeps the code layout identical across them
(D324); `head` against `none` shows the layout's own effect.

Workloads, each run once per mode per round, modes rotated per round:
`iocp-pipes` (run 1: four workers; run 2: two, plus the four-worker program
as `iocp-pipes-t4`), `pipe-stream`, `pipe-ping-pong`, `iocp-read` (btrfs),
`iocp-read-tmpfs` (the same program, work directory on tmpfs: the reactor
path), `timer-1ms` (`bench_timer_1ms.c`,
`../task44-item3-timers-on-reactor/`), `timer-1ms-pipe`
(`bench_timer_1ms_pipe.c`, `../d722-timers-on-the-reactor/`: timers on the
reactor while it carries pipe reads), `timer-set-cancel`
(`bench_timer_set.c`, `../task44-item3-timers-on-reactor/`). `sleep-1ms` was
not run: it is an engine wait and never reaches the reactor (row 3's note).

## Commands and exit codes

Host: AMD Ryzen 7 9800X3D (8 cores, 16 threads), Linux 7.3.6-3-cachyos,
governor `performance`, EPP `performance`, boost on (`metadata.txt`). Load
average 0.92 before and 1.84 after run 1, 0.83 and 1.58 for run 2 (the
runs' own load; `r*/load-*.txt`); nothing else heavy ran.

1. `cargo xtask guest-progs`: exit 0.
2. Trial: `cargo xtask bench --engines minwine,wine --warmups 0 --samples 1 iocp-pipes pipe-stream`: exit 0 (not filed).
3. Builds: `head` = `target/release/minwine` of that trial (`bc11c07e`
   plus this slice's guest-side changes only); the prototype =
   `cargo build --release -p cli` with `prototype.patch` applied: exit 0.
4. Step 1's check: `MINWINE_RING_FLAGS=si-naive minwine run ... bench_iocp_pipes.exe`: exit 1 (`si-naive.txt`).
5. Thread costs: `python3 -I cost.py proc 5 target/guest/system32 head=<head> none=<proto>,MINWINE_RING_FLAGS=none coop=... si=... si-defer=... -- <exes>`:
   exit 0 (`cost.txt`, `cost-load.txt`). `cost.py` is D723's, with an
   environment per mode and an optional tmpfs work directory.
6. Programs outside the tree (the timer programs, the idle probe, the
   scaled `iocp-pipes`), built with the guest-progs flags:
   `x86_64-w64-mingw32-clang <src>.c -o <src>.exe -O1 -Wall -Werror -e entry -Wl,--subsystem,console -nostdlib -lkernel32 -ffreestanding -fno-builtin -I tests/guest-progs`.
7. **Run 1** (four-worker `iocp-pipes`):
   `python3 -I interleave_flags.py 5 30 target/guest/system32 r1 head=... none=... coop=... si=... si-defer=... -- iocp-pipes=...@btrfs pipe-stream=... pipe-ping-pong=... iocp-read=...@btrfs iocp-read-tmpfs=...@tmpfs timer-1ms=... timer-1ms-pipe=... timer-set-cancel=...`:
   exit 0, every launch exit 0 with a valid checksum (`r1/`).
8. Scaling (`head` only): `cost.py proc 5` and `interleave_flags.py 1 10` over the five worker counts: exit 0 (`scale/`).
9. Profile: `perf record -F 20000 -e cycles:u` over 5 launches of the
   two-worker `iocp-pipes` under `head`: exit 0 (`perf-flat.txt`);
   `python3 -I ustime.py 10 target/guest/system32 <head> target/guest-progs/bench_iocp_pipes.exe`: exit 0 (`ustime-iocp-pipes.txt`).
10. **Run 2** (two-worker `iocp-pipes` in the tree, plus `iocp-pipes-t4`):
    the same command as 7 with both: exit 0 (`r2/`).
11. Tests and conformance with the prototype, per mode (step 5 below).
12. Prototype reverted (`git checkout -- crates/sys/src/uring.rs crates/runtime/src/io.rs`), then the tree's checks (step 6 below) and the
    harness run: `cargo xtask bench --engines minwine,wine,proton --warmups 5 --samples 30 iocp-pipes pipe-stream`: exit 0 (`harness/`).

`interleave_flags.py` writes every launch to `samples.tsv` and the median,
quartiles, IQR, p95, minimum, maximum and the ratio to `head` to
`summary.tsv`, with xtask's interpolated quantiles. 5 warmup rounds and 30
samples per mode and workload.

## 4. Results: ns per operation, 30 samples

Median (IQR), p95; then the ratio to `head` / to `none`. Below 1 is faster.

**Run 1** (`r1/summary.tsv`):

| workload | head | none | coop | si | si-defer |
|---|---|---|---|---|---|
| `iocp-pipes` (four workers) | 2,350.5 (22.2), 2,399.3 | 2,347.2 (35.4), 2,380.7; 0.999 | 2,343.4 (36.9), 2,397.4; 0.997 / 0.998 | 2,357.1 (34.9), 2,409.5; 1.003 / 1.004 | 2,350.4 (28.3), 2,407.9; 1.000 / 1.001 |
| `pipe-stream` | 1,193.3 (21.6), 1,232.4 | 1,197.5 (26.2), 1,227.8; 1.004 | 1,195.1 (22.8), 1,233.0; 1.001 / 0.998 | 1,199.2 (21.5), 1,230.6; 1.005 / 1.001 | 1,195.6 (26.3), 1,250.0; 1.002 / 0.998 |
| `pipe-ping-pong` | 4,539.4 (111.7), 4,701.1 | 4,529.5 (116.8), 4,819.0; 0.998 | 4,495.1 (38.4), 4,788.3; 0.990 / 0.992 | 4,514.6 (75.0), 4,788.7; 0.995 / 0.997 | 4,554.6 (312.2), 4,946.2; 1.003 / 1.006 |
| `iocp-read` (btrfs) | 708.0 (8.4), 721.7 | 713.5 (6.1), 722.5; 1.008 | 711.9 (7.0), 720.4; 1.005 / 0.998 | 712.8 (11.0), 723.4; 1.007 / 0.999 | 711.4 (6.7), 721.4; 1.005 / 0.997 |
| `iocp-read-tmpfs` | 3,044.7 (186.0), 3,491.7 | 3,023.6 (214.3), 3,428.5; 0.993 | 3,000.5 (267.2), 3,370.3; 0.985 / 0.992 | 3,052.5 (228.8), 3,285.3; 1.003 / 1.010 | 3,000.4 (296.5), 3,283.6; 0.985 / 0.992 |
| `timer-set-cancel` | 248.0 (1.0), 250.0 | 248.1 (1.2), 250.5; 1.000 | 247.5 (0.8), 250.6; 0.998 / 0.998 | 246.1 (0.6), 247.6; 0.992 / 0.992 | 247.6 (0.7), 249.7; 0.999 / 0.998 |

**Run 2** (`r2/summary.tsv`):

| workload | head | none | coop | si | si-defer |
|---|---|---|---|---|---|
| `iocp-pipes` (two workers) | 2,111.2 (30.5), 2,145.6 | 2,080.2 (18.4), 2,121.7; 0.985 | 2,072.7 (20.0), 2,109.7; 0.982 / 0.996 | 2,087.9 (22.2), 2,125.1; 0.989 / 1.004 | 2,091.2 (27.6), 2,145.7; 0.991 / 1.005 |
| `iocp-pipes-t4` | 2,388.1 (48.5), 2,466.9 | 2,402.2 (39.6), 2,438.8; 1.006 | 2,383.6 (42.6), 2,448.6; 0.998 / 0.992 | 2,395.9 (30.9), 2,440.6; 1.003 / 0.997 | 2,319.4 (34.8), 2,389.6; 0.971 / 0.966 |
| `pipe-stream` | 1,196.1 (24.7), 1,231.1 | 1,191.9 (21.3), 1,234.5; 0.996 | 1,193.9 (27.8), 1,243.6; 0.998 / 1.002 | 1,195.7 (20.1), 1,237.4; 1.000 / 1.003 | 1,190.8 (21.7), 1,228.9; 0.996 / 0.999 |
| `pipe-ping-pong` | 4,524.7 (102.5), 4,800.2 | 4,505.3 (116.0), 4,682.5; 0.996 | 4,537.3 (117.6), 4,797.7; 1.003 / 1.007 | 4,539.2 (174.9), 4,865.9; 1.003 / 1.008 | 4,495.7 (76.2), 4,828.8; 0.994 / 0.998 |
| `iocp-read` (btrfs) | 707.9 (9.3), 718.6 | 710.5 (9.2), 721.5; 1.004 | 709.1 (7.6), 723.2; 1.002 / 0.998 | 709.1 (10.0), 721.8; 1.002 / 0.998 | 710.7 (6.0), 724.7; 1.004 / 1.000 |
| `iocp-read-tmpfs` | 3,121.9 (370.3), 3,480.1 | 3,021.0 (193.7), 3,355.7; 0.968 | 3,027.8 (261.3), 3,379.8; 0.970 / 1.002 | 3,128.7 (311.0), 3,435.3; 1.002 / 1.036 | 3,068.1 (226.6), 3,218.0; 0.983 / 1.016 |
| `timer-set-cancel` | 247.8 (0.7), 251.1 | 247.7 (1.2), 249.0; 1.000 | 247.6 (0.9), 249.7; 0.999 / 1.000 | 245.8 (0.7), 248.0; 0.992 / 0.992 | 247.1 (0.7), 248.3; 0.997 / 0.998 |

**Timers** (µs; medians of the per-launch figures, IQR):

| metric | run | head | none | coop | si | si-defer |
|---|---|---|---|---|---|---|
| `timer-1ms` lateness p50 | r1 / r2 | 4 / 4 (0) | 4 / 4 | 4 / 4 | 4 / 4 | 4 / 4 |
| `timer-1ms` lateness p99 | r1 / r2 | 15 / 14 (3) | 14.5 / 15 | 15 / 14 | 14.5 / 16 | 15 / 16 |
| `timer-1ms-pipe` lateness p50 | r1 / r2 | 13 / 13 (0) | 13 / 13 | 13 / 13 | 13 / 13 | 13 / 13 |
| `timer-1ms-pipe` lateness p99 | r1 / r2 | 17 / 17 (9) | 18.5 / 23 | 17 / 22 | 17 / 24 | 20 / 20 |
| `timer-1ms-pipe` reads | r1 / r2 | 183,093 / 184,405 | 184,275 / 185,449 | 184,590 / 186,310 | 184,881 / 186,300 | 184,682 / 188,410 |

**Reading.**
- Every median is within the IQR of `none` (and of `head`), in both runs,
  except two:
  - `iocp-pipes-t4` under `si-defer` in run 2: 3.4% below `none`, outside
    its IQR. The same program was run 1's `iocp-pipes`, where `si-defer`
    was 0.1% above `none`. Not repeated, so noise.
  - `timer-set-cancel` under `si`: 0.8% (2 ns) below `none` in both runs,
    just outside an IQR of 1 ns. `si` leaves the timer path's ring calls as
    they are (a set with a later deadline makes none, D723), so the cause is
    not established; 2 ns of a 248 ns call is no gain for the work.
- `head` against `none` (layout only) moves `iocp-pipes` by 1.5% and
  `iocp-read-tmpfs` by 3%: the same size as any flag's difference.
- The `timer-1ms-pipe` p99 moves between 17 and 24 µs in every mode,
  including `none`, with an IQR of 9.

## 5. Idle cost

`probe_idle_armed.c`: a waitable timer set one hour out (an armed ring
timeout, D722) and one overlapped read pending on an empty named pipe (a
ring poll), then 10 s idle; it then checks that neither completed, cancels
the read (it must end `ERROR_OPERATION_ABORTED`) and exits. Five launches per
mode (`cost.txt`, rows `idle-armed`; figures are for the whole launch, about
10.1 s):

| mode | `minwine-io` voluntary switches | `minwine-io` CPU | `guest-main` CPU |
|---|---:|---:|---:|
| head | 2 | 44 µs | 2.33 ms |
| none | 1 | 59 µs | 2.25 ms |
| coop | 2 | 36 µs | 2.26 ms |
| si | 2 | 50 µs | 2.28 ms |
| si-defer | 1 | 37 µs | 2.24 ms |

The reactor does not wake while idle in any mode: one or two switches in the
whole launch (start and the final cancel). The rest of the process's idle
activity is `minwine-clock`'s 64 Hz tick (639 wakes in 10 s in a first
launch), which no ring flag touches.

## 6. Correctness with the prototype

Each mode set through `MINWINE_RING_FLAGS` (inherited by the test processes
and by `cargo xtask conformance`'s launches):

- `cargo test -p sys --lib uring` (the ring's 13 tests): all pass in every
  mode (`tests/tests-sys.txt`).
- `cargo test -p runtime` (280 unit tests, which include the reactor's
  cancellation, CQ-bound, wind-down, timer and pipe tests, plus the
  integration tests): all pass for `none`, `coop` and `si`. **`si-defer`
  fails one, repeatably** (5 of 5 runs; `none` passes 3 of 3 alone):
  `io::tests::a_timer_expiry_runs_its_pass_before_the_rest_of_a_batch`,
  "the pass ran behind the batch: ccccccccccccccccccccctccccccccccccccccccc"
  (`tests/tests-runtime.txt`, `tests/tests-si-defer-timer-order.txt`).
  - The cause, inferred from the code and the kernel (not traced): D723 item 2 runs a timer
    expiry ahead of the rest of a batch by re-reading the completion queue
    between completions, without a system call (`Loop::publish`). A
    timeout's completion is posted by task work. Without `DEFER_TASKRUN` that
    task work runs at the reactor's next kernel transition, and publication
    makes several (futex wakes, socket reads), so the expiry shows up
    mid-batch. With `DEFER_TASKRUN` it runs only in an `io_uring_enter`
    with `GETEVENTS`, which `publish` does not make: the expiry waits behind
    the batch.
  - Keeping D723's rule with `DEFER_TASKRUN` would need an enter between
    completions, the system call D723 item 2 avoided. Not prototyped.
- `cargo xtask conformance` with 20 cases (`m9_cancel_sync m9_childpipe m9_iocp m9_iocp_pending m9_iocp_suspend m9_overlapped_native m9_pipes m9_timer m9_timerqueue m9_tpio m9_tpio_callbacks m9_tpio_teardown m9_uring m9_uring_held m9_uring_pipe m9_uring_disabled m9_dirnotify m9_apc ntdll_io m9_wait_races`):
  19 pass in every mode. `m9_iocp_suspend` fails in every mode and also at
  `bc11c07e` without the prototype: its profile is `native-windows` only
  (`tests/conformance-*.txt`, `tests/conformance-head-iocp-suspend.txt`).
- `nt-layer` was not run: it creates no ring (it uses only
  `sys::uring::Holder`).
- CQ pressure: the prototype does not change the ring's sizes or the
  SQ-at-half-the-CQ bound (D257), and
  `ten_thousand_requests_stay_within_the_bounds_and_move_every_byte` and the
  backlog tests pass in every mode except as above.

## 7. Checks for what stays in the tree

After reverting the prototype (`tests/checks.txt`): `cargo xtask
guest-progs` exit 0, `cargo xtask bench --check` exit 0 (36 workloads),
`cargo test -p xtask -- bench::` exit 0 (19 passed), `cargo xtask
check-guest-binaries` exit 0, `cargo fmt --all -- --check` exit 0, `cargo
clippy -p xtask --all-targets -- -D warnings` exit 0.

## Files

- `prototype.patch`: the flag selector (`MINWINE_RING_FLAGS`) in
  `crates/sys/src/uring.rs` and the enable call in `crates/runtime/src/io.rs`.
  Not in the tree.
- `si-naive.txt`: step 1's run.
- `interleave_flags.py`, `cost.py`, `ustime.py`: the scripts.
- `probe_idle_armed.c`: the idle probe.
- `r1/`, `r2/`, `scale/`: samples and summaries; `cost.txt`,
  `cost-load.txt`, `ustime-iocp-pipes.txt`, `perf-flat.txt`.
- `tests/`: test and conformance results per mode, and the checks.
- `harness/`: the harness run of `iocp-pipes` and `pipe-stream` against
  Wine and Proton (`metadata.txt`, `samples.tsv`, `summary.tsv`,
  `report.md`, `final-conditions.txt`; its launch logs stayed in
  `target/bench/bc11c07ecc72-dirty/cachyos-pc/1796577083408179515-394628/`).
- `metadata.txt`: host, toolchain and kernel sources read.
