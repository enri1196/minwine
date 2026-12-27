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

/// The stores are this thread's until it drops. Nothing of the program's may be
/// read, written or called meanwhile: the arguments are copied before it is
/// taken, the answers written after it is gone.
pub struct Exclusive(Owned);

impl Exclusive {
    /// Wait for the stores. The last error stays as it is.
    pub fn lock() -> Result<Exclusive, Win32> {
        const INFINITE: u32 = u32::MAX;
        /// `WAIT_OBJECT_0`, and `WAIT_ABANDONED`: the thread that had it ended,
        /// which leaves each value whole.
        const MINE: [u32; 2] = [0, 0x80];
        let before = k::GetLastError();
        let mutex = Owned::new(k::CreateMutexW(GuestPtr::null(), 0, Name::new("Global\\advapi32.stores").ptr()))?;
        if !MINE.contains(&k::WaitForSingleObject(mutex.handle(), INFINITE)) {
            return Err(k::GetLastError());
        }
        // `ERROR_ALREADY_EXISTS`, when another thread has the mutex open.
        k::SetLastError(before);
        Ok(Exclusive(mutex))
    }
}

impl Drop for Exclusive {
    fn drop(&mut self) {
        k::ReleaseMutex(self.0.handle());
    }
}
