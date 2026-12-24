//! The messages of an `RT_MESSAGETABLE` resource, for `RtlFindMessage`
//! (D181, D1115): a `MESSAGE_RESOURCE_DATA` of blocks of consecutive IDs,
//! each with its entries one after the other.

use core::mem::offset_of;

use pe_core::image::{MessageResourceBlock, MessageResourceData, MessageResourceEntry};

/// `MESSAGE_RESOURCE_UNICODE`: the entry's text is UTF-16, not ANSI.
pub const UNICODE: u16 = 1;

const HEADER: usize = offset_of!(MessageResourceData, blocks);
/// An entry's `Length` and `Flags`.
pub const ENTRY_HEADER: usize = offset_of!(MessageResourceEntry, text);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// The table contradicts itself or its size.
    Malformed,
    /// No block has the ID.
    NotFound,
}

fn u32_at(d: &[u8], at: usize) -> Result<u32, Error> {
    let b = d.get(at..).and_then(|d| d.first_chunk()).ok_or(Error::Malformed)?;
    Ok(u32::from_le_bytes(*b))
}

/// The offset in `table` of message `id`'s entry, whose `Length` fits the
/// table.
pub fn find(table: &[u8], id: u32) -> Result<usize, Error> {
    let count = u32_at(table, offset_of!(MessageResourceData, number_of_blocks))? as usize;
    let blocks = &table[HEADER..];
    if count > blocks.len() / size_of::<MessageResourceBlock>() {
        return Err(Error::Malformed);
    }
    for block in blocks.as_chunks::<{ size_of::<MessageResourceBlock>() }>().0.iter().take(count) {
        let field = |at| u32_at(block, at);
        let (low, high) =
            (field(offset_of!(MessageResourceBlock, low_id))?, field(offset_of!(MessageResourceBlock, high_id))?);
        if high < low {
            return Err(Error::Malformed);
        }
        if !(low..=high).contains(&id) {
            continue;
        }
        let mut at = field(offset_of!(MessageResourceBlock, offset_to_entries))? as usize;
        // An entry takes at least its header, so a false range ends here too.
        for current in low..=id {
            let rest = table.get(at..).filter(|r| r.len() >= ENTRY_HEADER).ok_or(Error::Malformed)?;
            let length = usize::from(u16::from_le_bytes([rest[0], rest[1]]));
            if !(ENTRY_HEADER..=rest.len()).contains(&length) {
                return Err(Error::Malformed);
            }
            if current == id {
                return Ok(at);
            }
            at += length;
        }
    }
    Err(Error::NotFound)
}

#[cfg(test)]
mod tests {
    extern crate std;

    use std::vec::Vec;

    use super::*;

    /// Blocks 1..=2 and 0x4000_0005 with the texts "one", "two" and "five".
    fn table() -> Vec<u8> {
        let mut t = Vec::new();
        for v in [2u32, 1, 2, 28, 0x4000_0005, 0x4000_0005, 44] {
            t.extend(v.to_le_bytes());
        }
        for text in ["one\0", "two\0", "five"] {
            t.extend(8u16.to_le_bytes());
            t.extend(0u16.to_le_bytes());
            t.extend(text.bytes());
        }
        t
    }

    #[test]
    fn messages_are_found_by_id() {
        let t = table();
        assert_eq!([1, 2, 0x4000_0005].map(|id| find(&t, id)), [Ok(28), Ok(36), Ok(44)]);
        assert_eq!([0, 3, 5].map(|id| find(&t, id)), [Err(Error::NotFound); 3]);
        assert_eq!(find(&[0; 4], 1), Err(Error::NotFound), "no blocks");
    }

    #[test]
    fn a_malformed_table_is_an_error() {
        let good = table();
        let with = |at: usize, v: u32| {
            let mut t = good.clone();
            t[at..at + 4].copy_from_slice(&v.to_le_bytes());
            t
        };
        assert_eq!(find(&[], 1), Err(Error::Malformed));
        assert_eq!(find(&with(0, u32::MAX), 1), Err(Error::Malformed), "more blocks than the table holds");
        assert_eq!(find(&with(8, 0), 1), Err(Error::Malformed), "a block that ends before it starts");
        assert_eq!(find(&with(12, u32::MAX), 1), Err(Error::Malformed), "entries outside the table");
        assert_eq!(find(&with(28, 3), 1), Err(Error::Malformed), "an entry shorter than its header");
        assert_eq!(find(&with(36, 100), 2), Err(Error::Malformed), "an entry longer than the table");
        assert_eq!(find(&with(8, u32::MAX), u32::MAX - 1), Err(Error::Malformed), "a range without its entries");
        for n in 0..good.len() {
            for id in [1, 2, 0x4000_0005] {
                let _ = find(&good[..n], id);
            }
        }
    }
}
