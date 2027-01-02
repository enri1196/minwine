//! Types shared between the host and the guest DLLs.
//!
//! This crate is `no_std` and has no dependencies so that the guest DLL
//! workspace (target `x86_64-pc-windows-gnu`, `panic = "abort"`) can use it
//! unchanged. Everything here describes the guest-visible ABI: changing a
//! value is an ABI break and must be recorded in `docs/abi.md`.

#![no_std]
// On i686 only the ported structures are re-exported (D1127); the rest stay
// in their modules, unused.
#![cfg_attr(target_pointer_width = "32", allow(dead_code, unused_imports))]

pub mod abi;
pub mod charset;
pub mod classes;
pub mod console;
pub mod create_process;
pub mod debug;
pub mod extension;
pub mod fastsync;
pub mod file;
pub mod gpushare;
pub mod hid;
pub mod http;
pub mod layout;
pub mod memory;
pub mod msi;
pub mod procinfo;
pub mod redist;
pub mod registry;
pub mod section;
pub mod serial;
pub mod socket;
pub mod status;
pub mod sync;
pub mod syscall;
pub mod token;
pub mod tpm;
pub mod volume;
pub mod vulkan;
pub mod width;

pub use status::NtStatus;
pub use syscall::{Class, MAX_ARGS, RawCall, SYSCALLS, SyscallDesc, Sysno};
pub use width::{Ptr, SPtr, narrow, pick, wide, wide_s};

/// A guest handle value as the guest sees it.
///
/// Handle values are opaque integers. They are never host file descriptors
/// (plan §8, invariant 4).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[repr(transparent)]
pub struct Handle(pub u64);

impl Handle {
    /// `NtCurrentProcess()`: `(HANDLE)-1`.
    pub const CURRENT_PROCESS: Handle = Handle(u64::MAX);
    /// `NtCurrentThread()`: `(HANDLE)-2`.
    pub const CURRENT_THREAD: Handle = Handle(u64::MAX - 1);
    /// The null handle.
    pub const NULL: Handle = Handle(0);
    /// The std handles the broker creates first (`docs/abi.md`). They are
    /// stored in `RTL_USER_PROCESS_PARAMETERS` from M2.
    pub const STD_INPUT: Handle = Handle(4);
    pub const STD_OUTPUT: Handle = Handle(8);
    pub const STD_ERROR: Handle = Handle(12);

    /// True for the two pseudo-handles the broker understands.
    pub const fn is_pseudo(self) -> bool {
        self.0 == Self::CURRENT_PROCESS.0 || self.0 == Self::CURRENT_THREAD.0
    }

    /// Negative values other than the pseudo-handles are always invalid
    /// (plan M3, handle table rules).
    pub const fn is_negative(self) -> bool {
        (self.0 as i64) < 0
    }
}

pub mod platform;

pub mod window;
pub mod winevent;
