# M9 Task 44: evaluation of newer Linux facilities

**Draft, 2026-12-05.** This table is the deliverable that plan Task 44 asks
for (`docs/m9-implementation-tasks.md`, Task 44, item 1). It was drafted
from the decisions and evidence already in the tree. It records no decision
of its own. Rows 11 to 13 were settled by the user on 2026-12-05, ahead of
the task, in D722.

- Task 44 is still `[TODO]`. Under the plan's §3 rule 1, it cannot be claimed
  until its dependency Task 43 is `[DONE]`.
- Every "proposed" disposition needs the user's call and then a D entry. Until
  then each one is "proposed, not recorded".
- The plan's completion items still need two things: a sourced and measured
  disposition for every row, and tests for each retained path.

**Sources for this draft.**
- The decisions and the evidence folders cited in each row.
- The code at `69036f4` (`crates/sys/src/uring.rs`, `crates/runtime/src/io.rs`,
  `crates/sys/src/{fd,mm,shm}.rs`).
- The kernel UAPI headers of this machine (`linux-libc-dev`, Linux 6.8.12).
  Every supported host runs 7.3 or newer (D216), so a facility in those
  headers exists as UAPI on every supported host. A sysctl, a kernel
  configuration or a permission can still turn it off. The headers do not
  give the version that added a facility.
- Not used: the official kernel documentation. docs.kernel.org did not
  resolve from the session that wrote this draft. Rows that depend on it say so.
- Not used: codegraph, which that session did not have.

## Summary

States:
- **decided**: an existing D entry settles it.
- **measured**: numbers are filed, no decision yet.
- **reasoned**: an earlier decision gives a reason, without a measurement.
- **open**: nothing is filed yet.

| # | Facility | Call site | State | Proposed |
|---:|---|---|---|---|
| 1 | All synchronous regular-file I/O through the reactor | `NtReadFile`/`NtWriteFile` on synchronous files | decided (D360) | reject (done) |
| 2 | `RWF_NOWAIT` read on the calling thread | asynchronous regular-file reads that the page cache holds | decided (D392) | retain (done) |
| 3 | `SINGLE_ISSUER`, `DEFER_TASKRUN`, `COOP_TASKRUN` | the reactor's ring | measured, synchronous path only (D360) | measure with `iocp-read` and `pipe-stream`, then decide |
| 4 | One `io_uring_enter` per reactor pass | `Reactor::run`, `submit` and `wait` | decided (D723) | retain (done) |
| 5 | Multishot poll | the reactor's wake poll and background watches | decided (D723) | reject for the wake: an 8-byte ring read of the eventfd instead (done); watches unchanged |
| 6 | Registered files | reactor reads and writes | measured (item 4) | reject |
| 7 | Registered buffers | reactor reads and writes | measured (item 4) | reject |
| 8 | Provided-buffer rings | reads of unknown length | open | reject for M9 (no call site) |
| 9 | SQPOLL | the reactor's ring | open | reject without a prototype |
| 10 | IOPOLL | the reactor's ring | open | reject (no call site) |
| 11 | The timer scheduler on the reactor | `crates/runtime/src/timers.rs` | decided (D722) | move, no fallback (done) |
| 12 | `IORING_OP_TIMEOUT` in place of the timerfds | the reactor | decided (D722) | retain (done) |
| 13 | timerfd | the timer scheduler | decided (D722, replacing D253's choice) | drop (done) |
| 14 | `pidfd_getfd` against `SCM_RIGHTS` | child bootstrap and handle transfer | reasoned (D273) | reject |
| 15 | fanotify against inotify | directory change notifications | reasoned (D297) | reject |
| 16 | `copy_file_range`, `FICLONE`, sparse calls | `CopyFileEx`, the sparse FSCTLs | decided (D302, D303) | retain (done) |
| 17 | `futex_waitv` | an internal notification path | open (a presence probe only) | reject for M9 |
| 18 | `membarrier`, `rseq` | a publication or per-CPU structure | open | reject for M9 |
| 19 | `mseal` | an immutable runtime mapping | open; needs the kernel documentation | reject unless a survey finds a case |
| 20 | `MFD_NOEXEC_SEAL`, `MFD_EXEC` | the runtime's memfds | open; needs the kernel documentation | reject as containment; a host-sysctl question stays open |
| 21 | Newer stable kernel APIs | — | open (not surveyed) | survey the official documentation |
| 22 | The family path's cost (handed over by D272) | cross-process sync objects | open | measure if it matters |

So far: 8 rows decided, 3 measured, 2 reasoned, 9 open.

- Eight open rows can probably close with a cited reason and no prototype:
  8, 9, 10, 17, 18, 19, 20 and 22. Rows 19 and
  20 need the official kernel documentation. Row 22 first needs the user to
  say whether it matters.
- Row 3 needs a measurement on a workload where the reactor is the
  bottleneck. Rows 4 and 5 were settled by D723 (2026-12-05).
- Row 21 needs a survey of the documentation.

## Item 2: io_uring

The reactor is one ring per process, with 256 SQ entries, owned by the thread
`minwine-io` (D257). It sets no `IORING_SETUP_*` flag. Its data operations
are `READ`, `WRITE`, `POLL_ADD`, `TIMEOUT`, `ASYNC_CANCEL` and `FSYNC`. It
uses `FUTEX_WAIT` where the kernel has it (pipe quota, D285). A disabled ring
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

### 3. `SINGLE_ISSUER`, `DEFER_TASKRUN`, `COOP_TASKRUN`: measure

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

### 6. Registered files: reject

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
  `IORING_REGISTER_FILES_UPDATE`.
- **Proposed.** Reject: no measurable end-to-end gain for new lifetime
  machinery.

### 7. Registered buffers: reject

- **Evidence.** The same benchmark: buffered reads are 15 to 16 ns *slower*
  with a registered buffer, and nothing else improves.
- **Constraint.** They pin memory against `RLIMIT_MEMLOCK`. They save
  per-operation pinning, which only `O_DIRECT` does. minwine maps no
  `FILE_FLAG_NO_BUFFERING` to `O_DIRECT`.
- **Proposed.** Reject. Revisit only together with an `O_DIRECT` mapping,
  which needs its own decision and measurement.

### 8. Provided-buffer rings: reject for M9

- **Availability.** `IORING_REGISTER_PBUF_RING` is in the 6.8 UAPI headers.
- **Call site: none in M9.**
  - Provided buffers serve many idle reads of unknown length, as on a socket
    server.
  - minwine's reactor reads know their length: the staging buffer is the
    guest's request size (`Op::Read`).
  - Pipe ends wait with a readiness poll, not a ring read (D284).
- **Proposed.** Reject for M9. Revisit when a workload reads from many
  idle sockets.

### 9. SQPOLL: reject without a prototype

- **Constraint.** A kernel thread polls the SQ for each ring, and minwine has
  one ring per Windows process. The idle CPU cost grows with the number of
  processes, and the plan rules out busy polling by default.
- **Reason.** The measured cost is the hop between threads, not the
  submission system call:
  - D360: a queue push, an eventfd write, the reactor's wake and the caller's
    wake;
  - item 4: the ring operation is about 200 of 2,800 ns.
  SQPOLL removes only the submission call.
- **Proposed.** Reject. This matches D218 ("never enabled by default").

### 10. IOPOLL: reject

IOPOLL completes by polling, for `O_DIRECT` I/O on devices that support it.
minwine does no `O_DIRECT` I/O (row 7). **Proposed:** reject, no call site.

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
    `docs/m9-evidence/d697-timers-on-the-reactor/`, old code against new,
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

### 14. `pidfd_getfd` against `SCM_RIGHTS`: reject

- **Availability.** `__NR_pidfd_getfd` is in the 6.8 UAPI headers.
- **Call site.** Moving descriptors between members of a process family:
  - the child bootstrap and handle transfer use `SCM_RIGHTS` (D271);
  - named sections are not shared across the family (D273).
- **Reason (D273).** `pidfd_getfd` is subject to ptrace access checks. Under
  Yama or a container policy it fails where explicit transfer works, and
  pulling another member's descriptors "would be a proxy in all but name".
  The plan's item 3 already prefers explicit transfer in that case.
- **Proposed.** Reject, on D273's reason. If a number is wanted,
  `create-process` is the workload that carries the bootstrap transfer.

### 15. fanotify against inotify: reject

- **Reason (D297).** Unprivileged fanotify (Linux 5.13 and later) allows
  only inode marks with `FAN_REPORT_FID`, which give no more than inotify for
  one directory. The mount and filesystem marks that would cover a subtree at
  once need `CAP_SYS_ADMIN`, and minwine runs with the user's privileges
  (D89).
- **Proposed.** Reject; inotify stays (D218, probed as R7).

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

### 17. `futex_waitv`: reject for M9

- **Availability.** `__NR_futex_waitv` is in the 6.8 UAPI headers. `minwine
  doctor` probes it as optional (`futex_waitv`, `crates/sys/src/kernel.rs`).
- **Constraint (D69, D243).** It never stands in for NT object acquisition:
  wait-all must acquire atomically, which `futex_waitv` does not do. Only "a
  demonstrated internal notification need" qualifies (D218).
- **Reason.** No such need is on record.
  - Readiness relays already turn IOCP, queue, timer and process state into
    engine events (D243).
  - The ring has `FUTEX_WAIT` for the one shared-word wait the reactor needs
    (pipe quota, D285).
- **Proposed.** Reject for M9. Open question for the user: keep the optional
  doctor probe, or drop it with this rejection.

## Item 4: `membarrier` and `rseq`

### 18. `membarrier`, `rseq`: reject for M9

- **Availability.** Both are in the 6.8 UAPI headers.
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
- **Proposed.** Reject for M9.

## Item 5: sealing

### 19. `mseal`: reject unless a survey finds a case

- **Availability.** `__NR_mseal` is **not** in the 6.8 UAPI headers. It came
  in a later kernel, before 7.3. Cite the version from the official
  documentation (`https://docs.kernel.org/userspace-api/mseal.html`, which
  was unreachable for this draft).
- **Constraint (plan item 5).**
  - D89 excludes guest containment as a purpose, so sandbox-motivated sealing
    is rejected.
  - Never seal guest JIT, RWX or image mappings, or a backing that needs
    executable views.
  - `mseal` cannot be undone and blocks teardown and remapping, so it fits
    only an immutable runtime object that lives as long as the process.
- **To do.** Survey the runtime's own mappings (`crates/sys/src/mm.rs` and its
  callers) for such an object. This draft found none: the mappings it looked
  at are guest views, sections, or shared pages that the runtime updates or
  unmaps.
- **Proposed.** Reject, unless the survey finds a case with a reason other
  than containment.

### 20. `MFD_NOEXEC_SEAL` and `MFD_EXEC`: reject as containment; one open question

- **Availability.** Both flags are in the 6.8 UAPI headers
  (`linux/memfd.h`).
- **Call sites.** The runtime creates memfds without either flag:
  - `minwine-section`: pagefile-backed sections, which a guest may map with
    execute protection (`mm.rs`, `Backing::anonymous`);
  - `minwine-shared` and `minwine-fastsync`: shared data pages (`mm.rs`);
  - `SharedMap::create` (`shm.rs`);
  - the sealed bootstrap memfd (`fd.rs`, `sealed_memfd`, D271);
  - the R8 probe (`fd.rs`).
- **Reason.** Sealing against execution is a containment measure (D89), and
  section backings must keep executable views (plan item 5).
- **Open question, needing the official documentation**
  (`https://docs.kernel.org/userspace-api/mfd_noexec.html`):
  - What does the `vm.memfd_noexec` sysctl do to a `memfd_create` that passes
    neither flag?
  - Does `MFD_NOEXEC_SEAL` also refuse a `PROT_EXEC` mapping, or only
    `execve`?
  - If some sysctl value refuses or changes minwine's unflagged memfds, that
    is a host-compatibility problem, not a containment one. Passing
    `MFD_EXEC` on section backings and `MFD_NOEXEC_SEAL` on the others would
    then be a fix, with a probe in `minwine doctor`.
- **Proposed.** Reject as a containment measure. Answer the open question from
  the documentation before closing the row.

## Item 1: newer stable APIs

### 21. Survey of newer stable kernel APIs: open

The plan asks for stable APIs found in the current official kernel
documentation, beyond its initial list, with no ABI taken from proposals.
This survey has not been done. The 6.8 UAPI headers already show some
io_uring candidates. Each would need a row of its own:

| Candidate | Possible call site |
|---|---|
| `IORING_OP_WAITID` | process exit in the ring, in place of a pidfd readiness poll (D278) |
| `IORING_OP_FUTEX_WAITV` | as row 17: only on a demonstrated need |
| `IORING_REGISTER_RING_FDS` | saves the ring descriptor lookup on each `io_uring_enter` |
| `IORING_SETUP_NO_SQARRAY` | a smaller ring setup |

Facilities added between 6.9 and 7.3 need the official documentation and the
reference kernel's headers (D222: stable releases only).

## Items earlier decisions hand to Task 44

| Source | Item | Row |
|---|---|---|
| D257 | `IORING_SETUP_*` flags, registered files and buffers, provided buffers | 3, 6, 7, 8, 9, 10 |
| D257 | merging the timer scheduler into the reactor | 11 |
| D297 | fanotify | 15 |
| D243, D218 | `futex_waitv` | 17 |
| D272 | the family path's cost against the local path ("a benchmark is Task 44's if it matters") | 22 |

### 22. The family path's cost: open

- **Call site.** Sync objects shared by a process family go through the
  family arena (D272). Local objects never touch it.
- **Workload.** `named-object-open` opens an event or a mutex that a child
  process created, and `named-object-open-local` one the program created
  itself (`tests/bench/manifest.txt`). Together they compare the two paths
  for opening by name. Waits and signals on a family object have no
  workload yet.
- **Proposed.** Ask the user whether it matters for M9. If it does, add a
  wait/signal workload for a family object and record the numbers. If not,
  record that it was not measured, and why.

## Item 6: what has been dropped

- The full io_uring port (D360). Its harness and raw results are in
  `docs/m9-evidence/task10-sync-io-gate-host-microbench/` and
  `task10-sync-io-pipe-bench/`.
- The timer-on-reactor prototype was never merged. Its patch is in its
  evidence folder.
- The registered files and buffers harness changed nothing in minwine.
