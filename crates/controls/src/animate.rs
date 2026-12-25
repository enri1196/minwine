//! `SysAnimate32`'s clips (D1196): the AVI file an animation control plays,
//! which is one silent video stream of 8-bit frames, uncompressed or RLE8
//! ("Animation Control", Microsoft Learn).

use nt_types::abi::{BitmapInfoHeader, Plain};

/// `ACS_*`.
pub const ACS_CENTER: u32 = 0x1;
pub const ACS_TRANSPARENT: u32 = 0x2;
pub const ACS_AUTOPLAY: u32 = 0x4;

const BI_RGB: u32 = 0;
const BI_RLE8: u32 = 1;
/// More pixels a side than any clip has.
const MAX_SIDE: u32 = 4096;

/// A clip's header.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Clip {
    pub width: u32,
    pub height: u32,
    pub frames: u32,
    /// Milliseconds a frame shows, at least 1.
    pub interval: u32,
    rle: bool,
    /// Where the palette's `colours` quads are in the file.
    palette: usize,
    colours: usize,
    /// The `movi` list's chunks in the file.
    movi: (usize, usize),
}

nt_types::abi_struct! {
    #[layout(size = 8, no_padding, plain)]
    /// A RIFF chunk's header.
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct ChunkHeader {
        name: [u8; 4] = 0,
        size: u32 = 4,
    }
}

nt_types::abi_struct! {
    #[layout(size = 28, no_padding, plain)]
    /// aviriff.h's `MainAVIHeader` up to `dwStreams`.
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct AviHeader {
        micro_sec_per_frame: u32 = 0,
        max_bytes_per_sec: u32 = 4,
        padding_granularity: u32 = 8,
        flags: u32 = 12,
        total_frames: u32 = 16,
        initial_frames: u32 = 20,
        streams: u32 = 24,
    }
}

/// The structure at `at` of `d`.
fn read<T: Plain>(d: &[u8], at: usize) -> Option<T> {
    T::read_from(d.get(at..)?)
}

/// The chunks between `at` and `end`: each one's name, data start and end.
/// A chunk longer than what is left is cut.
struct Chunks<'a> {
    d: &'a [u8],
    at: usize,
    end: usize,
}

impl Iterator for Chunks<'_> {
    type Item = ([u8; 4], usize, usize);

    fn next(&mut self) -> Option<Self::Item> {
        let header: ChunkHeader = read(&self.d[..self.end], self.at)?;
        let start = self.at + ChunkHeader::SIZE;
        let end = start.saturating_add(header.size as usize).min(self.end);
        // Chunks start on even offsets.
        self.at = end + (end - start) % 2;
        Some((header.name, start, end))
    }
}

/// The lists' contents: their type, then the chunks after it.
fn lists(d: &[u8], at: usize, end: usize) -> impl Iterator<Item = ([u8; 4], usize, usize)> + '_ {
    Chunks { d, at, end }.filter_map(|(name, start, end)| {
        let kind = d[..end].get(start..start + 4)?.try_into().ok()?;
        (&name == b"LIST").then_some((kind, start + 4, end))
    })
}

fn chunk(d: &[u8], at: usize, end: usize, name: &[u8; 4]) -> Option<(usize, usize)> {
    Chunks { d, at, end }.find(|c| &c.0 == name).map(|c| (c.1, c.2))
}

impl Clip {
    /// The clip in the AVI file `d`; `None` for what the control cannot
    /// show: another file, a second stream (sound), another format.
    pub fn parse(d: &[u8]) -> Option<Clip> {
        let riff: ChunkHeader = read(d, 0)?;
        if &riff.name != b"RIFF" || d.get(8..12)? != b"AVI " {
            return None;
        }
        let end = (riff.size as usize).saturating_add(ChunkHeader::SIZE).min(d.len());
        let (_, hdrl, hdrl_end) = lists(d, 12, end).find(|l| &l.0 == b"hdrl")?;
        let (_, movi, movi_end) = lists(d, 12, end).find(|l| &l.0 == b"movi")?;
        let (avih, _) = chunk(d, hdrl, hdrl_end, b"avih")?;
        let avih: AviHeader = read(d, avih)?;
        let frames = avih.total_frames;
        let (_, strl, strl_end) = lists(d, hdrl, hdrl_end).find(|l| &l.0 == b"strl")?;
        let (strh, _) = chunk(d, strl, strl_end, b"strh")?;
        if avih.streams != 1 || frames == 0 || d.get(strh..strh + 4)? != b"vids" {
            return None;
        }
        // The palette comes after the header.
        let (bi, bi_end) = chunk(d, strl, strl_end, b"strf")?;
        let header: BitmapInfoHeader = read(d, bi)?;
        let (size, used) = (header.size as usize, header.clr_used);
        let (width, height) = (header.width as u32, header.height as u32);
        let sides = 1..=MAX_SIDE;
        if size < BitmapInfoHeader::SIZE || !sides.contains(&width) || !sides.contains(&height) || header.bit_count != 8
        {
            return None;
        }
        let rle = match header.compression {
            BI_RGB => false,
            BI_RLE8 => true,
            _ => return None,
        };
        let palette = bi.checked_add(size)?;
        let room = bi_end.saturating_sub(palette) / 4;
        let colours = (if used == 0 { 256 } else { used as usize }).min(256).min(room);
        let interval = (avih.micro_sec_per_frame / 1000).max(1);
        Some(Clip { width, height, frames, interval, rle, palette, colours, movi: (movi, movi_end) })
    }

    /// The bytes of a decoded frame: one a pixel, the top row first.
    pub fn pixels(&self) -> usize {
        (self.width * self.height) as usize
    }

    /// Colour `i` as a 32-bit DIB's pixel, 0x00RRGGBB.
    pub fn colour(&self, d: &[u8], i: u8) -> u32 {
        if usize::from(i) >= self.colours {
            return 0;
        }
        read::<u32>(d, self.palette + 4 * usize::from(i)).unwrap_or(0) & 0xFF_FFFF
    }

    /// Frame `n`'s data. Frames are the `movi` list's chunks of stream 0,
    /// in it or in its `rec ` lists.
    fn data<'a>(&self, d: &'a [u8], n: u32) -> Option<&'a [u8]> {
        let mut left = n;
        for (name, start, end) in (Chunks { d, at: self.movi.0, end: self.movi.1 }) {
            let mut frame = |name: [u8; 4], start, end| {
                if &name != b"00db" && &name != b"00dc" {
                    return None;
                }
                if left == 0 {
                    return Some(&d[start..end]);
                }
                left -= 1;
                None
            };
            if &name == b"LIST" {
                let inner = Chunks { d, at: start + 4, end };
                for c in inner {
                    if let Some(f) = frame(c.0, c.1, c.2) {
                        return Some(f);
                    }
                }
            } else if let Some(f) = frame(name, start, end) {
                return Some(f);
            }
        }
        None
    }

    /// Draw frame `n` over the one before it: `put(i, colour)` for each pixel
    /// `i` (below [`Clip::pixels`]) it has. An RLE8 frame leaves out what
    /// does not change.
    pub fn draw(&self, d: &[u8], n: u32, mut put: impl FnMut(usize, u8)) {
        let Some(data) = self.data(d, n) else { return };
        let (w, h) = (self.width as usize, self.height as usize);
        if self.rle {
            return rle8(data, w, h, put);
        }
        // Rows from the bottom, each padded to 4 bytes.
        let stride = w.next_multiple_of(4);
        for (y, row) in data.chunks_exact(stride).take(h).enumerate() {
            for (x, &c) in row[..w].iter().enumerate() {
                put((h - 1 - y) * w + x, c);
            }
        }
    }
}

/// Decode a BI_RLE8 bitmap (Learn, "Bitmap Compression"): runs of
/// one colour, literal runs padded to 2 bytes, and the escapes end of line,
/// end of bitmap and move.
fn rle8(data: &[u8], w: usize, h: usize, mut pixel: impl FnMut(usize, u8)) {
    let (mut x, mut y) = (0usize, 0usize);
    let mut put = |x: usize, y: usize, c: u8| {
        if x < w && y < h {
            pixel((h - 1 - y) * w + x, c);
        }
    };
    let mut at = 0;
    while let Some(&[n, v]) = data.get(at..at + 2) {
        at += 2;
        match (n, v) {
            (0, 0) => (x, y) = (0, y + 1),
            (0, 1) => return,
            (0, 2) => {
                let Some(&[dx, dy]) = data.get(at..at + 2) else { return };
                (x, y) = (x + usize::from(dx), y + usize::from(dy));
                at += 2;
            }
            (0, n) => {
                for &c in data.get(at..).unwrap_or(&[]).iter().take(usize::from(n)) {
                    put(x, y, c);
                    x += 1;
                }
                at += usize::from(n).next_multiple_of(2);
            }
            (n, c) => {
                for _ in 0..n {
                    put(x, y, c);
                    x += 1;
                }
            }
        }
    }
}

/// What ACM_PLAY's arguments select in a clip of `frames`: the first and
/// last frame, -1 being the clip's end; `None` when that is no range.
pub fn range(frames: u32, from: u16, to: u16) -> Option<(u32, u32)> {
    let last = if to == u16::MAX { frames - 1 } else { u32::from(to).min(frames - 1) };
    let from = u32::from(from);
    (from <= last).then_some((from, last))
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;
    use std::vec::Vec;

    fn boxed(name: &[u8], body: &[u8]) -> Vec<u8> {
        let mut v = name.to_vec();
        v.extend((body.len() as u32).to_le_bytes());
        v.extend(body);
        if body.len() % 2 == 1 {
            v.push(0);
        }
        v
    }

    fn list(kind: &[u8], parts: &[Vec<u8>]) -> Vec<u8> {
        boxed(b"LIST", &[kind, &parts.concat()].concat())
    }

    fn avi(streams: u32, compression: u32, w: u32, h: u32, frames: &[&[u8]]) -> Vec<u8> {
        let words = |v: &[u32]| v.iter().flat_map(|x| x.to_le_bytes()).collect::<Vec<u8>>();
        let avih = words(&[100_000, 0, 0, 0, frames.len() as u32, 0, streams, 0, w, h, 0, 0, 0, 0]);
        let mut strh = b"vidsRLE ".to_vec();
        strh.resize(56, 0);
        let strf = words(&[40, w, h, 1 | 8 << 16, compression, 0, 0, 0, 3, 0, 0x0000FF, 0x00FF00, 0xFFFFFF]);
        let hdrl =
            list(b"hdrl", &[boxed(b"avih", &avih), list(b"strl", &[boxed(b"strh", &strh), boxed(b"strf", &strf)])]);
        let mut movi: Vec<Vec<u8>> = frames.iter().map(|f| boxed(b"00dc", f)).collect();
        // The last frame in a record list.
        let rec = movi.pop().unwrap();
        movi.push(list(b"rec ", &[rec]));
        boxed(b"RIFF", &[&b"AVI "[..], &hdrl, &list(b"movi", &movi)].concat())
    }

    #[test]
    fn frames_build_on_the_one_before() {
        // 4 by 2: two runs; then a literal run after a move.
        let f0 = [4, 1, 0, 0, 2, 2, 2, 0, 0, 1];
        let f1 = [0, 2, 1, 1, 0, 3, 1, 2, 1, 0, 0, 1];
        let d = avi(1, 1, 4, 2, &[&f0, &f1]);
        let c = Clip::parse(&d).unwrap();
        assert_eq!((c.width, c.height, c.frames, c.interval, c.pixels()), (4, 2, 2, 100, 8));
        let mut p = [9u8; 8];
        c.draw(&d, 0, |i, c| p[i] = c);
        assert_eq!(p, [2, 2, 0, 0, 1, 1, 1, 1]);
        c.draw(&d, 1, |i, c| p[i] = c);
        assert_eq!(p, [2, 1, 2, 1, 1, 1, 1, 1]);
        c.draw(&d, 2, |i, c| p[i] = c);
        assert_eq!(p, [2, 1, 2, 1, 1, 1, 1, 1], "past the end: nothing");
        assert_eq!([c.colour(&d, 0), c.colour(&d, 2), c.colour(&d, 3)], [0xFF, 0xFF_FFFF, 0]);
    }

    #[test]
    fn uncompressed_rows_are_padded_and_bottom_up() {
        let d = avi(1, 0, 3, 2, &[&[1, 1, 1, 0, 2, 2, 2, 0]]);
        let c = Clip::parse(&d).unwrap();
        let mut p = [0u8; 6];
        c.draw(&d, 0, |i, c| p[i] = c);
        assert_eq!(p, [2, 2, 2, 1, 1, 1]);
    }

    #[test]
    fn what_the_control_cannot_show_is_refused() {
        let f: &[&[u8]] = &[&[0, 1]];
        assert!(Clip::parse(&avi(1, 1, 4, 2, f)).is_some());
        assert_eq!(Clip::parse(&avi(2, 1, 4, 2, f)), None, "sound");
        assert_eq!(Clip::parse(&avi(1, 0x6376_6964, 4, 2, f)), None, "another codec");
        assert_eq!(Clip::parse(&avi(1, 1, 0, 2, f)), None);
        let whole = avi(1, 1, 4, 2, &[&[4, 1, 0, 1]]);
        for n in 0..whole.len() {
            if let Some(c) = Clip::parse(&whole[..n]) {
                c.draw(&whole[..n], 0, |i, _| assert!(i < 8));
            }
        }
    }

    #[test]
    fn play_ranges() {
        assert_eq!(range(5, 0, u16::MAX), Some((0, 4)));
        assert_eq!(range(5, 2, 3), Some((2, 3)));
        assert_eq!(range(5, 2, 9), Some((2, 4)));
        assert_eq!(range(5, 5, u16::MAX), None);
    }
}
