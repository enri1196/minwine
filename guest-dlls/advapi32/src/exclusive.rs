//! The lock of the stores that the services, the event logs, the LSA and the
//! credentials keep in the prefix (D1421). On Windows a process of the system's
//! owns each and serves one request after another; here the functions read and
//! write the registry themselves, in every process of the prefix, so what reads
//! and then writes, or reads more than one value, holds this lock meanwhile.

use crate::error::Win32;
use crate::handle::Owned;
use crate::imports as k;
use crate::ptr::GuestPtr;
use crate::store::Name;

use guest_common::handle::HHeap;

/// The process heap is this thread's until it drops. What works on a store
/// allocates, here and in kernelbase. Were the store taken before the heap, a
/// program that calls while it holds its heap (`HeapLock`) would wait for the
/// store, and the store's owner for the heap, for ever. So the heap comes first,
/// and nobody waits for a store of this process with the heap.
///
/// Nor may the holder wait for a lock under which others use the heap: the
/// loader allocates with its own, and kernelbase copies the environment's
/// strings with the PEB's. Names, folders and DLLs are looked up before it.
pub struct HeldHeap(());

impl HeldHeap {
    fn handle() -> HHeap {
        HHeap::from_wide(guest_common::heap::process_heap())
    }

    pub fn hold() -> HeldHeap {
        k::RtlLockHeap(HeldHeap::handle());
        HeldHeap(())
    }
}

impl Drop for HeldHeap {
    fn drop(&mut self) {
        k::RtlUnlockHeap(HeldHeap::handle());
    }
}

/// The stores are this thread's until it drops. Nothing of the program's may be
/// read, written or called meanwhile: the arguments are copied before it is
/// taken, the answers written after it is gone.
pub struct Exclusive {
    mutex: Owned,
    /// Given back after the mutex.
    _heap: HeldHeap,
}

impl Exclusive {
    /// Wait for the stores. The last error stays as it is.
    pub fn lock() -> Result<Exclusive, Win32> {
        const INFINITE: u32 = u32::MAX;
        const TIMEOUT: u32 = 0x102;
        /// `WAIT_OBJECT_0`, and `WAIT_ABANDONED`: the thread that had it ended,
        /// which leaves each value whole.
        const MINE: [u32; 2] = [0, 0x80];
        let before = k::GetLastError();
        let mutex = Owned::new(k::CreateMutexW(GuestPtr::null(), 0, Name::new("Global\\advapi32.stores").ptr()))?;
        let wait = |ms| match k::WaitForSingleObject(mutex.handle(), ms) {
            r if MINE.contains(&r) => Ok(true),
            TIMEOUT => Ok(false),
            _ => Err(k::GetLastError()),
        };
        let heap = loop {
            let heap = HeldHeap::hold();
            if wait(0)? {
                break heap;
            }
            drop(heap);
            // Until the owner is done. Then the heap comes first again.
            if wait(INFINITE)? {
                k::ReleaseMutex(mutex.handle());
            }
        };
        // `ERROR_ALREADY_EXISTS`, when another thread has the mutex open.
        k::SetLastError(before);
        Ok(Exclusive { mutex, _heap: heap })
    }
}

impl Drop for Exclusive {
    fn drop(&mut self) {
        k::ReleaseMutex(self.mutex.handle());
    }
}
