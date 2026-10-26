//! Exercise the safe adapter with real mappings in a bounded subprocess.
use guest_mem::{DirectMemory, GuestMemory, GuestMemoryExt, MemError};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

#[test]
fn direct_memory_child() {
    if std::env::var_os("MINWINE_DIRECT_TEST").is_none() {
        return;
    }
    use nt_types::layout::{GUEST_END, GUEST_START};
    sys::mm::claim_guest_range(GUEST_START, GUEST_END).unwrap();
    let m = DirectMemory::new().unwrap();
    let addr = 0x2400_0000_0000;
    let _alt = sys::signals::install_fault_handlers().unwrap();
    sys::mm::map_fixed_noreplace(addr, 0x1000, sys::mm::Prot::RW).unwrap();
    m.write_u64(addr + 1, 0x0123_4567_89AB_CDEF).unwrap();
    assert_eq!(m.read_u64(addr + 1).unwrap(), 0x0123_4567_89AB_CDEF);
    assert_eq!(m.read(u64::MAX, &mut []), Ok(()));
    assert_eq!(m.write(u64::MAX, &[]), Ok(()));
    assert_eq!(m.write(u64::MAX, &[0; 2]), Err(MemError::Overflow));
    sys::mm::protect(addr, 0x1000, sys::mm::Prot::R).unwrap();
    let fault = MemError::Fault { addr, len: 1 };
    assert_eq!(m.write(addr, &[0]), Err(fault));
    assert_eq!(nt_types::NtStatus::from(fault), nt_types::NtStatus::ACCESS_VIOLATION);
    sys::mm::unmap(addr, 0x1000).unwrap();
    assert_eq!(m.read(addr, &mut [0]), Err(fault));
    assert_eq!(m.read(0, &mut [0]), Err(MemError::Fault { addr: 0, len: 1 }));
}

#[test]
fn direct_memory_contract() {
    let mut child = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "direct_memory_child", "--nocapture"])
        .env("MINWINE_DIRECT_TEST", "1")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let start = Instant::now();
    loop {
        if let Some(status) = child.try_wait().unwrap() {
            let output = child.wait_with_output().unwrap();
            assert!(status.success(), "{output:?}");
            break;
        }
        if start.elapsed() > Duration::from_secs(10) {
            child.kill().unwrap();
            let output = child.wait_with_output().unwrap();
            panic!("direct-memory test timed out: {output:?}");
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}
