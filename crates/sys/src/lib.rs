//! Audited unsafe code: the only host crate allowed to use `unsafe`.
//!
//! Every `unsafe` block carries a `// SAFETY:` comment, and each block
//! performs a single unsafe operation (enforced by clippy).
//!
//! System calls go through `rustix` wherever it has a stable wrapper, and
//! otherwise through the `libc` crate's bindings; there are no hand-written
//! `extern "C"` declarations of system calls (D724).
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
//! - [`futex`]: process-private futexes for thread parking (M6, D73).
//! - [`park`]: parking guest threads at process exit (M6, D72).
//! - [`debug_registers`]: a guest thread's hardware breakpoints, on the host's
//!   perf events (M11, D1656).
//! - [`uring`], [`process`], [`timer`], [`notify`], [`fd`], [`kernel`]: host
//!   capability probes for M9 (D226), on the `io-uring`, `rustix` and `libc`
//!   crates (D227, D724). Each creates its object and drops it.
//! - [`shm`]: the family arena's shared mapping, robust process-shared
//!   mutex, shared futexes and OFD liveness locks (M9 Task 13, D272).
//! - [`pipe`]: anonymous pipes for the NT layer's pipe ends (M9 Task 15,
//!   D282), on `rustix`.
//! - [`socket`]: `AF_UNIX` sockets for named pipe instances and the `dup3`
//!   that swaps a server end's connection (M9 Task 15 step 2, D284).
//! - [`sdl`]: SDL3 version and driver probes on `sdl3-sys` (D228), the
//!   main-thread owner and its gamepad and audio parts (D231, D454, D467).
//! - [`window`]: what a window backend reports; no unsafe code.
//! - [`tsc`]: the ordered `rdtsc` and the invariant-TSC checks behind
//!   the user-mode performance counter (D109).
//! - [`power`]: the power supplies' attributes under
//!   `/sys/class/power_supply`, read only (D436).
//! - [`cpu`]: the processors the process may run on and their topology
//!   and cache attributes under `/sys/devices/system/cpu`, read only
//!   (M10, D777).
//! - [`random`]: `getrandom` for `\Device\CNG`'s random bytes (M9 Task 35,
//!   D571, D575).
//!
//! - [`tty`]: host terminals for the console object: isatty, termios saved
//!   and restored, the window size, owned PTY pairs (M9 Task 40, D651).
//! - [`write_watch`]: the process's userfaultfd in async write-protect mode
//!   and `PAGEMAP_SCAN`, for `MEM_WRITE_WATCH` regions (M9 Task 52, D730).
//! - [`residency`]: `mlock`, `munlock` and `madvise` on guest pages, for
//!   `VirtualLock` and its companions (M11, D1111).
//! - [`vulkan`]: the host's Vulkan loader, `libvulkan.so.1` opened with
//!   `dlopen` at the first use, and the generic System V caller of
//!   vulkan-1.dll's commands (M10, D754).
//! - [`hidraw`]: the host's HID devices through Linux's hidraw, for the NT
//!   layer's HID collections (M11, D940).
//! - [`tpm`]: the host's TPM 2.0 resource manager, its TCG event log and
//!   its sysfs description, for tbs.dll (M11, D955).
//! - [`amdgpu`]: the amdgpu driver's GPU family and revision of an AMD
//!   card, from its render node, read only (M11, D1021).
//!
//! No replacement sandbox is planned (D89).

#[cfg(not(all(target_os = "linux", target_arch = "x86_64")))]
compile_error!("minwine runs on Linux x86-64 only (plan §1, host requirements)");

pub mod amdgpu;
pub mod audio;
pub mod cpu;
pub mod cputime;
pub mod debug_registers;
pub mod entry;
pub mod fd;
pub mod fp;
pub mod fs;
pub mod futex;
pub mod gate;
pub mod guest_copy;
pub mod hidraw;
pub mod hostenv;
pub mod ip;
pub mod kernel;
#[cfg(all(feature = "math-reference", target_env = "gnu"))]
pub mod math_reference;
pub mod media;
pub mod mm;
pub mod net;
pub mod notify;
pub mod pagemap;
pub mod park;
pub mod pipe;
pub mod power;
pub mod process;
pub mod procmap;
pub mod random;
pub mod residency;
pub mod resolver;
pub mod sdl;
pub mod serial;
pub mod shm;
pub mod signals;
pub mod socket;
pub mod supervise;
pub mod terminal;
pub mod thread;
pub mod timer;
pub mod tpm;
pub mod tsc;
pub mod tty;
pub mod uring;
pub mod vulkan;
pub mod wayland;
pub mod window;
pub mod wow64;
pub mod write_watch;

#[cfg(test)]
mod test_forks;
