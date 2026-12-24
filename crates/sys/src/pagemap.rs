//! The state of the process's own pages, from `/proc/self/pagemap` (Linux
//! `Documentation/admin-guide/mm/pagemap.rst`): which pages are in memory
//! and whether this process alone maps them (D1118). The frame numbers,
//! which need a privilege, are not used.

use std::io;
use std::os::unix::fs::FileExt;

const PAGE: u64 = 4096;
/// Bit 56: the page is mapped once, by this process.
const EXCLUSIVE: u64 = 1 << 56;
/// Bit 61: a file's page or shared anonymous memory.
const FILE_OR_SHARED: u64 = 1 << 61;
/// Bit 63: the page is in memory.
const PRESENT: u64 = 1 << 63;

/// One page's state.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PageState {
    /// In memory and mapped. A page that was swapped out, never touched or
    /// not mapped is not.
    pub present: bool,
    /// A file's page, or shared memory: not a private copy.
    pub shareable: bool,
    /// No other mapping of the page exists.
    pub exclusive: bool,
}

/// The process's page map, open.
#[derive(Debug)]
pub struct PageMap(std::fs::File);

impl PageMap {
    pub fn open() -> io::Result<PageMap> {
        std::fs::File::open("/proc/self/pagemap").map(PageMap)
    }

    /// The states of the `out.len()` pages from the page holding `addr` on.
    pub fn read(&self, addr: u64, out: &mut [PageState]) -> io::Result<()> {
        let mut raw = vec![0u8; out.len() * 8];
        self.0.read_exact_at(&mut raw, addr / PAGE * 8)?;
        for (state, bytes) in out.iter_mut().zip(raw.as_chunks::<8>().0) {
            let v = u64::from_le_bytes(*bytes);
            *state = PageState {
                present: v & PRESENT != 0,
                shareable: v & FILE_OR_SHARED != 0,
                exclusive: v & EXCLUSIVE != 0,
            };
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mm::{Backing, Prot, map_fixed_noreplace, unmap};

    /// Addresses no other test uses.
    const BASE: u64 = 0x3110_0000_0000;

    /// Write one byte from user mode.
    fn poke(addr: u64) {
        // SAFETY: the tests only poke their own mapped read-write pages; no
        // Rust object lives there.
        unsafe { std::ptr::write_volatile(addr as *mut u8, 0x5A) };
    }

    #[test]
    fn a_private_page_is_present_once_it_is_touched() {
        crate::mm::tests::claim();
        let at = BASE;
        map_fixed_noreplace(at, 2 * PAGE, Prot::RW).unwrap();
        poke(at + PAGE + 5);
        let mut s = [PageState::default(); 2];
        PageMap::open().unwrap().read(at + 7, &mut s).unwrap();
        assert!(!s[0].present, "never touched");
        assert_eq!(s[1], PageState { present: true, shareable: false, exclusive: true });
        unmap(at, 2 * PAGE).unwrap();
    }

    #[test]
    fn a_page_of_two_views_is_shareable_and_not_exclusive() {
        crate::mm::tests::claim();
        let at = BASE + 0x10_0000;
        let b = Backing::anonymous(PAGE).unwrap();
        b.map_into_guest(at, PAGE, Prot::RW, 0, true).unwrap();
        b.map_into_guest(at + 0x1_0000, PAGE, Prot::RW, 0, true).unwrap();
        poke(at);
        let mut s = [PageState::default()];
        let map = PageMap::open().unwrap();
        map.read(at, &mut s).unwrap();
        assert_eq!(s[0], PageState { present: true, shareable: true, exclusive: true });
        poke(at + 0x1_0000);
        map.read(at, &mut s).unwrap();
        assert_eq!(s[0], PageState { present: true, shareable: true, exclusive: false });
        unmap(at, PAGE).unwrap();
        unmap(at + 0x1_0000, PAGE).unwrap();
    }
}
