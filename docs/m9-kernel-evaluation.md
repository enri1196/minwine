# M9 Task 44: evaluation of newer Linux facilities

**Final, 2026-12-06 (Task 44 `[DONE]`; drafted 2026-12-05, revised in slices 1 to 4).** This
table is the deliverable that plan Task 44 asks for
(`docs/m9-implementation-tasks.md`, Task 44, item 1). It records no
decision of its own: every disposition is recorded in a D entry. Rows 11 to
13 were settled by the user on 2026-12-05, ahead of the task, in D722. The
user made the calls on the other rows without a D entry on 2026-12-06: D727
records them, and D728 records rows 17 and 23, which change code.

- Task 44 was claimed on 2026-12-06 (commit `4db13939`). D726 removed its
  dependency on Task 43.
- Slice 4 implemented D728: `IORING_OP_FUTEX_WAIT` is a required opcode, the
  pipe-quota backoff timer is gone, and so is the `futex_waitv` doctor probe.

**Sources for this draft.**
- The decisions and the evidence folders cited in each row.
- The code at `4db13939`, read with codegraph: `crates/sys/src/{uring,fd,mm,shm,random,kernel}.rs`,
  `crates/runtime/src/{io,lib,local,vm,process}.rs`,
  `crates/nt-layer/src/{sections,files,pipes,process,vfs,waits}.rs`,
  `guest-dlls/ntdll/src/sync.rs`. Calls into external crates (`memfd_create`)
  and uses of constants (`FILE_CREATED`, `MEM_WRITE_WATCH`) are not linked by
  codegraph; those were found with a text search.
- The kernel UAPI headers installed on this machine: `linux-api-headers 1:7.1-1`
  (`/usr/include/linux/version.h`: 7.1.0). The host runs Linux 7.3.6
  (CachyOS). Every supported host runs 7.3 or newer (D216).
- The version that added a facility: the first release tag, from v6.0 to v7.3,
  whose UAPI header defines it (`include/uapi/linux/{io_uring,fcntl,stat,fs,pidfd,futex,prctl,mman}.h`,
  `include/uapi/asm-generic/mman-common.h`,
  `arch/x86/entry/syscalls/syscall_64.tbl`). "Before 6.0" means v5.19 has it
  already. Where a man page gives another version, the row says so.
- Official documentation, cited in each row: docs.kernel.org (mseal, mfd_noexec,
  futex2, pagemap, userfaultfd, Yama, admin-guide sysctl/vm), man7.org
  (man-pages 6.19, and liburing's io_uring pages), kernelnewbies.org (Linux
  6.3, 6.6, 6.10, 6.11).
- Kernel source and commit messages, at tag v7.3 (`mm/memfd.c`, `mm/mmap.c`,
  the commits named in row 20 and row 26).
- One host experiment for row 20: a small C program, in a scratch directory
  outside the tree, that creates memfds with each flag and maps them with
  execute protection. Its results are quoted in row 20.
- Not used: git.kernel.org and lore.kernel.org. Both returned HTTP 403 to this
  session's fetches. The kernel source and commit messages above were read
  from the GitHub mirror of Linus Torvalds' tree (`torvalds/linux`), by tag
  and by commit id. The commit links in the rows point to git.kernel.org.
- One benchmark run, for row 22 (slice 2,
  `docs/m9-evidence/task44-row22-family-path/`).
- Two interleaved runs of a ring-flag prototype, for row 3 (slice 3,
  `docs/m9-evidence/task44-row3-ring-flags/`), and the kernel's
  `io_uring/{io_uring.c,register.c,tctx.c}` at v7.3, read through the GitHub
  API.
- Not run: any other benchmark, and the `vm.memfd_noexec` values 1 and 2
  (setting the sysctl needs root, also inside a user namespace; row 20).

## Summary

States:
- **decided**: a D entry settles it. The parenthesis names the entry and,
  for rows Task 44 decided, the evidence behind it:
  - **measured**: numbers are filed;
  - **reasoned**: a decision, the kernel documentation or the code gives a
    reason, without a measurement;
  - **surveyed**: row 21, whose findings are rows 23 to 30.
- **done**: the disposition needed a code change, and it is made.

| # | Facility | Call site | State | Disposition |
|---:|---|---|---|---|
| 1 | All synchronous regular-file I/O through the reactor | `NtReadFile`/`NtWriteFile` on synchronous files | decided (D360) | reject (done) |
| 2 | `RWF_NOWAIT` read on the calling thread | asynchronous regular-file reads that the page cache holds | decided (D392) | retain (done) |
| 3 | `SINGLE_ISSUER`, `DEFER_TASKRUN`, `COOP_TASKRUN` | the reactor's ring | decided (D727; measured: `iocp-pipes` and seven other workloads, two runs; D360) | reject all three: no gain outside the noise; `SINGLE_ISSUER` needs the ring enabled on `minwine-io`; `DEFER_TASKRUN` breaks D723 item 2 |
| 4 | One `io_uring_enter` per reactor pass | `Reactor::run`, `submit` and `wait` | decided (D723) | retain (done) |
| 5 | Multishot poll | the reactor's wake poll and background watches | decided (D723) | reject for the wake: an 8-byte ring read of the eventfd instead (done); watches unchanged |
| 6 | Registered files | reactor reads and writes | decided (D727; measured, item 4) | reject |
| 7 | Registered buffers | reactor reads and writes | decided (D727; measured, item 4) | reject |
| 8 | Provided-buffer rings | reads of unknown length | decided (D727; reasoned) | reject for M9 (no call site) |
| 9 | SQPOLL | the reactor's ring | decided (D727; reasoned) | reject without a prototype |
| 10 | IOPOLL | the reactor's ring | decided (D727; reasoned) | reject (no call site) |
| 11 | The timer scheduler on the reactor | `crates/runtime/src/timers.rs` | decided (D722) | move, no fallback (done) |
| 12 | `IORING_OP_TIMEOUT` in place of the timerfds | the reactor | decided (D722) | retain (done) |
| 13 | timerfd | the timer scheduler | decided (D722, replacing D253's choice) | drop (done) |
| 14 | `pidfd_getfd` against `SCM_RIGHTS` | child bootstrap and handle transfer | decided (D727; reasoned, D273, D532) | reject |
| 15 | fanotify against inotify | directory change notifications | decided (D727; reasoned, D297) | reject |
| 16 | `copy_file_range`, `FICLONE`, sparse calls | `CopyFileEx`, the sparse FSCTLs | decided (D302, D303) | retain (done) |
| 17 | `futex_waitv` | an internal notification path | decided (D727), probe removed (D728) | reject for M9; the doctor probe is removed (done) |
| 18 | `membarrier`, `rseq` | a publication or per-CPU structure | decided (D727; reasoned) | reject for M9 |
| 19 | `mseal` | an immutable runtime mapping | decided (D727; reasoned, mappings surveyed) | reject |
| 20 | `MFD_NOEXEC_SEAL`, `MFD_EXEC` | the runtime's memfds | decided (D727; reasoned, host probe) | reject; no host-sysctl problem found; never pass `MFD_EXEC` |
| 21 | Newer stable kernel APIs | — | decided (D727; surveyed) | rows 23 to 30, and the sub-table under row 21 |
| 22 | The family path's cost (handed over by D272) | sync objects in the prefix region | decided (D727; measured: `event-ping-pong-process`, `event-ping-pong-named`) | keep the family path as it is for M9: 5.3x the local fast path, 1.7x the local gateway path, 2.8x faster than Wine |
| 23 | `IORING_OP_FUTEX_WAIT` as a required opcode | the pipe-quota wait (D285) | decided (D728), done | required; the backoff-timer fallback is dropped (done) |
| 24 | `IORING_TIMEOUT_IMMEDIATE_ARG` | the reactor's timeouts (D722) | decided (D727; reasoned) | defer: check it with `IORING_TIMEOUT_ABS` first |
| 25 | `IORING_OP_WAITID` | child exit (D278) | decided (D727; reasoned) | reject |
| 26 | `PIDFD_GET_INFO` with `PIDFD_INFO_EXIT` | a member's exit code (D534) | decided (D727; reasoned) | defer to the owner of D534 |
| 27 | `F_CREATED_QUERY` | `NtCreateFile`'s `FILE_CREATED` | decided (D727; reasoned) | defer to the VFS: a race test first |
| 28 | `RWF_DONTCACHE` | `FILE_NO_INTERMEDIATE_BUFFERING` I/O | decided (D727; reasoned) | defer: needs a workload |
| 29 | `PAGEMAP_SCAN` with userfaultfd write-protect | `MEM_WRITE_WATCH` | decided (D727; reasoned) | defer to whoever implements write watch; M9 Task 52 implements it (D729, D730) |
| 30 | `getrandom` in the vDSO | `\Device\CNG` random bytes | decided (D727; reasoned) | reject for M9 |

Now: all 30 rows are decided, none open.
- Eight were decided before Task 44 (D360, D392, D722, D723, D302, D303).
- D727 decides the other 22 (4 measured, 17 reasoned, 1 surveyed): 14
  rejected, 5 deferred to a named owner, row 22 kept as it is, row 23
  required, and the survey of row 21.
- D728 records the two rows that change code, 17 and 23. Both are done.

- The reasoned rows close with a cited reason and no prototype (D727).
  Rows 23 to 30 are new, from the survey of row 21.
- Row 3 was measured in slice 3 on a new common workload, `iocp-pipes`,
  where the reactor thread is busy 85% of the run. Its disposition is
  recorded in D727.
- Row 22 was measured in slice 2 (the user asked for the benchmark on
  2026-12-06). Its disposition is recorded in D727.
- Row 20 found no correctness problem with `vm.memfd_noexec`. It found that
  the draft's suggested fix (`MFD_EXEC` on section backings) would break
  every unnamed pagefile section and every image section on a host with
  `vm.memfd_noexec = 2`. It also notes a side
  issue for named pagefile sections on a `noexec` mount, not tested.

## Item 2: io_uring

The reactor is one ring per process, with 256 SQ entries, owned by the thread
`minwine-io` (D257). It sets no `IORING_SETUP_*` flag. Its data operations
are `READ`, `WRITE`, `POLL_ADD`, `TIMEOUT`, `ASYNC_CANCEL` and `FSYNC`. It
also requires `FUTEX_WAIT` (pipe quota, D285, D728). A disabled ring
(`MINWINE_IO_URING=off`, or the `kernel.io_uring_disabled` sysctl, probed as
R3) leaves synchronous file I/O working (D360).

Constraints for every row in this section (plan item 2):
- no busy polling and no privileged scheduler change by default;
- memory pinning counts against `RLIMIT_MEMLOCK`;
- the CQ must not overflow (D257 sizes the SQ at half the CQ);
- cancellation and shutdown stay as D255 and D257 define them.

### 1. All synchronous regular-file I/O through the reactor: rejected (D360)

- **Workload.** A host micro-benchmark of the reactor's bare round trip on
  btrfs and tmpfs (`docs/m9-evidence/task10-sync-io-gate-host-microbench/`).
- **Result.** 3.5× to 25× slower than direct `pread`/`pwrite`. The caller
  spinning before it sleeps saves 20 to 35%. A per-thread ring passes only
  for btrfs reads.
- **Disposition.** Rejected on 2026-11-17, the user's call. Synchronous
  waits without bound and flushes moved to the reactor instead (D361).

### 2. `RWF_NOWAIT` on the calling thread: retained (D392)

An asynchronous regular-file read that the page cache holds completes before
its call returns. Anything else goes to the reactor as before. The user asked
for this on 2026-11-20.

### 3. `SINGLE_ISSUER`, `DEFER_TASKRUN`, `COOP_TASKRUN`: rejected (D727)

- **Availability.** All three are in the 6.8 UAPI headers.
- **Call site.** `io_uring_setup` in `crates/sys/src/uring.rs`.
- **Constraint.** One thread submits to and reaps the ring (D257), so
  single-issuer use fits the design. Task work must still run while the
  reactor waits.
- **Evidence so far.** D360 measured `SINGLE_ISSUER | DEFER_TASKRUN` on the
  synchronous path only: "changes nothing measurable". The plan's input from
  D360 says these flags need a workload where the reactor is the bottleneck.
- **Next step.** Run `iocp-read` and `pipe-stream` (`tests/bench/manifest.txt`),
  25 interleaved samples, with and without the flags.
  - Keep them if the gain is outside the noise. Item 4's evidence puts
    `iocp-read`'s run-to-run noise at about 5%.
  - Otherwise reject.
  - Then run the cancellation and teardown tests of Tasks 10 and 11.
- **Note (2026-12-06, from reading the code; nothing was run).** Which
  workloads of `tests/bench/manifest.txt` reach the reactor:
  - `iocp-read` mostly does not. Its 4 KiB reads of a 64 KiB file hit the
    page cache, and since D392 a cached asynchronous read completes on the
    calling thread (`files.rs`, `try_cached_read`). The second timer run
    (row 11) saw `minwine-io` take the NT-layer lock 0 times on such reads.
  - `pipe-stream` does. Its writer runs ahead by the 64 KiB quota. When it
    must wait, the reactor runs the write step by step and waits with a ring
    `FUTEX_WAIT` (`io.rs`, `step_write`, D285). A synchronous read that is not
    answered within 1 ms (`CALLER_WAIT`, `files.rs`) is handed to a reactor
    `POLL_ADD`. It is the only manifest workload found where the reactor sits
    on the critical path. Whether it is reactor-bound is not measured; the
    reactor's `stats().completed` counter would show how many requests it
    carries.
  - `pipe-ping-pong` mostly does not: the responder answers within the 1 ms
    caller wait, so reads complete on the calling thread.
  - `sleep-1ms`, `event-ping-pong` and `wait-multiple` are engine waits
    (`NtDelayExecution` is an engine wait for no object, `waits.rs`, `delay`),
    not reactor work.
  - Outside the manifest, D722's `bench_timer_1ms_pipe.c`
    (`docs/m9-evidence/d722-timers-on-the-reactor/`) keeps pipe reads pending
    on the reactor.
- **Measured (2026-12-06, slice 3).** `docs/m9-evidence/task44-row3-ring-flags/`.
  Ryzen 7 9800X3D, Linux 7.3.6, two runs of 5 warmups and 30 samples, the
  modes rotated per round. One prototype binary selects the flags at ring
  creation (`prototype.patch`, reverted from the tree).
  - **The issuer rules, from the code and the kernel.** One thread,
    `minwine-io`, submits, enters and reaps; guest threads only queue
    commands and write the eventfd. But the ring is created on the first
    guest thread that needs it (`make`), then moved to `minwine-io`.
    Linux makes the creating thread the single issuer, so `SINGLE_ISSUER`
    as is fails the reactor's first `io_uring_enter` with `EEXIST`
    (checked). The prototype creates the ring `R_DISABLED` and enables it
    from `minwine-io`. `COOP_TASKRUN` only stops task work from sending an
    IPI; the reactor reaps after its own system calls, so `TASKRUN_FLAG`
    would set a bit nobody reads (not measured).
  - **Which workloads reach the reactor** (per-thread CPU from `/proc`). The
    note above was wrong about `pipe-stream`: `minwine-io` spends 0.01 µs
    per chunk on it. `pipe-ping-pong` and `iocp-read` (btrfs, D392) do not
    reach it. `iocp-read` with its file on tmpfs does, because tmpfs refuses
    `RWF_NOWAIT`: 1.9 µs of `minwine-io` per 3.0 µs read.
  - **A new common workload, `iocp-pipes`**: 16 overlapped named pipes on one
    completion port, every read pending on the reactor, two worker threads.
    `minwine-io` is on CPU for 85% of the run (1.8 µs per completion), the
    busiest thread; one worker is itself the bottleneck, more contend for
    the port. 2,112 ns per chunk, 3.8 times faster than Wine 11.23 and
    GE-Proton11-7. Of the reactor's time, 42% is system time; of its user
    cycles, 28% is a contended mutex (the NT-layer lock).
  - **Results, ratio to the same binary without flags** (run 1 / run 2):

| workload | `COOP_TASKRUN` | `SINGLE_ISSUER` | `SINGLE_ISSUER \| DEFER_TASKRUN` |
|---|---|---|---|
| `iocp-pipes`, 4 workers | 0.998 / 0.992 | 1.004 / 0.997 | 1.001 / 0.966 |
| `iocp-pipes`, 2 workers | — / 0.996 | — / 1.004 | — / 1.005 |
| `pipe-stream` | 0.998 / 1.002 | 1.001 / 1.003 | 0.998 / 0.999 |
| `pipe-ping-pong` | 0.992 / 1.007 | 0.997 / 1.008 | 1.006 / 0.998 |
| `iocp-read` (btrfs) | 0.998 / 0.998 | 0.999 / 0.998 | 0.997 / 1.000 |
| `iocp-read` (tmpfs) | 0.992 / 1.002 | 1.010 / 1.036 | 0.992 / 1.016 |
| `timer-set-cancel` | 0.998 / 1.000 | 0.992 / 0.992 | 0.998 / 0.998 |

  - Every one is within the IQR but two: `DEFER_TASKRUN` on four-worker
    `iocp-pipes` in run 2 (−3.4%; +0.1% in run 1, so not repeated) and
    `SINGLE_ISSUER` on `timer-set-cancel` (2 ns of 248). The build alone
    (the same flags, another binary) moves `iocp-pipes` 1.5% and tmpfs
    `iocp-read` 3%. Timer lateness (1 ms timer, idle and with reactor pipe
    reads): p50 4 and 13 µs in every mode; p99 14 to 24 µs in every mode,
    `none` included.
  - **Idle.** A process with a timer armed an hour out and a pending pipe
    read, idle for 10 s: `minwine-io` switches 1 to 2 times in the whole
    launch in every mode. No flag changes idle cost.
  - **Correctness.** `cargo test -p sys` (ring) and `-p runtime`, and 20
    conformance cases for overlapped I/O, IOCP, pipes, cancellation, timers
    and teardown, pass with each flag except: under `DEFER_TASKRUN`,
    `a_timer_expiry_runs_its_pass_before_the_rest_of_a_batch` fails
    repeatably. D723 item 2 runs a timer expiry ahead of the rest of a
    batch by re-reading the completion queue between completions without a
    system call; with `DEFER_TASKRUN` the expiry's completion is posted only
    in the next `io_uring_enter`, so it waits behind the batch (inferred
    from the kernel's task-work rule, not traced). (`m9_iocp_suspend` fails
    in every mode and without the prototype: a `native-windows` case.)
- **Decided (D727): reject all three flags** (and `TASKRUN_FLAG`)
  and keep the ring without setup flags.
  - No gain outside the noise in two runs, on the workload that keeps the
    reactor busiest. The reactor's cost is its publication (the NT-layer
    lock, guest copies, the pipe reads), not how task work reaches it.
  - `SINGLE_ISSUER` would also need the ring enabled from `minwine-io`, and
    `DEFER_TASKRUN` gives up D723 item 2's timer ordering or adds a system
    call per completion.
  - `iocp-pipes` stays in the manifest as the reactor's workload.

### 4. One `io_uring_enter` per reactor pass: retained (D723)

- **Decided (2026-12-05, the user, D723 item 1).** The loop's separate
  submit goes; the wait submits what is queued, in one `io_uring_enter`.
  Measured in `docs/m9-evidence/d723-reactor-timer-cost/`: on the 1 ms timer
  loop, 3 to 2 `io_uring_enter` per iteration; on the pipe workload, 5.3 to
  3.6. Timing is unchanged on this host.

The draft before the decision:

- **Call site.** Each pass of `Reactor::run` (`crates/runtime/src/io.rs`)
  drains every queued command into the ring. `submit` then hands the entries
  over with one `io_uring_enter`, and `wait` makes a second one to wait.
  Submissions are already batched per pass.
- **Candidate.** Submit and wait in a single enter when the pass has nothing
  more to queue.
- **Constraint.** `submit` handles `EAGAIN` and `EBUSY` by reaping first. A
  merged call has to keep that behaviour.
- **Workload.** `iocp-read`, `pipe-ping-pong`, `event-ping-pong` (as a
  control).
- **Not measured.** It saves one system call per pass with work queued.
  Next to item 4's evidence (a ring operation is about 200 ns of a 2,800 ns
  overlapped read), it is likely below the noise. If so, reject.

### 5. Multishot poll: rejected for the wake (D723)

- **Decided (2026-12-05, the user, D723 item 4).** The wake is an 8-byte
  `IORING_OP_READ` of a blocking eventfd: it removes the `read` after each
  wake (1 call per wake), which multishot poll would not. Measured: 4.1 to
  3.1 calls per 1 ms timer iteration on the reactor. The background watches
  (D298) keep their one-shot polls; they were not measured.

The draft before the decision:

- **Availability.** `IORING_POLL_ADD_MULTI` is in the 6.8 UAPI headers.
- **Call site.**
  - The wake poll is re-queued after every wake (`Reactor::run`,
    `KIND_WAKE`).
  - Background watches re-arm a one-shot poll from their sink (D298,
    `arm_watch`).
- **Constraint.**
  - A multishot poll can end by itself; the CQE then lacks `IORING_CQE_F_MORE`
    and the poll must be re-armed.
  - Removal and the stale-id rule of D257 must hold for every CQE it
    produces.
- **Workload.** `timer-set-cancel` from item 3's evidence (one wake per call)
  and `iocp-read`.
- **Not measured.**

### 6. Registered files: rejected (D727)

- **Evidence.** `docs/m9-evidence/task44-item4-registered-files-buffers/`.
  Host: Ryzen 7 9800X3D, Linux 7.3.4, 8 rounds, 2 runs.
- **Result.** 4 KiB buffered reads from a warm page cache on btrfs:
  - 199.0 to 191.9 ns at depth 1 (−3.5%);
  - 134.1 to 126.6 ns at depth 32 (−5.5%);
  - no difference where the kernel punts to io-wq (btrfs writes, all tmpfs
    I/O).
- **End to end.** A minwine overlapped read costs about 2,800 ns, so the best
  case is 0.25%, below the 5% run-to-run noise.
- **Cost.** A file table with slot reuse as handles close, kept current with
  `IORING_REGISTER_FILES_UPDATE` (since 5.5; the set may be sparse, with -1
  slots: https://man7.org/linux/man-pages/man2/io_uring_register.2.html).
- **Decided (D727).** Reject: no measurable end-to-end gain for new
  lifetime machinery.

### 7. Registered buffers: rejected (D727)

- **Evidence.** The same benchmark: buffered reads are 15 to 16 ns *slower*
  with a registered buffer, and nothing else improves.
- **Constraint.** The kernel locks registered buffers in memory and charges
  them against `RLIMIT_MEMLOCK`, at most 1 GiB per buffer, and pins a whole
  huge page even if only part is used (io_uring_register(2), above). They save
  per-operation pinning, which only `O_DIRECT` does. minwine maps no
  `FILE_FLAG_NO_BUFFERING` to `O_DIRECT`: it checks the sector alignment and
  uses the page cache (`files.rs`, the `FILE_NO_INTERMEDIATE_BUFFERING` checks).
- **Decided (D727).** Reject. Revisit only together with an `O_DIRECT`
  mapping, which needs its own decision and measurement.

### 8. Provided-buffer rings: rejected for M9 (D727)

- **Availability.** `IORING_REGISTER_PBUF_RING` since 5.19
  (https://man7.org/linux/man-pages/man2/io_uring_register.2.html). A buffer
  is chosen by the kernel for a request that sets `IOSQE_BUFFER_SELECT`, and
  the CQE names it.
- **Call site: none in M9.**
  - Provided buffers serve many idle reads of unknown length, as on a socket
    server.
  - minwine's reactor reads know their length: the staging buffer is the
    guest's request size (`Op::Read`, `crates/sys/src/uring.rs`).
  - Pipe ends wait with a readiness poll, not a ring read (D284). When the
    poll fires, the reactor reads with `pipes::read_now`, which counts every
    byte of a named pipe against the writer's quota (D285). A kernel-side
    read, including `IORING_OP_READ_MULTISHOT` (6.7, pollable files only,
    io_uring_enter(2)), would bypass that accounting.
- **Decided (D727).** Reject for M9. Revisit when a workload reads
  from many idle sockets.

### 9. SQPOLL: rejected without a prototype (D727)

- **Documentation.** "A kernel thread is created to perform submission queue
  polling." It sleeps after `sq_thread_idle` ms without work; "if I/O is kept
  busy, the kernel thread will never sleep." No privilege is needed since 5.13
  (https://man7.org/linux/man-pages/man2/io_uring_setup.2.html).
- **Constraint.** minwine has one ring per Windows process (D257), so it
  would add one polling kernel thread per process. Plan item 2 rules out busy
  polling by default, and D218 says SQPOLL is "never enabled by default".
- **Reason.** The measured cost is the hop between threads, not the
  submission system call:
  - D360: a queue push, an eventfd write, the reactor's wake and the caller's
    wake;
  - item 4: the ring operation is about 200 of 2,800 ns;
  - D723 already merged submit and wait into one `io_uring_enter` per pass.
  SQPOLL removes only the submission call.
- **Decided (D727).** Reject.

### 10. IOPOLL: rejected (D727)

- **Documentation.** IOPOLL works only on descriptors opened with `O_DIRECT`,
  on a file system and block device that support polling, with the device
  configured for it. "Most non-polled I/O requests are forbidden" on such a
  ring (io_uring_setup(2), above). `IORING_SETUP_HYBRID_IOPOLL` (6.13) only
  delays the polling.
- **Reason.**
  - minwine does no `O_DIRECT` I/O (row 7).
  - The reactor's ring also carries `POLL_ADD`, `TIMEOUT` (D722) and
    `FUTEX_WAIT` (D285), none of them polled I/O. Which of them an IOPOLL ring
    refuses was not checked; the page's "most non-polled I/O requests" points
    to a second ring for IOPOLL.
- **Decided (D727).** Reject: no call site.

### 11. The timer scheduler on the reactor: moved (D722)

- **Evidence.** `docs/m9-evidence/task44-item3-timers-on-reactor/`. The
  prototype (`prototype.patch`) is not in the tree. It ran 10 alternating
  rounds twice, in one release binary.
- **Results.**

| workload | separate thread (r1 / r2) | on the reactor (r1 / r2) |
|---|---|---|
| `timer-set-cancel`, ns per set + cancel | 561 / 564 | 467 / 465 |
| `waitable-timer-1ms`, lateness p50 | 4 / 4 µs | 4 / 4 µs |
| `waitable-timer-1ms-io`, lateness p50 | 5 / 4 µs | 13 / 13 µs |
| `waitable-timer-1ms-io`, reads completed | 183,019 / 177,137 | 213,939 / 211,710 |
| `iocp-read` (control), ns per read | — / 2,928 | — / 2,769 |

- **Reading.**
  - *Set + cancel, 17% cheaper.* The cause is merged wakes: about 8,000
    passes against 15,000 for 40,000 wakes. A separate thread that merged
    wakes the same way would get the same gain.
  - *Under I/O load.* The timer fires about 8 µs later on the reactor (1% of
    a 1 ms period), and reads are 17 to 19% faster. The cause of the faster
    reads is not established: probably less contention for the NT-layer
    lock, but `perf` did not see the guest process.
  - One thread fewer per process that sets a timer.
- **Costs of the move.**
  - It needs a fallback to the thread when the ring is disabled; the
    prototype has none.
  - Its shutdown has to join the reactor's.
  - It starts the ring in processes that only use timers (D257 kept them
    apart for that reason).
- **Proposed, in two parts.**
  - **(a) Merge wakes in the existing thread.** Drain the eventfd and every
    pending set and cancel before one pass. Measure `timer-set-cancel`;
    retain it if the 17% comes back.
  - **(b) Defer the move to the reactor** until the cause of the read gain
    is found, with `perf` on the guest process. That unexplained gain is the
    only number that would justify the move's costs. If it is lock
    contention, a fix to the lock may get it without the move.
- **Second run (2026-12-05).** `docs/m9-evidence/task44-item3-timers-on-reactor-r2/`,
  on current code with a lock-contention counter. It ran on a noisy 4-vCPU
  cloud VM (Linux 6.18, below D216's 7.3), so it does not compare directly
  with the first run.
  - *Set + cancel.* The reactor median is again 17 to 20% lower (1,474 /
    1,300 against 1,832 / 1,561 ns), with half the passes (6,505 / 7,273
    against 12,384 / 11,575). The ranges overlap, so the time is
    inconclusive here. The pass counts confirm merged wakes as the cause.
  - *Lateness.* No difference, idle or under I/O, on a host with about
    80 µs of p50 lateness.
  - *Reads under timer load.* No gain: 545,630 / 540,751 (thread) against
    543,311 / 475,121 (reactor), ranges overlapping. But the workload's
    reads no longer reach the reactor. Since D392 (2026-11-20), a cached
    read completes on the calling thread, and the `minwine-io` thread took
    the NT-layer lock 0 times in every mode. The lock hypothesis for the
    first run's read gain is therefore **not tested**. A test needs reads
    that miss the page cache, or a temporary switch for D392.
  - The `iocp-read` control stayed within noise across the four modes.
  - This does not contradict (a) or (b). It adds that the read gain
    behind (b) was measured before D392 and is not seen on current code
    with cached reads.
- **Decided (2026-12-05, the user, D722).** Move the scheduler to the
  reactor, with no fallback thread. The user's reasons: no regression was
  measured, set + cancel gains, and concentrating the host waiting in
  io_uring removes the timerfds from the runtime. This replaces (a) and (b)
  above.
  - The merged wakes of (a) come with the move.
  - The costs above are answered as follows. A disabled ring fails
    `NtSetTimer` with `STATUS_NOT_SUPPORTED`, logged once, as D257 does for
    asynchronous I/O. The reactor cancels its armed timeouts at wind-down.
    A timer-only process runs `minwine-io` in place of `minwine-timers`.
  - The cause of the first run's read gain stays unexplained. D722 asks for
    a benchmark where the reactor carries I/O (pipe reads).
  - **Implemented and measured** in
    `docs/m9-evidence/d722-timers-on-the-reactor/`, old code against new,
    on the same noisy VM. Every range overlaps, so the host can't resolve a
    difference of a few µs.
    - Pipe reads, all pending on the reactor: lateness p50 80.5 / 73 →
      84 / 77 µs, and reads completed 7,428 / 7,957 → 7,591 / 8,260.
    - Set + cancel: inconclusive (2,282 / 1,216 → 1,309 / 1,230 ns).

### 12. `IORING_OP_TIMEOUT` in place of the timerfds: decided with row 11 (D722)

- **Availability.** `IORING_TIMEOUT_REALTIME` is in the 6.8 UAPI headers.
- **Change.** It would save two `timerfd_settime` calls per pass and two
  descriptors.
- **Constraint.** It only applies if the scheduler moves to the reactor.
- **Proposed.** Decide together with row 11(b). Not measured.
- **Decided (D722).** One absolute timeout per clock (`IORING_TIMEOUT_ABS`,
  plus `IORING_TIMEOUT_REALTIME` for absolute due times). The reactor
  re-arms only for an earlier deadline, with `ASYNC_CANCEL` and a new
  timeout; both opcodes are already required. `TIMEOUT_REMOVE` with
  `IORING_TIMEOUT_UPDATE` is not used, because it would add a required
  opcode.

## Item 3: descriptors, timers, notifications, copies and futexes

### 13. timerfd: dropped (D722)

Until D722, two timerfds (monotonic and realtime) and an eventfd drove the
waitable timers (D253), and timerfd was a required building block (D218),
probed as R5. D722 replaces them with row 12's timeouts.
- timerfd leaves the required building blocks.
- R5's check `timerfd.create` becomes `io_uring.timeout`: an absolute
  timeout on each clock completes.

### 14. `pidfd_getfd` against `SCM_RIGHTS`: rejected (D727)

- **Availability.** Since Linux 5.6
  (https://man7.org/linux/man-pages/man2/pidfd_getfd.2.html).
- **Documentation.** "Permission to duplicate another process's file
  descriptor is governed by a ptrace access mode
  `PTRACE_MODE_ATTACH_REALCREDS` check"; it fails with `EPERM` otherwise
  (pidfd_getfd(2)). Yama's `ptrace_scope` 1 limits `PTRACE_ATTACH` to
  descendants, 2 to `CAP_SYS_PTRACE`, 3 forbids it
  (https://docs.kernel.org/admin-guide/LSM/Yama.html). That Yama's rule also
  applies to `pidfd_getfd`'s check is an inference: the Yama page speaks only
  of `PTRACE_ATTACH`.
- **Call site.** Moving descriptors between processes:
  - the child bootstrap and handle transfer use `SCM_RIGHTS` (D271);
  - since D532 (which amends D273), named pagefile sections are files in the
    prefix's `run/sections/`, opened by name by any process of the prefix
    (`sections.rs`, `SectionOp::run`). No descriptor crosses for them.
- **Reason.**
  - D273: pulling another member's descriptors "would be a proxy in all but
    name", and ptrace restrictions can refuse it where explicit transfer
    works. The plan's item 3 prefers explicit transfer in that case.
  - D532 puts unrelated launches in one prefix in one object region. They are
    not each other's descendants, so a host with `ptrace_scope` 1 would
    refuse the check between them (inference, above).
- **Decided (D727).** Reject. If a number is wanted,
  `create-process` is the workload that carries the bootstrap transfer.

### 15. fanotify against inotify: rejected (D727)

- **Documentation.** Since Linux 5.13 a user without `CAP_SYS_ADMIN` gets a
  group "with limited functionality": it must identify objects by file
  handles (for example `FAN_REPORT_FID`), may "only mark inodes", gets no
  permission events and no pid of other processes
  (https://man7.org/linux/man-pages/man2/fanotify_init.2.html).
  `FAN_MARK_MOUNT` and `FAN_MARK_FILESYSTEM` require `CAP_SYS_ADMIN`
  (https://man7.org/linux/man-pages/man2/fanotify_mark.2.html).
- **Reason (D297).** Inode marks give no more than inotify for one
  directory. The mount and filesystem marks that would cover a subtree at
  once need a capability, and minwine runs with the user's privileges (D89).
- **Decided (D727).** Reject; inotify stays (D218, probed as R7).

### 16. `copy_file_range`, `FICLONE`, sparse calls: retained (D302, D303)

- `CopyFileEx` copies with `copy_file_range`, which clones extents where the
  filesystem shares them. It falls back to a read/write loop on `EXDEV`,
  `EINVAL`, `EOPNOTSUPP` or `ENOSYS`.
- A whole-file `FICLONE` was rejected: it would skip the progress callbacks
  and the cancel points.
- Sparse files use `fallocate` with `FALLOC_FL_PUNCH_HOLE` and
  `SEEK_DATA`/`SEEK_HOLE`.
- A throughput number against a read/write loop is optional. The choice
  rests on semantics.

### 17. `futex_waitv`: rejected for M9 (D727), probe removed (D728)

- **Availability.** The syscall is in the v5.19 table, so before 6.0; every
  host of D216 has it. `IORING_OP_FUTEX_WAITV` since 6.7
  (https://man7.org/linux/man-pages/man2/io_uring_enter.2.html). `minwine
  doctor` probed the syscall as optional (`futex_waitv_present`,
  `crates/sys/src/kernel.rs`) until D728 removed the probe.
- **Documentation.** `futex_waitv` sleeps until one of up to 128 futexes is
  woken and returns its index: it wakes on any, and has no wait-all
  (https://docs.kernel.org/userspace-api/futex2.html).
- **Constraint (D69, D243).** It never stands in for NT object acquisition:
  wait-all must acquire atomically, which `futex_waitv` does not do. Only "a
  demonstrated internal notification need" qualifies (D218).
- **Reason.** No such need is on record.
  - Readiness relays already turn IOCP, queue, timer and process state into
    engine events (D243).
  - The ring has `FUTEX_WAIT` for the one shared-word wait the reactor needs
    (pipe quota, D285; row 23).
- **Decided (D727, D728).** Reject for M9. The user dropped the optional
  doctor probe with this rejection: on a 7.3 host it could only fail where a
  seccomp filter or similar blocks the call. D728 removed it (done):
  `futex_waitv_present`, the `futex_waitv` fact and its doctor check are gone.

## Item 4: `membarrier` and `rseq`

### 18. `membarrier`, `rseq`: rejected for M9 (D727)

- **Availability.** Both syscalls are before 6.0 (v5.19 table). Two later
  additions touch the same ground: `PR_RSEQ_SLICE_EXTENSION` (7.0, "RSEQ time
  slice extensions" by its header comment; its documentation was not read) and `PR_FUTEX_HASH` (6.16, the
  size of a process-private futex hash), both in `linux/prctl.h`.
- **Constraint.** The plan admits them only for a measured publication or
  per-CPU bottleneck, with a written memory model and a proof that migration,
  preemption and abort are handled. It forbids rewriting working locks for a
  newer API.
- **Reason.**
  - No such bottleneck is on record. After the guest fast path (D421, D422),
    `critical-section-contention` and `srw-contention` sit within their
    interleaved noise, and lock workloads move by up to ±10% with code layout
    alone (D324).
  - `MEMBARRIER_CMD_PRIVATE_EXPEDITED_SYNC_CORE` was already rejected for
    instruction-cache flushing (D98): IPIs on every call, and a guarantee
    Windows does not give.
  - The two prctl additions fall under the same rule: no measured lock or
    futex-hash bottleneck, so no candidate.
- **Decided (D727).** Reject for M9, with the two prctl additions.

## Item 5: sealing

### 19. `mseal`: rejected (D727)

- **Availability.** Linux 6.10: the syscall (462) first appears in the v6.10
  table, and kernelnewbies lists it for 6.10
  (https://kernelnewbies.org/Linux_6.10, commit
  https://git.kernel.org/linus/8be7258aad44b5e25977a98db136f677fa6f4370). It is
  in this machine's 7.1 headers. man-pages 6.19 has no `mseal(2)` page.
- **Documentation** (https://docs.kernel.org/userspace-api/mseal.html):
  - a sealed range refuses `munmap`, `mmap`, `mremap`, `mprotect`,
    `pkey_mprotect` and destructive `madvise` with `EPERM`;
  - "once mapping is sealed, it can't be unsealed"; it stays until the
    process exits or calls `execve`;
  - it does not make memory immutable: `/proc/self/mem`, ptrace and
    userfaultfd can still write read-only memory;
  - the named users are glibc's dynamic linker, Chrome, and the kernel's own
    system mappings (`CONFIG_MSEAL_SYSTEM_MAPPINGS`, which the page says
    breaks checkpoint/restore, UML, gVisor and rr).
- **Constraint (plan item 5).**
  - D89 excludes guest containment as a purpose, so sandbox-motivated sealing
    is rejected.
  - Never seal guest JIT, RWX or image mappings, or a backing that needs
    executable views.
  - `mseal` cannot be undone and blocks teardown and remapping, so it fits
    only an immutable runtime object that lives as long as the process.
- **Survey of the runtime's mappings** (`crates/sys/src/mm.rs` and callers):
  - the guest range and everything in it (private memory, views, image views,
    RWX and JIT memory) changes with `NtAllocateVirtualMemory`,
    `NtProtectVirtualMemory`, `NtFreeVirtualMemory` and view calls;
  - host stacks (`HostStack`), the family and prefix region (`SharedMap`), the
    shared pages' host mappings (`SharedPage`, `SharedRegion`) and the
    io_uring rings are unmapped when their owner drops;
  - the fast-sync arena's guest view (D421, D720) is read-write, and the type's
    own comment expects the guest to unmap or protect it (`SharedRegion`);
  - two read-only guest pages stay for the whole process: `KUSER_SHARED_DATA`
    (`process::map_fixed_pages`, then `live_kuser_shared_data` maps the
    shared page over it with `MAP_FIXED`) and the gate page.
- **Reason.** Only those two pages fit. Sealing them would change nothing the
  NT calls can do, since those go through minwine's VA manager (inferred;
  what the VA manager answers for a free of these two pages was not checked). It would only
  stop a raw Linux `munmap` or `mprotect` issued by guest code, or a runtime
  bug, from changing them: that is containment or hardening (D89), not
  compatibility or speed. The documentation names no performance effect. The
  runtime's in-process tests also map and unmap fixed guest addresses again
  and again in one process, which sealing would break.
- **Decided (D727).** Reject.

### 20. `MFD_NOEXEC_SEAL` and `MFD_EXEC`: rejected (D727); no host-sysctl problem found

- **Availability.** Linux 6.3 ("memfd: introduce MFD_NOEXEC_SEAL and
  MFD_EXEC", https://kernelnewbies.org/Linux_6.3, commit
  https://git.kernel.org/linus/105ff5339f498af74e60d7662c8f1c4d21f1342d).
  `F_SEAL_EXEC` first appears in v6.3's `linux/fcntl.h`. man-pages 6.19's
  `memfd_create(2)` does not describe the flags.
- **Call sites.** The runtime creates memfds without either flag:
  - `minwine-section` (`mm.rs`, `Backing::anonymous`): unnamed pagefile
    sections, and the laid-out image of every image section (D445,
    `sections.rs`, `image_core`). A data view maps it `MAP_SHARED` or
    `MAP_PRIVATE` with the view's protection, `PROT_EXEC` included
    (`Backing::map_into_guest`). An image view maps it `MAP_PRIVATE`
    read-only, then `mprotect`s each run of pages to its protection,
    execute included (`vm.rs`, `map_image_view`). So this memfd needs
    executable mappings.
  - `minwine-shared` (`SharedPage::new`, `KUSER_SHARED_DATA`) and
    `minwine-fastsync` (`SharedRegion::new`, D421, D720): read and read-write
    only.
  - `SharedMap::create` (`shm.rs`): the prefix's object region (D272, D532).
  - The sealed bootstrap memfd (`fd.rs`, `sealed_memfd`, D271) and the R8
    probe (`memfd_sealable`), both with `MFD_ALLOW_SEALING`.
- **What the documentation says**
  (https://docs.kernel.org/userspace-api/mfd_noexec.html):
  - `MFD_NOEXEC_SEAL` creates the memfd "with NX" and adds `F_SEAL_EXEC`, so
    execute permission cannot be added later; `MFD_EXEC` creates it "with X".
  - `vm.memfd_noexec` 0: a call with neither flag acts as `MFD_EXEC`. 1: it
    acts as `MFD_NOEXEC_SEAL`. 2: "`memfd_create()` without `MFD_NOEXEC_SEAL`
    will be rejected."
  - The sysctl is per pid namespace; the most restrictive value from the
    caller's namespace up to the root applies.
  - The page says nothing about `mmap` or `PROT_EXEC`.
  - `docs.kernel.org/admin-guide/sysctl/vm.html` has no `memfd_noexec` entry.
- **What the v7.3 source does** (`mm/memfd.c`, read at tag v7.3):
  - `check_sysctl_memfd_noexec`: a call with neither flag gets
    `MFD_NOEXEC_SEAL` when the value is 1 or 2, else `MFD_EXEC`. Then, at 2,
    a call without `MFD_NOEXEC_SEAL` fails with `EACCES` and a rate-limited
    kernel message. So at 2 only an explicit `MFD_EXEC` is refused; an
    unflagged call is not. This dates from Linux 6.6, commit
    https://git.kernel.org/linus/202e14222fadb246dfdf182e67de1518e86a1e20
    ("memfd: do not -EACCES old memfd_create() users with
    vm.memfd_noexec=2"). The documentation's wording for value 2 is older
    than that commit.
  - `MFD_NOEXEC_SEAL` clears the inode's execute bits (`i_mode &= ~0111`),
    sets `F_SEAL_EXEC` and removes `F_SEAL_SEAL`, which makes the memfd
    sealable even without `MFD_ALLOW_SEALING`.
  - `mm/mmap.c`: a file mapping with execute fails only on a `noexec` mount
    (`path_noexec`), not on the inode's mode bits.
- **Host probe (Linux 7.3.6, `vm.memfd_noexec = 0`).** For a memfd made with
  `MFD_CLOEXEC | MFD_NOEXEC_SEAL`: mode 0666, seals `F_SEAL_EXEC` only;
  `mmap(PROT_READ | PROT_EXEC, MAP_PRIVATE)` succeeds,
  `mmap(PROT_READ | PROT_WRITE | PROT_EXEC, MAP_SHARED)` succeeds, `mprotect`
  of a private read-only mapping to read-write-execute succeeds; `fchmod`
  adding execute fails with `EPERM`. An unflagged memfd: mode 0777, seals
  `F_SEAL_SEAL`, the same mappings succeed. The sysctl values 1 and 2 were
  not set: writing `/proc/sys/vm/memfd_noexec` was refused also inside a new
  user and pid namespace, and it needs root.
- **Conclusion.** No correctness problem found.
  - At 1 and 2 minwine's unflagged memfds are created as `MFD_NOEXEC_SEAL`
    (source). Such a memfd still maps and `mprotect`s with execute (probe of
    the explicit flag). So sections and image views keep working. That the
    sysctl path gives the same result as the explicit flag is an inference
    from the source; it was not run.
  - The other effects at 1 and 2: mode 0666 (nothing in minwine reads it;
    `Backing::stat` reads size, device and inode), `F_SEAL_EXEC`, and a
    sealable memfd. The bootstrap check `read_sealed` requires its seals as a
    subset (`seals.contains(BOOT_SEALS)`, `fd.rs`), so the extra
    `F_SEAL_EXEC` passes.
  - The draft's suggested fix, `MFD_EXEC` on section backings, would be
    wrong: at 2 the kernel refuses `MFD_EXEC` with `EACCES`, and every
    pagefile and image section would fail. minwine must not pass `MFD_EXEC`.
  - Passing `MFD_NOEXEC_SEAL` explicitly on every memfd would make the
    behaviour the same at every sysctl value. It changes nothing a program
    can see, so it is not needed. Not checked: whether an LSM policy
    (SELinux, AppArmor) refuses execute mappings of a memfd on some hosts.
- **Side finding, not tested: named pagefile sections on a `noexec` mount.**
  Since D532 a named pagefile section is a regular file in the prefix's
  `run/sections/` (`sections.rs`, `SectionOp::run`), not a memfd. If the
  prefix lies on a `noexec` mount, a view with `PAGE_EXECUTE*` gets `EPERM`
  from `mmap` (`path_noexec`), which `view_os` (`crates/runtime/src/lib.rs`)
  turns into `STATUS_ACCESS_DENIED`. An unnamed pagefile section, a memfd,
  works on the same host. On Windows both are pagefile-backed. The same
  `EPERM` applies to file sections of files on a `noexec` mount. This is an
  inference from `mm/mmap.c`; no test ran it.
- **Decided (D727).** Reject both flags: sealing against execution
  is containment (D89), section backings need executable views (plan item
  5), and the sysctl needs no host fix. Never pass `MFD_EXEC`. The
  `noexec` side finding goes to the owner of D532 (sections) for a decision.

## Item 1: newer stable APIs

### 21. Survey of newer stable kernel APIs: surveyed, accepted (D727)

The plan asks for stable APIs found in the current official kernel
documentation, beyond its initial list, with no ABI taken from proposals.
This survey covers the stable releases 6.0 to 7.3 (D222). It reads the UAPI
headers of each release tag (see "Sources"), the liburing man pages on
man7.org for io_uring, docs.kernel.org, and kernelnewbies. A facility with a
plausible minwine call site has a row of its own (23 to 30). The others
are rejected in one line each below.

| Facility | Since | Call site in minwine | Disposition (D727) |
|---|---|---|---|
| `IORING_SETUP_NO_MMAP`, `IORING_SETUP_REGISTERED_FD_ONLY` | 6.5 | ring setup (`uring::setup`) | reject: caller-allocated ring memory saves no measured cost |
| `IORING_SETUP_NO_SQARRAY` | 6.6 | ring setup | reject: a smaller setup, no measured cost; the `io-uring` crate sets up the ring |
| `IORING_SETUP_SQ_REWIND` | 7.0 | ring setup | reject: needs `NO_SQARRAY`; no measured submission cost (row 9's reason) |
| `IORING_REGISTER_RING_FDS` | 5.18 (io_uring_register(2)) | `io_uring_enter` | reject: saves the descriptor lookup per enter; after D723 one enter per pass, far below item 4's noise |
| `IORING_REGISTER_CLOCK` | 6.12 | the reactor's wait | reject: it only picks the clock of the CQ-wait timeout, `CLOCK_MONOTONIC` or `CLOCK_BOOTTIME`; the reactor's timers are `IORING_OP_TIMEOUT` (D722) |
| `IORING_REGISTER_RESIZE_RINGS` | 6.13 | the ring's size | reject: D257 bounds the in-flight count at half the CQ, so the CQ cannot overflow |
| `IORING_OP_READ_MULTISHOT` | 6.7 | pipe reads | reject with row 8: it would bypass the pipe-quota accounting (D285) |
| `IORING_OP_FUTEX_WAKE`, `IORING_OP_FUTEX_WAITV` | 6.7 | — | reject: wakes come from guest and host threads, not the reactor; `WAITV` as row 17 |
| `IORING_OP_FTRUNCATE` | 6.9 | `SetEndOfFile` | reject: synchronous, under the file's I/O mutex (D95, D170) |
| `IORING_OP_FIXED_FD_INSTALL` | 6.8 | — | reject: no registered files (row 6) |
| `IORING_OP_BIND`, `IORING_OP_LISTEN`, `IORING_OP_SEND_ZC` (6.0), `IORING_OP_RECV_ZC` (6.15) | 6.11 | — | reject: the tree has no Winsock layer, so no network sockets to bind, listen on or receive from; zero-copy receive also needs NIC support |
| `IORING_OP_EPOLL_WAIT` | 6.15 | — | reject: minwine uses no epoll (D218) |
| `IORING_OP_PIPE` | 6.16 | `CreatePipe` | reject: pipe creation is synchronous and rare |
| `IORING_REGISTER_BPF_FILTER` | 7.0 | — | reject: filtering what a ring may do is containment (D89) |
| `PIDFD_THREAD`, `PIDFD_SIGNAL_THREAD` | 6.9 | — | reject: guest threads are host threads of one process; minwine signals no thread through a pidfd |
| `PIDFD_SELF` | 6.15 | — | reject: no call site |
| `cachestat` | 6.5 | — | reject: no Windows API minwine serves asks for page-cache residency |
| `listmount`, `statmount` | 6.8 | volume queries | reject: the volume serial is a constant (`files.rs`, `VOLUME_SERIAL`); drives are prefix directories |
| `FS_IOC_GETFSUUID` | 6.9 | volume serial | reject: as above |
| `STATX_MNT_ID_UNIQUE` (6.8), `STATX_SUBVOL` (6.10), `STATX_DIOALIGN` (6.1), `STATX_WRITE_ATOMIC` (6.11) | — | `stat_in` (`sys/src/fs.rs`: basic stats and birth time) | reject: the file id is the inode and the volume serial a constant; no `O_DIRECT` (row 7) |
| `fchmodat2` | 6.6 | — | not checked: whether `FILE_ATTRIBUTE_READONLY` changes on a symlink need it |
| `futex_wait`, `futex_wake`, `futex_requeue` (futex2) | 6.7 | `WaitOnAddress` | reject: `RtlWaitOnAddress` keeps its waiters in guest buckets and blocks with `NtWaitForAlertByThreadId` (`guest-dlls/ntdll/src/sync.rs`); the kernel supports only 32-bit futexes (futex2 page), and `WaitOnAddress` takes 1, 2, 4 and 8 bytes |
| `FUTEX2_NUMA` (6.7), `FUTEX2_MPOL` (6.16), `PR_FUTEX_HASH` (6.16) | — | host futexes | reject with row 18 |
| `PR_RSEQ_SLICE_EXTENSION` | 7.0 | locks | reject with row 18 |
| `MAP_DROPPABLE` | 6.11 | `MEM_RESET`, `OfferVirtualMemory` | reject: `MEM_RESET` keeps the contents by design (`local.rs`, `allocate`); dropped pages read as zero without notice, while `ReclaimVirtualMemory` must tell whether contents were discarded |
| `MADV_GUARD_INSTALL` | 6.13 | `HostStack`'s guard page | reject: one `mprotect`ed page per host stack, no measured VMA pressure; Windows `PAGE_GUARD` is a one-shot exception, not a permanent fault |
| `map_shadow_stack` (6.6), `PR_SET_SHADOW_STACK_STATUS` (6.13) | — | — | reject for M9: guest code switches stacks through the gate; user shadow stacks for CET-compatible images are not in M9's scope |
| `PR_SET_MDWE` | 6.3 | — | reject: W^X enforcement is containment (D89) and breaks RWX memory (D98) |
| `PR_SET_MEMORY_MERGE` | 6.4 | — | reject: no call site |
| Landlock | before 6.0 | — | reject: containment (D89) |
| epoll busy-poll ioctls (`EPIOCSPARAMS`) | 6.9 | — | reject: no epoll, and plan item 2 forbids busy polling by default |
| `uretprobe` | 6.11 | — | reject: a tracing trampoline's syscall; a program that calls it gets `SIGILL` (https://kernelnewbies.org/Linux_6.11) |
| `openat2` `RESOLVE_*`, `O_TMPFILE`, `process_mrelease` | before 6.0 | VFS, `TerminateProcess` | reject: the VFS resolves each component itself, case-insensitively (`vfs.rs`, `find`); no measured memory-release delay after `TerminateProcess` |

### 23. `IORING_OP_FUTEX_WAIT` as a required opcode: required (D728), done

- **Availability.** Since 6.7 (io_uring_enter(2); first in v6.7's
  `linux/io_uring.h`). Every host of D216 has it.
- **Call site, before D728.** The ring treated it as optional ("Optional
  (Linux 6.7)", `crates/sys/src/uring.rs`, `OP_FUTEX_WAIT` and
  `Ring::has_futex_wait`). A named-pipe write that waits for quota used it
  (`crates/runtime/src/io.rs`, `step_write`, the `Drain` arm). Without it,
  the write parked on a backoff timer and checked again (the second `Drain`
  arm, `WRITE_BACKOFF_MAX`).
- **Reason.** The backoff arm is a fallback for kernels older than 6.7, which
  D216 does not support. The plan's completion items forbid a legacy-host
  fallback. A 7.3 kernel without the opcode would be one built without futex
  support, which minwine needs anyway for its shared futexes
  (`sys::futex::wait_shared`); that is an inference, not checked against the
  kernel's configuration options.
- **Cost.** None at run time. It removes one code path and its test branch
  (`a_futex_wait_completes_...` accepted `PushError::Unsupported`).
- **Decided (D728), done.** Required; it amends D218 and D285.
  - `OP_FUTEX_WAIT` is in `uring::REQUIRED`, so `Ring::new` refuses a ring
    without it as it refuses one without any other required opcode, and the
    reactor reports io_uring as unavailable.
  - `minwine doctor` has a required `io_uring.op.futex_wait` check in every
    profile (`REQUIRED_OPCODES`, `crates/platform/src/capability.rs`).
  - The backoff arm, its delays and `Ring::has_futex_wait` are gone. An
    asynchronous write waiting for quota always waits with the ring's
    `FUTEX_WAIT` plus D285's 50 ms recheck.

### 24. `IORING_TIMEOUT_IMMEDIATE_ARG`: deferred (D727)

- **Availability.** Since 7.1: "Since kernel 7.1, `IORING_TIMEOUT_IMMEDIATE_ARG`
  can be set in `timeout_flags`" (io_uring_enter(2)); first in v7.1's header.
  Every host of D216 has it.
- **Documentation.** The SQE's `addr` holds the timeout in nanoseconds
  instead of a pointer to a `timespec`; "this avoids the need to keep a
  timespec structure valid in user memory until the request is submitted."
  The page does not say whether it combines with `IORING_TIMEOUT_ABS`.
- **Call site.** `Ring::push`, `Op::Timeout` (`crates/sys/src/uring.rs`):
  each armed timeout allocates a boxed `Timespec`, held in `Held::_ts` until
  the completion. D722's timeouts are absolute.
- **Constraint.** The `io-uring` crate pinned in `Cargo.lock` (0.7.15) has no
  named flag for it.
- **Reason.** It saves one small allocation per armed timeout and a field of
  `Held`. The reactor re-arms only for an earlier deadline (D722), so this is
  not on a hot path. It is a simplification, not a measured gain.
- **Decided (D727).** Defer. Owner: the reactor's next change. First
  check on a 7.3 host that `IMMEDIATE_ARG | ABS` (and `| REALTIME`) completes
  at the absolute time, as the R5 probe does (`uring::timeout_probe`).

### 25. `IORING_OP_WAITID`: rejected (D727)

- **Availability.** First in v6.7's header; io_uring_enter(2) says "Available
  since 6.5". The header is taken as the source.
- **Call site.** A child's end (D278): the runtime watches the pidfd, then
  `ChildProcess::reap` (`crates/nt-layer/src/process.rs`) calls `waitid` with
  `WNOWAIT` for the status, reads the zombie's times from `/proc`, and reaps
  with a second `waitid`. A family member that is not our child (D534) cannot
  be waited for and keeps the readiness poll.
- **Reason.** A ring `waitid` would replace the poll and the first `waitid`
  for children only. The times still need the zombie, so the second `waitid`
  stays, and members keep the poll: two paths instead of one, to save one
  system call per process exit. `create-process` (200 operations, each an
  exec) is dominated by process start.
- **Decided (D727).** Reject.

### 26. `PIDFD_GET_INFO` with `PIDFD_INFO_EXIT`: deferred (D727)

- **Availability.** `PIDFD_GET_INFO` since 6.13, `PIDFD_INFO_EXIT` since 6.15
  (`linux/pidfd.h` of each tag). man-pages 6.19 has no page for the ioctl.
- **What it gives.** The exit status of a process, through any pidfd held on
  it, also after it has been reaped. The series "pidfs: provide information
  after task has been reaped" says: "exit information is only provided once
  the task has been reaped", after `EPOLLHUP` on the pidfd (merge commit
  https://git.kernel.org/linus/6092c50160056dfa0f747df5e8b107124146e363; read from
  the GitHub mirror).
- **Call site.** `ChildProcess::reap` for a D534 member: its code is the one it
  wrote in its family slot. A member that ended without writing one (killed)
  reports `STATUS_NOT_SUPPORTED` (`exit_status`).
- **Reason.** The ioctl could tell that such a member died of `SIGKILL`. It
  cannot give the Windows code that another member's `TerminateProcess`
  chose, so the mapping from a signal to a code needs its own decision. This
  is correctness for a corner case, not speed.
- **Decided (D727).** Defer. Owner: the process-object work of D534.

### 27. `F_CREATED_QUERY`: deferred (D727)

- **Availability.** Since 6.12 (`linux/fcntl.h`: "Was the file just
  created?"). man-pages 6.19's `fcntl(2)` does not describe it.
- **Call site.** `NtCreateFile`'s `IO_STATUS_BLOCK.Information`
  (`crates/nt-layer/src/vfs.rs`):
  - a name that `find` does not see is created with `O_CREAT | O_EXCL` and
    reported `FILE_CREATED`. If another process creates the name between
    `find` and `openat`, the call fails with the `EEXIST` status, where
    `FILE_OPEN_IF` on Windows would open the file and report `FILE_OPENED`;
  - a dangling host symlink under `FILE_OPEN_IF` or `FILE_OVERWRITE_IF` is
    followed with `O_CREAT` and no `O_EXCL`, and reported `FILE_CREATED` even
    if another process created the target first.
  Both races are inferred from the code; no test shows them.
- **Reason.** With `O_CREAT` alone and `F_CREATED_QUERY` after it, the kernel
  would say whether this open created the file, atomically. That is
  correctness under a race, not speed.
- **Decided (D727).** Defer. Owner: the VFS (`NtCreateFile`). First a
  test that races two creators of one name.

### 28. `RWF_DONTCACHE`: deferred (D727)

- **Availability.** Since 6.14 (https://man7.org/linux/man-pages/man2/readv.2.html,
  and v6.14's `linux/fs.h`).
- **Documentation.** Reads and writes "will prune instantiated page cache
  content when the operation completes"; a write starts writeback of the range
  it dirtied. It is "a hint, or best effort". A file that does not support it
  fails with `EOPNOTSUPP` (readv(2)). The page names no file systems.
- **Call site.** I/O on a file opened with `FILE_NO_INTERMEDIATE_BUFFERING`
  (`FILE_FLAG_NO_BUFFERING`, `guest-dlls/kernelbase/src/file.rs`). minwine
  checks the sector alignment and then reads and writes through the page cache
  (`crates/nt-layer/src/files.rs`). Windows does not cache such I/O.
- **Reason.** `RWF_DONTCACHE` would keep such I/O from filling the page cache,
  without `O_DIRECT`'s constraints (row 7). It may also make a later read of
  the same range slower. No workload in `tests/bench/manifest.txt` opens
  files without buffering, so nothing measures it.
- **Decided (D727).** Defer. Owner: file I/O, with a large streaming
  read or copy with `FILE_FLAG_NO_BUFFERING` as the workload, and the
  `EOPNOTSUPP` case handled as ordinary buffered I/O for that file.

### 29. `PAGEMAP_SCAN` with userfaultfd write-protect: deferred (D727)

- **Availability.** `PAGEMAP_SCAN` and `PAGE_IS_WRITTEN` since 6.7 (v6.7's
  `linux/fs.h`).
- **Documentation.** `PAGE_IS_WRITTEN` marks a page of a
  `UFFDIO_REGISTER_MODE_WP` range "written to since it was write-protected";
  with `UFFD_FEATURE_WP_ASYNC` it is "used ... to implement memory dirty
  tracking in userspace", and one ioctl can read and re-protect
  (`PM_SCAN_WP_MATCHING`) (https://docs.kernel.org/admin-guide/mm/pagemap.html).
  In async mode the kernel resolves the write fault itself and sends no
  message. Any user may create a userfaultfd for user-mode faults
  (`UFFD_USER_MODE_ONLY`); kernel faults need `CAP_SYS_PTRACE` or
  `vm.unprivileged_userfaultfd = 1`, which defaults to 0
  (https://docs.kernel.org/admin-guide/mm/userfaultfd.html).
- **Call site.** `NtAllocateVirtualMemory` refuses `MEM_WRITE_WATCH` with
  `STATUS_NOT_SUPPORTED` (`crates/runtime/src/local.rs`, `allocate`).
  `GetWriteWatch` and `ResetWriteWatch` would read and reset the bits.
- **Open questions.** Whether Windows counts a write by the kernel (a
  `ReadFile` into a watched buffer) is not observed here. Whether a
  user-mode-only userfaultfd in async mode records a write by the kernel is
  not stated on either page. Both need an answer before an implementation.
- **Decided (D727).** Defer. Owner: whoever implements
  `MEM_WRITE_WATCH` when a target program needs it. It is the kernel interface
  for that feature, not a fast path.

### 30. `getrandom` in the vDSO: rejected for M9 (D727)

- **Availability.** Linux 6.11, "Implement getrandom() in vDSO"
  (https://kernelnewbies.org/Linux_6.11, which lists four commits, among them
  https://git.kernel.org/linus/4ad10a5f5f78a5b3e525a63bd075a4eb1139dde1).
  man-pages 6.19 does not list it (`vdso(7)`, `getrandom(2)`).
- **Call site.** `\Device\CNG`'s random bytes (D571, D575):
  `crates/sys/src/random.rs` calls `rustix::rand::getrandom`. In rustix 1.1.6
  (the version in `Cargo.lock`) that is a raw system call
  (`backend/linux_raw/rand/syscalls.rs`); it has no vDSO path.
- **Reason.** Each request already crosses the gate and the NT layer, which
  likely cost more than the system call (inferred, not measured). No workload
  is bound by random bytes.
- **Decided (D727).** Reject for M9.

## Items earlier decisions hand to Task 44

| Source | Item | Row |
|---|---|---|
| D257 | `IORING_SETUP_*` flags, registered files and buffers, provided buffers | 3, 6, 7, 8, 9, 10 |
| D257 | merging the timer scheduler into the reactor | 11 |
| D297 | fanotify | 15 |
| D243, D218 | `futex_waitv` | 17 |
| D272 | the family path's cost against the local path ("a benchmark is Task 44's if it matters") | 22 |

### 22. The family path's cost: measured, kept as it is for M9 (D727)

- **Call site.** Events, mutexes and semaphores in the prefix's object region
  (D272, amended by D276, D532, D537): an object exported to a child is
  promoted there, and every named one is created there, because every root
  process joins the region at start (`runtime::nt_layer` calls `join_prefix`;
  `waits.rs`, `create`). A wait on such an object takes the arena lock, then
  its engine lock, and sleeps on a poke word after a 2 µs poll (D600).
  Unnamed objects that are never exported stay in the process's engine,
  with the guest fast path (D421, D422).
- **Workloads (slice 2).** Two new common workloads, each shaped as
  `event-ping-pong`: 20,000 round trips, every wait checked to return
  `WAIT_OBJECT_0`, the count as the checksum.
  - `event-ping-pong-process`: two processes, through two unnamed events
    whose inheritable handles the child inherits (promoted at export). The
    child's exit code is its count; process start is outside the timing.
  - `event-ping-pong-named`: two threads of one process, through two named
    events: the region's path without a second process.
  - The existing `named-object-open-local` opens region objects too since
    D537, so it does not compare the two paths as this row's draft said.
- **Run.** `cargo xtask bench --engines minwine,wine,proton --warmups 5
  --samples 30 event-ping-pong event-ping-pong-process event-ping-pong-named`,
  interleaved, release build, exit 0. Ryzen 7 9800X3D, Linux 7.3.6,
  governor `performance`, load average under 1. A probe, `event-ping-pong`
  with alertable waits (no guest fast path, D421), gives the local path
  through the gateway, in a second interleaved minwine run.
  Evidence: `docs/m9-evidence/task44-row22-family-path/`.
- **Results, ns per round trip, median (IQR), p95:**

  | workload | minwine | Wine 11.23 (ntsync) | GE-Proton11-7 |
  |---|---|---|---|
  | `event-ping-pong` (local) | 121.0 (5.8), 127.8 | 2,037.9 (370.3), 2,356.9 | 2,045.0 (270.1), 2,272.1 |
  | `event-ping-pong-process` (family) | 637.8 (7.9), 650.1 | 1,815.8 (361.4), 2,130.5 | 1,776.9 (211.9), 2,013.9 |
  | `event-ping-pong-named` (family) | 763.4 (21.5), 808.3 | 1,918.3 (240.9), 2,173.7 | 2,116.0 (304.9), 2,505.7 |
  | probe: local, alertable (second run) | 380.3 (22.4), 418.8 | not run | not run |

  - Family against the local fast path: 5.3 (two processes) and 6.3 (one
    process). Against the local gateway path: 1.7 and 1.9 (the probe run).
  - No heavy tail: the family p95 is within 2% and 6% of the median.
  - minwine's family round trip is 2.8 times faster than Wine's and
    Proton's; they have one path for both cases.
- **Why (profile and code; `README.md` there).** Nobody sleeps: tens of
  context switches per 20,000 round trips, so the 250 ms sleep cap and the
  poke's futex wake are not on this path. About half of the difference
  from the local fast path is the gateway crossing, which the fast path
  avoids and every family call pays. The rest is inferred: the arena lock
  (a robust `pthread_mutex_timedlock` with a `CLOCK_REALTIME` read on every
  lock, D537; a robust mutex goes to the futex at once under contention,
  and the family runs spend 4 to 10 ms of system time per launch against
  0 to 2 ms locally), two locks and a waiter-slot registration per wait, and,
  in one process, contention on the shared engine lock.
- **Decided (D727).** Keep the family path as it is for M9.
  - The cost is user-space locking and gateway crossings. No Linux facility
    in this evaluation changes it: `futex_waitv` (row 17) would change only
    sleeping waits, and none sleep here.
  - No M9 target is known to be bound by cross-process event round trips,
    and the path is already faster than Wine's.
  - Non-kernel follow-ups, for whoever owns the region if a target needs
    them (D727 leaves them with the region's owner): a trylock before the timed lock, which would
    skip the clock read when the lock is free; a guest fast path for region
    events (D421 excludes them).

## Item 6: what has been dropped

- The full io_uring port (D360). Its harness and raw results are in
  `docs/m9-evidence/task10-sync-io-gate-host-microbench/` and
  `task10-sync-io-pipe-bench/`.
- The timer-on-reactor prototype was never merged. Its patch is in its
  evidence folder.
- The registered files and buffers harness changed nothing in minwine.
