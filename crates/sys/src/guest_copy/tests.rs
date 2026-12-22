use super::*;
use crate::mm::{self, Prot};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Barrier};
use std::time::{Duration, Instant};

const BASE: u64 = 0x2300_0000_0000;
const PAGE: u64 = 0x1000;

fn mapped() -> GuestAccess {
    mm::map_fixed_noreplace(BASE, 2 * PAGE, Prot::RW).unwrap();
    GuestAccess::new().unwrap()
}

/// Faults must not kill or hang the ordinary test runner. Every scenario,
/// including success cases, executes in a fresh exec'd process, never fork.
fn subprocess(case: &str, fatal: bool) {
    let forks = crate::test_forks::spawning();
    let mut child = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "guest_copy::tests::child", "--nocapture"])
        .env("MINWINE_COPY_TEST", case)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    drop(forks);
    let start = Instant::now();
    let status = loop {
        if let Some(s) = child.try_wait().unwrap() {
            break s;
        }
        if start.elapsed() > Duration::from_secs(20) {
            child.kill().unwrap();
            let output = child.wait_with_output().unwrap();
            panic!("copy test {case} timed out: {output:?}");
        }
        std::thread::sleep(Duration::from_millis(5));
    };
    let output = child.wait_with_output().unwrap();
    if fatal {
        assert_eq!(status.code(), Some(5), "{case}: {output:?}");
        assert!(String::from_utf8_lossy(&output.stderr).contains("minwine: unhandled"), "{case}: {output:?}");
    } else {
        assert!(status.success(), "{case}: {output:?}");
    }
}

macro_rules! scenarios {
    ($($name:ident => $fatal:expr),+ $(,)?) => { $(
        #[test]
        fn $name() { subprocess(stringify!($name), $fatal); }
    )+ };
}

scenarios! {
    bounds_and_setup => false,
    permissions_and_partial_copies => false,
    sigbus => false,
    concurrent_copies => false,
    protection_and_unmap_races => false,
    fixup_is_exact_and_thread_local => false,
    copy_fault_does_not_park_under_lock => false,
    host_fault_after_copy_is_fatal => true,
    host_operand_fault_is_fatal => true,
    unguarded_copy_is_fatal => true,
    another_threads_active_copy_cannot_recover => true,
    nested_seh_delivery_stays_fatal => true,
    abi_and_direction_flag => false,
    host_mapping_in_guest_hole_is_not_guest_storage => false,
    cached_file_reads_go_straight_to_guest_pages => false,
    direct_copies => false,
    direct_copies_see_no_protection_change => false,
}

#[test]
fn child() {
    let Ok(case) = std::env::var("MINWINE_COPY_TEST") else { return };
    assert!(matches!(GuestAccess::new(), Err(CopyError::NoGuestRange)));
    mm::tests::claim();
    let m = GuestAccess::new().unwrap();
    if case == "bounds_and_setup" {
        assert_eq!(m.read(u64::MAX, &mut []), Ok(()));
        assert_eq!(m.write(0, &[]), Ok(()));
        assert_eq!(m.read(BASE, &mut [0]), Err(CopyError::Unprepared));
        let alt = crate::signals::install_fault_handlers().unwrap();
        assert!(crate::signals::install_fault_handlers().is_err());
        for addr in [0, 0xFFFF, nt_types::layout::GUEST_END, u64::MAX - 1] {
            assert!(m.read(addr, &mut [0; 4]).is_err());
            assert!(m.write(addr, &[0; 4]).is_err());
        }
        assert_eq!(m.write(u64::MAX, &[0; 2]), Err(CopyError::Overflow));
        let mut host = [0x55; 4];
        assert_eq!(m.write(host.as_mut_ptr() as u64, &[0; 4]), Err(CopyError::Fault));
        assert_eq!(host, [0x55; 4]);
        // Reject host buffers in the guest range without forming such a slice.
        assert_eq!(m.check(BASE, BASE + PAGE, 1), Err(CopyError::Fault));
        assert_eq!(m.check(BASE, m.start - 1, 2), Err(CopyError::Fault));
        assert_eq!(m.read(BASE, &mut [0]), Err(CopyError::Fault));
        assert!(!ACTIVE.with(|s| s.active.load(Ordering::Relaxed)));
        drop(alt);
        assert_eq!(m.read(BASE, &mut [0]), Err(CopyError::Unprepared));
        return;
    }
    let _alt = crate::signals::install_fault_handlers().unwrap();
    let m = mapped();
    match case.as_str() {
        "cached_file_reads_go_straight_to_guest_pages" => {
            use std::io::Write;
            use std::os::fd::AsFd;
            // Not the temporary directory: tmpfs has no RWF_NOWAIT reads.
            let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/tmp");
            std::fs::create_dir_all(&dir).unwrap();
            let path = dir.join(format!("read-into-{}", std::process::id()));
            let data: Vec<u8> = (0..3 * PAGE).map(|i| (i * 7) as u8).collect();
            std::fs::File::create(&path).unwrap().write_all(&data).unwrap();
            let f = std::fs::File::open(&path).unwrap();
            // Written just now, so in the page cache.
            assert_eq!(m.read_fd_cached(f.as_fd(), BASE + 5, 100, 9), ReadInto::Read(100));
            let mut back = [0u8; 100];
            m.read(BASE + 5, &mut back).unwrap();
            assert_eq!(back[..], data[9..109]);
            // At and past the end of the file.
            assert_eq!(m.read_fd_cached(f.as_fd(), BASE, 10, 3 * PAGE), ReadInto::Read(0));
            assert_eq!(m.read_fd_cached(f.as_fd(), BASE, 2 * PAGE as usize, 3 * PAGE - 4), ReadInto::Read(4));
            assert_eq!(m.read_fd_cached(f.as_fd(), BASE, 0, 0), ReadInto::Read(0));
            // Outside the owned guest storage, or across its end.
            assert_eq!(m.read_fd_cached(f.as_fd(), BASE + 2 * PAGE, 1, 0), ReadInto::Fault);
            assert_eq!(m.read_fd_cached(f.as_fd(), BASE + PAGE, 2 * PAGE as usize, 0), ReadInto::Fault);
            let mut host = [0u8; 4];
            assert_eq!(m.read_fd_cached(f.as_fd(), host.as_mut_ptr() as u64, 4, 0), ReadInto::Fault);
            assert_eq!(host, [0; 4]);
            // A protected guest page is the kernel's EFAULT, not a signal.
            mm::protect(BASE + PAGE, PAGE, Prot::R).unwrap();
            assert_eq!(m.read_fd_cached(f.as_fd(), BASE + PAGE, 16, 0), ReadInto::Fault);
            let _ = std::fs::remove_file(&path);
        }
        "direct_copies" => {
            let (src, dst) = (BASE + 0x10_0000, BASE + 0x20_0000);
            const N: u64 = 16;
            let size = (N * PAGE) as usize;
            mm::map_fixed_noreplace(src, N * PAGE, Prot::RW).unwrap();
            mm::map_fixed_noreplace(dst, N * PAGE, Prot::RW).unwrap();
            let data: Vec<u8> = (0..size).map(|i| ((i * 31) >> 3) as u8).collect();
            m.write(src, &data).unwrap();
            let bytes = |at: u64| {
                let mut b = vec![0; size];
                m.read(at, &mut b).unwrap();
                b
            };
            let whole = [Run { dst, src, len: size }];
            assert_eq!(m.copy_direct((src, N * PAGE), &whole), Some(Ok(())));
            assert_eq!(bytes(dst), data);
            // Unaligned rows in descending order, with gaps, as a bottom-up
            // bitmap's; the source given exactly.
            m.write(dst, &vec![0; size]).unwrap();
            let rows: Vec<Run> =
                (0..30u64).rev().map(|y| Run { dst: dst + 3 + y * 2000, src: src + 5 + y * 1500, len: 1201 }).collect();
            assert_eq!(m.copy_direct((src + 5, 29 * 1500 + 1201), &rows), Some(Ok(())));
            let mut want = vec![0u8; size];
            for r in &rows {
                let (d, s) = ((r.dst - dst) as usize, (r.src - src) as usize);
                want[d..d + r.len].copy_from_slice(&data[s..s + r.len]);
            }
            assert_eq!(bytes(dst), want);
            // Declined with nothing written: no bytes, too sparse, a run
            // outside the source, an overlap, memory that is not owned.
            let declined = |source, runs: &[Run]| {
                let before = bytes(dst);
                assert_eq!(m.copy_direct(source, runs), None, "{source:x?} {runs:x?}");
                assert_eq!(bytes(dst), before);
            };
            let half = size / 2;
            declined((src, N * PAGE), &[Run { dst, src, len: 0 }]);
            declined((src, N * PAGE), &[Run { dst, src, len: PAGE as usize }]);
            declined((src, 1 << 32), &whole);
            declined((src, PAGE), &whole);
            declined((src, N * PAGE), &[Run { dst: src + PAGE, src, len: half }]);
            declined((src, N * PAGE), &[Run { dst: src + 1, src, len: half }]);
            declined((dst + 2 * N * PAGE, N * PAGE), &[Run { dst, src: dst + 2 * N * PAGE, len: size }]);
            declined((src, N * PAGE), &[Run { dst: dst + N * PAGE - 1, src, len: size }]);
            declined((src, N * PAGE), &[Run { dst: u64::MAX - 1, src, len: size }]);
            declined((u64::MAX, N * PAGE), &whole);
            assert_eq!(m.copy_direct((src, 0), &[]), None);
            // One unreadable page anywhere in the source: nothing written.
            for bad in [0, 7, N - 1] {
                mm::protect(src + bad * PAGE, PAGE, Prot::NONE).unwrap();
                declined((src, N * PAGE), &whole);
                mm::protect(src + bad * PAGE, PAGE, Prot::RW).unwrap();
            }
            assert!(!ACTIVE.with(|s| s.active.load(Ordering::Relaxed)));
            // A read-only source is fine. A destination that faults part way
            // stops the copy where separate writes would.
            mm::protect(src, N * PAGE, Prot::R).unwrap();
            m.write(dst, &vec![0; size]).unwrap();
            mm::protect(dst + 9 * PAGE, PAGE, Prot::R).unwrap();
            assert_eq!(m.copy_direct((src, N * PAGE), &whole), Some(Err(CopyError::Fault)));
            let nine = 9 * PAGE as usize;
            assert_eq!(bytes(dst)[..nine], data[..nine]);
            assert!(bytes(dst)[nine..].iter().all(|&b| b == 0));
            assert!(!ACTIVE.with(|s| s.active.load(Ordering::Relaxed)));
            mm::protect(dst + 9 * PAGE, PAGE, Prot::RW).unwrap();
            // Two views of one section: the addresses differ, the bytes are
            // the same, so a view is never a source.
            let section = mm::Backing::anonymous(2 * N * PAGE).unwrap();
            let (v1, v2) = (BASE + 0x40_0000, BASE + 0x50_0000);
            section.map_into_guest(v1, 2 * N * PAGE, Prot::RW, 0, true).unwrap();
            section.map_into_guest(v2, 2 * N * PAGE, Prot::RW, 0, true).unwrap();
            declined((v1, N * PAGE), &[Run { dst: v2 + PAGE, src: v1, len: size }]);
            declined((v1, N * PAGE), &[Run { dst, src: v1, len: size }]);
            // Private memory into a view cannot alias.
            assert_eq!(m.copy_direct((src, N * PAGE), &[Run { dst: v1, src, len: size }]), Some(Ok(())));
            assert_eq!(bytes(v2), data);
            // A run longer than one instruction's piece.
            let long = 2 * PIECE + 0x1801;
            let (a, b) = (BASE + 0x100_0000, BASE + 0x200_0000);
            mm::map_fixed_noreplace(a, 4 * PIECE as u64, Prot::RW).unwrap();
            mm::map_fixed_noreplace(b, 4 * PIECE as u64, Prot::RW).unwrap();
            let data: Vec<u8> = (0..long).map(|i| ((i * 7) >> 5) as u8).collect();
            m.write(a + 1, &data).unwrap();
            assert_eq!(m.copy_direct((a + 1, long as u64), &[Run { dst: b + 9, src: a + 1, len: long }]), Some(Ok(())));
            let mut got = vec![0; long + 2];
            m.read(b + 8, &mut got).unwrap();
            assert_eq!((got[0], &got[1..=long], got[long + 1]), (0, &data[..], 0));
        }
        "direct_copies_see_no_protection_change" => {
            // The guarantee under a race: while another thread takes away
            // and gives back a page near the source's end, a copy is whole
            // or not done; it never stops half way.
            let (src, dst) = (BASE + 0x10_0000, BASE + 0x20_0000);
            const N: u64 = 32;
            let size = (N * PAGE) as usize;
            mm::map_fixed_noreplace(src, N * PAGE, Prot::RW).unwrap();
            mm::map_fixed_noreplace(dst, N * PAGE, Prot::RW).unwrap();
            m.write(src, &vec![0xAB; size]).unwrap();
            let stop = Arc::new(AtomicBool::new(false));
            let stopped = stop.clone();
            let job = std::thread::spawn(move || {
                let last = src + (N - 1) * PAGE;
                while !stopped.load(Ordering::Acquire) {
                    mm::protect(last, PAGE, Prot::NONE).unwrap();
                    mm::protect(last, PAGE, Prot::RW).unwrap();
                    std::hint::spin_loop();
                }
            });
            let (mut done, mut declined) = (0, 0);
            let start = Instant::now();
            while (done < 200 || declined < 200) && start.elapsed() < Duration::from_secs(10) {
                m.write(dst, &vec![0; size]).unwrap();
                let r = m.copy_direct((src, N * PAGE), &[Run { dst, src, len: size }]);
                let mut b = vec![0; size];
                m.read(dst, &mut b).unwrap();
                match r {
                    Some(Ok(())) => {
                        done += 1;
                        assert!(b.iter().all(|&b| b == 0xAB));
                    }
                    None => {
                        declined += 1;
                        assert!(b.iter().all(|&b| b == 0));
                    }
                    Some(Err(e)) => panic!("{e:?} after a write"),
                }
            }
            stop.store(true, Ordering::Release);
            job.join().unwrap();
            assert!(done > 0 && declined > 0, "both seen: {done} {declined}");
        }
        "abi_and_direction_flag" => {
            let bytes = [0x5A; 8];
            for addr in [BASE, BASE + 2 * PAGE] {
                let _active =
                    ActiveGuard::enter(Active { guest: addr, host: bytes.as_ptr() as u64, len: 8, write: true })
                        .unwrap();
                let (mut r12, mut r13, mut r14, mut r15) = (12u64, 13u64, 14u64, 15u64);
                let (result, flags): (u32, u64);
                // SAFETY: the only call is the audited copy routine with the
                // claimed guest destination and separate borrowed source.
                // Set DF only inside this asm: the routine must clear it on
                // success and recovery before returning to any Rust code.
                // SysV volatile registers are clobbered; selected callee-saved
                // registers are explicit in/out operands checked below.
                unsafe {
                    core::arch::asm!(
                        "std", "call {copy}", "pushfq", "pop r8",
                        copy = sym minwine_guest_copy,
                        in("rdi") addr, in("rsi") bytes.as_ptr(), in("rdx") 8usize,
                        inout("r12") r12, inout("r13") r13, inout("r14") r14, inout("r15") r15,
                        lateout("eax") result, lateout("r8") flags, clobber_abi("C"),
                    );
                }
                assert_eq!((r12, r13, r14, r15), (12, 13, 14, 15));
                assert_eq!(flags & 0x400, 0, "DF must be clear");
                assert_eq!(result, u32::from(addr != BASE));
            }
        }
        "nested_seh_delivery_stays_fatal" => {
            mm::protect(BASE, PAGE, Prot::NONE).unwrap();
            crate::signals::tests::nested_copy_fault(m, BASE);
        }
        "permissions_and_partial_copies" => {
            // Unaligned, exact endpoint, adjacent pages and zero-sized copies.
            for (addr, len) in [(BASE + 1, 31), (BASE + PAGE - 7, 7), (BASE + PAGE - 3, 9)] {
                let bytes = vec![0xA5; len];
                m.write(addr, &bytes).unwrap();
                let mut read = vec![0; len];
                m.read(addr, &mut read).unwrap();
                assert_eq!(bytes, read);
            }
            m.write(BASE, &vec![0x11; 2 * PAGE as usize]).unwrap();
            mm::protect(BASE + PAGE, PAGE, Prot::NONE).unwrap();
            assert!(m.read(BASE + PAGE, &mut [0]).is_err());
            assert!(m.write(BASE + PAGE, &[1]).is_err());
            let mut buf = [0xCC; 16];
            assert_eq!(m.read(BASE + PAGE - 8, &mut buf), Err(CopyError::Fault));
            assert_eq!(&buf[..8], &[0x11; 8]);
            assert_eq!(&buf[8..], &[0xCC; 8]);
            assert_eq!(m.write(BASE + PAGE - 8, &[0x22; 16]), Err(CopyError::Fault));
            m.read(BASE + PAGE - 8, &mut buf[..8]).unwrap();
            assert_eq!(&buf[..8], &[0x22; 8]);
            mm::protect(BASE, PAGE, Prot::R).unwrap();
            assert_eq!(m.write(BASE, &[3]), Err(CopyError::Fault));
            m.read(BASE, &mut [0]).unwrap();
            mm::unmap(BASE, 2 * PAGE).unwrap();
            assert_eq!(m.read(BASE, &mut [0]), Err(CopyError::Fault));
            assert_eq!(m.write(BASE, &[0]), Err(CopyError::Fault));
            assert!(!ACTIVE.with(|s| s.active.load(Ordering::Relaxed)));
        }
        "sigbus" => {
            // Replace the second page with a file view, then truncate it.
            use rustix::mm::{MapFlags, ProtFlags};
            let path = std::env::temp_dir().join(format!("minwine-copy-{}", std::process::id()));
            let file = std::fs::OpenOptions::new().read(true).write(true).create_new(true).open(&path).unwrap();
            std::fs::remove_file(&path).unwrap();
            file.set_len(PAGE).unwrap();
            let (rw, flags) = (ProtFlags::READ | ProtFlags::WRITE, MapFlags::SHARED | MapFlags::FIXED);
            // SAFETY: replaces only the test-owned second guest page; no
            // Rust objects live there. fd stays open through both copies.
            let p = unsafe { rustix::mm::mmap((BASE + PAGE) as *mut _, PAGE as usize, rw, flags, &file, 0) }.unwrap();
            assert_eq!(p as u64, BASE + PAGE);
            m.write(BASE + PAGE, &[1]).unwrap();
            file.set_len(0).unwrap();
            assert_eq!(m.read(BASE + PAGE, &mut [0]), Err(CopyError::Fault));
            assert_eq!(m.write(BASE + PAGE, &[1]), Err(CopyError::Fault));
            m.write(BASE, &[2]).unwrap();
            assert!(!ACTIVE.with(|s| s.active.load(Ordering::Relaxed)));
        }
        "concurrent_copies" => {
            mm::map_fixed_noreplace(BASE + 2 * PAGE, PAGE, Prot::NONE).unwrap();
            let barrier = Arc::new(Barrier::new(9));
            let jobs: Vec<_> = (0..8)
                .map(|i| {
                    let barrier = barrier.clone();
                    std::thread::spawn(move || {
                        let _alt = crate::signals::install_fault_handlers().unwrap();
                        barrier.wait();
                        let addr = BASE + i * 64;
                        for _ in 0..2000 {
                            m.write(addr, &[i as u8; 32]).unwrap();
                            let mut buf = [0; 32];
                            m.read(addr, &mut buf).unwrap();
                            assert_eq!(buf, [i as u8; 32]);
                            assert_eq!(m.read(BASE + 2 * PAGE, &mut buf), Err(CopyError::Fault));
                        }
                    })
                })
                .collect();
            barrier.wait();
            for job in jobs {
                job.join().unwrap();
            }
        }
        "protection_and_unmap_races" => {
            let stop = Arc::new(AtomicBool::new(false));
            let stopped = stop.clone();
            let barrier = Arc::new(Barrier::new(2));
            let ready = barrier.clone();
            let job = std::thread::spawn(move || {
                ready.wait();
                while !stopped.load(Ordering::Acquire) {
                    mm::protect(BASE, PAGE, Prot::NONE).unwrap();
                    mm::protect(BASE, PAGE, Prot::RW).unwrap();
                    mm::unmap(BASE, PAGE).unwrap();
                    mm::map_fixed_noreplace(BASE, PAGE, Prot::RW).unwrap();
                }
            });
            barrier.wait();
            for _ in 0..20000 {
                let mut buf = [0; 128];
                assert!(matches!(m.read(BASE, &mut buf), Ok(()) | Err(CopyError::Fault)));
                assert!(matches!(m.write(BASE, &[7; 128]), Ok(()) | Err(CopyError::Fault)));
            }
            stop.store(true, Ordering::Release);
            job.join().unwrap();
            m.write(BASE, &[9]).unwrap();
            assert!(!ACTIVE.with(|s| s.active.load(Ordering::Relaxed)));
        }
        "fixup_is_exact_and_thread_local" => {
            let a = Active { guest: BASE, host: 0x7000_0000_0000, len: 8, write: false };
            let pc = minwine_guest_copy_fault as *const () as u64;
            assert!(recovery(11, 1, BASE, pc, a.host, BASE, 8).is_none());
            let active = ActiveGuard::enter(a).unwrap();
            assert!(matches!(ActiveGuard::enter(a), Err(CopyError::Reentrant)));
            assert_eq!(m.write(BASE, &[1]), Err(CopyError::Reentrant));
            assert!(recovery(11, 1, BASE, pc, a.host, BASE, 8).is_some());
            assert!(recovery(7, 2, BASE + 3, pc, a.host + 3, BASE + 3, 5).is_some());
            for (sig, code, addr, rip, dst, src, left) in [
                (11, 0, BASE, pc, a.host, BASE, 8),
                (11, -6, BASE, pc, a.host, BASE, 8),
                (4, 1, BASE, pc, a.host, BASE, 8),
                (11, 1, BASE, pc + 1, a.host, BASE, 8),
                (11, 1, a.host, pc, a.host, BASE, 8),
                (11, 1, BASE, pc, a.host + 1, BASE, 8),
                (11, 1, BASE, pc, a.host, BASE, 0),
                (11, 1, BASE, pc, a.host, BASE, 9),
            ] {
                assert!(recovery(sig, code, addr, rip, dst, src, left).is_none());
            }
            std::thread::spawn(move || assert!(recovery(11, 1, BASE, pc, a.host, BASE, 8).is_none())).join().unwrap();
            // A copy's descriptor does not cover the probe.
            let probe = minwine_guest_probe as *const () as u64;
            assert!(recovery(11, 1, BASE, probe, BASE, 0, 0).is_none());
            drop(active);
            // The probe (D1063): a page of its range, in RDI.
            let active = ActiveGuard::enter(Active { guest: BASE, host: 0, len: 2 * PAGE, write: false }).unwrap();
            assert!(recovery(11, 2, BASE + PAGE, probe, BASE + PAGE, 1, 0).is_some());
            assert!(recovery(11, 1, BASE + 2 * PAGE, probe, BASE + 2 * PAGE, 1, 0).is_none());
            assert!(recovery(11, 1, BASE, probe, BASE + PAGE, 1, 0).is_none());
            assert!(recovery(11, 1, BASE, probe + 1, BASE, 1, 0).is_none());
            drop(active);
            // A direct copy: either operand is the guest's.
            let both = Active { guest: BASE, host: BASE + PAGE, len: 8, write: true };
            let active = ActiveGuard::enter(both).unwrap();
            assert!(recovery(11, 1, BASE, pc, BASE, BASE + PAGE, 8).is_some());
            assert!(recovery(11, 1, BASE + PAGE, pc, BASE, BASE + PAGE, 8).is_some());
            assert!(recovery(11, 1, BASE + PAGE + 1, pc, BASE, BASE + PAGE, 8).is_none());
            drop(active);
            assert!(!ACTIVE.with(|s| s.active.load(Ordering::Relaxed)));
            m.write(BASE, &[1]).unwrap();
        }
        "copy_fault_does_not_park_under_lock" => {
            mm::protect(BASE, PAGE, Prot::NONE).unwrap();
            let state = Arc::new(crate::park::ParkState::default());
            let _park = crate::park::register(state.clone());
            state.request();
            let lock = std::sync::Mutex::new(());
            let guard = lock.lock().unwrap();
            assert_eq!(m.read(BASE, &mut [0]), Err(CopyError::Fault));
            drop(guard);
            assert!(lock.try_lock().is_ok());
            assert_eq!(state.state(), crate::park::RUNNING);
        }
        "host_fault_after_copy_is_fatal" => {
            mm::protect(BASE, PAGE, Prot::NONE).unwrap();
            assert!(m.read(BASE, &mut [0]).is_err());
            // SAFETY: deliberate machine fault in an isolated child; unlike
            // a Rust dereference, inline assembly imposes no valid-pointer
            // precondition. The production handler must terminate the child.
            unsafe { core::arch::asm!("mov al, byte ptr [rax]", in("rax") 0u64, lateout("al") _, options(nostack)) };
        }
        "host_operand_fault_is_fatal" => {
            let _active = ActiveGuard::enter(Active { guest: BASE, host: 0, len: 1, write: true }).unwrap();
            // SAFETY: deliberate faulting host operand, executed only in this
            // isolated child. The handler must NOT recover it as a guest fault.
            unsafe { minwine_guest_copy(BASE as *mut u8, core::ptr::null(), 1) };
        }
        "unguarded_copy_is_fatal" => {
            let mut byte = 0;
            // SAFETY: deliberate copy-site fault without active TLS, isolated
            // in a child. No invalid Rust reference is created.
            unsafe { minwine_guest_copy(&mut byte, (BASE + 2 * PAGE) as *const u8, 1) };
        }
        "another_threads_active_copy_cannot_recover" => {
            let mut byte = 0;
            let host = (&mut byte as *mut u8) as u64;
            let barrier = Arc::new(Barrier::new(2));
            let ready = barrier.clone();
            std::thread::spawn(move || {
                let _active =
                    ActiveGuard::enter(Active { guest: BASE + 2 * PAGE, host, len: 1, write: false }).unwrap();
                ready.wait();
                loop {
                    std::thread::park();
                }
            });
            barrier.wait();
            // SAFETY: deliberate unguarded copy fault in a different thread
            // from the active descriptor, isolated in the subprocess.
            unsafe { minwine_guest_copy(&mut byte, (BASE + 2 * PAGE) as *const u8, 1) };
        }
        "host_mapping_in_guest_hole_is_not_guest_storage" => {
            let lease = mm::owned(BASE, PAGE).unwrap();
            let (started, ready) = std::sync::mpsc::channel();
            let (done, ended) = std::sync::mpsc::channel();
            let job = std::thread::spawn(move || {
                started.send(()).unwrap();
                mm::unmap(BASE, PAGE).unwrap();
                done.send(()).unwrap();
            });
            ready.recv().unwrap();
            assert!(matches!(
                ended.recv_timeout(Duration::from_millis(20)),
                Err(std::sync::mpsc::RecvTimeoutError::Timeout)
            ));
            drop(lease);
            ended.recv_timeout(Duration::from_secs(2)).unwrap();
            job.join().unwrap();
            use rustix::mm::{MapFlags, ProtFlags};
            let (rw, flags) = (ProtFlags::READ | ProtFlags::WRITE, MapFlags::PRIVATE | MapFlags::FIXED_NOREPLACE);
            // SAFETY: a test-owned allocation simulates host reuse of the
            // hole. NOREPLACE cannot replace anything else. Do not register
            // it as guest storage; this is precisely the distinction tested.
            let p = unsafe { rustix::mm::mmap_anonymous(BASE as *mut _, PAGE as usize, rw, flags) }.unwrap();
            assert_eq!(p as u64, BASE);
            // SAFETY: the new writable host allocation belongs to this test.
            unsafe { p.cast::<u8>().write_volatile(0x5A) };
            assert_eq!(m.write(BASE, &[0]), Err(CopyError::Fault));
            assert_eq!(m.read(BASE, &mut [0]), Err(CopyError::Fault));
            assert!(mm::protect(BASE, PAGE, Prot::NONE).is_err());
            assert!(mm::decommit(BASE, PAGE).is_err());
            assert!(mm::unmap(BASE, PAGE).is_err());
            assert!(mm::SharedPage::new().unwrap().map_into_guest(BASE).is_err());
            // SAFETY: still our original allocation; safe guest APIs must
            // not have changed its contents or invalidated it.
            assert_eq!(unsafe { p.cast::<u8>().read_volatile() }, 0x5A);
            // SAFETY: only this test owns the allocation; it is no longer used.
            unsafe { rustix::mm::munmap(p, PAGE as usize) }.unwrap();
        }
        _ => panic!("unknown copy test: {case}"),
    }
}
