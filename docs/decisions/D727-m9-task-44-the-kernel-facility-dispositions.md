# D727. M9 Task 44: the kernel-facility dispositions

- **Status:** active
- **Recorded:** 2026-12-06
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

**Decision.** Every row of `docs/m9-kernel-evaluation.md` without a D entry gets the
disposition below. Rows 1, 2, 4, 5, 11, 12, 13 and 16 were already decided
(D360, D392, D722, D723, D302, D303) and are unchanged. The user made these
calls on 2026-12-06, after going through the rows in four groups. The reasons,
sources and measurements are in each row's section of the evaluation; this
entry gives one line per row.

**io_uring options.**
- **3** `IORING_SETUP_COOP_TASKRUN`, `SINGLE_ISSUER`, `DEFER_TASKRUN` (and
  `TASKRUN_FLAG`): reject. No gain outside the noise in two interleaved runs on
  eight workloads, `iocp-pipes` among them, which keeps the reactor thread on
  CPU 85% of its run; no idle difference. `SINGLE_ISSUER` would need the ring
  created disabled and enabled by `minwine-io`; `DEFER_TASKRUN` breaks D723
  item 2's timer ordering (`docs/m9-evidence/task44-row3-ring-flags/`).
- **6** Registered files: reject (at most 0.25% of an overlapped read).
- **7** Registered buffers: reject (slower for buffered reads; only `O_DIRECT`
  gains; memory pinned against `RLIMIT_MEMLOCK`).
- **8** Provided-buffer rings, and `IORING_OP_READ_MULTISHOT`: reject for M9
  (reads know their length; a kernel-side pipe read bypasses D285's quota).
- **9** SQPOLL: reject (a polling kernel thread per process; no busy polling
  by default).
- **10** IOPOLL: reject (needs `O_DIRECT` on polled devices; no call site).
- **24** `IORING_TIMEOUT_IMMEDIATE_ARG` (7.1): defer. A host check that it
  works with `IORING_TIMEOUT_ABS` comes first; owner: whoever next changes the
  reactor's timeouts.
- **25** `IORING_OP_WAITID`: reject (one syscall per child exit saved, a
  second exit path added).

**Processes and files.**
- **14** `pidfd_getfd`: reject; descriptors keep crossing by `SCM_RIGHTS` and
  by name (D273, D532).
- **15** fanotify: reject; inotify stays (D297).
- **26** `PIDFD_INFO_EXIT` (6.15): defer to the owner of D534 (a signal's
  Windows exit code needs its own decision).
- **27** `F_CREATED_QUERY` (6.12): defer to the VFS owner. A race test of
  `NtCreateFile`'s `FILE_CREATED` against `FILE_OPENED` comes first; the races
  are inferred from the code, not observed.
- **28** `RWF_DONTCACHE` (6.14): defer until a workload opens files with
  `FILE_FLAG_NO_BUFFERING`.

**Memory.**
- **19** `mseal`: reject. The only process-lifetime unchanging mappings are
  `KUSER_SHARED_DATA` and the gate page; sealing them is containment (D89).
- **20** `MFD_NOEXEC_SEAL` and `MFD_EXEC`: reject both. minwine never passes
  `MFD_EXEC`: with `vm.memfd_noexec=2` the kernel refuses it with `EACCES`,
  while a memfd created with neither flag still maps executable at every
  value of the sysctl (Linux 6.6 and later, `mm/memfd.c`). Section memfds rely
  on this.
- **29** `PAGEMAP_SCAN` with userfaultfd write-protect (6.7): defer to whoever
  implements `MEM_WRITE_WATCH`. The user asked to discuss it after Task 44.

**Sync, CPU and the rest.**
- **17** `futex_waitv`: reject for M9. The `doctor` presence probe is removed
  (D728).
- **18** `membarrier`, `rseq`, `PR_RSEQ_SLICE_EXTENSION`, `PR_FUTEX_HASH`,
  `FUTEX2_NUMA`/`MPOL`: reject for M9 (no measured bottleneck).
- **22** The family path (D272): keep it as it is for M9. A family round trip
  costs 640 to 760 ns against 121 ns local (380 ns local through the gate),
  with no tail, and is 2.8 times faster than Wine and Proton
  (`docs/m9-evidence/task44-row22-family-path/`). Two possible follow-ups stay
  with the prefix region's owner, for a target that needs them: try the lock
  before the timed lock, and a guest fast path for region events.
- **23** `IORING_OP_FUTEX_WAIT`: required (D728).
- **30** `getrandom` in the vDSO: reject for M9.
- **21** The survey of stable UAPI from 6.0 to 7.3: the one-line rejections in
  its sub-table are accepted as written. One line is an open check, not a
  rejection: whether `fchmodat2` is needed to change `FILE_ATTRIBUTE_READONLY`
  on a symlink; it goes to the VFS owner with row 27.

**What this rules out.** Enabling any rejected facility without a new
measurement and a new D entry; reading a deferral as an implementation; and
passing `MFD_EXEC` to `memfd_create`.
