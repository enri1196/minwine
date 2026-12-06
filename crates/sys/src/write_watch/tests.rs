//! Write watches on real guest mappings (`crate::mm`, as the VA manager
//! backs private memory): user and kernel writes, reset, `max_pages`,
//! decommit, protection changes, the `walk_end` resume and a writer racing
//! a scan with reset.

use super::*;
use crate::mm::tests::claim;
use crate::mm::{self, Prot};

/// Each test's own 4 GiB slot of the claimed range.
const BASE: u64 = 0x2800_0000_0000;

/// A reservation of `pages` pages in slot `slot`, registered and
/// write-protected as a `MEM_RESERVE | MEM_WRITE_WATCH` region is, then
/// committed read-write.
fn watched(w: &WriteWatch, slot: u64, pages: u64) -> u64 {
    claim();
    let a = BASE + (slot << 32);
    mm::map_fixed_noreplace(a, pages * PAGE, Prot::NONE).unwrap();
    w.register(a, pages * PAGE).unwrap();
    w.protect(a, pages * PAGE).unwrap();
    mm::protect(a, pages * PAGE, Prot::RW).unwrap();
    a
}

/// Write one byte of the page at `addr` from user mode.
fn poke(addr: u64) {
    // SAFETY: the tests only poke owned, committed read-write guest pages
    // of their own slot; no Rust object lives there.
    unsafe { std::ptr::write_volatile(addr as *mut u8, 0x5A) };
}

/// Read one byte from user mode (a first touch maps the zero page).
fn peek(addr: u64) -> u8 {
    // SAFETY: as for `poke`, on a readable page.
    unsafe { std::ptr::read_volatile(addr as *const u8) }
}

/// The written pages of `a..a + pages`, as page indices.
fn scan(w: &WriteWatch, a: u64, pages: u64, max: u64, reset: bool) -> Vec<u64> {
    let mut out = Vec::new();
    w.scan(a, pages * PAGE, max, reset, &mut out).unwrap();
    out.iter().map(|p| (p - a) / PAGE).collect()
}

#[test]
fn user_writes_are_listed_ascending_and_reset_exactly() {
    let w = WriteWatch::open().expect("the M9 host gives write watches (D216, D730)");
    let a = watched(&w, 0, 64);
    assert_eq!(scan(&w, a, 64, 0, false), Vec::<u64>::new(), "nothing after the protect");
    for p in [0, 1, 2, 3] {
        peek(a + p * PAGE);
    }
    assert_eq!(scan(&w, a, 64, 0, false), Vec::<u64>::new(), "a first-touch read is not a write (D730)");
    for p in [63, 7, 4, 0] {
        poke(a + p * PAGE);
    }
    // A write across a page boundary marks both pages.
    // SAFETY: as for `poke`: four bytes across pages 9 and 10.
    unsafe { std::ptr::write_unaligned((a + 10 * PAGE - 2) as *mut u32, 0x0102_0304) };
    assert_eq!(scan(&w, a, 64, 0, false), [0, 4, 7, 9, 10, 63]);
    assert_eq!(scan(&w, a, 64, 0, false), [0, 4, 7, 9, 10, 63], "a scan alone resets nothing");
    // A window of the range.
    let mut out = Vec::new();
    w.scan(a + 4 * PAGE, 4 * PAGE, 0, false, &mut out).unwrap();
    assert_eq!(out, [a + 4 * PAGE, a + 7 * PAGE]);
    // `max_pages` returns the first pages and resets only those.
    assert_eq!(scan(&w, a, 64, 2, true), [0, 4]);
    assert_eq!(scan(&w, a, 64, 0, false), [7, 9, 10, 63]);
    assert_eq!(scan(&w, a, 64, 0, true), [7, 9, 10, 63]);
    assert_eq!(scan(&w, a, 64, 0, false), Vec::<u64>::new());
    // A written page written again after its reset is listed again.
    poke(a + 7 * PAGE);
    assert_eq!(scan(&w, a, 64, 0, false), [7]);
    w.reset(a, 64 * PAGE).unwrap();
    assert_eq!(scan(&w, a, 64, 0, false), Vec::<u64>::new());
    mm::unmap(a, 64 * PAGE).unwrap();
}

#[test]
fn kernel_writes_are_recorded() {
    let w = WriteWatch::open().unwrap();
    let a = watched(&w, 1, 16);
    // `read()` from a pipe into page 2 (unpopulated) and, after a user
    // write and a reset, into page 5 (populated, write-protected).
    let (r, wr) = rustix::pipe::pipe().unwrap();
    rustix::io::write(&wr, &[7u8; 100]).unwrap();
    // SAFETY: an owned read-write guest page of this test, written only by
    // the kernel through this slice for the length of the call.
    let page2 = unsafe { std::slice::from_raw_parts_mut((a + 2 * PAGE) as *mut u8, 100) };
    assert_eq!(rustix::io::read(&r, page2).unwrap(), 100);
    poke(a + 5 * PAGE);
    assert_eq!(scan(&w, a, 16, 0, true), [2, 5]);
    rustix::io::write(&wr, &[8u8; 100]).unwrap();
    // SAFETY: as above, page 5.
    let page5 = unsafe { std::slice::from_raw_parts_mut((a + 5 * PAGE) as *mut u8, 100) };
    assert_eq!(rustix::io::read(&r, page5).unwrap(), 100);
    assert_eq!(scan(&w, a, 16, 0, true), [5]);
    // An io_uring read (from the pipe, on io-wq) into pages 8 and 9.
    rustix::io::write(&wr, &[9u8; 200]).unwrap();
    let mut ring = io_uring::IoUring::new(4).unwrap();
    let fd = io_uring::types::Fd(std::os::fd::AsRawFd::as_raw_fd(&r));
    let sqe = io_uring::opcode::Read::new(fd, (a + 9 * PAGE - 100) as *mut u8, 200).build().user_data(1);
    // SAFETY: the buffer is 200 bytes of owned read-write guest memory that
    // nothing else uses until the completion is reaped below.
    unsafe { ring.submission().push(&sqe) }.unwrap();
    ring.submit_and_wait(1).unwrap();
    let cqe = ring.completion().next().unwrap();
    assert_eq!(cqe.result(), 200);
    assert_eq!(scan(&w, a, 16, 0, false), [8, 9], "a transfer across a boundary marks both pages");
    assert_eq!((peek(a + 9 * PAGE - 100), peek(a + 9 * PAGE + 99)), (9, 9));
    mm::unmap(a, 16 * PAGE).unwrap();
}

#[test]
fn decommit_needs_a_new_protect_and_protection_changes_keep_the_bits() {
    let w = WriteWatch::open().unwrap();
    let a = watched(&w, 2, 16);
    for p in [1, 3, 6] {
        poke(a + p * PAGE);
    }
    // Protection changes keep a bit and report nothing themselves.
    mm::protect(a + PAGE, PAGE, Prot::R).unwrap();
    mm::protect(a + 3 * PAGE, PAGE, Prot::NONE).unwrap();
    mm::protect(a + 2 * PAGE, PAGE, Prot::R).unwrap();
    assert_eq!(scan(&w, a, 16, 0, false), [1, 3, 6]);
    // A reset under read-only holds once the page is writable again.
    w.reset(a + PAGE, PAGE).unwrap();
    mm::protect(a + PAGE, 3 * PAGE, Prot::RW).unwrap();
    assert_eq!(scan(&w, a, 16, 0, false), [3, 6]);
    // Decommit (`MADV_DONTNEED`) drops the markers: the empty page reads
    // as written until it is write-protected again.
    mm::decommit(a + 6 * PAGE, 2 * PAGE).unwrap();
    assert_eq!(scan(&w, a, 16, 0, false), [3, 6, 7], "decommitted pages read as written");
    w.protect(a + 6 * PAGE, 2 * PAGE).unwrap();
    assert_eq!(scan(&w, a, 16, 0, false), [3]);
    mm::protect(a + 6 * PAGE, 2 * PAGE, Prot::RW).unwrap();
    peek(a + 6 * PAGE);
    assert_eq!(scan(&w, a, 16, 0, false), [3], "a recommit and a read report nothing");
    poke(a + 7 * PAGE);
    assert_eq!(scan(&w, a, 16, 0, false), [3, 7]);
    // An unregistered range is refused by the async-mode check.
    w.unregister(a, 16 * PAGE).unwrap();
    let mut out = Vec::new();
    let e = w.scan(a, 16 * PAGE, 0, false, &mut out).unwrap_err();
    assert_eq!(e.raw_os_error(), Some(rustix::io::Errno::PERM.raw_os_error()), "{e}");
    mm::unmap(a, 16 * PAGE).unwrap();
    // Outside the owned mappings nothing is touched.
    assert!(w.register(a, PAGE).is_err());
    assert!(w.scan(0x10_0000, PAGE, 0, false, &mut out).is_err(), "outside the guest range");
}

#[test]
fn a_scan_resumes_after_the_last_region_not_at_walk_end() {
    // Every other page of 4096 written: 2048 one-page regions, four times
    // the kernel's 512-entry buffer.
    let w = WriteWatch::open().unwrap();
    let n = 4096;
    let a = watched(&w, 3, n);
    for p in (0..n).step_by(2) {
        poke(a + p * PAGE);
    }
    let want: Vec<u64> = (0..n).step_by(2).collect();
    assert_eq!(scan(&w, a, n, 0, false), want, "each page once, in order");
    assert_eq!(scan(&w, a, n, 1000, true), want[..1000]);
    assert_eq!(scan(&w, a, n, 0, true), want[1000..]);
    assert_eq!(scan(&w, a, n, 0, false), Vec::<u64>::new());
    mm::unmap(a, n * PAGE).unwrap();
}

#[test]
fn a_write_racing_a_scan_with_reset_is_never_lost() {
    // The README's `threads` family: a writer writes each page once while
    // this thread scans with reset; every page must come back at least once
    // (a page may come back twice, as on Windows, r3 `threads-more`).
    let w = WriteWatch::open().unwrap();
    let n = 4096u64;
    let a = watched(&w, 4, n);
    for round in 0..4 {
        let writer = std::thread::spawn(move || {
            for p in 0..n {
                poke(a + p * PAGE);
                if p % 64 == 0 {
                    std::thread::yield_now();
                }
            }
        });
        let mut seen = vec![0u32; n as usize];
        let mut scans = 0;
        loop {
            let done = writer.is_finished();
            for p in scan(&w, a, n, 0, true) {
                seen[p as usize] += 1;
            }
            scans += 1;
            if done {
                break;
            }
        }
        writer.join().unwrap();
        let never = seen.iter().filter(|&&c| c == 0).count();
        assert_eq!(never, 0, "round {round}: {never} written pages never reported in {scans} scans");
    }
    mm::unmap(a, n * PAGE).unwrap();
}

#[test]
fn the_probe_opens_and_closes() {
    probe().expect("userfaultfd with WP_ASYNC and PAGEMAP_SCAN on the M9 host");
}
