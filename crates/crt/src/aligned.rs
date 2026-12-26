//! Checked layout arithmetic for UCRT's original aligned allocator (D181).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Invalid,
    Overflow,
}
pub const HEADER: u64 = 32;
/// The heap block for `size` bytes; none is too small for one (native run
/// 51923981536, `[aligned]`: size 0 gives a block), and an offset is inside it.
pub fn allocation(size: u64, alignment: u64, offset: u64) -> Result<u64, Error> {
    if !alignment.is_power_of_two() || (offset != 0 && offset >= size) {
        return Err(Error::Invalid);
    }
    size.checked_add(HEADER)
        .and_then(|n| n.checked_add(alignment - 1))
        .filter(|n| *n <= isize::MAX as u64)
        .ok_or(Error::Overflow)
}
pub fn address(base: u64, alignment: u64, offset: u64) -> Option<u64> {
    base.checked_add(HEADER)?.checked_add(offset)?.checked_add(alignment - 1).map(|p| (p & !(alignment - 1)) - offset)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn layouts_cover_payload_and_offset_for_every_base_residue() {
        for align in [1, 2, 4, 8, 16, 64, 4096] {
            for base in 0..align {
                for offset in [0, 1, 17, 99] {
                    let total = allocation(100, align, offset).unwrap();
                    let p = address(base, align, offset).unwrap();
                    assert_eq!((p + offset) % align, 0);
                    assert!(p >= base + HEADER && p + 100 <= base + total);
                }
            }
        }
    }
    #[test]
    fn invalid_and_overflow_are_distinct() {
        assert_eq!(allocation(0, 16, 0), Ok(HEADER + 15));
        assert_eq!(allocation(0, 16, 1), Err(Error::Invalid));
        assert_eq!(allocation(10, 3, 0), Err(Error::Invalid));
        assert_eq!(allocation(10, 16, 10), Err(Error::Invalid));
        assert_eq!(allocation(u64::MAX, 16, 0), Err(Error::Overflow));
        assert_eq!(allocation(16, 1 << 63, 0), Err(Error::Overflow));
        assert_eq!(address(u64::MAX, 16, 0), None);
    }
}
