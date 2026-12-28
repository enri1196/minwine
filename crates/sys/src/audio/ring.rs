//! One stream's sample queue: a byte ring between the guest's side, under
//! the stream's lock, and PipeWire's realtime data thread, which takes no
//! lock (D1420).

use std::cell::UnsafeCell;
use std::sync::atomic::{AtomicU64, Ordering};

/// A single-producer, single-consumer byte ring. `read` and `write` only
/// grow; `write - read` bytes are queued.
pub(super) struct Ring {
    buf: Box<[UnsafeCell<u8>]>,
    read: AtomicU64,
    write: AtomicU64,
}

// SAFETY: the bytes between `read` and `write` belong to the consumer and the
// rest to the producer; the release stores below hand them over, and the
// methods that touch them require one thread at a time on each side.
unsafe impl Sync for Ring {}

impl std::fmt::Debug for Ring {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Ring").field("len", &self.buf.len()).field("queued", &self.queued()).finish()
    }
}

impl Ring {
    /// A ring of `len` bytes, `None` when there is no memory for it.
    pub fn new(len: usize) -> Option<Self> {
        let mut buf = Vec::new();
        buf.try_reserve_exact(len).ok()?;
        buf.resize_with(len, || UnsafeCell::new(0));
        Some(Self { buf: buf.into_boxed_slice(), read: AtomicU64::new(0), write: AtomicU64::new(0) })
    }

    /// The bytes queued.
    pub fn queued(&self) -> usize {
        // `read` first: it never passes the `write` loaded after it.
        let read = self.read.load(Ordering::Acquire);
        (self.write.load(Ordering::Acquire) - read) as usize
    }

    /// The part of the buffer from position `at`, `len` bytes, in the two
    /// pieces the wrap makes: offset and length of the first, length of the
    /// second (at offset 0).
    fn pieces(&self, at: u64, len: usize) -> (usize, usize, usize) {
        let start = (at % self.buf.len() as u64) as usize;
        let first = len.min(self.buf.len() - start);
        (start, first, len - first)
    }

    /// Queue as much of `bytes` as fits: the bytes queued.
    ///
    /// # Safety
    /// No other call of `push` or `clear` runs at the same time.
    pub unsafe fn push(&self, bytes: &[u8]) -> usize {
        if self.buf.is_empty() {
            return 0;
        }
        let write = self.write.load(Ordering::Relaxed);
        let queued = (write - self.read.load(Ordering::Acquire)) as usize;
        let n = bytes.len().min(self.buf.len() - queued);
        let (start, first, second) = self.pieces(write, n);
        let base = UnsafeCell::raw_get(self.buf.as_ptr());
        // SAFETY: `start < buf.len()`.
        let to = unsafe { base.add(start) };
        // SAFETY: `start + first` is within the buffer; the free part is the
        // producer's alone, and `bytes` is not part of it.
        unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), to, first) };
        // SAFETY: `second <= start`, the free part's wrapped rest.
        unsafe { std::ptr::copy_nonoverlapping(bytes[first..].as_ptr(), base, second) };
        self.write.store(write + n as u64, Ordering::Release);
        n
    }

    /// Take up to `out.len()` bytes: the bytes taken.
    ///
    /// # Safety
    /// No other call of `pop` or `clear` runs at the same time.
    pub unsafe fn pop(&self, out: &mut [u8]) -> usize {
        if self.buf.is_empty() {
            return 0;
        }
        let read = self.read.load(Ordering::Relaxed);
        let queued = (self.write.load(Ordering::Acquire) - read) as usize;
        let n = out.len().min(queued);
        let (start, first, second) = self.pieces(read, n);
        let base = UnsafeCell::raw_get(self.buf.as_ptr());
        // SAFETY: `start < buf.len()`.
        let from = unsafe { base.add(start) };
        // SAFETY: `start + first` is within the buffer; the queued part is
        // the consumer's alone, and `out` is not part of it.
        unsafe { std::ptr::copy_nonoverlapping(from, out.as_mut_ptr(), first) };
        // SAFETY: the queued part's wrapped rest, `second` bytes from 0.
        unsafe { std::ptr::copy_nonoverlapping(base, out[first..].as_mut_ptr(), second) };
        self.read.store(read + n as u64, Ordering::Release);
        n
    }

    /// Drop everything queued.
    ///
    /// # Safety
    /// No other call of `push`, `pop` or `clear` runs at the same time.
    pub unsafe fn clear(&self) {
        self.read.store(self.write.load(Ordering::Acquire), Ordering::Release);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bytes_come_out_in_order_across_the_wrap() {
        let r = Ring::new(10).unwrap();
        let (mut next, mut want) = (0u8, 0u8);
        for step in [7usize, 3, 9, 10, 1, 6] {
            let bytes: Vec<u8> = (0..step as u8).map(|i| next.wrapping_add(i)).collect();
            // SAFETY: one thread.
            assert_eq!(unsafe { r.push(&bytes) }, step);
            next = next.wrapping_add(step as u8);
            assert_eq!(r.queued(), step);
            let mut out = [0u8; 12];
            // SAFETY: one thread.
            assert_eq!(unsafe { r.pop(&mut out) }, step, "no more than is queued");
            for b in &out[..step] {
                assert_eq!(*b, want);
                want = want.wrapping_add(1);
            }
        }
    }

    #[test]
    fn a_full_ring_takes_no_more_and_a_cleared_one_is_empty() {
        let r = Ring::new(8).unwrap();
        // SAFETY: one thread.
        assert_eq!(unsafe { r.push(&[1; 6]) }, 6);
        // SAFETY: one thread.
        assert_eq!(unsafe { r.push(&[2; 6]) }, 2);
        // SAFETY: one thread.
        unsafe { r.clear() };
        assert_eq!(r.queued(), 0);
        // SAFETY: one thread.
        assert_eq!(unsafe { r.push(&[3; 8]) }, 8);
        let mut out = [0; 8];
        // SAFETY: one thread.
        assert_eq!(unsafe { r.pop(&mut out) }, 8);
        assert_eq!(out, [3; 8]);
        let none = Ring::new(0).unwrap();
        // SAFETY: one thread.
        assert_eq!(unsafe { none.push(&[1]) }, 0);
    }

    #[test]
    fn two_threads_lose_nothing() {
        const N: usize = 200_000;
        let r = Ring::new(997).unwrap();
        std::thread::scope(|s| {
            s.spawn(|| {
                let bytes: Vec<u8> = (0..N).map(|i| (i % 251) as u8).collect();
                let mut at = 0;
                while at < N {
                    let end = (at + 300).min(N);
                    // SAFETY: the only producer.
                    at += unsafe { r.push(&bytes[at..end]) };
                    std::hint::spin_loop();
                }
            });
            let (mut at, mut out) = (0, [0u8; 480]);
            while at < N {
                // SAFETY: the only consumer.
                let n = unsafe { r.pop(&mut out) };
                for (i, b) in out[..n].iter().enumerate() {
                    assert_eq!(*b, ((at + i) % 251) as u8);
                }
                at += n;
                std::hint::spin_loop();
            }
        });
    }
}
