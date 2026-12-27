//! The BSTR block both combase (error objects' strings) and oleaut32
//! allocate and free (D321, run r5): a process-heap block, 16-aligned,
//! whose first 8 bytes are a [`Header`]; the BSTR points past them (8 mod
//! 16), and the string is followed by a NUL unit. An odd count of bytes is filled
//! up to a whole unit before that, which the count does not say (native run D6,
//! 52162518846): who reads units up to the NUL stays in the block.

use core::mem::{offset_of, size_of};

/// The 8 bytes before a BSTR's string (D321, D693): 4 bytes that keep the
/// string at 8 mod 16, then its length in bytes, which programs read as
/// `((DWORD *)bstr)[-1]` (run r5 `bstr-alloc ... prefix=10 align=8`).
/// Written by oleaut32 `bstr.rs` `make` and combase `errorinfo.rs`
/// `bstr_of`; read by oleaut32 (`SysStringLen`, `SysStringByteLen`) and
/// the program.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Header {
    /// Not written: whatever the heap block holds there.
    pub _pad0: u32,
    /// The string's length in bytes, the NUL not counted.
    pub byte_len: u32,
}

const _: () = {
    assert!(size_of::<Header>() == 8);
    assert!(offset_of!(Header, byte_len) == 4);
};

/// From the block to the string.
pub const HEADER: u64 = size_of::<Header>() as u64;

/// The block's size for `bytes` bytes of string, rounded to 16; `None` if
/// it does not fit in 32 bits (run r5: those sizes are refused).
pub fn block_size(bytes: u64) -> Option<u64> {
    // Windows' bound: the length word, the string and the NUL, rounded up
    // to 16, within 32 bits.
    let need = bytes.checked_add(4 + 2)?.checked_add(15)? & !15;
    (need <= u64::from(u32::MAX)).then_some(HEADER + bytes.next_multiple_of(2) + 2)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_block_holds_whole_units_and_the_nul() {
        for (bytes, size) in [(0, 10), (1, 12), (2, 12), (3, 14), (6, 16)] {
            assert_eq!(block_size(bytes), Some(size), "{bytes}");
        }
        assert_eq!(block_size(u64::from(u32::MAX) - 1), None);
        assert_eq!(block_size(u64::MAX), None);
    }
}
