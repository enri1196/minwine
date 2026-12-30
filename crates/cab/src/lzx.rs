//! LZX data of a cabinet folder ([MS-PATCH] §2 describes the format; the
//! cabinet variant has 24-bit block sizes and no "delta" extensions).
//!
//! A folder is one stream of 16-bit little-endian words, read from the
//! highest bit down, cut into frames of 32 KiB of output, one per `CFDATA`.
//! The stream is back at a word's start after each frame. Blocks have their
//! own sizes and run over the frames' ends; a match does not.

use alloc::vec;
use alloc::vec::Vec;

use super::{BLOCK, CabError};

/// The window sizes, as powers of two, and each one's position slots.
const SLOTS: [(u16, usize); 7] = [(15, 30), (16, 32), (17, 34), (18, 36), (19, 38), (20, 42), (21, 50)];
const LITERALS: usize = 256;
/// The length tree's symbols, for matches of 9 bytes and more.
const LENGTHS: usize = 249;
/// The main symbols' length part that sends the reader to the length tree.
const LONG: usize = 7;
const MIN_MATCH: usize = 2;
/// The frames whose calls are translated.
const TRANSLATED_FRAMES: usize = 32768;

fn corrupt(what: &'static str) -> CabError {
    CabError::Corrupt(what)
}

/// The words, by bit position.
struct Bits<'a> {
    data: &'a [u8],
    at: usize,
}

impl Bits<'_> {
    /// The next 16 bits; zeros past the end, which `skip` refuses to reach.
    fn peek(&self) -> u32 {
        let word = |i: usize| match self.data.get(2 * i..2 * i + 2) {
            Some(w) => u32::from(u16::from_le_bytes([w[0], w[1]])),
            None => 0,
        };
        let (i, used) = (self.at / 16, self.at % 16);
        ((word(i) << 16 | word(i + 1)) << used) >> 16
    }

    fn skip(&mut self, n: usize) -> Result<(), CabError> {
        self.at += n;
        if self.at > 8 * self.data.len() { Err(CabError::Truncated) } else { Ok(()) }
    }

    /// The next `n` bits, 16 at most.
    fn read(&mut self, n: usize) -> Result<usize, CabError> {
        if n == 0 {
            return Ok(0);
        }
        let v = self.peek() >> (16 - n);
        self.skip(n)?;
        Ok(v as usize)
    }

    fn read_long(&mut self, high: usize, low: usize) -> Result<usize, CabError> {
        Ok(self.read(high)? << low | self.read(low)?)
    }

    /// An offset's extra bits, 17 at most.
    fn read_extra(&mut self, n: usize) -> Result<usize, CabError> {
        if n > 16 { self.read_long(n - 16, 16) } else { self.read(n) }
    }

    fn align(&mut self) -> Result<(), CabError> {
        self.skip(self.at.next_multiple_of(16) - self.at)
    }

    /// `n` bytes; the position is at a byte's start.
    fn bytes(&mut self, n: usize) -> Result<&[u8], CabError> {
        let from = self.at / 8;
        self.skip(8 * n)?;
        Ok(&self.data[from..from + n])
    }
}

/// A canonical Huffman code of at most 16 bits.
struct Tree {
    /// The codes of each length, and the symbols ordered by length and value.
    counts: [u32; 17],
    symbols: Vec<u16>,
}

impl Tree {
    /// The code of the symbols' `lengths`; one with too many codes is corrupt.
    /// One with too few decodes until a missing code comes up.
    fn new(lengths: &[u8]) -> Result<Tree, CabError> {
        let mut counts = [0u32; 17];
        for &l in lengths {
            counts[usize::from(l)] += 1;
        }
        counts[0] = 0;
        let room = (1..=16).fold(0u64, |used, l| used + (u64::from(counts[l]) << (16 - l)));
        if room > 1 << 16 {
            return Err(corrupt("an LZX tree with too many codes"));
        }
        let mut symbols: Vec<u16> = (0..lengths.len() as u16).filter(|&s| lengths[usize::from(s)] != 0).collect();
        symbols.sort_by_key(|&s| lengths[usize::from(s)]);
        Ok(Tree { counts, symbols })
    }

    fn read(&self, bits: &mut Bits<'_>) -> Result<usize, CabError> {
        let next = bits.peek();
        // The first code of the length, and the symbols before it.
        let (mut first, mut before) = (0u32, 0u32);
        for length in 1..=16 {
            first <<= 1;
            let code = next >> (16 - length);
            let count = self.counts[length];
            if code < first + count {
                bits.skip(length)?;
                return Ok(self.symbols[(before + code - first) as usize].into());
            }
            first += count;
            before += count;
        }
        Err(corrupt("a code no LZX tree has"))
    }
}

/// Read the code lengths `lengths` as changes from the last block's.
fn read_lengths(bits: &mut Bits<'_>, lengths: &mut [u8]) -> Result<(), CabError> {
    let mut pre = [0u8; 20];
    for l in &mut pre {
        *l = bits.read(4)? as u8;
    }
    let pre = Tree::new(&pre)?;
    let changed = |old: u8, symbol: usize| ((usize::from(old) + 17 - symbol) % 17) as u8;
    let mut i = 0;
    while i < lengths.len() {
        let (run, value) = match pre.read(bits)? {
            17 => (4 + bits.read(4)?, 0),
            18 => (20 + bits.read(5)?, 0),
            19 => {
                let run = 4 + bits.read(1)?;
                match pre.read(bits)? {
                    symbol @ 0..=16 => (run, changed(lengths[i], symbol)),
                    _ => return Err(corrupt("a run of an LZX run")),
                }
            }
            symbol => (1, changed(lengths[i], symbol)),
        };
        lengths.get_mut(i..i + run).ok_or(corrupt("LZX code lengths past their tree"))?.fill(value);
        i += run;
    }
    Ok(())
}

/// The kinds of block.
enum Kind {
    Verbatim,
    /// With the tree of the offsets' low three bits.
    Aligned(Tree),
    Uncompressed,
}

/// Decode a folder: `data` is its blocks' data joined, `frames` each block's
/// output size, `window` the window's size as a power of two.
pub(super) fn decode(data: &[u8], frames: &[usize], window: u16) -> Result<Vec<u8>, CabError> {
    let slots = SLOTS.iter().find(|(w, _)| *w == window).ok_or(corrupt("an LZX window size"))?.1;
    let mut bits = Bits { data, at: 0 };
    let mut out: Vec<u8> = Vec::new();
    out.try_reserve_exact(frames.iter().sum()).map_err(|_| CabError::NoMemory)?;
    let mut main_lengths = vec![0u8; LITERALS + 8 * slots];
    let mut length_lengths = [0u8; LENGTHS];
    let (mut main, mut lengths) = (Tree::new(&[])?, Tree::new(&[])?);
    let mut recent = [1usize; 3];
    let mut kind = Kind::Verbatim;
    let (mut size, mut left) = (0usize, 0usize);
    // The size the calls' addresses are taken in, 0 for no translation.
    let translated = if bits.read(1)? != 0 { bits.read_long(16, 16)? as u32 as i32 } else { 0 };

    for &frame in frames {
        let end = out.len() + frame;
        while out.len() < end {
            if left == 0 {
                if matches!(kind, Kind::Uncompressed) && size % 2 != 0 {
                    bits.skip(8)?;
                }
                let block = bits.read(3)?;
                size = bits.read_long(16, 8)?;
                left = size;
                kind = match block {
                    1 | 2 => {
                        let mut aligned = [0u8; 8];
                        if block == 2 {
                            for l in &mut aligned {
                                *l = bits.read(3)? as u8;
                            }
                        }
                        let (literals, matches) = main_lengths.split_at_mut(LITERALS);
                        read_lengths(&mut bits, literals)?;
                        read_lengths(&mut bits, matches)?;
                        read_lengths(&mut bits, &mut length_lengths)?;
                        main = Tree::new(&main_lengths)?;
                        lengths = Tree::new(&length_lengths)?;
                        if block == 2 { Kind::Aligned(Tree::new(&aligned)?) } else { Kind::Verbatim }
                    }
                    3 => {
                        // One to 16 bits to the next word.
                        bits.skip(1)?;
                        bits.align()?;
                        for r in &mut recent {
                            let b = bits.bytes(4)?;
                            *r = u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize;
                        }
                        Kind::Uncompressed
                    }
                    _ => return Err(corrupt("an LZX block's kind")),
                };
                continue;
            }
            if matches!(kind, Kind::Uncompressed) {
                let n = left.min(end - out.len());
                out.extend_from_slice(bits.bytes(n)?);
                left -= n;
                continue;
            }
            let symbol = main.read(&mut bits)?;
            if symbol < LITERALS {
                out.push(symbol as u8);
                left -= 1;
                continue;
            }
            let (slot, mut length) = ((symbol - LITERALS) / 8, (symbol - LITERALS) % 8);
            if length == LONG {
                length += lengths.read(&mut bits)?;
            }
            length += MIN_MATCH;
            if slot < 3 {
                recent.swap(0, slot);
            } else {
                let (base, extra) = position(slot);
                let low = match &kind {
                    Kind::Aligned(tree) if extra >= 3 => bits.read_extra(extra - 3)? << 3 | tree.read(&mut bits)?,
                    _ => bits.read_extra(extra)?,
                };
                recent = [base + low - 2, recent[0], recent[1]];
            }
            let offset = recent[0];
            if length > left || length > end - out.len() {
                return Err(corrupt("an LZX match past its block or frame"));
            }
            if offset == 0 || offset > out.len() || offset > 1 << window {
                return Err(corrupt("an LZX match before the data"));
            }
            let from = out.len() - offset;
            for i in from..from + length {
                out.push(out[i]);
            }
            left -= length;
        }
        bits.align()?;
    }
    if translated != 0 {
        translate_calls(&mut out, translated);
    }
    Ok(out)
}

/// Position slot `slot`'s first position and its extra bits.
fn position(slot: usize) -> (usize, usize) {
    let extra = |s: usize| if s < 4 { 0 } else { (s / 2 - 1).min(17) };
    ((0..slot).map(|s| 1 << extra(s)).sum(), extra(slot))
}

/// Turn the absolute addresses the compressor put after x86 call opcodes
/// (`E8`) back into relative ones, in each frame by itself.
fn translate_calls(out: &mut [u8], size: i32) {
    for (n, frame) in out.chunks_mut(BLOCK).take(TRANSLATED_FRAMES).enumerate() {
        let mut i = 0;
        while i + 10 < frame.len() {
            if frame[i] != 0xE8 {
                i += 1;
                continue;
            }
            let here = (n * BLOCK + i) as i32;
            let address = &mut frame[i + 1..i + 5];
            let absolute = i32::from_le_bytes([address[0], address[1], address[2], address[3]]);
            if absolute >= -here && absolute < size {
                let relative = if absolute >= 0 { absolute - here } else { absolute + size };
                address.copy_from_slice(&relative.to_le_bytes());
            }
            i += 5;
        }
    }
}

#[cfg(test)]
mod tests;
