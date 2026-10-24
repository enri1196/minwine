//! Audited unsafe code: the only host crate allowed to use `unsafe`.
//!
//! Every `unsafe` block carries a `// SAFETY:` comment, and each block
//! performs a single unsafe operation (enforced by clippy).
//!
//! Present:
//! - [`process_vm`]: safe wrappers over `process_vm_readv`/`process_vm_writev`,
//!   used by `guest-mem::ProcessVmMemory` (plan §4.3).
//! - [`mm`]: the guest range claim, `mmap`/`mprotect`/`munmap` with
//!   `MAP_FIXED_NOREPLACE` inside it, and host stacks (M2).
//! - [`thread`]: `arch_prctl(ARCH_SET_GS)` and `gettid` (M2).
//! - [`entry`]: `unsafe fn call_entry` (`extern "win64"` call on the guest
//!   stack) and its checked wrapper `enter_guest` (M2).
//! - [`signals`]: sigaltstack, and host faults as guest exceptions (M2, M7).
//! - [`gate`]: the `extern "win64"` gate entry, its stack switch and exit
//!   path (M3).
//! - [`fs`]: `openat2` beneath a directory fd, directory listing and
//!   `mkdirat`, for the broker's virtual FS (M3).
//!
//! - [`ring`]: the shared ring memfd between broker and guest child, its
//!   atomics and futexes, and the process side: fork, exec, pidfd (M5).
//! - [`ntsync`]: `/dev/ntsync`, the differential oracle for the broker's
//!   sync engine (M6, D69).
//! - [`futex`]: process-private futexes for thread parking (M6, D73).
//! - [`park`]: parking guest threads at process exit (M6, D72).
//!
//! Planned, by milestone (plan §5):
//! - M9: `seccomp`, `sud` (Syscall User Dispatch), `rlimit`, `namespaces`.

#[cfg(not(all(target_os = "linux", target_arch = "x86_64")))]
compile_error!("minwine runs on Linux x86-64 only (plan §1, host requirements)");

pub mod entry;
pub mod fs;
pub mod futex;
pub mod gate;
pub mod mm;
pub mod ntsync;
pub mod park;
pub mod process_vm;
pub mod ring;
pub mod signals;
pub mod thread;
