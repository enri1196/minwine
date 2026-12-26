//! D104/D211: allocation failure calls the handler before reporting ENOMEM.

/// Retry after each failed attempt while the handler requests another attempt.
/// The caller sets errno only after this returns zero, so a recovering handler
/// does not observe a premature ENOMEM from this allocation.
pub fn retry(mut allocate: impl FnMut() -> u64, mut handler: impl FnMut() -> bool) -> u64 {
    loop {
        let block = allocate();
        if block != 0 || !handler() {
            return block;
        }
    }
}

/// `_HEAP_MAXREQ`: the largest request the heap functions take, as wide as
/// the DLL's own `size_t`. More is refused before the heap is asked: `ENOMEM`,
/// and the last error stays (native run 51923981536, `[sizes]`, `malloc`,
/// `realloc` and `calloc` of both runtimes). The new handler is not called for it
/// either (inferred: no attempt was made that it could help).
pub const HEAP_MAXREQ: u64 = usize::MAX as u64 & !0x1F;

/// `_recalloc`'s byte count (D865, Learn "_recalloc"): `count * size`, or
/// `None` (`ENOMEM`) when it overflows or exceeds [`HEAP_MAXREQ`].
pub fn array_bytes(count: u64, size: u64) -> Option<u64> {
    count.checked_mul(size).filter(|&n| n <= HEAP_MAXREQ)
}

/// The bytes `_recalloc` zeroes after resizing a block of `old` bytes to
/// `new`: `(offset, length)` of the grown part, `None` when it did not
/// grow.
pub fn grown(old: u64, new: u64) -> Option<(u64, u64)> {
    (new > old).then(|| (old, new - old))
}

/// `_expand`'s request (D865, Learn "_expand"): `None` (`ENOMEM`) above
/// [`HEAP_MAXREQ`]; 0 asks for one byte, as `malloc(0)` does (D104;
/// inferred for `_expand`).
pub fn expand_bytes(size: u64) -> Option<u64> {
    (size <= HEAP_MAXREQ).then_some(size.max(1))
}

/// Whether `count` elements of `size` bytes from the address `base` on lie in an
/// address space whose last address is `top` (D1329): what a sort or search
/// over a program's array checks before it computes an element's address.
pub fn addressable(base: u64, count: u64, size: u64, top: u64) -> bool {
    count.checked_mul(size).and_then(|n| base.checked_add(n)).is_some_and(|end| end <= top)
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::cell::Cell;

    #[test]
    fn recalloc_and_expand_sizes() {
        assert_eq!(array_bytes(4, 8), Some(32));
        assert_eq!(array_bytes(0, u64::MAX), Some(0));
        assert_eq!(array_bytes(u64::MAX, 2), None);
        assert_eq!(array_bytes(1, HEAP_MAXREQ), Some(HEAP_MAXREQ));
        assert_eq!(array_bytes(1, HEAP_MAXREQ + 1), None);
        assert_eq!(grown(16, 64), Some((16, 48)));
        assert_eq!(grown(64, 16), None);
        assert_eq!(grown(16, 16), None);
        assert_eq!(grown(0, 8), Some((0, 8)));
        assert_eq!(expand_bytes(0), Some(1));
        assert_eq!(expand_bytes(100), Some(100));
        assert_eq!(expand_bytes(HEAP_MAXREQ + 1), None);
    }

    #[test]
    fn addressable_refuses_what_wraps() {
        let x86 = u64::from(u32::MAX);
        assert!(addressable(0x1000, 4, 8, x86));
        assert!(addressable(0xffff_0000, 0xffff, 1, x86));
        assert!(!addressable(0xffff_0000, 0x10000, 1, x86));
        assert!(!addressable(0x1000, 1 << 31, 4, x86));
        assert!(!addressable(0x1000, 1 << 62, 4, u64::MAX));
        assert!(!addressable(u64::MAX, 1, 1, u64::MAX));
        assert!(addressable(0, 0, u64::MAX, x86));
    }

    #[test]
    fn handler_runs_between_failure_and_successful_retry() {
        let step = Cell::new(0);
        assert_eq!(
            retry(
                || {
                    let n = step.get();
                    step.set(n + 1);
                    match n {
                        0 => 0,
                        2 => 42,
                        _ => panic!("allocation before handler"),
                    }
                },
                || {
                    assert_eq!(step.get(), 1);
                    step.set(2);
                    true
                }
            ),
            42
        );
        assert_eq!(step.get(), 3);
    }

    #[test]
    fn success_skips_handler_and_rejection_stops_retrying() {
        assert_eq!(retry(|| 42, || panic!("handler after success")), 42);
        let attempts = Cell::new(0);
        assert_eq!(
            retry(
                || {
                    attempts.set(attempts.get() + 1);
                    0
                },
                || false
            ),
            0
        );
        assert_eq!(attempts.get(), 1);
    }
}
