//! `qsort`, `bsearch` and `rand` without guest memory (D178).
//!
//! The DLLs give the element comparison and exchange as closures over guest
//! memory. Sorting is an in-place heapsort: no allocation, no recursion and
//! O(n log n) comparisons in every case. Like Microsoft's `qsort`, it is not
//! stable; the order of elements that compare equal is not promised
//! ("qsort", Microsoft Learn).

use core::cmp::Ordering;

fn sift(mut root: usize, end: usize, less: &mut dyn FnMut(usize, usize) -> bool, swap: &mut dyn FnMut(usize, usize)) {
    loop {
        let mut child = 2 * root + 1;
        if child >= end {
            return;
        }
        if child + 1 < end && less(child, child + 1) {
            child += 1;
        }
        if !less(root, child) {
            return;
        }
        swap(root, child);
        root = child;
    }
}

/// Sort `n` elements: `less(i, j)` says whether element `i` sorts before
/// element `j`, `swap(i, j)` exchanges them.
pub fn heapsort(n: usize, mut less: impl FnMut(usize, usize) -> bool, mut swap: impl FnMut(usize, usize)) {
    if n < 2 {
        return;
    }
    for start in (0..n / 2).rev() {
        sift(start, n, &mut less, &mut swap);
    }
    for end in (1..n).rev() {
        swap(0, end);
        sift(0, end, &mut less, &mut swap);
    }
}

/// Binary search over `n` sorted elements: `compare(i)` orders the key
/// against element `i`. Returns an index whose element compares equal, or
/// `None`. Which of several equal elements is found is not promised.
pub fn bsearch(n: usize, mut compare: impl FnMut(usize) -> Ordering) -> Option<usize> {
    let (mut lo, mut hi) = (0usize, n);
    while lo < hi {
        let mid = lo + (hi - lo) / 2;
        match compare(mid) {
            Ordering::Equal => return Some(mid),
            Ordering::Less => hi = mid,
            Ordering::Greater => lo = mid + 1,
        }
    }
    None
}

/// `rand`'s generator: the next state and the result in 0 to `RAND_MAX`
/// (0x7FFF), the linear congruential generator of Microsoft's C runtimes
/// (D178).
pub fn rand_step(state: u32) -> (u32, i32) {
    let next = state.wrapping_mul(214_013).wrapping_add(2_531_011);
    (next, ((next >> 16) & 0x7FFF) as i32)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sorted(mut v: [i32; 12]) -> [i32; 12] {
        let cell = core::cell::RefCell::new(&mut v);
        heapsort(12, |i, j| cell.borrow()[i] < cell.borrow()[j], |i, j| cell.borrow_mut().swap(i, j));
        v
    }

    #[test]
    fn heapsort_orders_every_shape() {
        assert_eq!(sorted([5, 3, 9, 1, 1, 0, -4, 12, 7, 7, 2, 8]), [-4, 0, 1, 1, 2, 3, 5, 7, 7, 8, 9, 12]);
        assert_eq!(sorted([0; 12]), [0; 12]);
        let up = core::array::from_fn(|i| i as i32);
        assert_eq!(sorted(up), up);
        let down = core::array::from_fn(|i| 11 - i as i32);
        assert_eq!(sorted(down), up);
        let mut none = [3];
        heapsort(0, |_, _| unreachable!(), |_, _| unreachable!());
        heapsort(1, |_, _| unreachable!(), |i, j| none.swap(i, j));
        assert_eq!(none, [3]);
    }

    #[test]
    fn bsearch_finds_and_misses() {
        let v = [1, 3, 5, 7, 9, 11];
        for (i, x) in v.iter().enumerate() {
            assert_eq!(bsearch(v.len(), |j| x.cmp(&v[j])), Some(i));
        }
        for x in [0, 2, 12] {
            assert_eq!(bsearch(v.len(), |j| x.cmp(&v[j])), None);
        }
        assert_eq!(bsearch(0, |_| unreachable!()), None);
    }

    #[test]
    fn rand_sequence_after_srand_1() {
        // The first values after srand(1), checked against the oracle's
        // output in crt_task19 (D178).
        let mut s = 1;
        let mut out = [0; 4];
        for o in &mut out {
            (s, *o) = rand_step(s);
        }
        assert_eq!(out, [41, 18467, 6334, 26500]);
    }
}
