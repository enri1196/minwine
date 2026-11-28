//! The `DROPFILES` block an `HDROP` holds (D435), for `DragQueryFileW` and
//! `DragQueryPoint`.
//!
//! The block is the 20-byte header (`pFiles`, `pt`, `fNC`, `fWide`) and,
//! at `pFiles`, the file names, each NUL-terminated, the list ended by an
//! empty name. `fWide` says whether the names are UTF-16 or ANSI bytes.

/// The header's fields' offsets and its size.
pub const P_FILES: usize = 0;
pub const PT_X: usize = 4;
pub const PT_Y: usize = 8;
pub const F_NC: usize = 12;
pub const F_WIDE: usize = 16;
pub const HEADER: usize = 20;

/// The names of a list whose unit at index `i` (from `pFiles`, in the
/// list's own unit) is `at(i)`, zero past the block: `f(index, start,
/// length)` for each, until it returns false. Returns how many there are
/// (up to the stop).
pub fn each(at: impl Fn(usize) -> u16, mut f: impl FnMut(u32, usize, usize) -> bool) -> u32 {
    let mut i = 0;
    let mut n = 0u32;
    loop {
        let start = i;
        while at(i) != 0 {
            i += 1;
        }
        if i == start {
            return n;
        }
        if !f(n, start, i - start) {
            return n + 1;
        }
        n += 1;
        i += 1;
    }
}

/// How many names the list holds.
pub fn count(at: impl Fn(usize) -> u16) -> u32 {
    each(at, |_, _, _| true)
}

/// Name `index`'s start and length in units, if the list has it.
pub fn name(at: impl Fn(usize) -> u16, index: u32) -> Option<(usize, usize)> {
    let mut found = None;
    each(at, |k, start, len| {
        if k == index {
            found = Some((start, len));
            false
        } else {
            true
        }
    });
    found
}

/// What `DragQueryFileW` returns and copies for a name of `len` units into a
/// buffer of `cch` units: the units copied before the NUL (`cch` - 1 at
/// most, Learn: "the count of the characters copied to the buffer, not
/// including the terminating null character"); none for an empty buffer.
pub fn copied(len: usize, cch: u32) -> usize {
    len.min((cch as usize).saturating_sub(1))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(units: &[u16]) -> impl Fn(usize) -> u16 + '_ {
        move |i| units.get(i).copied().unwrap_or(0)
    }

    #[test]
    fn names_and_counts() {
        let l = [b'a' as u16, 0, b'b' as u16, b'c' as u16, 0, 0];
        assert_eq!(count(list(&l)), 2);
        assert_eq!(name(list(&l), 0), Some((0, 1)));
        assert_eq!(name(list(&l), 1), Some((2, 2)));
        assert_eq!(name(list(&l), 2), None);
        assert_eq!(count(list(&[0, 0])), 0, "an empty list");
        // A list cut short by the end of the block ends there.
        assert_eq!(count(list(&[b'x' as u16])), 1);
    }

    #[test]
    fn copies_leave_room_for_the_nul() {
        assert_eq!(copied(5, 10), 5);
        assert_eq!(copied(5, 6), 5);
        assert_eq!(copied(5, 5), 4);
        assert_eq!(copied(5, 1), 0);
        assert_eq!(copied(5, 0), 0);
    }
}
