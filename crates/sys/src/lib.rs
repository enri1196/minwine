//! Audited unsafe code: the only host crate allowed to use `unsafe`.
//!
//! Every `unsafe` block carries a `// SAFETY:` comment, and each block
//! performs a single unsafe operation (enforced by clippy).
//!
//! Present:
//! - [`guest_copy`]: claimed-range direct copies with narrowly scoped signal
//!   recovery (M8a, D92). The safe adapter lives in `guest-mem`.
//! - [`mm`]: the guest range claim, `mmap`/`mprotect`/`munmap` with
//!   `MAP_FIXED_NOREPLACE` inside it, and host stacks (M2).
//! - [`thread`]: `arch_prctl(ARCH_SET_GS)` and `gettid` (M2).
//! - [`entry`]: `unsafe fn call_entry` (`extern "win64"` call on the guest
//!   stack) and its checked wrapper `enter_guest` (M2).
//! - [`signals`]: sigaltstack, and host faults as guest exceptions (M2, M7).
//! - [`gate`]: the `extern "win64"` gate entry, its stack switch and exit
//!   path (M3).
//! - [`fs`]: ordinary `openat`, directory listing and `mkdirat`, for
//!   the NT layer's C:/Z: namespace (D97).
//!
//! - [`ntsync`]: `/dev/ntsync`, the differential oracle for the broker's
//!   sync engine (M6, D69).
//! - [`futex`]: process-private futexes for thread parking (M6, D73).
//! - [`park`]: parking guest threads at process exit (M6, D72).
//! - [`tsc`]: the ordered `rdtsc` and the invariant-TSC checks behind
//!   the user-mode performance counter (D109).
//!
//! No replacement sandbox is planned (D89).

#[cfg(not(all(target_os = "linux", target_arch = "x86_64")))]
compile_error!("minwine runs on Linux x86-64 only (plan §1, host requirements)");

pub mod entry;
pub mod fp;
pub mod fs;
pub mod futex;
pub mod gate;
pub mod guest_copy;
#[cfg(all(feature = "math-reference", target_env = "gnu"))]
pub mod math_reference;
pub mod mm;
pub mod ntsync;
pub mod park;
pub mod signals;
pub mod terminal;
pub mod thread;
pub mod tsc;
