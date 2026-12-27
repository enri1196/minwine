//! Item ID lists (`ITEMIDLIST`): `SHITEMID`s one after another, each with its
//! size in front, ended by a size of 0 (M11, D1324).

/// The bytes of a list with its terminator, where `word` reads the 16 bits at a
/// byte offset; `None` when it does not end within `room` bytes.
pub fn size(room: usize, word: impl Fn(usize) -> u16) -> Option<usize> {
    let mut at = 0;
    while at + 2 <= room {
        match word(at) {
            0 => return Some(at + 2),
            // An item has at least its own size.
            1 => return None,
            n => at += usize::from(n),
        }
    }
    None
}

#[cfg(test)]
mod tests {
    fn size(bytes: &[u8]) -> Option<usize> {
        super::size(bytes.len(), |i| u16::from_le_bytes([bytes[i], bytes[i + 1]]))
    }

    #[test]
    fn sizes_of_lists() {
        assert_eq!(size(&[0, 0]), Some(2));
        assert_eq!(size(&[3, 0, 9, 2, 0, 0, 0, 7]), Some(7));
        // Cut before the terminator, inside it, in an item and nowhere at all.
        assert_eq!([size(&[3, 0, 9]), size(&[3, 0, 9, 0]), size(&[200, 0, 9, 0, 0]), size(&[])], [None; 4]);
        assert_eq!(size(&[1, 0, 0, 0]), None);
    }
}
