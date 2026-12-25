use super::*;

/// The writer of LZX words.
#[derive(Default)]
struct Writer {
    bits: Vec<bool>,
}

impl Writer {
    fn put(&mut self, value: usize, n: usize) {
        self.bits.extend((0..n).rev().map(|i| value >> i & 1 != 0));
    }

    fn align(&mut self) {
        self.bits.resize(self.bits.len().next_multiple_of(16), false);
    }

    /// Bytes from a word's start, padded to a whole number of words.
    fn bytes(&mut self, bytes: &[u8]) {
        for pair in bytes.chunks(2) {
            self.put(usize::from(*pair.get(1).unwrap_or(&0)), 8);
            self.put(pair[0].into(), 8);
        }
    }

    fn block(&mut self, kind: usize, size: usize) {
        self.put(kind, 3);
        self.put(size, 24);
    }

    /// Code lengths from all zeros, through a pre-tree whose 20 codes all
    /// have 5 bits.
    fn lengths(&mut self, lengths: &[u8]) {
        for _ in 0..20 {
            self.put(5, 4);
        }
        for &l in lengths {
            self.put((17 - usize::from(l)) % 17, 5);
        }
    }

    fn finish(mut self) -> Vec<u8> {
        self.align();
        self.bits.chunks(16).flat_map(|w| w.iter().fold(0u16, |v, &b| v << 1 | u16::from(b)).to_le_bytes()).collect()
    }
}

/// A 15-bit window's main tree: every symbol has 9 bits, so its code is its
/// number (496 of 512 codes).
const MAIN: usize = LITERALS + 8 * 30;

/// The trees of a verbatim or aligned block; every length code has 8 bits.
fn trees(w: &mut Writer) {
    w.lengths(&[9; LITERALS]);
    w.lengths(&[9; MAIN - LITERALS]);
    w.lengths(&[8; LENGTHS]);
}

fn literal(w: &mut Writer, b: u8) {
    w.put(b.into(), 9);
}

/// A match through `slot`, its length below 9.
fn copy(w: &mut Writer, slot: usize, length: usize) {
    w.put(LITERALS + 8 * slot + length - MIN_MATCH, 9);
}

#[test]
fn literals_matches_and_the_recent_offsets() {
    let mut w = Writer::default();
    w.put(0, 1);
    w.block(1, 26);
    trees(&mut w);
    for b in *b"abcd" {
        literal(&mut w, b);
    }
    // Slot 4 holds the positions 4 and 5: offset 3, then offset 2.
    copy(&mut w, 4, 3);
    w.put(1, 1);
    copy(&mut w, 4, 2);
    w.put(0, 1);
    // The recent offsets are 2, 3, 1: 3, then 2, then 1.
    copy(&mut w, 1, 2);
    copy(&mut w, 1, 2);
    copy(&mut w, 2, 2);
    // Length 11 through the length tree, with offset 1 again.
    w.put(LITERALS + LONG, 9);
    w.put(11 - MIN_MATCH - LONG, 8);
    let got = decode(&w.finish(), &[26], 15).unwrap();
    let mut want = b"abcd".to_vec();
    for (offset, length) in [(3, 3), (2, 2), (3, 2), (2, 2), (1, 2), (1, 11)] {
        for _ in 0..length {
            want.push(want[want.len() - offset]);
        }
    }
    assert_eq!(got, want);
}

#[test]
fn an_aligned_block_codes_the_low_bits_of_an_offset() {
    let mut w = Writer::default();
    w.put(0, 1);
    w.block(2, 24);
    // Eight codes of 3 bits.
    for _ in 0..8 {
        w.put(3, 3);
    }
    trees(&mut w);
    for b in 0..20 {
        literal(&mut w, b);
    }
    // Slot 8: positions 16 to 23, three extra bits, all aligned: offset 16.
    copy(&mut w, 8, 2);
    w.put(2, 3);
    // Slot 6 has two extra bits, too few to align: positions 8 to 11, offset 7.
    copy(&mut w, 6, 2);
    w.put(1, 2);
    let got = decode(&w.finish(), &[24], 15).unwrap();
    assert_eq!(got[20..], [4, 5, 15, 16]);
}

#[test]
fn blocks_run_over_frames_and_frames_start_at_a_word() {
    let mut w = Writer::default();
    w.put(0, 1);
    // An uncompressed block of odd size, and a pad byte after it.
    w.block(3, BLOCK + 3);
    w.align();
    for r in [5u32, 6, 7] {
        w.bytes(&r.to_le_bytes());
    }
    let data: Vec<u8> = (0..BLOCK + 3).map(|i| (i % 253) as u8).collect();
    w.bytes(&data);
    // A verbatim block over the second frame's end: 2 bytes at the second
    // recent offset (6), then literals.
    w.block(1, 4);
    trees(&mut w);
    copy(&mut w, 1, 2);
    w.align();
    literal(&mut w, b'x');
    literal(&mut w, b'y');
    let got = decode(&w.finish(), &[BLOCK, 5, 2], 15).unwrap();
    assert_eq!(got[..data.len()], data);
    assert_eq!(got[data.len()..], [data[BLOCK - 3], data[BLOCK - 2], b'x', b'y']);
}

#[test]
fn a_second_blocks_trees_are_changes_of_the_firsts() {
    let mut w = Writer::default();
    w.put(0, 1);
    w.block(1, 1);
    trees(&mut w);
    literal(&mut w, b'a');
    w.block(1, 2);
    // No change: a run (19) of 5, then one by one.
    for n in [LITERALS, MAIN - LITERALS, LENGTHS] {
        for _ in 0..20 {
            w.put(5, 4);
        }
        w.put(19, 5);
        w.put(1, 1);
        for _ in 4..n {
            w.put(0, 5);
        }
    }
    literal(&mut w, b'b');
    literal(&mut w, b'c');
    assert_eq!(decode(&w.finish(), &[3], 15).unwrap(), b"abc");
}

#[test]
fn call_addresses_become_relative_again() {
    let mut w = Writer::default();
    // The file is 0x1000 bytes long.
    w.put(1, 1);
    w.put(0, 16);
    w.put(0x1000, 16);
    let mut data = [0x90u8; 32];
    data[4] = 0xE8;
    data[5..9].copy_from_slice(&0x104i32.to_le_bytes());
    // Negative, down to where the call is.
    data[10] = 0xE8;
    data[11..15].copy_from_slice(&(-8i32).to_le_bytes());
    // Not an address in the file.
    data[16] = 0xE8;
    data[17..21].copy_from_slice(&0x1000i32.to_le_bytes());
    // In a frame's last ten bytes.
    data[22] = 0xE8;
    w.block(3, 32);
    w.align();
    for _ in 0..3 {
        w.bytes(&1u32.to_le_bytes());
    }
    w.bytes(&data);
    let got = decode(&w.finish(), &[32], 15).unwrap();
    data[5..9].copy_from_slice(&0x100i32.to_le_bytes());
    data[11..15].copy_from_slice(&0xFF8i32.to_le_bytes());
    assert_eq!(got, data);
}

#[test]
fn slots_hold_the_documented_positions() {
    let firsts: Vec<usize> = (0..10).map(|s| position(s).0).collect();
    assert_eq!(firsts, [0, 1, 2, 3, 4, 6, 8, 12, 16, 24]);
    assert_eq!(position(35), (196_608, 16));
    assert_eq!(position(36), (262_144, 17));
    // The last slot of the largest window ends at its size.
    let (first, extra) = position(49);
    assert_eq!(first + (1 << extra), 1 << 21);
}

#[test]
fn bad_data_is_an_error() {
    assert_eq!(decode(&[0; 8], &[1], 14).unwrap_err(), CabError::Corrupt("an LZX window size"));
    assert_eq!(decode(&[], &[1], 15).unwrap_err(), CabError::Truncated);
    assert_eq!(decode(&[0; 8], &[1], 15).unwrap_err(), CabError::Corrupt("an LZX block's kind"));
    let start = |size: usize| {
        let mut w = Writer::default();
        w.put(0, 1);
        w.block(1, size);
        trees(&mut w);
        w
    };
    // A match with nothing before it, past its block, past its frame.
    let mut w = start(4);
    copy(&mut w, 0, 2);
    assert_eq!(decode(&w.finish(), &[4], 15).unwrap_err(), CabError::Corrupt("an LZX match before the data"));
    for (block, frame) in [(2, 9), (9, 2)] {
        let mut w = start(block);
        literal(&mut w, 1);
        copy(&mut w, 0, 2);
        let past = CabError::Corrupt("an LZX match past its block or frame");
        assert_eq!(decode(&w.finish(), &[frame], 15).unwrap_err(), past);
    }
    // Three codes of one bit.
    assert!(Tree::new(&[1, 1, 1]).is_err());
    // The data ends in the block.
    let mut w = start(100);
    literal(&mut w, 1);
    assert_eq!(decode(&w.finish(), &[100], 15).unwrap_err(), CabError::Truncated);
}
