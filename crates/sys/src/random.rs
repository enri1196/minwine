//! Random bytes from the host kernel (M9 Task 35, D571, D575): `getrandom(2)`
//! with flags 0, the urandom source, which blocks only until the kernel's
//! generator is first initialized. There is no fallback: no `/dev/urandom`,
//! no generator of our own, no `GRND_RANDOM`, `GRND_NONBLOCK` or
//! `GRND_INSECURE`. A host that refuses the call (a seccomp filter) gets its
//! error back.

use std::io;

/// The most one `getrandom` call returns (getrandom(2): 33554431 bytes).
pub const MAX_PER_CALL: usize = 33_554_431;

/// Fill `buf` with random bytes: one or more `getrandom` calls of at most
/// [`MAX_PER_CALL`] bytes, partial returns continued, `EINTR` retried, any
/// other error returned (the bytes already written are then unspecified).
pub fn fill(buf: &mut [u8]) -> io::Result<()> {
    fill_with(buf, getrandom)
}

/// One `getrandom(buf, len, 0)` call: the bytes it wrote.
fn getrandom(buf: &mut [u8]) -> io::Result<usize> {
    // SAFETY: the kernel writes at most `buf.len()` bytes to `buf`, which is
    // valid for writes for that length; flags 0 asks for nothing else.
    let r = unsafe { libc::syscall(libc::SYS_getrandom, buf.as_mut_ptr(), buf.len(), 0u32) };
    if r < 0 { Err(io::Error::last_os_error()) } else { Ok(r as usize) }
}

/// [`fill`]'s loop over the raw call `raw`, which tests replace.
fn fill_with(buf: &mut [u8], mut raw: impl FnMut(&mut [u8]) -> io::Result<usize>) -> io::Result<()> {
    let mut done = 0;
    while done < buf.len() {
        let end = buf.len().min(done + MAX_PER_CALL);
        match raw(&mut buf[done..end]) {
            // getrandom never returns 0 for a nonempty request; a source that
            // does would loop forever.
            Ok(0) => return Err(io::Error::from(io::ErrorKind::UnexpectedEof)),
            Ok(n) => done += n.min(end - done),
            Err(e) if e.raw_os_error() == Some(libc::EINTR) => {}
            Err(e) => return Err(e),
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn partial_returns_continue_where_they_stopped() {
        let mut buf = [0u8; 10];
        let mut asked = Vec::new();
        let mut next = 1u8;
        fill_with(&mut buf, |b| {
            asked.push(b.len());
            let n = b.len().min(3);
            for x in &mut b[..n] {
                *x = next;
                next += 1;
            }
            Ok(n)
        })
        .unwrap();
        assert_eq!(buf, [1, 2, 3, 4, 5, 6, 7, 8, 9, 10]);
        assert_eq!(asked, vec![10, 7, 4, 1]);
    }

    #[test]
    fn eintr_is_retried_and_other_errors_are_returned() {
        let mut buf = [0u8; 8];
        let mut calls = 0;
        fill_with(&mut buf, |b| {
            calls += 1;
            if calls < 3 {
                return Err(io::Error::from_raw_os_error(libc::EINTR));
            }
            b.fill(7);
            Ok(b.len())
        })
        .unwrap();
        assert_eq!((calls, buf), (3, [7; 8]));
        for errno in [libc::ENOSYS, libc::EPERM, libc::EFAULT, libc::EAGAIN] {
            let e = fill_with(&mut buf, |_| Err(io::Error::from_raw_os_error(errno))).unwrap_err();
            assert_eq!(e.raw_os_error(), Some(errno));
        }
        // An error after a partial fill is still an error.
        let mut first = true;
        let e = fill_with(&mut buf, |b| {
            if std::mem::take(&mut first) { Ok(b.len() / 2) } else { Err(io::Error::from_raw_os_error(libc::EIO)) }
        })
        .unwrap_err();
        assert_eq!(e.raw_os_error(), Some(libc::EIO));
    }

    #[test]
    fn a_zero_return_is_an_error_not_a_loop() {
        let mut buf = [0u8; 4];
        let e = fill_with(&mut buf, |_| Ok(0)).unwrap_err();
        assert_eq!(e.kind(), io::ErrorKind::UnexpectedEof);
        // An empty buffer makes no call at all.
        fill_with(&mut [], |_| panic!("no call for an empty buffer")).unwrap();
    }

    #[test]
    fn no_call_asks_for_more_than_getrandom_returns() {
        // A source that never writes: only the requested lengths matter.
        let mut buf = vec![0u8; 2 * MAX_PER_CALL + 5];
        let mut asked = Vec::new();
        fill_with(&mut buf, |b| {
            asked.push(b.len());
            Ok(b.len())
        })
        .unwrap();
        assert_eq!(asked, vec![MAX_PER_CALL, MAX_PER_CALL, 5]);
    }

    #[test]
    fn the_kernel_fills_more_than_one_call_and_two_fills_differ() {
        // 64 MiB: more than one getrandom call. Only "not all zero" and
        // "different" are checked; no statistical test is a proof of quality.
        let mut a = vec![0u8; 64 << 20];
        let mut b = vec![0u8; 64 << 20];
        fill(&mut a).unwrap();
        fill(&mut b).unwrap();
        assert!(a.iter().any(|&x| x != 0));
        assert!(a[a.len() - 64..].iter().any(|&x| x != 0), "the tail is written too");
        assert_ne!(a, b);
        let (mut s1, mut s2) = ([0u8; 32], [0u8; 32]);
        fill(&mut s1).unwrap();
        fill(&mut s2).unwrap();
        assert_ne!(s1, s2);
        fill(&mut []).unwrap();
    }
}
