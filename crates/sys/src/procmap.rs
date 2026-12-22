//! The process's mappings, asked by address: the `PROCMAP_QUERY` ioctl of
//! `/proc/self/maps` (Linux 6.11, on every supported host: D216). One query
//! costs less than a microsecond whatever the number of mappings; the file's
//! text costs hundreds in a process with thousands of them.

use std::io;
use std::os::fd::{AsFd, OwnedFd};

use rustix::fs::{Mode, OFlags};
use rustix::io::Errno;
use rustix::ioctl::{Ioctl, IoctlOutput, Opcode, opcode};

/// The mapping that covers the address, else the next one above it.
const PROCMAP_QUERY_COVERING_OR_NEXT_VMA: u64 = 0x10;

/// `struct procmap_query`. With the name and build id sizes 0 the kernel
/// writes to nothing outside it.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
struct ProcmapQuery {
    size: u64,
    query_flags: u64,
    query_addr: u64,
    vma_start: u64,
    vma_end: u64,
    vma_flags: u64,
    vma_page_size: u64,
    vma_offset: u64,
    inode: u64,
    dev_major: u32,
    dev_minor: u32,
    vma_name_size: u32,
    build_id_size: u32,
    vma_name_addr: u64,
    build_id_addr: u64,
}

const PROCMAP_QUERY_OP: Opcode = opcode::read_write::<ProcmapQuery>(b'f', 17);

// The size and the request number `linux/fs.h` gives.
const _: () = assert!(size_of::<ProcmapQuery>() == 104);
const _: () = assert!(PROCMAP_QUERY_OP as u64 == 0xC068_6611);

struct Query<'a>(&'a mut ProcmapQuery);

// SAFETY: `as_ptr` points at one live, exclusively borrowed `ProcmapQuery`,
// the opcode's argument type (size-checked above); the result is dropped.
unsafe impl Ioctl for Query<'_> {
    type Output = ();
    const IS_MUTATING: bool = true;

    fn opcode(&self) -> Opcode {
        PROCMAP_QUERY_OP
    }

    fn as_ptr(&mut self) -> *mut core::ffi::c_void {
        std::ptr::from_mut(self.0).cast()
    }

    unsafe fn output_from_ptr(_: IoctlOutput, _: *mut core::ffi::c_void) -> rustix::io::Result<()> {
        Ok(())
    }
}

/// The mapping that covers `addr`, else the first above it: its start and
/// end. `None` when there is none.
fn covering_or_next(maps: &impl AsFd, addr: u64) -> rustix::io::Result<Option<(u64, u64)>> {
    let mut q = ProcmapQuery {
        size: size_of::<ProcmapQuery>() as u64,
        query_flags: PROCMAP_QUERY_COVERING_OR_NEXT_VMA,
        query_addr: addr,
        ..ProcmapQuery::default()
    };
    // SAFETY: `Query` passes the live structure that is the opcode's
    // argument; the kernel writes only that structure, as the name and
    // build id buffers are absent (sizes 0).
    match unsafe { rustix::ioctl::ioctl(maps, Query(&mut q)) } {
        Ok(()) => Ok(Some((q.vma_start, q.vma_end))),
        Err(Errno::NOENT) => Ok(None),
        Err(e) => Err(e),
    }
}

fn open() -> rustix::io::Result<OwnedFd> {
    rustix::fs::open("/proc/self/maps", OFlags::RDONLY | OFlags::CLOEXEC, Mode::empty())
}

/// The lowest of the process's mappings that intersects `start..end`: its
/// start and end. `None` when the range is free.
pub fn first_conflict(start: u64, end: u64) -> io::Result<Option<(u64, u64)>> {
    Ok(covering_or_next(&open()?, start)?.filter(|&(a, _)| a < end))
}

/// The highest end address of any of the process's mappings that intersects
/// `start..end`; `None` when none does, or the kernel does not say. One
/// query for each mapping in the range, and one more.
pub fn conflict_end(start: u64, end: u64) -> Option<u64> {
    let maps = open().ok()?;
    let mut found = None;
    let mut at = start;
    while at < end {
        match covering_or_next(&maps, at) {
            Ok(Some((a, b))) if a < end && b > at => {
                found = Some(b);
                at = b;
            }
            _ => break,
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mm::{Prot, map_fixed_noreplace, unmap};

    #[test]
    fn conflict_end_is_the_end_of_the_highest_mapping_in_the_range() {
        crate::mm::tests::claim();
        const PAGE: u64 = 0x1000;
        // Addresses no other test uses.
        let a = 0x3100_0000_0000;
        let (low, high) = (a + 0x10_0000, a + 0x80_0000);
        assert_eq!(conflict_end(a, a + 0x100_0000), None);
        assert_eq!(first_conflict(a, a + 0x100_0000).unwrap(), None);
        map_fixed_noreplace(low, 2 * PAGE, Prot::RW).unwrap();
        map_fixed_noreplace(high, PAGE, Prot::NONE).unwrap();
        assert_eq!(conflict_end(a, a + 0x100_0000), Some(high + PAGE));
        assert_eq!(conflict_end(a, a + 0x20_0000), Some(low + 2 * PAGE));
        assert_eq!(first_conflict(a, a + 0x100_0000).unwrap(), Some((low, low + 2 * PAGE)));
        assert_eq!(first_conflict(low + 2 * PAGE, a + 0x100_0000).unwrap(), Some((high, high + PAGE)));
        assert_eq!(first_conflict(low + 2 * PAGE, high).unwrap(), None);
        // From inside a mapping, and a range that ends inside one.
        assert_eq!(conflict_end(low + PAGE, a + 0x20_0000), Some(low + 2 * PAGE));
        assert_eq!(conflict_end(a, low + PAGE), Some(low + 2 * PAGE));
        // Neither end touches: the range between them, and one that ends
        // where a mapping starts.
        assert_eq!(conflict_end(low + 2 * PAGE, high), None);
        assert_eq!(conflict_end(a, low), None);
        assert_eq!(conflict_end(a, a), None);
        unmap(low, 2 * PAGE).unwrap();
        unmap(high, PAGE).unwrap();
        assert_eq!(conflict_end(a, a + 0x100_0000), None);
    }

    #[test]
    fn nothing_lies_above_the_highest_mapping() {
        // The user address space ends below this; `vsyscall`, when there is
        // one, is not a mapping of the process.
        assert_eq!(conflict_end(0x7FFF_FFFF_F000, u64::MAX), None);
    }
}
