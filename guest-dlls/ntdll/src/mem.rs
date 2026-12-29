//! The process's memory as `rtl`'s containers use it (D1275).

use core::sync::atomic::AtomicU64;

use nt_types::{Handle, NtStatus, SPtr, narrow};
use rtl::mem::{Heap, Pages};

use crate::heap::{HeapBlock, VirtualRegion};
use crate::ptr::{self, addr_of};
use crate::stubs;
use crate::sync::{RtlAcquireSRWLockExclusive, RtlReleaseSRWLockExclusive};

/// This process. A bad address faults here, as in Windows' functions.
pub(crate) struct Guest;

/// `rtl`'s [`Memory`] for a type that stands for this process.
macro_rules! this_process {
    ($type:ty) => {
        impl rtl::mem::Memory for $type {
            type Ptr = nt_types::Ptr;

            fn read_u8(&self, at: u64) -> u8 {
                $crate::ptr::read_u8(at)
            }
            fn read_u16(&self, at: u64) -> u16 {
                $crate::ptr::read_u16(at)
            }
            fn read_u32(&self, at: u64) -> u32 {
                $crate::ptr::read_u32(at)
            }
            fn read_u64(&self, at: u64) -> u64 {
                $crate::ptr::read_u64(at)
            }
            fn write_u8(&mut self, at: u64, v: u8) {
                $crate::ptr::write_u8(at, v)
            }
            fn write_u16(&mut self, at: u64, v: u16) {
                $crate::ptr::write_u16(at, v)
            }
            fn write_u32(&mut self, at: u64, v: u32) {
                $crate::ptr::write_u32(at, v)
            }
            fn write_u64(&mut self, at: u64, v: u64) {
                $crate::ptr::write_u64(at, v)
            }
            fn copy(&mut self, dst: u64, src: u64, len: u64) {
                $crate::ptr::copy(dst, src, len)
            }
            fn fill(&mut self, at: u64, len: u64, byte: u8) {
                $crate::ptr::fill(at, len, byte)
            }
        }
    };
}
pub(crate) use this_process;

this_process!(Guest);

impl Heap for Guest {
    fn allocate(&mut self, len: u64) -> u64 {
        alloc(len)
    }
    fn free(&mut self, at: u64) {
        release(at);
    }
}

impl Pages for Guest {
    fn map(&mut self, len: u64) -> u64 {
        if !fits(len) {
            return 0;
        }
        VirtualRegion::commit(len).map_or(0, VirtualRegion::into_raw)
    }
    fn unmap(&mut self, at: u64) {
        drop(VirtualRegion::from_raw(at));
    }
    fn pin(&mut self, at: u64, len: u64, on: bool) -> NtStatus {
        /// `MAP_PROCESS`: this process's working set.
        const MAP_PROCESS: u32 = 1;
        let process: SPtr = narrow(Handle::CURRENT_PROCESS.0);
        let (mut base, mut size) = (at, len);
        let (base_at, size_at) = (narrow(addr_of(&mut base)), narrow(addr_of(&mut size)));
        let call = if on { stubs::NtLockVirtualMemory } else { stubs::NtUnlockVirtualMemory };
        NtStatus(call(process, base_at, size_at, MAP_PROCESS))
    }
}

/// Is `len` a size? On x86 the calls below would take its low half.
fn fits(len: u64) -> bool {
    usize::try_from(len).is_ok()
}

/// `len` zeroed bytes of the process heap, 0 without memory. The structure
/// they are for owns them, until [`release`].
pub(crate) fn alloc(len: u64) -> u64 {
    if !fits(len) {
        return 0;
    }
    HeapBlock::new_zeroed(len).map_or(0, HeapBlock::into_raw)
}

/// Free an [`alloc`] block; 0 is nothing.
pub(crate) fn release(at: u64) {
    drop(HeapBlock::from_raw(at));
}

/// Run `f` with the SRW lock `lock` held.
pub(crate) fn locked<R>(lock: &AtomicU64, f: impl FnOnce() -> R) -> R {
    locked_at(lock.as_ptr() as u64, f)
}

/// Run `f` with the SRW lock at `lock` held.
pub(crate) fn locked_at<R>(lock: u64, f: impl FnOnce() -> R) -> R {
    RtlAcquireSRWLockExclusive(ptr::GuestPtr::new(lock));
    let r = f();
    RtlReleaseSRWLockExclusive(ptr::GuestPtr::new(lock));
    r
}
