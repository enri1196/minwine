//! LZNT1, XPRESS and XPRESS with Huffman codes, from \[MS-XCA\]
//! (`RtlCompressBuffer`, ...; D1275). The buffers are the program's, read
//! and written through [`Memory`]; tables that are needed while compressing
//! are blocks of our own, not the caller's work space.
//!
//! The formats leave the choice of matches to the compressor, so the bytes
//! are not those of Windows; either side decompresses the other's.

use core::array;

use nt_types::status::NtStatus;

use crate::mem::{At, Heap, Memory};

/// `COMPRESSION_FORMAT_*`, those that are implemented.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Lznt1,
    Xpress,
    XpressHuff,
}

/// The `CompressionFormat` of the decompressing functions: the format is the
/// low byte, and an engine beside it does not matter (run r1). Above 8 nothing
/// is a format, and 5 to 8, which Windows has, are not here.
pub fn format(v: u16) -> Result<Format, NtStatus> {
    match v & 0xFF {
        0 | 1 => Err(NtStatus::INVALID_PARAMETER),
        2 => Ok(Format::Lznt1),
        3 => Ok(Format::Xpress),
        4 => Ok(Format::XpressHuff),
        _ => Err(UNSUPPORTED_COMPRESSION),
    }
}

/// `CompressionFormatAndEngine`, the format in its low byte: whether the
/// engine is `COMPRESSION_ENGINE_MAXIMUM`.
pub fn format_and_engine(v: u16) -> Result<(Format, bool), NtStatus> {
    let format = format(v)?;
    match v >> 8 {
        0 => Ok((format, false)),
        1 => Ok((format, true)),
        _ => Err(NtStatus::NOT_SUPPORTED),
    }
}

/// `RtlGetCompressionWorkSpaceSize`: the bytes that Windows' compression and
/// its fragments need, in a 64-bit or a 32-bit process (run r1). None of it is
/// used here, but a program may allocate what is said.
pub fn work_space(format: Format, maximum: bool, wide: bool) -> (u32, u32) {
    match (format, maximum) {
        (Format::Lznt1, false) => (if wide { 65_568 } else { 32_784 }, CHUNK),
        (Format::Lznt1, true) => (if wide { 32 } else { 16 }, CHUNK),
        (Format::Xpress, false) => (if wide { 61_223 } else { 30_611 }, 0),
        (Format::Xpress, true) => (if wide { 393_223 } else { 196_611 }, 0),
        // The run does not have the maximum engine's; the same is inferred.
        (Format::XpressHuff, _) if wide => (166_495, 5161),
        (Format::XpressHuff, _) => (123_575, 5157),
    }
}

/// `STATUS_BUFFER_ALL_ZEROS`.
pub const BUFFER_ALL_ZEROS: NtStatus = NtStatus(0x117);
/// `STATUS_BAD_COMPRESSION_BUFFER`.
pub const BAD_COMPRESSION_BUFFER: NtStatus = NtStatus(0xC000_0242);
/// `STATUS_UNSUPPORTED_COMPRESSION`.
pub const UNSUPPORTED_COMPRESSION: NtStatus = NtStatus(0xC000_025F);

/// The uncompressed bytes of an LZNT1 chunk.
pub const CHUNK: u32 = 0x1000;
/// The uncompressed bytes that share a table of Huffman codes.
const BLOCK: u64 = 0x1_0000;
const MIN_MATCH: u32 = 3;
/// The least that XPRESS compresses: Windows has no room large enough for 5
/// bytes and takes 18 (run r1); that 6 are enough is inferred.
const XPRESS_LEAST: u32 = 6;

/// A buffer of the program.
#[derive(Clone, Copy, Debug)]
pub struct Buffer {
    pub at: u64,
    pub len: u32,
}

impl Buffer {
    fn cursor(self) -> Cursor {
        Cursor { start: self.at, at: self.at, end: self.at + u64::from(self.len) }
    }
}

/// A place in a buffer; what does not fit in it is `None`.
#[derive(Clone, Copy, Debug)]
struct Cursor {
    start: u64,
    at: u64,
    end: u64,
}

impl Cursor {
    fn left(&self) -> u64 {
        self.end - self.at
    }

    fn done(&self) -> u32 {
        (self.at - self.start) as u32
    }

    /// Where the next `len` bytes are.
    fn skip(&mut self, len: u64) -> Option<u64> {
        let at = self.at;
        (len <= self.left()).then(|| {
            self.at += len;
            at
        })
    }

    /// The next `len` bytes as a buffer of their own.
    fn split(&mut self, len: u64) -> Option<Cursor> {
        self.skip(len).map(|at| Cursor { start: at, at, end: at + len })
    }

    fn u8<M: Memory>(&mut self, m: &M) -> Option<u32> {
        self.skip(1).map(|at| m.get(At::<u8>::new(at)).into())
    }

    fn u16<M: Memory>(&mut self, m: &M) -> Option<u32> {
        self.skip(2).map(|at| m.get(At::<u16>::new(at)).into())
    }

    fn u32<M: Memory>(&mut self, m: &M) -> Option<u32> {
        self.skip(4).map(|at| m.get(At::<u32>::new(at)))
    }

    fn put_u8<M: Memory>(&mut self, m: &mut M, v: u32) -> Option<()> {
        self.skip(1).map(|at| m.set(At::new(at), v as u8))
    }

    fn put_u16<M: Memory>(&mut self, m: &mut M, v: u32) -> Option<()> {
        self.skip(2).map(|at| m.set(At::new(at), v as u16))
    }

    /// Repeat `len` of the bytes that start `offset` back. They may
    /// overlap, so the first is copied first.
    fn repeat<M: Memory>(&mut self, m: &mut M, offset: u64, len: u64) -> Option<()> {
        if offset > self.at - self.start {
            return None;
        }
        let to = self.skip(len)?;
        if offset >= len {
            m.copy(to, to - offset, len);
            return Some(());
        }
        for i in 0..len {
            let byte = m.get(At::<u8>::new(to - offset).add(i));
            m.set(At::<u8>::new(to).add(i), byte);
        }
        Some(())
    }
}

// ---------------------------------------------------------- decompression

/// `RtlDecompressBufferEx`: the status, and the size to store. An error stores
/// 0 or nothing (run r1).
pub fn decompress<M: Memory>(m: &mut M, format: Format, dst: Buffer, src: Buffer) -> (NtStatus, Option<u32>) {
    let (mut out, mut input) = (dst.cursor(), src.cursor());
    let result = match format {
        Format::Lznt1 => lznt1_start(m, &input).and_then(|()| lznt1(m, &mut out, &mut input)),
        Format::Xpress => xpress(m, &mut out, &mut input).ok_or(Bad::Quiet),
        Format::XpressHuff => huffman(m, &mut out, &mut input).ok_or(Bad::Quiet),
    };
    match result {
        Ok(()) => (NtStatus::SUCCESS, Some(out.done())),
        Err(Bad::NoSize) => (BAD_COMPRESSION_BUFFER, Some(0)),
        Err(Bad::Quiet) => (BAD_COMPRESSION_BUFFER, None),
    }
}

/// Data that cannot be decompressed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Bad {
    /// The size is stored, as 0.
    NoSize,
    /// The size is left as it was. (Windows leaves it, or stores what is no
    /// size at all.)
    Quiet,
}

/// The bits of a match's distance after `u` bytes of its chunk.
fn distance_bits(u: u32) -> u32 {
    (u32::BITS - u.saturating_sub(1).leading_zeros()).clamp(4, 12)
}

/// There is a chunk at all.
fn lznt1_start<M: Memory>(m: &M, input: &Cursor) -> Result<(), Bad> {
    { *input }.u16(m).map(drop).ok_or(Bad::NoSize)
}

/// The next chunk: whether it is compressed, and its data. `Ok(None)` at
/// the end.
fn lznt1_header<M: Memory>(m: &M, input: &mut Cursor) -> Option<Option<(bool, Cursor)>> {
    let header = match input.left() {
        0 | 1 => 0,
        _ => input.u16(m)?,
    };
    if header == 0 {
        return Some(None);
    }
    input.split(u64::from(header & 0xFFF) + 1).map(|data| Some((header & 0x8000 != 0, data)))
}

/// Decompress the chunks at `input`. A chunk that is not the last fills
/// 4096 bytes, with zeroes if need be. The end of the output ends it.
fn lznt1<M: Memory>(m: &mut M, out: &mut Cursor, input: &mut Cursor) -> Result<(), Bad> {
    let mut chunk_end = out.at;
    while let Some((compressed, data)) = lznt1_header(m, input).ok_or(Bad::Quiet)? {
        let pad = chunk_end - out.at;
        if pad >= out.left() {
            break;
        }
        m.fill(out.at, pad, 0);
        out.at += pad;
        chunk_end = out.at + u64::from(CHUNK);
        lznt1_chunk(m, out, compressed, data)?;
    }
    Ok(())
}

/// Decompress one chunk. Literals may be cut off by the end of the output,
/// a match may not.
fn lznt1_chunk<M: Memory>(m: &mut M, out: &mut Cursor, compressed: bool, mut data: Cursor) -> Result<(), Bad> {
    let most = u64::from(CHUNK).min(out.left());
    let mut chunk = Cursor { start: out.at, at: out.at, end: out.at + most };
    if !compressed {
        let len = data.left().min(most);
        m.copy(chunk.at, data.at, len);
        out.at += len;
        return Ok(());
    }
    'chunk: while data.left() != 0 {
        let flags = data.u8(m).ok_or(Bad::NoSize)?;
        for i in 0..8 {
            if data.left() == 0 || chunk.at == out.end {
                break 'chunk;
            }
            if flags >> i & 1 == 0 {
                let byte = data.u8(m).ok_or(Bad::NoSize)?;
                chunk.put_u8(m, byte).ok_or(Bad::NoSize)?;
                continue;
            }
            let word = data.u16(m).ok_or(Bad::NoSize)?;
            let length_bits = 16 - distance_bits(chunk.done());
            let len = (word & ((1 << length_bits) - 1)) + MIN_MATCH;
            let offset = u64::from(word >> length_bits) + 1;
            if offset > chunk.done().into() {
                return Err(Bad::Quiet);
            }
            chunk.repeat(m, offset, len.into()).ok_or(Bad::NoSize)?;
        }
    }
    out.at = chunk.at;
    Ok(())
}

/// `RtlDecompressFragment` for LZNT1: the bytes from `offset` on, each
/// chunk decompressed in a block of our own, so any part of it can be had.
///
/// The data of a compressed chunk that ends in front of the offset goes on
/// with zeroes up to 4096 bytes; where it ends at the offset, that is the end.
/// An uncompressed chunk is taken for 4096 bytes when its own reach the
/// offset, so the compressed data behind a short one is part of it; else it is
/// an error (all run r1's). Never more than the input is read, which Windows
/// is not known to keep to.
pub fn decompress_fragment<M: Heap>(m: &mut M, dst: Buffer, src: Buffer, offset: u32) -> Result<u32, NtStatus> {
    let (mut out, mut input) = (dst.cursor(), src.cursor());
    lznt1_start(m, &input).map_err(|_| BAD_COMPRESSION_BUFFER)?;
    let work = m.allocate(CHUNK.into());
    if work == 0 {
        return Err(NtStatus::NO_MEMORY);
    }
    let result = lznt1_fragment(m, &mut out, &mut input, offset, Buffer { at: work, len: CHUNK });
    m.free(work);
    result.map(|()| out.done()).ok_or(BAD_COMPRESSION_BUFFER)
}

fn lznt1_fragment<M: Memory>(m: &mut M, out: &mut Cursor, input: &mut Cursor, offset: u32, work: Buffer) -> Option<()> {
    for _ in 0..offset / CHUNK {
        if lznt1_header(m, input)?.is_none() {
            return Some(());
        }
    }
    let (full, mut skip, mut pad) = (u64::from(CHUNK), u64::from(offset % CHUNK), 0);
    while let Some((compressed, mut data)) = lznt1_header(m, input)? {
        if pad >= out.left() {
            break;
        }
        m.fill(out.at, pad, 0);
        out.at += pad;
        let len = if compressed {
            let mut chunk = work.cursor();
            lznt1_chunk(m, &mut chunk, compressed, data).ok()?;
            m.fill(chunk.at, chunk.left(), 0);
            let done = u64::from(chunk.done());
            if done == skip {
                break;
            }
            let size = if done < skip { full } else { done };
            let len = (size - skip).min(out.left());
            m.copy(out.at, work.at + skip, len);
            len
        } else {
            data.skip(skip).filter(|_| data.left() != 0)?;
            let len = (full - skip).min(out.left()).min(input.end - data.at);
            m.copy(out.at, data.at, len);
            len
        };
        out.at += len;
        pad = full - skip - len;
        skip = 0;
    }
    Some(())
}

/// The rest of a length that is 15 or more: a byte, or 255 and the whole
/// length in two bytes, or 0 there and the length in four. `base` is what
/// the short forms hold.
///
/// \[MS-XCA\] contradicts itself for XPRESS_HUFF: the encoder of 2.1.4.3
/// writes the form with four bytes, and the decoder of 2.2.4 has only the
/// one with two, where a 0 is invalid. What the encoder writes is read.
fn long_length<M: Memory>(m: &M, input: &mut Cursor, base: u32) -> Option<u32> {
    match input.u8(m)? {
        255 => {
            let len = match input.u16(m)? {
                0 => input.u32(m)?,
                len => len,
            };
            (len >= base).then_some(len)
        }
        len => Some(len + base),
    }
}

fn xpress<M: Memory>(m: &mut M, out: &mut Cursor, input: &mut Cursor) -> Option<()> {
    let (mut flags, mut count) = (0u32, 0);
    // The byte whose high half is the next length.
    let mut half = None;
    loop {
        if count == 0 {
            flags = input.u32(m)?;
            count = 32;
        }
        count -= 1;
        if flags >> count & 1 == 0 {
            let byte = input.u8(m)?;
            out.put_u8(m, byte)?;
            continue;
        }
        if input.left() == 0 {
            return Some(());
        }
        let word = input.u16(m)?;
        let mut len = word & 7;
        if len == 7 {
            let nibble = match half.take() {
                Some(byte) => byte >> 4,
                None => {
                    let byte = input.u8(m)?;
                    half = Some(byte);
                    byte & 15
                }
            };
            len = if nibble == 15 { long_length(m, input, 15 + 7)? } else { nibble + 7 };
        }
        out.repeat(m, u64::from(word >> 3) + 1, u64::from(len) + u64::from(MIN_MATCH))?;
    }
}

const SYMBOLS: usize = 512;
const TABLE: u64 = SYMBOLS as u64 / 2;
const MAX_BITS: usize = 15;
/// Codes up to this long are looked up at once.
const FAST_BITS: usize = 10;
/// The end of the data, and also a match.
const EOF: usize = 256;

/// The canonical codes of a block.
struct Codes {
    /// By the next 10 bits: symbol and length, or 0 for a longer code.
    fast: [u16; 1 << FAST_BITS],
    /// The symbols by length and value.
    sorted: [u16; SYMBOLS],
    /// For each length the end of its codes, in 15 bits, and what to add
    /// to the code for the place in `sorted`.
    end: [u32; MAX_BITS + 1],
    base: [i32; MAX_BITS + 1],
}

impl Codes {
    /// From the lengths, a nibble for each symbol; `None` unless the codes
    /// are complete.
    fn read<M: Memory>(m: &M, table: At<u8>) -> Option<Codes> {
        // Read once: the places below fit only the lengths that were counted.
        let packed: [u8; SYMBOLS / 2] = array::from_fn(|i| m.get(table.add(i as u64)));
        let length = |s: usize| usize::from(packed[s / 2] >> (4 * (s & 1)) & 15);
        let mut codes =
            Codes { fast: [0; 1 << FAST_BITS], sorted: [0; SYMBOLS], end: [0; MAX_BITS + 1], base: [0; MAX_BITS + 1] };
        let mut count = [0u32; MAX_BITS + 1];
        (0..SYMBOLS).for_each(|s| count[length(s)] += 1);
        let mut next = [0u32; MAX_BITS + 1];
        let (mut place, mut code) = (0, 0);
        for bits in 1..=MAX_BITS {
            next[bits] = place;
            codes.base[bits] = place as i32 - (code >> (MAX_BITS - bits)) as i32;
            place += count[bits];
            code += count[bits] << (MAX_BITS - bits);
            codes.end[bits] = code;
        }
        if code != 1 << MAX_BITS {
            return None;
        }
        for s in 0..SYMBOLS {
            let bits = length(s);
            if bits == 0 {
                continue;
            }
            let place = next[bits];
            next[bits] += 1;
            codes.sorted[place as usize] = s as u16;
            if bits <= FAST_BITS {
                let first = (place as i32 - codes.base[bits]) as usize;
                let shift = FAST_BITS - bits;
                codes.fast[first << shift..(first + 1) << shift].fill((s << 4 | bits) as u16);
            }
        }
        Some(codes)
    }

    /// The symbol that starts the 15 bits, and its length.
    fn symbol(&self, next: u32) -> (usize, u32) {
        let fast = usize::from(self.fast[next as usize >> (MAX_BITS - FAST_BITS)]);
        if fast != 0 {
            return (fast >> 4, fast as u32 & 15);
        }
        // The codes are complete, so 15 bits are always enough.
        let bits = (FAST_BITS + 1..MAX_BITS).find(|&b| next < self.end[b]).unwrap_or(MAX_BITS);
        let place = (next >> (MAX_BITS - bits)) as i32 + self.base[bits];
        (self.sorted[place as usize].into(), bits as u32)
    }
}

/// The next bits of a block, the first in the highest place.
struct Bits {
    next: u32,
    /// The bits there are beyond the 16 that are always there.
    extra: i32,
}

impl Bits {
    fn drop<M: Memory>(&mut self, m: &M, input: &mut Cursor, count: u32) -> Option<()> {
        self.next = self.next.checked_shl(count).unwrap_or(0);
        self.extra -= count as i32;
        if self.extra < 0 {
            self.next |= input.u16(m)? << -self.extra;
            self.extra += 16;
        }
        Some(())
    }
}

fn huffman<M: Memory>(m: &mut M, out: &mut Cursor, input: &mut Cursor) -> Option<()> {
    loop {
        let Some(table) = input.skip(TABLE) else {
            return (out.left() == 0).then_some(());
        };
        let codes = Codes::read(m, At::new(table))?;
        let mut bits = Bits { next: input.u16(m)? << 16, extra: 16 };
        bits.next |= input.u16(m)?;
        let block_end = out.at + BLOCK;
        while out.at < block_end {
            let (symbol, len) = codes.symbol(bits.next >> (32 - MAX_BITS));
            bits.drop(m, input, len)?;
            if symbol < EOF {
                out.put_u8(m, symbol as u32)?;
                continue;
            }
            if symbol == EOF && input.left() == 0 && out.left() == 0 {
                return Some(());
            }
            let (mut len, distance_bits) = (symbol as u32 & 15, (symbol as u32 - 256) >> 4);
            if len == 15 {
                len = long_length(m, input, 15)?;
            }
            // Of 32 bits the shift by 32 - 0 leaves nothing.
            let low = bits.next.checked_shr(32 - distance_bits).unwrap_or(0);
            bits.drop(m, input, distance_bits)?;
            out.repeat(m, u64::from((1 << distance_bits) + low), u64::from(len) + u64::from(MIN_MATCH))?;
        }
    }
}

// ------------------------------------------------------------ compression

const HASH_BITS: u32 = 14;
/// The positions whose predecessor is known; a power of two.
const WINDOW: u32 = 0x1_0000;

/// Finds matches: the last position with each hash of three bytes, and for
/// each position in the window how far back the one before with its hash
/// is. Both are in a block of our own; a position is stored plus one.
struct Finder {
    src: At<u8>,
    len: u32,
    last: At<u32>,
    before: At<u16>,
    /// The largest distance, and how many candidates to look at.
    reach: u32,
    tries: u32,
}

impl Finder {
    const BYTES: u64 = (4 << HASH_BITS) + 2 * WINDOW as u64;

    fn new(work: u64, src: Buffer, reach: u32, maximum: bool) -> Finder {
        Finder {
            src: At::new(src.at),
            len: src.len,
            last: At::new(work),
            before: At::new(work + (4 << HASH_BITS)),
            reach,
            tries: if maximum { 256 } else { 16 },
        }
    }

    fn byte<M: Memory>(&self, m: &M, i: u32) -> u32 {
        m.get(self.src.add(i.into())).into()
    }

    /// Note position `i`; the distance to the one before with its hash.
    fn note<M: Memory>(&self, m: &mut M, i: u32) -> u32 {
        if self.len - i < MIN_MATCH {
            return 0;
        }
        let key = self.byte(m, i) | self.byte(m, i + 1) << 8 | self.byte(m, i + 2) << 16;
        let last = self.last.add((key.wrapping_mul(0x9E37_79B1) >> (32 - HASH_BITS)).into());
        let distance = match m.get(last) {
            0 => 0,
            at => i + 1 - at,
        };
        let distance = if distance < WINDOW { distance } else { 0 };
        m.set(last, i + 1);
        m.set(self.before.add((i % WINDOW).into()), distance as u16);
        distance
    }

    /// The longest match at `i`, as length and distance, that starts no
    /// earlier than `start` and is at most `most` long. Notes `i`.
    fn find<M: Memory>(&self, m: &mut M, i: u32, start: u32, most: u32) -> Option<(u32, u32)> {
        let mut distance = self.note(m, i);
        let (mut step, mut best) = (distance, (MIN_MATCH - 1, 0));
        for _ in 0..self.tries {
            if step == 0 || distance > self.reach.min(i - start) {
                break;
            }
            let len = (0..most).take_while(|&n| self.byte(m, i + n) == self.byte(m, i + n - distance)).count() as u32;
            if len > best.0 {
                best = (len, distance);
                if len == most {
                    break;
                }
            }
            step = m.get(self.before.add(((i - distance) % WINDOW).into())).into();
            distance += step;
        }
        (best.1 != 0).then_some(best)
    }

    /// Go through the bytes `start..end`: `each` gets every literal, as its
    /// byte and distance 0, or match, as length and distance, until it
    /// returns `None`. `most` limits the length of a match at a position.
    fn parse<M: Memory>(
        &self,
        m: &mut M,
        (start, end): (u32, u32),
        first: u32,
        most: impl Fn(u32) -> u32,
        mut each: impl FnMut(&mut M, u32, u32) -> Option<()>,
    ) -> Option<()> {
        let mut i = start;
        while i < end {
            match self.find(m, i, first, most(i).min(end - i)) {
                Some((len, distance)) => {
                    (i + 1..i + len).for_each(|at| {
                        self.note(m, at);
                    });
                    i += len;
                    each(m, len, distance)?;
                }
                None => {
                    let byte = self.byte(m, i);
                    i += 1;
                    each(m, byte, 0)?;
                }
            }
        }
        Some(())
    }
}

/// `RtlCompressBuffer`: the status, a success or not, and with a success
/// the bytes written. Only LZNT1 says that all bytes are 0, as also of none.
pub fn compress<M: Heap>(m: &mut M, format: Format, maximum: bool, dst: Buffer, src: Buffer) -> (NtStatus, u32) {
    if format == Format::Xpress && src.len < XPRESS_LEAST {
        return (NtStatus::BUFFER_TOO_SMALL, 0);
    }
    let tokens = if format == Format::XpressHuff { 4 * BLOCK } else { 0 };
    let work = m.allocate(Finder::BYTES + tokens);
    if work == 0 {
        return (NtStatus::NO_MEMORY, 0);
    }
    let mut out = dst.cursor();
    let result = match format {
        Format::Lznt1 => lznt1_pack(m, &Finder::new(work, src, CHUNK, maximum), &mut out),
        Format::Xpress => xpress_pack(m, &Finder::new(work, src, 0x2000, maximum), &mut out),
        Format::XpressHuff => {
            let finder = Finder::new(work, src, 0xFFFF, maximum);
            huffman_pack(m, &finder, At::new(work + Finder::BYTES), &mut out)
        }
    };
    m.free(work);
    let zeroes = format == Format::Lznt1 && (0..src.len.into()).all(|i| m.get(At::<u8>::new(src.at).add(i)) == 0);
    match result {
        None => (NtStatus::BUFFER_TOO_SMALL, 0),
        Some(()) if zeroes => (BUFFER_ALL_ZEROS, out.done()),
        Some(()) => (NtStatus::SUCCESS, out.done()),
    }
}

fn lznt1_pack<M: Memory>(m: &mut M, finder: &Finder, out: &mut Cursor) -> Option<()> {
    for start in (0..finder.len).step_by(CHUNK as usize) {
        let len = CHUNK.min(finder.len - start);
        let header = out.skip(2)?;
        // Bytes that take more than a whole chunk's are stored as they are.
        // (Run r1 has 5 bytes in 8, so not only what is smaller counts.)
        let room = out.left().min(CHUNK.into());
        let mut chunk = Cursor { start: out.at, at: out.at, end: out.at + room };
        let kind = if lznt1_pack_chunk(m, finder, start, len, &mut chunk).is_some() {
            out.at = chunk.at;
            0xB000
        } else {
            let to = out.skip(len.into())?;
            m.copy(to, finder.src.add(start.into()).addr(), len.into());
            0x3000
        };
        m.set(At::new(header), (kind | (out.at - header - 3)) as u16);
    }
    // The end marker, if it fits; it does not count.
    if out.left() >= 2 {
        m.set(At::new(out.at), 0u16);
    }
    Some(())
}

fn lznt1_pack_chunk<M: Memory>(m: &mut M, finder: &Finder, start: u32, len: u32, out: &mut Cursor) -> Option<()> {
    let (mut flags_at, mut flags, mut count) = (At::<u8>::new(0), 0u8, 8);
    let mut done = 0;
    let length_bits = |u: u32| 16 - distance_bits(u);
    let most = |i: u32| (1 << length_bits(i - start)) - 1 + MIN_MATCH;
    finder.parse(m, (start, start + len), start, most, |m, len, distance| {
        if count == 8 {
            (flags_at, flags, count) = (At::new(out.skip(1)?), 0, 0);
            m.set(flags_at, 0);
        }
        if distance == 0 {
            out.put_u8(m, len)?;
            done += 1;
        } else {
            out.put_u16(m, (distance - 1) << length_bits(done) | (len - MIN_MATCH))?;
            flags |= 1 << count;
            m.set(flags_at, flags);
            done += len;
        }
        count += 1;
        Some(())
    })
}

/// Write the rest of a length that is `base` or more, as [`long_length`]
/// reads it.
fn put_long_length<M: Memory>(m: &mut M, out: &mut Cursor, len: u32, base: u32) -> Option<()> {
    if len - base < 255 {
        return out.put_u8(m, len - base);
    }
    out.put_u8(m, 255)?;
    if len < 0x1_0000 {
        return out.put_u16(m, len);
    }
    out.put_u16(m, 0)?;
    out.skip(4).map(|at| m.set(At::new(at), len))
}

fn xpress_pack<M: Memory>(m: &mut M, finder: &Finder, out: &mut Cursor) -> Option<()> {
    let (mut flags_at, mut flags, mut count) = (At::<u32>::new(out.skip(4)?), 0u32, 0);
    let mut half: Option<At<u8>> = None;
    finder.parse(
        m,
        (0, finder.len),
        0,
        |_| u32::MAX,
        |m, len, distance| {
            flags <<= 1;
            if distance == 0 {
                out.put_u8(m, len)?;
            } else {
                flags |= 1;
                let len = len - MIN_MATCH;
                out.put_u16(m, (distance - 1) << 3 | len.min(7))?;
                if len >= 7 {
                    let nibble = (len - 7).min(15);
                    match half.take() {
                        Some(at) => {
                            let low = m.get(at);
                            m.set(at, low | (nibble as u8) << 4);
                        }
                        None => {
                            half = Some(At::new(out.at));
                            out.put_u8(m, nibble)?;
                        }
                    }
                    if nibble == 15 {
                        put_long_length(m, out, len, 15 + 7)?;
                    }
                }
            }
            count += 1;
            if count == 32 {
                m.set(flags_at, flags);
                (flags_at, count) = (At::new(out.skip(4)?), 0);
            }
            Some(())
        },
    )?;
    // The flags left over are ones: a match where the input ends.
    m.set(
        flags_at,
        !(u32::MAX.checked_shr(count).unwrap_or(0)) & flags.checked_shl(32 - count).unwrap_or(0) | u32::MAX >> count,
    );
    Some(())
}

/// The lengths of a Huffman code, at most 15, for the symbols that occur.
/// It is complete, so there are always two.
fn code_lengths(counts: &mut [u32; SYMBOLS]) -> [u8; SYMBOLS] {
    let mut lengths = [0; SYMBOLS];
    for s in 0..2 {
        if counts.iter().filter(|&&c| c != 0).count() < 2 && counts[s] == 0 {
            counts[s] = 1;
        }
    }
    loop {
        // By count, then symbol. The counts of a block fit in 17 bits.
        let mut order = [0u32; SYMBOLS];
        let mut n = 0;
        for (s, &count) in counts.iter().enumerate().filter(|c| *c.1 != 0) {
            order[n] = count << 9 | s as u32;
            n += 1;
        }
        let order = &mut order[..n];
        order.sort_unstable();
        let mut weights = [0u32; SYMBOLS];
        let weights = &mut weights[..n];
        weights.iter_mut().zip(&*order).for_each(|(w, o)| *w = o >> 9);
        if minimum_redundancy(weights) <= MAX_BITS as u32 {
            order.iter().zip(weights).for_each(|(o, w)| lengths[*o as usize % SYMBOLS] = *w as u8);
            return lengths;
        }
        // Flatter counts make a shorter code.
        counts.iter_mut().for_each(|c| *c = c.div_ceil(2));
    }
}

/// Turn two or more weights, the lowest first, into the lengths of their
/// Huffman code, in place (Moffat and Katajainen); the longest.
fn minimum_redundancy(a: &mut [u32]) -> u32 {
    let n = a.len();
    let (mut root, mut leaf) = (0, 0);
    // The sums; a node that is used holds its parent.
    for next in 0..n - 1 {
        let mut sum = 0;
        for _ in 0..2 {
            if leaf >= n || (root < next && a[root] < a[leaf]) {
                sum += a[root];
                a[root] = next as u32;
                root += 1;
            } else {
                sum += a[leaf];
                leaf += 1;
            }
        }
        a[next] = sum;
    }
    // The depths of the inner nodes, from the root down.
    a[n - 2] = 0;
    for i in (0..n - 2).rev() {
        a[i] = a[a[i] as usize] + 1;
    }
    // The depths of the leaves: what the inner nodes leave free.
    let (mut free, mut depth) = (1, 0);
    let (mut inner, mut leaf) = (n - 1, n);
    while free > 0 {
        let mut used = 0;
        while inner > 0 && a[inner - 1] == depth {
            used += 1;
            inner -= 1;
        }
        for _ in used..free {
            leaf -= 1;
            a[leaf] = depth;
        }
        free = 2 * used;
        depth += 1;
    }
    depth - 1
}

/// Writes 16-bit words of bits, each into the place where the reader will
/// look for it: bytes between them are written as they come.
struct BitWriter {
    word: u32,
    free: u32,
    places: [At<u16>; 2],
}

impl BitWriter {
    fn new(out: &mut Cursor) -> Option<BitWriter> {
        Some(BitWriter { word: 0, free: 16, places: [At::new(out.skip(2)?), At::new(out.skip(2)?)] })
    }

    /// The low `count` bits of `bits`, 15 at most.
    fn put<M: Memory>(&mut self, m: &mut M, out: &mut Cursor, count: u32, bits: u32) -> Option<()> {
        if count <= self.free {
            self.free -= count;
            self.word = self.word << count | bits;
            return Some(());
        }
        let over = count - self.free;
        m.set(self.places[0], (self.word << self.free | bits >> over) as u16);
        self.places = [self.places[1], At::new(out.skip(2)?)];
        self.word = bits & ((1 << over) - 1);
        self.free = 16 - over;
        Some(())
    }

    fn finish<M: Memory>(self, m: &mut M) {
        m.set(self.places[0], (self.word << self.free) as u16);
        m.set(self.places[1], 0);
    }
}

/// The symbol of a literal (distance 0, its byte) or a match, whose length
/// is given less 3.
fn symbol_of(value: u32, distance: u32) -> usize {
    match distance {
        0 => value as usize,
        d => (256 + value.min(15) + 16 * d.ilog2()) as usize,
    }
}

fn huffman_pack<M: Memory>(m: &mut M, finder: &Finder, tokens: At<u32>, out: &mut Cursor) -> Option<()> {
    let mut start = 0;
    loop {
        let len = (BLOCK as u32).min(finder.len - start);
        let last = start + len == finder.len;
        // A literal, or the distance in the high half and the length.
        let (mut n, mut counts) = (0, [0u32; SYMBOLS]);
        finder.parse(
            m,
            (start, start + len),
            0,
            |_| u32::MAX,
            |m, value, distance| {
                let value = if distance == 0 { value } else { value - MIN_MATCH };
                m.set(tokens.add(n), distance << 16 | value);
                n += 1;
                counts[symbol_of(value, distance)] += 1;
                Some(())
            },
        )?;
        if last {
            counts[EOF] += 1;
        }
        let lengths = code_lengths(&mut counts);
        for [low, high] in lengths.as_chunks::<2>().0 {
            out.put_u8(m, (low | high << 4).into())?;
        }
        // The code of each symbol, by length and value.
        let mut codes = [0u16; SYMBOLS];
        let mut code = 0u32;
        for bits in 1..=MAX_BITS as u8 {
            code <<= 1;
            for s in (0..SYMBOLS).filter(|&s| lengths[s] == bits) {
                codes[s] = code as u16;
                code += 1;
            }
        }
        let mut writer = BitWriter::new(out)?;
        for i in 0..n {
            let token = m.get(tokens.add(i));
            let (value, distance) = (token & 0xFFFF, token >> 16);
            let symbol = symbol_of(value, distance);
            writer.put(m, out, lengths[symbol].into(), codes[symbol].into())?;
            if distance != 0 {
                if value >= 15 {
                    put_long_length(m, out, value, 15)?;
                }
                let bits = distance.ilog2();
                writer.put(m, out, bits, distance - (1 << bits))?;
            }
        }
        if last {
            writer.put(m, out, lengths[EOF].into(), codes[EOF].into())?;
        }
        writer.finish(m);
        if last {
            return Some(());
        }
        start += len;
    }
}

#[cfg(test)]
mod tests {
    extern crate std;

    use std::cell::RefCell;
    use std::collections::BTreeSet;
    use std::vec::Vec;
    use std::{format, vec};

    use super::Format::{Lznt1, Xpress, XpressHuff};
    use super::*;
    use crate::mem::testing::{Fake, Lcg};

    const FORMATS: [Format; 3] = [Lznt1, Xpress, XpressHuff];

    fn buffer(m: &mut Fake<u64>, data: &[u8]) -> Buffer {
        let at = m.alloc(data.len() as u64);
        m.at_mut(at, data.len() as u64).copy_from_slice(data);
        Buffer { at, len: data.len() as u32 }
    }

    fn room(m: &mut Fake<u64>, len: u32) -> Buffer {
        Buffer { at: m.alloc(len.into()), len }
    }

    /// Unpack into `len` bytes, with the bytes behind them checked.
    fn unpack(format: Format, data: &[u8], len: u32) -> Result<Vec<u8>, NtStatus> {
        let mut m = Fake::<u64>::default();
        let (src, dst) = (buffer(&mut m, data), room(&mut m, len + 8));
        let (status, size) = decompress(&mut m, format, Buffer { len, ..dst }, src);
        assert_eq!(m.at(dst.at + u64::from(len), 8), [0xCC; 8]);
        match status {
            NtStatus::SUCCESS => Ok(m.at(dst.at, size.unwrap().into()).to_vec()),
            status => Err(status),
        }
    }

    fn pack(format: Format, maximum: bool, data: &[u8], len: u32) -> (NtStatus, Vec<u8>) {
        let mut m = Fake::<u64>::default();
        let (src, dst) = (buffer(&mut m, data), room(&mut m, len + 8));
        let (status, n) = compress(&mut m, format, maximum, Buffer { len, ..dst }, src);
        assert_eq!(m.at(dst.at + u64::from(len), 8), [0xCC; 8]);
        assert!(m.blocks.is_empty() && n <= len);
        (status, m.at(dst.at, n.into()).to_vec())
    }

    fn hex(s: &str) -> Vec<u8> {
        s.split_whitespace().map(|b| u8::from_str_radix(b, 16).unwrap()).collect()
    }

    fn alphabet() -> Vec<u8> {
        (b'a'..=b'z').collect()
    }

    /// The Huffman table with these nibbles, then `rest`.
    fn table(nibbles: &[(usize, u8)], rest: &str) -> Vec<u8> {
        let mut t = vec![0u8; 256];
        nibbles.iter().for_each(|&(s, bits)| t[s / 2] |= bits << (4 * (s & 1)));
        t.extend(hex(rest));
        t
    }

    // The examples of [MS-XCA] section 3.
    #[test]
    fn the_specification_s_xpress_examples() {
        let plain = hex("3f 00 00 00 61 62 63 64 65 66 67 68 69 6a 6b 6c 6d 6e 6f 70 71 72 73 74 75 76 77 78 79 7a");
        assert_eq!(unpack(Xpress, &plain, 26), Ok(alphabet()));
        assert_eq!(pack(Xpress, false, &alphabet(), 100), (NtStatus::SUCCESS, plain));
        let long = hex("ff ff ff 1f 61 62 63 17 00 0f ff 26 01");
        let abc = b"abc".repeat(100);
        assert_eq!(unpack(Xpress, &long, 300), Ok(abc.clone()));
        assert_eq!(pack(Xpress, false, &abc, 300), (NtStatus::SUCCESS, long));

        let mut nibbles: Vec<(usize, u8)> = (0x61..=0x7A).map(|s| (s, if s < 0x77 { 5 } else { 4 })).collect();
        nibbles.push((EOF, 4));
        let huffman = table(&nibbles, "d8 52 3e d7 94 11 5b e9 19 5f f9 d6 7c df 8d 04 00 00 00 00");
        assert_eq!(unpack(XpressHuff, &huffman, 26), Ok(alphabet()));
        assert_eq!(pack(XpressHuff, false, &alphabet(), 400), (NtStatus::SUCCESS, huffman));
        let huffman = table(&[(0x61, 3), (0x62, 3), (0x63, 2), (EOF, 2), (256 + 31, 2)], "a8 dc 00 00 ff 26 01");
        assert_eq!(unpack(XpressHuff, &huffman, 300), Ok(abc.clone()));
        assert_eq!(pack(XpressHuff, false, &abc, 400), (NtStatus::SUCCESS, huffman));
    }

    const TEXT: &[u8] = b"F# F# G A A G F# E D D E F# F# E E F# F# G A A G F# E D D E F# E D D E E F# D E F# G F# \
D E F# G F# E D E A F# F# G A A G F# E D D E F# E D D\0";

    #[test]
    fn the_specification_s_lznt1_example() {
        let packed =
            hex("38 b0 88 46 23 20 00 20 47 20 41 00 10 a2 47 01 a0 45 20 44 00 08 45 01 50 79 00 c0 45 20 05 24
            13 88 05 b4 02 4a 44 ef 03 58 02 8c 09 16 01 48 45 00 be 00 9e 00 04 01 18 90 00");
        assert_eq!(TEXT.len(), 142);
        assert_eq!(unpack(Lznt1, &packed, 142), Ok(TEXT.to_vec()));
        let (status, ours) = pack(Lznt1, false, TEXT, 142);
        assert!(status == NtStatus::SUCCESS && ours.len() <= packed.len(), "{}", ours.len());
    }

    /// Data of several kinds and sizes.
    fn samples() -> Vec<Vec<u8>> {
        let mut r = Lcg(5);
        let mut all =
            vec![vec![], vec![7], b"to and fro and to and fro".to_vec(), TEXT.repeat(500), vec![b'a'; 70_000]];
        for len in [1u32, 2, 3, 4, 31, 32, 33, 4095, 4096, 4097, 65536, 66_000] {
            all.push((0..len).map(|_| r.below(255) as u8 + 1).collect());
            all.push((0..len).map(|_| r.below(4) as u8 + b'a').collect());
            // Skewed, for long codes.
            all.push((0..len).map(|_| (r.next() | 1 << 20).trailing_zeros() as u8 * 3 + 1).collect());
            all.push((0..len).map(|i| (i / 300 % 250 + 1) as u8).collect());
            let words: Vec<u8> = (0..len / 4 + 1).flat_map(|_| format!("w{} ", r.below(900)).into_bytes()).collect();
            all.push(words[..len as usize].to_vec());
        }
        all
    }

    #[test]
    fn what_is_packed_unpacks() {
        for data in samples() {
            let len = data.len() as u32;
            for format in FORMATS {
                for maximum in [false, true] {
                    let (status, packed) = pack(format, maximum, &data, 2 * len + 300);
                    if format == Xpress && len < XPRESS_LEAST {
                        assert_eq!(status, NtStatus::BUFFER_TOO_SMALL);
                        continue;
                    }
                    let none = format == Lznt1 && len == 0;
                    assert_eq!(status, if none { BUFFER_ALL_ZEROS } else { NtStatus::SUCCESS });
                    if packed.is_empty() {
                        // Nothing makes no chunk, and no chunk is an error.
                        assert!(none);
                        continue;
                    }
                    assert_eq!(unpack(format, &packed, len).as_deref(), Ok(&*data), "{format:?} {len}");
                    // It fits exactly, and not in less.
                    assert_eq!(pack(format, maximum, &data, packed.len() as u32), (status, packed.clone()));
                    if let Some(less) = (packed.len() as u32).checked_sub(1) {
                        // A chunk of LZNT1 may still fit as it is.
                        match pack(format, maximum, &data, less) {
                            (NtStatus::SUCCESS, packed) if format == Lznt1 => {
                                assert_eq!(unpack(format, &packed, len).as_deref(), Ok(&*data));
                            }
                            (status, _) => assert_eq!(status, NtStatus::BUFFER_TOO_SMALL),
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn zeroes_and_ratios() {
        for format in FORMATS {
            let (status, packed) = pack(format, false, &[0; 10_000], 10_000);
            assert_eq!(status, if format == Lznt1 { BUFFER_ALL_ZEROS } else { NtStatus::SUCCESS });
            assert_eq!(unpack(format, &packed, 10_000), Ok(vec![0; 10_000]));
            let text = TEXT.repeat(100);
            let (standard, best) = (pack(format, false, &text, 20_000).1, pack(format, true, &text, 20_000).1);
            assert!(best.len() <= standard.len() && standard.len() < text.len() / 8, "{format:?} {}", standard.len());
        }
        let mut m = Fake::<u64>::default();
        m.fail_after = Some(0);
        let (dst, src) = (room(&mut m, 9), room(&mut m, 9));
        assert_eq!(compress(&mut m, Lznt1, false, dst, src), (NtStatus::NO_MEMORY, 0));
    }

    /// LZNT1 data put together element by element from the grammar of
    /// [MS-XCA] section 2.5.1, with the data it stands for.
    #[derive(Clone, Default)]
    struct Stream {
        packed: Vec<u8>,
        data: Vec<u8>,
        /// Of the chunk: where it starts in both, its flag byte, and how
        /// many elements it has.
        chunk: (usize, usize),
        flags: usize,
        elements: usize,
        /// Where each compressed word's data ends, and where it starts.
        words: Vec<(usize, usize)>,
    }

    impl Stream {
        fn chunk(&mut self, compressed: bool, fill: impl FnOnce(&mut Stream)) {
            self.chunk = (self.packed.len(), self.data.len());
            self.elements = 0;
            self.packed.extend([0; 2]);
            fill(self);
            let (at, size) = (self.chunk.0, self.packed.len() - self.chunk.0);
            let header = u16::from(compressed) << 15 | 3 << 12 | (size - 3) as u16;
            self.packed[at..at + 2].copy_from_slice(&header.to_le_bytes());
        }

        /// The bytes of the chunk so far: the specification's U.
        fn u(&self) -> usize {
            self.data.len() - self.chunk.1
        }

        /// The largest M in 4..=12 with 2^(M-1) < U, or 4.
        fn width(&self) -> u32 {
            (4..=12).rev().find(|&m| 1 << (m - 1) < self.u()).unwrap_or(4)
        }

        fn flag(&mut self, word: bool) {
            if self.elements.is_multiple_of(8) {
                self.flags = self.packed.len();
                self.packed.push(0);
            }
            self.packed[self.flags] |= u8::from(word) << (self.elements % 8);
            self.elements += 1;
        }

        fn literal(&mut self, byte: u8) {
            self.flag(false);
            self.packed.push(byte);
            self.data.push(byte);
        }

        fn word(&mut self, displacement: usize, len: usize) {
            let word = (displacement - 1) << (16 - self.width()) | (len - 3);
            self.flag(true);
            self.packed.extend((word as u16).to_le_bytes());
            let start = self.data.len();
            for i in start..start + len {
                // Too far back only where a test wants it refused.
                self.data.push(i.checked_sub(displacement).map_or(0, |i| self.data[i]));
            }
            self.words.push((start, start + len));
        }

        /// Both elements at random until the chunk stands for `u` bytes.
        fn advance(&mut self, r: &mut Lcg, u: usize) {
            while self.u() < u {
                let left = u - self.u();
                if self.u() < 6 || left < 3 || r.below(4) == 0 {
                    self.literal(r.next() as u8);
                } else {
                    let len = 3 + r.below(15) as usize;
                    self.word(1 + r.below(self.u() as u32) as usize, len.min(left));
                }
            }
        }

        /// What comes out with room for `len` bytes: literals are cut, and a
        /// compressed word is not.
        fn cut(&self, len: usize) -> Result<&[u8], NtStatus> {
            match self.words.iter().any(|&(start, end)| start < len && len < end) {
                true => Err(BAD_COMPRESSION_BUFFER),
                false => Ok(&self.data[..len.min(self.data.len())]),
            }
        }
    }

    #[test]
    fn each_width_of_a_displacement() {
        let mut r = Lcg(31);
        for width in 4..=12u32 {
            let first = if width == 4 { 1 } else { (1 << (width - 1)) + 1 };
            for u in [first, first + 1, (1 << width) - 1, 1 << width].map(|u| u.min(4093)) {
                let mut s = Stream::default();
                s.chunk(true, |s| {
                    s.advance(&mut r, u);
                    assert_eq!(s.width(), width);
                    // As far back and as long as it can be.
                    s.word(u, ((1 << (16 - width)) + 2).min(4096 - u));
                });
                assert_eq!(unpack(Lznt1, &s.packed, 5000).as_deref(), Ok(&*s.data), "{width} {u}");
                if u < 1 << width {
                    let mut s = Stream::default();
                    s.chunk(true, |s| {
                        s.advance(&mut r, u);
                        s.word(u + 1, 3);
                    });
                    assert_eq!(unpack(Lznt1, &s.packed, 5000), Err(BAD_COMPRESSION_BUFFER), "{width} {u}");
                }
            }
        }
    }

    #[test]
    fn each_element_of_the_grammar() {
        let mut s = Stream::default();
        let check = |s: &Stream| assert_eq!(unpack(Lznt1, &s.packed, 0x4000).as_deref(), Ok(&*s.data));
        s.chunk(false, |s| {
            let bytes: Vec<u8> = (0..4096).map(|i| ((i * i) >> 4) as u8).collect();
            s.packed.extend(&bytes);
            s.data.extend(&bytes);
        });
        check(&s);
        s.chunk(true, |s| {
            (0..12).for_each(|i| s.literal(200 - i));
            s.word(9, 4084);
        });
        check(&s);
        s.chunk(true, |s| s.literal(1));
        check(&s);
        // The flags that no element uses do not matter.
        for unused in 1..128 {
            let mut s = s.clone();
            s.packed[s.flags] |= unused << 1;
            check(&s);
        }
        // Nor does the signature, but for a header of 0 (D1275).
        for signature in 0..8 {
            let mut s = s.clone();
            let header = &mut s.packed[s.chunk.0 + 1];
            *header = *header & 0x8F | signature << 4;
            check(&s);
        }
        // End_of_buffer, and what is behind it.
        s.packed.extend([0, 0, 0xA5, 0x5A, 0xA5]);
        check(&s);
    }

    #[test]
    fn a_stream_cut_at_every_byte() {
        let mut r = Lcg(8);
        let (mut s, mut ends) = (Stream::default(), vec![]);
        for u in [4096, 4096, 41] {
            s.chunk(true, |s| s.advance(&mut r, u));
            ends.push((s.packed.len(), s.data.len()));
        }
        for n in 0..=s.packed.len() {
            // A byte alone is no header, and so the end, but not at the start.
            let want = ends.iter().find(|e| n == e.0 || n == e.0 + 1).map(|e| &s.data[..e.1]);
            assert_eq!(unpack(Lznt1, &s.packed[..n], 9000).as_deref().ok(), want, "{n}");
        }
    }

    #[test]
    fn a_chunk_into_every_room() {
        let mut s = Stream::default();
        s.chunk(true, |s| s.advance(&mut Lcg(12), 300));
        for room in 0..310 {
            assert_eq!(unpack(Lznt1, &s.packed, room as u32).as_deref().map_err(|e| *e), s.cut(room), "{room}");
        }
    }

    /// Run r1's: which errors store a size of 0.
    #[test]
    fn sizes_of_errors() {
        let size = |data: &str, len: u32| {
            let mut m = Fake::<u64>::default();
            let (src, dst) = (buffer(&mut m, &hex(data)), room(&mut m, len));
            decompress(&mut m, Lznt1, dst, src)
        };
        let (no_size, quiet) = ((BAD_COMPRESSION_BUFFER, Some(0)), (BAD_COMPRESSION_BUFFER, None));
        let a_match = "06 b0 10 70 71 72 73 09 30";
        assert_eq!(size(a_match, 16), (NtStatus::SUCCESS, Some(16)));
        assert_eq!(size(a_match, 15), no_size);
        assert_eq!(size("05 b0 10 70 71 72 73 09", 32), no_size, "a match cut in two");
        assert_eq!((size("", 32), size("03", 32)), (no_size, no_size));
        assert_eq!(size("02 b0 01 00 30", 32), quiet, "a match before the start");
        assert_eq!((size("03 b0", 32), size("03 b0 00 6b 6c", 32)), (quiet, quiet));
    }

    #[test]
    fn chunks_that_do_not_shrink() {
        let (few, zeroes) = (hex("01 02 03 04 05"), [vec![0; 4096], vec![1]].concat());
        assert_eq!(pack(Lznt1, false, &few, 100).1, hex("05 b0 00 01 02 03 04 05"));
        assert_eq!(pack(Lznt1, false, &zeroes, 100).1, hex("03 b0 02 00 fc 0f 01 b0 00 01"));
        let mut r = Lcg(3);
        let noise: Vec<u8> = (0..4096).map(|_| r.next() as u8).collect();
        assert_eq!(pack(Lznt1, false, &noise, 5000).1, [&hex("ff 3f")[..], &noise].concat());
    }

    /// Run r1's fragments of a short chunk and one of 2 bytes: what is at the
    /// offset, with room for 6 bytes.
    #[test]
    fn fragments_of_short_chunks() {
        let compressed = hex("03 b0 00 6b 6c 6d 02 b0 00 78 79");
        let stored = hex("03 30 6b 6c 6d 6e 02 b0 00 78 79");
        for (offset, packed, plain) in [
            (0, "6b 6c 6d", Some("6b 6c 6d 6e 02 b0")),
            (2, "6d", Some("6d 6e 02 b0 00 78")),
            (3, "", Some("6e 02 b0 00 78 79")),
            (4, "00 00 00 00 00 00", None),
            (100, "00 00 00 00 00 00", None),
            (4095, "00 78 79", None),
            (4096, "78 79", Some("78 79")),
            (4098, "", Some("")),
            (4099, "00 00 00 00 00 00", Some("00 00 00 00 00 00")),
            (8192, "", Some("")),
        ] {
            assert_eq!(fragment(&compressed, offset, 6), Ok(hex(packed)), "{offset}");
            assert_eq!(fragment(&stored, offset, 6), plain.map(hex).ok_or(BAD_COMPRESSION_BUFFER), "{offset}");
        }
    }

    fn fragment(data: &[u8], offset: u32, len: u32) -> Result<Vec<u8>, NtStatus> {
        let mut m = Fake::<u64>::default();
        let (src, dst) = (buffer(&mut m, data), room(&mut m, len));
        let result = decompress_fragment(&mut m, dst, src, offset);
        assert!(m.blocks.is_empty());
        result.map(|n| m.at(dst.at, n.into()).to_vec())
    }

    #[test]
    fn short_chunks_are_filled_up() {
        let mut r = Lcg(90);
        let mut s = Stream::default();
        let mut whole = Vec::new();
        for u in [700, 4096, 1, 900] {
            s.chunk(true, |s| s.advance(&mut r, u));
            whole.resize(whole.len().next_multiple_of(4096), 0);
            whole.extend(&s.data[s.data.len() - u..]);
        }
        assert_eq!(unpack(Lznt1, &s.packed, 0x5000).as_deref(), Ok(&*whole));
        assert_eq!(unpack(Lznt1, &s.packed, 2000).as_deref(), Ok(&whole[..700]), "no room for the next");
        for offset in (0..0x5000).step_by(233) {
            for len in [1, 2500, 0x5000] {
                // An offset behind the last data still has the chunk's rest.
                let end = if offset < whole.len() { whole.len() } else { offset.next_multiple_of(4096).min(0x4000) };
                let mut want = whole.clone();
                want.resize(want.len().max(end), 0);
                let got = fragment(&s.packed, offset as u32, len as u32).unwrap();
                let all = &want[offset.min(end)..end];
                // Zeroes in front of a chunk there is no room for are left out.
                assert!(all.starts_with(&got), "{offset} {len}");
                assert!(all[got.len()..].iter().take(len - got.len()).all(|&b| b == 0), "{offset} {len}");
            }
        }
    }

    #[test]
    fn fragments_are_parts() {
        for data in samples().iter().filter(|d| d.len() > 5000 && d.len().is_multiple_of(4096) || d.len() == 71_000) {
            let packed = pack(Lznt1, false, data, 2 * data.len() as u32).1;
            for (offset, len) in [(0, 100), (0, 9000), (1, 4095), (1, 4096), (4095, 2), (4096, 4096), (9999, 20_000)] {
                assert_eq!(fragment(&packed, offset, len).as_deref(), Ok(&data[offset as usize..][..len as usize]));
            }
        }
        // There has to be a header.
        let mut s = Stream::default();
        for len in [4096usize, 50] {
            s.chunk(false, |s| {
                s.packed.extend(vec![9; len]);
                s.data.extend(vec![9; len]);
            });
        }
        assert_eq!(fragment(&s.packed, 96, 4000), Ok(vec![9; 4000]));
        assert_eq!(fragment(&s.packed, 96, 4001), Ok(vec![9; 4001]));
        assert_eq!(fragment(&s.packed[..1], 0, 100), Err(BAD_COMPRESSION_BUFFER));
        let mut m = Fake::<u64>::default();
        m.fail_after = Some(0);
        let (src, dst) = (buffer(&mut m, &s.packed), room(&mut m, 9));
        assert_eq!(decompress_fragment(&mut m, dst, src, 0), Err(NtStatus::NO_MEMORY));
    }

    /// A literal and a match at the distance 1, with the long forms of its
    /// length.
    #[test]
    fn lengths_of_two_and_of_four_bytes() {
        // x is 0, the end 10, the match 11.
        let huffman = |len: &[u8]| {
            let mut t = table(&[(0x78, 1), (EOF, 2), (256 + 15, 2)], "00 70 00 00 ff");
            t.extend(len);
            unpack(XpressHuff, &t, 70_001)
        };
        // Its flags are 01, then an end.
        let xpress = |len: &[u8]| {
            let mut t = hex("ff ff ff 7f 78 07 00 0f ff");
            t.extend(len);
            unpack(Xpress, &t, 70_001)
        };
        let four = |len: u32| [&[0, 0], &len.to_le_bytes()[..]].concat();
        for (len, bytes) in [(70_000, four(69_997)), (65_538, 65_535u16.to_le_bytes().to_vec()), (60, four(57))] {
            assert_eq!(xpress(&bytes), Ok(vec![b'x'; len + 1]), "{len}");
        }
        assert_eq!(huffman(&four(69_997)), Ok(vec![b'x'; 70_001]));
        for bytes in [four(u32::MAX), four(u32::MAX - 2), four(14), four(0), vec![14, 0], vec![0, 0, 1]] {
            assert_eq!(huffman(&bytes), Err(BAD_COMPRESSION_BUFFER));
            assert_eq!(xpress(&bytes), Err(BAD_COMPRESSION_BUFFER));
        }
    }

    #[test]
    fn broken_data_is_an_error_or_some_data() {
        let mut r = Lcg(77);
        let data = TEXT.repeat(40);
        for format in FORMATS {
            let packed = pack(format, false, &data, 10_000).1;
            for n in 0..packed.len() {
                let part = unpack(format, &packed[..n], data.len() as u32);
                assert!(part.as_deref() != Ok(&*data), "{format:?} {n}");
            }
            for len in [0, 1, 100, data.len() as u32 - 1] {
                assert!(format == Lznt1 || unpack(format, &packed, len).is_err());
            }
            for _ in 0..3000 {
                let mut broken = packed.clone();
                let at = r.below(broken.len() as u32) as usize;
                broken[at] ^= 1 << r.below(8);
                _ = unpack(format, &broken, r.below(7000));
                let noise: Vec<u8> = (0..r.below(600)).map(|_| r.next() as u8).collect();
                _ = unpack(format, &noise, r.below(7000));
            }
        }
    }

    /// Memory of which each byte is another one when it is read again.
    struct Changing {
        fake: Fake<u64>,
        seen: RefCell<BTreeSet<u64>>,
    }

    impl Memory for Changing {
        type Ptr = u64;

        fn read_u8(&self, at: u64) -> u8 {
            let v = self.fake.read_u8(at);
            if self.seen.borrow_mut().insert(at) { v } else { v ^ 0x11 }
        }
        fn read_u16(&self, at: u64) -> u16 {
            self.fake.read_u16(at)
        }
        fn read_u32(&self, at: u64) -> u32 {
            self.fake.read_u32(at)
        }
        fn read_u64(&self, at: u64) -> u64 {
            self.fake.read_u64(at)
        }
        fn write_u8(&mut self, at: u64, v: u8) {
            self.fake.write_u8(at, v);
        }
        fn write_u16(&mut self, at: u64, v: u16) {
            self.fake.write_u16(at, v);
        }
        fn write_u32(&mut self, at: u64, v: u32) {
            self.fake.write_u32(at, v);
        }
        fn write_u64(&mut self, at: u64, v: u64) {
            self.fake.write_u64(at, v);
        }
        fn copy(&mut self, dst: u64, src: u64, len: u64) {
            self.fake.copy(dst, src, len);
        }
        fn fill(&mut self, at: u64, len: u64, byte: u8) {
            self.fake.fill(at, len, byte);
        }
    }

    /// The code lengths of a block, which another thread changes meanwhile.
    #[test]
    fn code_lengths_are_read_once() {
        let mut fake = Fake::default();
        let table = buffer(&mut fake, &[0x99; TABLE as usize]);
        let m = Changing { fake, seen: RefCell::default() };
        let codes = Codes::read(&m, At::new(table.at)).expect("512 codes of 9 bits");
        assert_eq!(codes.symbol(511 << (MAX_BITS - 9)), (511, 9));
    }

    #[test]
    fn formats_and_engines() {
        let all = [0, 1, 0x100, 2, 0x102, 0x402, 3, 4, 5, 8, 9, 0xFFFF].map(format);
        let (invalid, unsupported) = (Err(NtStatus::INVALID_PARAMETER), Err(UNSUPPORTED_COMPRESSION));
        let want = [invalid, invalid, invalid, Ok(Lznt1), Ok(Lznt1), Ok(Lznt1), Ok(Xpress), Ok(XpressHuff)]
            .into_iter()
            .chain([unsupported; 4]);
        assert!(all.into_iter().eq(want));
        assert_eq!(format_and_engine(0x103), Ok((Xpress, true)));
        assert_eq!(format_and_engine(0x204), Err(NtStatus::NOT_SUPPORTED));
        assert_eq!(format_and_engine(0x201), Err(NtStatus::INVALID_PARAMETER));
    }

    #[test]
    fn codes_stay_short() {
        // Fibonacci counts make the longest codes.
        let mut counts = [0; SYMBOLS];
        let (mut a, mut b) = (1, 1);
        for count in &mut counts[..22] {
            *count = a;
            (a, b) = (b, a + b);
        }
        let lengths = code_lengths(&mut counts);
        assert!(lengths.iter().all(|&l| l <= 15) && lengths[0] > 10);
        assert_eq!(lengths.iter().filter(|&&l| l != 0).map(|&l| 1 << (15 - l)).sum::<u32>(), 1 << 15);
    }
}
