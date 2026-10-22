//! Safe wrappers over `process_vm_readv(2)` and `process_vm_writev(2)`.
//!
//! The kernel validates the remote range and reports faults as `EFAULT`
//! instead of delivering a signal, so a bad guest pointer can never crash the
//! host. The local buffer is always a Rust slice, so the local side is valid
//! by construction.
//!
//! Declared directly against glibc rather than through `libc`/`rustix` to
//! keep the host dependency set minimal (see `docs/decisions.md`).

use std::io;

#[repr(C)]
struct IoVec {
    base: *mut core::ffi::c_void,
    len: usize,
}

unsafe extern "C" {
    fn process_vm_readv(
        pid: i32,
        local_iov: *const IoVec,
        liovcnt: u64,
        remote_iov: *const IoVec,
        riovcnt: u64,
        flags: u64,
    ) -> isize;

    fn process_vm_writev(
        pid: i32,
        local_iov: *const IoVec,
        liovcnt: u64,
        remote_iov: *const IoVec,
        riovcnt: u64,
        flags: u64,
    ) -> isize;
}

fn check_remote(addr: u64, len: usize) -> io::Result<()> {
    if addr.checked_add(len as u64).is_none() || len > isize::MAX as usize {
        return Err(io::Error::from_raw_os_error(14 /* EFAULT */));
    }
    Ok(())
}

fn pid_i32(pid: u32) -> io::Result<i32> {
    i32::try_from(pid).map_err(|_| io::Error::from_raw_os_error(3 /* ESRCH */))
}

/// Read `buf.len()` bytes at `addr` in process `pid`.
///
/// Returns the number of bytes actually read. A short count means the range
/// crossed into unmapped or unreadable memory.
pub fn read(pid: u32, addr: u64, buf: &mut [u8]) -> io::Result<usize> {
    if buf.is_empty() {
        return Ok(0);
    }
    check_remote(addr, buf.len())?;
    let local = IoVec { base: buf.as_mut_ptr().cast(), len: buf.len() };
    let remote = IoVec { base: addr as *mut _, len: buf.len() };
    // SAFETY: `local` describes `buf`, which is valid for writes of
    // `buf.len()` bytes for the duration of the call. The remote range is
    // validated by the kernel, which returns EFAULT instead of faulting.
    let n = unsafe { process_vm_readv(pid_i32(pid)?, &local, 1, &remote, 1, 0) };
    if n < 0 { Err(io::Error::last_os_error()) } else { Ok(n as usize) }
}

/// Write `data` at `addr` in process `pid`. Returns the number of bytes
/// written; a short count means the range hit unmapped or read-only memory.
pub fn write(pid: u32, addr: u64, data: &[u8]) -> io::Result<usize> {
    if data.is_empty() {
        return Ok(0);
    }
    check_remote(addr, data.len())?;
    let local = IoVec { base: data.as_ptr() as *mut _, len: data.len() };
    let remote = IoVec { base: addr as *mut _, len: data.len() };
    // SAFETY: `local` describes `data`, which is valid for reads of
    // `data.len()` bytes; the kernel only reads from the local iovec in
    // process_vm_writev. The remote range is validated by the kernel.
    let n = unsafe { process_vm_writev(pid_i32(pid)?, &local, 1, &remote, 1, 0) };
    if n < 0 { Err(io::Error::last_os_error()) } else { Ok(n as usize) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn read_and_write_own_memory() {
        let src = [1u8, 2, 3, 4, 5];
        let mut dst = [0u8; 5];
        let n = read(std::process::id(), src.as_ptr() as u64, &mut dst).unwrap();
        assert_eq!(n, 5);
        assert_eq!(dst, [1, 2, 3, 4, 5]);

        let mut target = [0u8; 3];
        let n = write(std::process::id(), target.as_mut_ptr() as u64, &[9, 8, 7]).unwrap();
        assert_eq!(n, 3);
        assert_eq!(target, [9, 8, 7]);
    }

    #[test]
    fn unmapped_address_is_an_error_not_a_crash() {
        let mut dst = [0u8; 8];
        let err = read(std::process::id(), 0x10, &mut dst).unwrap_err();
        assert_eq!(err.raw_os_error(), Some(14));
    }

    #[test]
    fn wrapping_range_is_rejected() {
        let mut dst = [0u8; 8];
        assert!(read(std::process::id(), u64::MAX - 2, &mut dst).is_err());
    }
}
