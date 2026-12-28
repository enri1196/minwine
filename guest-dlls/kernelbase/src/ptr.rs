//! kernelbase.dll's guest-memory boundary: guest_common's helpers. A bad pointer
//! of the program's faults in the guest, as on Windows (D14).

pub use guest_common::ptr::*;

use crate::{file, file2, find, nt};

// SAFETY: `#[repr(C)]`: numbers, and no padding between or behind them.
unsafe impl Pod for nt::Basic {}
// SAFETY: as above.
unsafe impl Pod for nt::Standard {}
// SAFETY: as above.
unsafe impl Pod for nt::NetworkOpen {}
// SAFETY: as above.
unsafe impl Pod for nt::Key {}
// SAFETY: as above; its members are as wide as a pointer, all four.
unsafe impl Pod for nt::OverlappedEntry {}
// SAFETY: as above.
unsafe impl Pod for nt::OnePrivilege {}
// SAFETY: as above; its layout is checked where it is.
unsafe impl Pod for file2::FileIdDescriptor {}
// SAFETY: as above.
unsafe impl Pod for find::FindHead {}
// SAFETY: as above.
unsafe impl Pod for file::Device {}
// SAFETY: as above.
unsafe impl Pod for file::All {}
// SAFETY: as above.
unsafe impl Pod for file::VolumeStart {}
