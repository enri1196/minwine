//! The BSTR block both combase (error objects' strings) and oleaut32
//! allocate and free (D321, run r5): a process-heap block, 16-aligned,
//! whose first 8 bytes hold padding and the byte length; the BSTR points
//! past them (8 mod 16), and the string is followed by a NUL unit.

/// From the block to the string.
pub const HEADER: u64 = 8;

/// The block's size for `bytes` bytes of string, rounded to 16; `None` if
/// it does not fit in 32 bits (run r5: those sizes are refused).
pub fn block_size(bytes: u64) -> Option<u64> {
    // Windows' bound: the length word, the string and the NUL, rounded up
    // to 16, within 32 bits.
    let need = bytes.checked_add(4 + 2)?.checked_add(15)? & !15;
    (need <= u64::from(u32::MAX)).then_some(bytes + HEADER + 2)
}
