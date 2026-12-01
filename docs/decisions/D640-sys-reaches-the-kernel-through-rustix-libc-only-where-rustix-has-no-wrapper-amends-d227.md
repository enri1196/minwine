# D640. sys reaches the kernel through rustix; libc only where rustix has no wrapper (amends D227)

- **Status:** active
- **Recorded:** 2026-12-01
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

**Decision.** Every system call `crates/sys` makes goes through a stable,
public `rustix` 1.1.6 wrapper (linux_raw backend) where `rustix` has one.
Where it has none, the call goes through the `libc` crate's binding (its
function, type and constants). No hand-written `extern "C"` declaration of a
system call or of a C library wrapper around one remains in `sys`. The user
directed this on 2026-12-01: substitute every function that calls into the
kernel with the `rustix` equivalent, finish the work already started, and
remove the remaining custom bindings.

The workspace's `rustix` features gain `mm`, `param`, `rand`, `stdio` and
`thread`. The pin (`=1.1.6`) and the crate set do not change.

**What moved to `rustix`.**

| Module | Calls | `rustix` |
|---|---|---|
| `fs` | `openat`, `mkdirat`, `unlinkat`, `renameat2`, `getdents64` | `fs::{openat, mkdirat, unlinkat, renameat_with, RawDir}` |
| `futex` | `FUTEX_WAIT`/`FUTEX_WAKE`, private and shared | `thread::futex::{wait, wake}` |
| `kernel` | the `futex_waitv` probe; the `MAP_FIXED_NOREPLACE` probe | `thread::futex::waitv`; `mm::{mmap_anonymous, munmap}` |
| `thread` | `gettid`, `PR_SET_TIMERSLACK`, `PR_GET_TIMERSLACK` | `thread::{gettid, set_current_timer_slack, current_timer_slack}` |
| `mm`, `shm` | `mmap`, `munmap`, `mprotect`, `madvise(MADV_DONTNEED)`, `memfd_create`, `ftruncate`, `fcntl(F_GETFD)` | `mm::*`, `fs::{memfd_create, ftruncate}`, `io::fcntl_getfd` |
| `random` | `getrandom` | `rand::getrandom` |
| `park` | `getpid`, `pause` | `process::getpid`, `event::pause` |
| `process` | `dup3` and `write` in the exec stub; `sysconf(_SC_CLK_TCK)` | `io::{dup3, write}`; `param::clock_ticks_per_second` |
| `signals`, `terminal` | `write` from the fault handler and the terminal record; `fcntl(F_GETFL)`, `fcntl(F_DUPFD_CLOEXEC)` | `io::write`, `stdio::stderr`; `fs::fcntl_getfl`, `io::fcntl_dupfd_cloexec` |
| `socket` | `dup3(O_CLOEXEC)` | `io::dup3` |

D227 said `futex_waitv` had no `rustix` wrapper. 1.1.6 has one
(`thread::futex::waitv`), so the probe now uses it.

**What stays on `libc`, and why.**

- **Signal dispositions and process exit.** `sigaction`, `sigaltstack`,
  `signal(SIGPIPE, SIG_IGN)` and `_exit` stay with glibc. `rustix` leaves
  them to the C library: `rustix::not_implemented::libc_internals` lists
  `sigaction`, `sigaltstack`, `sigprocmask` and `clone3`, and `quite_yet`
  lists `_exit` and `execve`. Its `runtime` module has `kernel_sigaction`,
  `kernel_sigaltstack`, `exit_group`, `execve` and `kernel_sigprocmask`. That
  module is `doc(hidden)` and outside semver, and its documentation says some
  of its functions cannot be used in a process that also has a libc. minwine's
  host process is a glibc process, so `sys` does not use `rustix::runtime`.
  glibc's own `sigaction` also installs its `SA_RESTORER` trampoline, which a
  raw `rt_sigaction` would have to supply itself. `SIGRTMIN` is glibc's
  reserved-signal query (`libc::SIGRTMIN()`), not a system call.
- **No `rustix` wrapper.** These stay raw `libc::syscall`s with `libc`'s
  `SYS_*` numbers: `clone3`, `tgkill` (`not_implemented::yet`),
  `close_range`, `rt_sigprocmask` and `execve` in the child's exec
  stub (D278), `arch_prctl(ARCH_SET_GS/ARCH_GET_GS)`, and `getxattrat`
  (Linux 6.13). `sync_file_range` and `getrusage` stay `libc` functions.
- **Byte-range OFD locks.** `shm`'s `F_OFD_SETLK`, `F_OFD_SETLKW` and
  `F_OFD_GETLK` on a `struct flock` range stay on `libc::fcntl`. `rustix`'s
  `fcntl_lock` locks the whole file with `F_SETLK`, a process-associated
  lock, so it is not the same call.
- **Robust process-shared mutexes** (`pthread_mutex_*`, D272) are glibc
  objects, not system calls.
- **Kernel ABI values neither crate names for x86-64 glibc** are still
  spelled in `sys`, each next to its use and its header:
  - `struct clone_args` and `CLONE_CLEAR_SIGHANDLER` (`<linux/sched.h>`);
  - `ARCH_SET_GS` and `ARCH_GET_GS` (`<asm/prctl.h>`);
  - `getxattrat`'s number 464 (`<asm/unistd_64.h>`) and `struct xattr_args`
    (`<linux/xattr.h>`).

  Adding `linux-raw-sys` as a direct dependency would not remove them all:
  0.12.1 lacks `CLONE_CLEAR_SIGHANDLER` and the `ARCH_*` codes too.

**Consequences.**

- `rustix` is I/O-safe and needs a `BorrowedFd` or `OwnedFd` where the raw
  calls took a number. Four places hold only a number and wrap it under a
  `// SAFETY:` comment:
  - `terminal::duplicate_pipe` (the `--status-fd` the parent hands down);
  - `shm::adopt_fd` (a number the caller states it owns);
  - `socket::replace` (the borrowed target, as a `ManuallyDrop<OwnedFd>`
    that only carries the number into `dup3`);
  - the exec stub's targets 3 and 4 (likewise, in the child, which owns its
    whole descriptor table).
- `rustix` returns errors without setting `errno`. The exec stub therefore
  carries the failing step's error itself; `errno` is read only after the
  `libc` steps.
- `clock_ticks` reads `AT_CLKTCK` through `rustix::param`. It reads the aux
  vector once (`PR_GET_AUXV` or `/proc/self/auxv`) instead of glibc's copy.
  The value is the same, and the fallback of 100 for a zero answer is kept.
- The public constants of `sys::fs` (`flags::O_*`, `ENOENT` and the others)
  and `sys::mm::EEXIST` keep their names and types. Their values now come
  from `rustix` instead of hand-written numbers.
- No behaviour visible to programs changes, and no guest ABI changes.

**Rules out.** Hand-written `extern "C"` declarations of system calls or of
their C library wrappers in `sys`, and `rustix::runtime` in the host process.
The `extern "C"` blocks that remain are not kernel bindings: `guest_copy`'s
own `global_asm!` symbols, `faudio::ffi` (D550), and `math_reference`'s
`dl*` functions (a test-only feature).
