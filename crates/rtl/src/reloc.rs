//! Applying a block of base relocations (D1277): the types of Learn's PE
//! format ("Base relocation types").

use crate::mem::{At, Memory};

/// Apply the `count` entries at `entries` to the page at `page`, the image
/// being `delta` from where it was linked for: the address after the last
/// entry, or `None` at a type this machine has none of.
pub fn apply<M: Memory>(m: &mut M, page: u64, count: u32, entries: u64, delta: u64) -> Option<u64> {
    let entries = At::<u16>::new(entries);
    let mut i = 0;
    while i < u64::from(count) {
        let entry = m.get(entries.add(i));
        i += 1;
        let at = page + u64::from(entry & 0xFFF);
        let half = At::<u16>::new(at);
        match entry >> 12 {
            // IMAGE_REL_BASED_ABSOLUTE: padding.
            0 => {}
            // HIGH, LOW.
            1 => m.set(half, m.get(half).wrapping_add((delta >> 16) as u16)),
            2 => m.set(half, m.get(half).wrapping_add(delta as u16)),
            // HIGHLOW.
            3 => m.set(At::<u32>::new(at), m.get(At::<u32>::new(at)).wrapping_add(delta as u32)),
            // HIGHADJ: the 32-bit value's low half is the next entry.
            4 => {
                let low = m.get(entries.add(i)) as i16;
                i += 1;
                let value = (u32::from(m.get(half)) << 16).wrapping_add_signed(low.into());
                m.set(half, (value.wrapping_add(delta as u32).wrapping_add(0x8000) >> 16) as u16);
            }
            // DIR64.
            10 => m.set(At::<u64>::new(at), m.get(At::<u64>::new(at)).wrapping_add(delta)),
            _ => return None,
        }
    }
    Some(entries.add(i).addr())
}

#[cfg(test)]
mod tests {
    extern crate std;

    use super::*;
    use crate::mem::testing::Fake;
    use std::vec::Vec;

    fn run(entries: &[u16], delta: u64) -> (Option<u64>, Vec<u8>) {
        let mut m = Fake::<u64>::default();
        let (page, list) = (m.alloc(32), m.alloc(32));
        m.at_mut(page, 32).copy_from_slice(&core::array::from_fn::<u8, 32, _>(|i| i as u8));
        for (i, &e) in entries.iter().enumerate() {
            m.set(At::<u16>::new(list).add(i as u64), e);
        }
        let end = apply(&mut m, page, entries.len() as u32, list, delta);
        (end.map(|e| e - list), m.at(page, 32).to_vec())
    }

    #[test]
    fn each_type_changes_what_it_says() {
        let (end, page) = run(&[0xA000, 0x3008, 0x100C, 0x200E, 0x0010], 0x1_0002_0003);
        assert_eq!(end, Some(10));
        assert_eq!(page[..8], (0x0706_0504_0302_0100u64 + 0x1_0002_0003).to_le_bytes());
        assert_eq!(page[8..12], (0x0B0A_0908u32 + 0x0002_0003).to_le_bytes());
        assert_eq!(page[12..14], (0x0D0Cu16 + 2).to_le_bytes());
        assert_eq!(page[14..16], (0x0F0Eu16 + 3).to_le_bytes());
        assert_eq!(page[16], 16, "padding changes nothing");
    }

    #[test]
    fn highadj_takes_two_entries_and_rounds() {
        // The high half 0x0100 and the low one -0x7000: 0x00FF_9000.
        let (end, page) = run(&[0x4000, 0x9000], 0x8000);
        assert_eq!((end, &page[..2]), (Some(4), &0x0100u16.to_le_bytes()[..]));
        assert_eq!(run(&[0x4000, 0x9000], 0xF000).1[..2], 0x0101u16.to_le_bytes());
    }

    #[test]
    fn an_unknown_type_ends_it() {
        assert_eq!(run(&[0x3000, 0x9000, 0x3000], 1).0, None);
        assert_eq!(run(&[], 1).0, Some(0));
    }
}
