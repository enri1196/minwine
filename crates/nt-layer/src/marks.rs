//! The handles of the menu, cursor, accelerator and input context tables:
//! a mark, the slot's generation and its index plus 1.
//!
//! In a 64-bit process the mark is two letters in bits 48 to 63. A WoW64
//! process keeps a handle's low 32 bits only and sign-extends it when it
//! hands it back (D1109), so there the mark is a digit in bits 28 to 30:
//! the handle is below bit 31, and zero- and sign-extension agree. GDI
//! handles and HWNDs are below it in every process.

/// A table's two marks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Mark {
    /// Bits 48 to 63 of a 64-bit process's handles.
    pub wide: u16,
    /// Bits 28 to 30 of a WoW64 process's: 1 to 7.
    pub narrow: u8,
}

/// The generation bits of a WoW64 process's handle.
const NARROW_GENERATION: u32 = 0xFFF;

impl Mark {
    /// The handle of slot `i` (below 65535) with `generation`.
    pub fn handle(self, wow64: bool, i: usize, generation: u32) -> u64 {
        let low = (i + 1) as u64;
        if wow64 {
            (u64::from(self.narrow) << 28) | (u64::from(generation & NARROW_GENERATION) << 16) | low
        } else {
            (u64::from(self.wide) << 48) | (u64::from(generation) << 16) | low
        }
    }

    /// The slot `h` names, if it carries the mark; the caller compares `h`
    /// with the slot's [`Mark::handle`].
    pub fn slot(self, wow64: bool, h: u64) -> Option<usize> {
        let marked = if wow64 { h >> 28 == u64::from(self.narrow) } else { h >> 48 == u64::from(self.wide) };
        (marked && h & 0xFFFF != 0).then(|| (h & 0xFFFF) as usize - 1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const M: Mark = Mark { wide: 0x4D4E, narrow: 1 };

    #[test]
    fn a_wide_handle_has_its_letters_on_top() {
        let h = M.handle(false, 4, 0x1_2345);
        assert_eq!(h, 0x4D4E_0001_2345_0005);
        assert_eq!(M.slot(false, h), Some(4));
        assert_eq!(M.slot(true, h), None);
        assert_eq!(M.slot(false, 0x4D4E_0000_0001_0000), None, "no index");
    }

    #[test]
    fn a_wow64_handle_survives_32_bits_either_way() {
        for generation in [1, 0xFFF, 0x1000, u32::MAX] {
            let h = M.handle(true, 65534, generation);
            assert_eq!(u64::from(h as u32), h, "zero-extended");
            assert_eq!(h as u32 as i32 as i64 as u64, h, "sign-extended");
            assert_eq!(M.slot(true, h), Some(65534));
        }
        assert_eq!(M.slot(true, 0x2001_0001), None, "another table's");
        assert_eq!(M.slot(true, 5), None, "a control's id");
    }
}
