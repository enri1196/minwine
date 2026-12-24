//! Whether guest pages are resident (M11, D1111): locking them in memory
//! for `VirtualLock`, dropping their contents for `DiscardVirtualMemory`, and
//! the kernel's advice for offered and prefetched ranges.
//!
//! As in [`crate::write_watch`], every operation is confined to owned guest
//! mappings, under the ownership lease `mprotect` takes: a range cannot be
//! unmapped or reused by the host meanwhile. None of them can touch a Rust
//! object: none lives in the guest range.

use std::io;

use rustix::mm::{Advice, MlockFlags};

use crate::mm::owned_guest;

/// `mlock`: fault the pages in and keep them in memory. `ENOMEM` or `EPERM`
/// past `RLIMIT_MEMLOCK`, `ENOMEM` for an inaccessible page (some pages of
/// the range may then be locked).
pub fn lock(addr: u64, len: u64) -> io::Result<()> {
    let _owned = owned_guest(addr, len)?;
    // SAFETY: the lease keeps these guest pages mapped; locking them changes
    // no contents and no Rust object lives there.
    Ok(unsafe { rustix::mm::mlock(addr as *mut _, len as usize) }?)
}

/// [`lock`] for write-watched pages ([`crate::write_watch`]): `mlock` faults
/// writable pages in as writes, which a watch would record. Here each page
/// is locked as it comes in, and read in.
pub fn lock_unwritten(addr: u64, len: u64) -> io::Result<()> {
    let _owned = owned_guest(addr, len)?;
    // SAFETY: as for `lock`.
    unsafe { rustix::mm::mlock_with(addr as *mut _, len as usize, MlockFlags::ONFAULT) }?;
    // SAFETY: as for `lock`; reading pages in changes no contents.
    Ok(unsafe { rustix::mm::madvise(addr as *mut _, len as usize, Advice::LinuxPopulateRead) }?)
}

/// `munlock`.
pub fn unlock(addr: u64, len: u64) -> io::Result<()> {
    let _owned = owned_guest(addr, len)?;
    // SAFETY: as for `lock`.
    Ok(unsafe { rustix::mm::munlock(addr as *mut _, len as usize) }?)
}

fn advise(addr: u64, len: u64, advice: Advice) -> io::Result<()> {
    let _owned = owned_guest(addr, len)?;
    // SAFETY: the lease keeps these guest pages mapped; the caller asked for
    // the advice's effect on their contents, and no Rust object lives there.
    Ok(unsafe { rustix::mm::madvise(addr as *mut _, len as usize, advice) }?)
}

/// Drop the contents of private anonymous pages: they read as zero again.
/// `EINVAL` when a page is locked.
pub fn discard(addr: u64, len: u64) -> io::Result<()> {
    advise(addr, len, Advice::LinuxDontNeed)
}

/// Make the pages the first the kernel reclaims; their contents stay.
pub fn cold(addr: u64, len: u64) -> io::Result<()> {
    advise(addr, len, Advice::LinuxCold)
}

/// Start reading the pages in.
pub fn will_need(addr: u64, len: u64) -> io::Result<()> {
    advise(addr, len, Advice::WillNeed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mm::tests::claim;
    use crate::mm::{self, Prot};

    const PAGE: u64 = 0x1000;
    /// A slot of the claimed range no other test uses.
    const BASE: u64 = 0x2900_0000_0000;

    #[test]
    fn locked_pages_refuse_a_discard_and_unlocked_ones_read_as_zero() {
        claim();
        mm::map_fixed_noreplace(BASE, 4 * PAGE, Prot::RW).unwrap();
        // SAFETY: an owned, committed guest page of this test only.
        unsafe { std::ptr::write_volatile(BASE as *mut u8, 0x5A) };
        // SAFETY: as above.
        let first = || unsafe { std::ptr::read_volatile(BASE as *const u8) };
        lock(BASE, PAGE).unwrap();
        assert!(discard(BASE, PAGE).is_err(), "locked");
        assert_eq!(first(), 0x5A);
        unlock(BASE, PAGE).unwrap();
        cold(BASE, 4 * PAGE).unwrap();
        will_need(BASE, 4 * PAGE).unwrap();
        assert_eq!(first(), 0x5A, "advice keeps the contents");
        discard(BASE, PAGE).unwrap();
        assert_eq!(first(), 0);
        mm::unmap(BASE, 4 * PAGE).unwrap();
        assert!(lock(BASE, PAGE).is_err(), "not owned any more");
        assert!(lock(BASE + 1, PAGE).is_err(), "not page aligned");
    }
}
