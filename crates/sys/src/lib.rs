//! Audited unsafe code: the only host crate allowed to use `unsafe`.
//!
//! Every `unsafe` block carries a `// SAFETY:` comment, and each block
//! performs a single unsafe operation (enforced by clippy).
//!
//! Present:
//! - [`process_vm`]: safe wrappers over `process_vm_readv`/`process_vm_writev`,
//!   used by `guest-mem::ProcessVmMemory` (plan §4.3).
//!
//! Planned, by milestone (plan §5):
//! - M2: `mm` (mmap/mprotect with `MAP_FIXED_NOREPLACE`), `stack` (guest and
//!   host gate stacks), `tls` (`arch_prctl(ARCH_SET_GS)`), `entry`
//!   (`unsafe fn call_entry`, `extern "win64"`), `signals` (sigaltstack
//!   stopgap handlers).
//! - M3: `gate` (the `extern "win64"` gate entry and stack switch).
//! - M9: `seccomp`, `sud` (Syscall User Dispatch), `rlimit`, `namespaces`.

#[cfg(not(all(target_os = "linux", target_arch = "x86_64")))]
compile_error!("minwine runs on Linux x86-64 only (plan §1, host requirements)");

pub mod process_vm;
