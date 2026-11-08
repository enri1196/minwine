# D62. Kernel interfaces for M5, M6 and M9 (after M4)

- **Status:** superseded
- **Recorded:** —
- **Milestone:** —
- **Amended by:** —
- **Superseded by:** D89

Wine routes waits and asynchronous I/O through one server process and is only now moving them into the kernel (fsync on `futex_waitv`, ntsync). minwine has no such server: each guest thread has its own ring slot and broker worker (M5), and thread parking is futex-backed in the guest (M6). These are the kernel interfaces still to place:

- **io_uring, never in the guest.** Operations submitted through a ring do not pass the seccomp filter, and io_uring has been a large share of recent kernel exploits (Google disabled it on ChromeOS and its servers; Docker's default profile blocks it). The M9 allowlist must not contain `io_uring_setup`, `io_uring_enter` or `io_uring_register`; one showing up in the `SECCOMP_RET_LOG` run is a bug to fix, not a syscall to allow.
- **io_uring in the broker, only for asynchronous I/O.** Synchronous, one-call-at-a-time I/O gains nothing from it. If overlapped I/O and completion ports move out of `later` (Go's runtime uses completion ports), the broker backs them with io_uring: an NT completion port maps closely onto a completion queue, and `IORING_OP_OPENAT2` keeps `RESOLVE_BENEATH` (plan §8 invariant 9). It is probed at startup (`kernel.io_uring_disabled` can turn it off), and the synchronous path stays as the fallback.
- **pidfd in M5.** The broker opens a pidfd for the child right after the fork (`pidfd_open`, Linux 5.3, within the 5.11 minimum) and watches it to learn of the child's exit, instead of relying on SIGCHLD. The child keeps `PR_SET_PDEATHSIG` for the other direction.
- **`futex_waitv`: an open question for M6.** As planned, `NtWaitForMultipleObjects` blocks the calling thread's broker worker on objects the broker owns, so it needs no `futex_waitv`: the broker waits in its own address space. `futex_waitv` (Linux 5.16) matters only if object state moves into memory shared with the guest, so that `SetEvent` and an uncontended wait skip the gateway round trip, as fsync does for Wine. That would need the 5.16 minimum or a fallback, and broker-side checks of state the guest can write. M6 decides it from the M5 microbenchmark of a trivial call. (Decided in D69: no.)
- **Landlock** stays optional hardening for the broker (plan host requirements), considered in M9.
