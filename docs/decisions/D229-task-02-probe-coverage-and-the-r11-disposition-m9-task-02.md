# D229. Task 02 probe coverage and the R11 disposition (M9 Task 02)

- **Status:** active
- **Recorded:** 2026-11-08
- **Milestone:** M9
- **Amended by:** D550
- **Superseded by:** —

Recorded 2026-11-08, with the user's direction to finish Task 02.

- Every R1–R11 row of `docs/m9-validation-matrix.md` §3.2 now has a probe, a
  report check and a test (matrix §3.2a). Probes that only created an object now
  also use it: eventfd signals and reads back, memfd gets a seal, inotify reports
  a `MOVED_TO` event in a private temporary directory, and timerfd arms a 1 ms
  timer and reads the expiration. The `clone3` probe starts a child with
  `CLONE_PIDFD` and waits for it through `waitid(P_PIDFD)`; the child calls
  `_exit` straight after the system call, so no Rust code runs in the copy.
  `SCM_RIGHTS` is probed by passing a memfd and comparing device and inode.
- `openat2` is not required and is not probed. No code uses it: the namespace is
  ordinary `openat` on cached directory fds (D96, D97, plan §4.4). If a later task
  needs it, that task adds the probe and a check.
- `MAP_FIXED_NOREPLACE` is probed, because the VA manager depends on it
  (`crates/runtime/src/vm.rs`, `crates/sys/src/mm.rs`). A kernel that ignores
  unknown flags would silently replace mappings, so the probe requires `EEXIST`.
- R10 is a test (`crates/sys/tests/cloexec_probes.rs`), not a runtime check.
- The probes are unchanged for every other host profile: none of the new probes
  initialises SDL or needs a display, and each closes what it opens.
- New check ids in `minwine doctor`: `pidfd.clone3_child`, `socketpair.scm_rights`,
  `mmap.fixed_noreplace`. `timerfd.create` now covers arm and read, and
  `eventfd.create`, `inotify.create` and `memfd.seal` now cover the operations
  above. All of them are required in `linux-core`.
- FAudio 26.11 is built by `cargo xtask faudio-build` after `sdl-build`, static
  against the pinned SDL3 (D225, `docs/dependencies.md` §5).

Rules out: a probe that only creates an object and then claims the operation
works, and treating an absent `openat2` as a Task 02 failure.
