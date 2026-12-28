//! kernelbase.dll's guest-memory boundary: guest_common's helpers. A bad pointer
//! of the program's faults in the guest, as on Windows (D14).

pub use guest_common::ptr::*;

use crate::{actctx, create, dosdev, fiber, file, file2, find, memory, nt, pool, pss, volume};

// SAFETY: `#[repr(C)]`: numbers, and no padding between or behind them.
unsafe impl Pod for nt::Basic {}
// SAFETY: as above; the layout is checked where it is.
unsafe impl Pod for create::AttributeList {}
// SAFETY: as above.
unsafe impl Pod for create::AttributeEntry {}
// SAFETY: as above.
unsafe impl Pod for nt::Standard {}
// SAFETY: as above.
unsafe impl Pod for nt::NetworkOpen {}
// SAFETY: as above.
unsafe impl Pod for nt::Key {}
// SAFETY: as above; its members are as wide as a pointer, all four.
unsafe impl Pod for nt::OverlappedEntry {}
// SAFETY: as above.
unsafe impl Pod for nt::TokenPrivileges {}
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
// SAFETY: as above.
unsafe impl Pod for volume::FullSize {}
// SAFETY: as above.
unsafe impl Pod for volume::Size {}
// SAFETY: as above.
unsafe impl Pod for volume::Volume {}
// SAFETY: as above.
unsafe impl Pod for volume::System {}
// SAFETY: as above.
unsafe impl Pod for dosdev::MountPointHeader {}
// SAFETY: as above.
unsafe impl Pod for dosdev::DiskSpace {}
// SAFETY: a number.
unsafe impl Pod for memory::HLocal {}
// SAFETY: `#[repr(C)]`: numbers, and no padding between or behind them (`abi_struct!`).
unsafe impl Pod for memory::MoveablePrefix {}
// SAFETY: a number.
unsafe impl Pod for nt::Param {}
// SAFETY: a number.
unsafe impl Pod for crate::shl_reg::HUsKey {}
// SAFETY: a number.
unsafe impl Pod for actctx::HActCtx {}
// SAFETY: a number.
unsafe impl Pod for actctx::Cookie {}
// SAFETY: as above; the hole before the size is a member.
unsafe impl Pod for pss::SectionBasic {}
// SAFETY: a number.
unsafe impl Pod for pool::HPool {}
// SAFETY: a number.
unsafe impl Pod for pool::HWork {}
// SAFETY: a number.
unsafe impl Pod for pool::HPoolTimer {}
// SAFETY: a number.
unsafe impl Pod for crate::module::DllDirectory {}
// SAFETY: a number.
unsafe impl Pod for pool::HPoolWait {}
// SAFETY: a number.
unsafe impl Pod for pool::HPoolIo {}
// SAFETY: a number.
unsafe impl Pod for pool::HCleanupGroup {}
// SAFETY: a number.
unsafe impl Pod for pool::HTimerQueue {}
// SAFETY: a number.
unsafe impl Pod for pool::HQueueTimer {}
// SAFETY: a number.
unsafe impl Pod for pool::HRegisteredWait {}
// SAFETY: `#[repr(C)]`: numbers, and no padding between or behind them (`abi_struct!`).
unsafe impl Pod for fiber::FiberContext {}
// SAFETY: as above; its members before the context are as wide as a pointer, all six,
// and four of 4 bytes.
unsafe impl Pod for fiber::Fiber {}
// SAFETY: `#[repr(C)]`: numbers, and no padding between or behind them.
unsafe impl Pod for crate::security::GenericMapping {}
// SAFETY: `#[repr(C)]`: numbers, and no padding between or behind them.
unsafe impl Pod for crate::security::LuidAndAttributes {}
// SAFETY: `#[repr(C)]`: numbers, and no padding between or behind them.
unsafe impl Pod for crate::security::PrivilegeSet {}
// SAFETY: `#[repr(C)]`: numbers, and no padding between or behind them.
unsafe impl Pod for crate::tokens::QualityOfService {}
// SAFETY: `#[repr(C)]`: numbers, and no padding between or behind them.
unsafe impl Pod for crate::tokens::SidAndAttributes {}
// SAFETY: `#[repr(C)]`: two handles, and no padding between or behind them.
unsafe impl Pod for crate::shl_reg::Keys {}
