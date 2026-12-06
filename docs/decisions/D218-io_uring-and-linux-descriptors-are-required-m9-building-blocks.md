# D218. io_uring and Linux descriptors are required M9 building blocks

- **Status:** active
- **Recorded:** 2026-11-07
- **Milestone:** —
- **Amended by:** D722, D728
- **Superseded by:** —

Recorded 2026-11-07 from the user's M9 plan (§1, §4).

- Production asynchronous I/O uses one bounded io_uring reactor per application
  process, on a dedicated host thread. io_uring is required. If it is absent or
  disabled, the host profile is unsupported; there is no epoll fallback. This
  supersedes the "retain an epoll fallback" sentence of plan M9.
- The required building blocks are pidfd (with clone3 `CLONE_PIDFD`), timerfd,
  eventfd and inotify. Optional features get separate flags: `futex_waitv` only
  for a demonstrated internal notification need (Task 44), `/dev/ntsync` only as
  a differential-test reference (D219), and SQPOLL, IOPOLL, registered buffers
  and provided-buffer rings are never enabled by default (Tasks 10 and 44).
- Probes check working operations and the sysctl or permission state, not just
  the kernel version (Task 02).

Rules out: a second dispatcher on SDL's Wayland event queue, one host thread per
outstanding file read, and exposing SQE/CQE addresses to guests.
