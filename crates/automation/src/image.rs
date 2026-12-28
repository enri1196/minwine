//! Picture files: which icon of several, and GIF images (GIF89a, CompuServe
//! 1990) as device-independent bitmaps.

/// What the first bytes of a picture say it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Bitmap,
    Icon,
    Cursor,
    Gif,
    Jpeg,
    /// Which is not read, as on Windows.
    Png,
    /// A Windows metafile after the header that says how large its picture is.
    Placeable,
    /// One without that header, of which nobody knows that.
    Metafile,
    Enhanced,
}

pub fn kind(b: &[u8]) -> Option<Kind> {
    Some(match b {
        [b'B', b'M', ..] => Kind::Bitmap,
        [0, 0, 1, 0, ..] => Kind::Icon,
        [0, 0, 2, 0, ..] => Kind::Cursor,
        [b'G', b'I', b'F', b'8', b'7' | b'9', b'a', ..] => Kind::Gif,
        // One whose next byte is not that of a marker is one too (native run D24).
        [0xFF, 0xD8, ..] => Kind::Jpeg,
        [0x89, b'P', b'N', b'G', ..] => Kind::Png,
        [0xD7, 0xCD, 0xC6, 0x9A, ..] => Kind::Placeable,
        [1 | 2, 0, 9, 0, ..] => Kind::Metafile,
        [1, 0, 0, 0, rest @ ..] if rest.get(36..40) == Some(b" EMF") => Kind::Enhanced,
        _ => return None,
    })
}

/// The first `N` little-endian words of `b`.
fn words<const N: usize>(b: &[u8]) -> Option<[u16; N]> {
    let (all, _) = b.as_chunks::<2>();
    let mut out = [0; N];
    out.iter_mut().zip(all.get(..N)?).for_each(|(o, &w)| *o = u16::from_le_bytes(w));
    Some(out)
}

/// One image of an icon or cursor file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Entry<'a> {
    pub width: u32,
    pub height: u32,
    pub depth: u32,
    /// A cursor's hot spot.
    pub hot: [u16; 2],
    pub image: &'a [u8],
}

const PNG: [u8; 4] = [0x89, b'P', b'N', b'G'];

fn entry<'a>(file: &'a [u8], e: &[u8; 16]) -> Option<Entry<'a>> {
    let [size, _, x, y, len0, len1, at0, at1] = words(e)?;
    let [w, h] = size.to_le_bytes();
    let long = |low: u16, high: u16| usize::from(low) | usize::from(high) << 16;
    let image = file.get(long(at0, at1)..)?.get(..long(len0, len1))?;
    // The header says more than the directory: a cursor's has no depth.
    let depth = match words(image) {
        _ if image.starts_with(&PNG) => 32,
        Some([_, _, _, _, _, _, _, depth]) => depth.into(),
        None => return None,
    };
    // 0 is 256.
    let side = |b: u8| if b == 0 { 256 } else { u32::from(b) };
    Some(Entry { width: side(w), height: side(h), depth, hot: [x, y], image })
}

/// The image of the icon or cursor file `file` that is nearest to `width` by
/// `height`, a larger one before a smaller one, with the most colours of at
/// most `depth` bits, or the fewest above.
pub fn choose(file: &[u8], width: u32, height: u32, depth: u32) -> Option<Entry<'_>> {
    let [_, _, n] = words(file)?;
    let off = |have: u32, want: u32| 2 * u64::from(have.abs_diff(want)) + u64::from(have < want);
    let (all, _) = file.get(size_of::<[u16; 3]>()..)?.as_chunks::<16>();
    all.iter().take(n.into()).filter_map(|e| entry(file, e)).min_by_key(|e| {
        let deep = if e.depth <= depth { (0, depth - e.depth) } else { (1, e.depth) };
        (off(e.width, width) + off(e.height, height), deep)
    })
}

/// What is before the rows of an icon file of one image: the directory, the
/// image's `BITMAPINFOHEADER`, whose height counts the mask too. `bytes` is
/// the length of the colours and rows; a cursor has a hot spot.
pub fn icon_head(size: [u32; 2], depth: u16, hot: Option<[u16; 2]>, bytes: u32) -> [u8; 62] {
    let [w, h] = size;
    let side = |n: u32| u16::from(u8::try_from(n).unwrap_or(0));
    let (kind, [x, y]) = hot.map_or((1, [1, depth]), |hot| (2, hot));
    let halves = |n: u32| [n as u16, (n >> 16) as u16];
    let ([l0, l1], [w0, w1], [h0, h1]) = (halves(bytes + 40), halves(w), halves(2 * h));
    #[rustfmt::skip]
    let words = [
        0, kind, 1,
        side(w) | side(h) << 8, 0, x, y, l0, l1, 22, 0,
        40, 0, w0, w1, h0, h1, 1, depth, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
    ];
    let mut out = [0; 62];
    out.iter_mut().zip(words.iter().flat_map(|w: &u16| w.to_le_bytes())).for_each(|(o, b)| *o = b);
    out
}

/// A GIF's first image.
#[derive(Clone, Copy, Debug)]
pub struct Gif<'a> {
    /// The logical screen, the picture's size.
    pub width: u32,
    pub height: u32,
    background: u8,
    colours: &'a [u8],
    /// Left, top, width and height of the image on the screen.
    frame: [usize; 4],
    interlaced: bool,
    code_bits: u8,
    /// The blocks of the compressed codes.
    data: &'a [u8],
}

/// The size of a `BITMAPINFOHEADER`.
pub(crate) const INFO: u32 = 40;
/// It and 256 colours.
const DIB_HEAD: usize = INFO as usize + 256 * 4;
/// More than any picture a program shows, and less than memory.
const MOST: u64 = 1 << 28;

fn blocks_end(b: &[u8]) -> Option<&[u8]> {
    let (&n, rest) = b.split_first()?;
    if n == 0 { Some(rest) } else { blocks_end_loop(rest, n) }
}

fn blocks_end_loop(mut b: &[u8], mut n: u8) -> Option<&[u8]> {
    while n != 0 {
        let (&next, rest) = b.get(n.into()..)?.split_first()?;
        (n, b) = (next, rest);
    }
    Some(b)
}

fn table(b: &[u8], flags: u8) -> Option<(&[u8], &[u8])> {
    if flags & 0x80 == 0 { Some((&[], b)) } else { b.split_at_checked(3 << ((flags & 7) + 1)) }
}

impl<'a> Gif<'a> {
    pub fn parse(file: &'a [u8]) -> Option<Gif<'a>> {
        let (head, rest) = file.split_at_checked(13)?;
        let ([_, _, _, width, height], &[.., flags, back, _]) = (words(head)?, head) else { return None };
        let (global, mut rest) = table(rest, flags)?;
        loop {
            let (&what, b) = rest.split_first()?;
            match what {
                // An extension: its label, then its blocks.
                0x21 => rest = blocks_end(b.get(1..)?)?,
                0x2C => {
                    let (d, b) = b.split_at_checked(9)?;
                    let ([left, top, w, h], &[.., flags]) = (words(d)?, d) else { return None };
                    let (local, b) = table(b, flags)?;
                    let (&code_bits, data) = b.split_first()?;
                    let gif = Gif {
                        width: width.into(),
                        height: height.into(),
                        background: if local.is_empty() { back } else { 0 },
                        colours: if local.is_empty() { global } else { local },
                        frame: [left, top, w, h].map(usize::from),
                        interlaced: flags & 0x40 != 0,
                        code_bits,
                        data,
                    };
                    let fits = width != 0 && height != 0 && matches!(code_bits, 2..=8) && gif.dib_size() <= MOST;
                    return fits.then_some(gif);
                }
                _ => return None,
            }
        }
    }

    fn stride(&self) -> usize {
        self.width.next_multiple_of(4) as usize
    }

    /// The size of the bitmap that [`dib`](Self::dib) fills in.
    pub fn dib_size(&self) -> u64 {
        DIB_HEAD as u64 + self.stride() as u64 * u64::from(self.height)
    }

    /// The image as a `CF_DIB`, in `out` of [`dib_size`](Self::dib_size)
    /// bytes. What a damaged file does not have is the background.
    pub fn dib(&self, out: &mut [u8]) {
        let (head, pixels) = out.split_at_mut(DIB_HEAD);
        head.fill(0);
        let info = [INFO, self.width, self.height, 1 | 8 << 16];
        head.iter_mut().zip(info.iter().flat_map(|w| w.to_le_bytes())).for_each(|(o, b)| *o = b);
        let (to, _) = head[INFO as usize..].as_chunks_mut::<4>();
        for (to, &[r, g, b]) in to.iter_mut().zip(self.colours.as_chunks::<3>().0) {
            *to = [b, g, r, 0];
        }
        pixels.fill(self.background);
        let [left, top, width, height] = self.frame;
        let (stride, screen) = (self.stride(), [self.width as usize, self.height as usize]);
        let (mut x, mut row) = (0, 0);
        self.codes(|c| {
            if x == width {
                (x, row) = (0, row + 1);
            }
            if row >= height || width == 0 {
                return false;
            }
            let y = top + if self.interlaced { interlace(row, height) } else { row };
            if left + x < screen[0] && y < screen[1] {
                // The last row is first.
                pixels[(screen[1] - 1 - y) * stride + left + x] = c;
            }
            x += 1;
            true
        });
    }

    /// Unpack the pixels, in their order, until `put` has enough.
    fn codes(&self, mut put: impl FnMut(u8) -> bool) {
        const MOST_CODES: usize = 4096;
        let clear = 1usize << self.code_bits;
        let (mut before, mut last) = ([0u16; MOST_CODES], [0u8; MOST_CODES]);
        let mut stack = [0u8; MOST_CODES + 1];
        let (mut next, mut bits, mut previous): (usize, u32, Option<usize>) =
            (clear + 2, u32::from(self.code_bits) + 1, None);
        let (mut held, mut have) = (0u32, 0u32);
        let mut first = 0;
        let mut bytes = Blocks { rest: self.data, left: 0 };
        loop {
            while have < bits {
                let Some(b) = bytes.next() else { return };
                held |= u32::from(b) << have;
                have += 8;
            }
            let code = (held & ((1 << bits) - 1)) as usize;
            (held, have) = (held >> bits, have - bits);
            if code == clear {
                (next, bits, previous) = (clear + 2, u32::from(self.code_bits) + 1, None);
                continue;
            }
            if code == clear + 1 {
                return;
            }
            // A code not made yet is the previous one and its own first.
            let mut n = 0;
            let mut c = code;
            match previous {
                Some(p) if code == next => {
                    stack[0] = first;
                    (n, c) = (1, p);
                }
                _ if code >= next || previous.is_none() && code >= clear => return,
                _ => {}
            }
            while c >= clear {
                stack[n] = last[c];
                n += 1;
                c = before[c].into();
            }
            first = c as u8;
            stack[n] = first;
            if !stack[..=n].iter().rev().all(|&c| put(c)) {
                return;
            }
            if let Some(p) = previous
                && next < MOST_CODES
            {
                (before[next], last[next]) = (p as u16, first);
                next += 1;
                if next == 1 << bits && bits < 12 {
                    bits += 1;
                }
            }
            previous = Some(code);
        }
    }
}

/// The place of the `n`th row of an interlaced image of `height` rows: every
/// eighth, every eighth from the fourth, every fourth from the second, the odd
/// ones.
fn interlace(mut n: usize, height: usize) -> usize {
    for (first, step) in [(0, 8), (4, 8), (2, 4)] {
        let rows = height.saturating_sub(first).div_ceil(step);
        if n < rows {
            return first + n * step;
        }
        n -= rows;
    }
    1 + 2 * n
}

/// The bytes of a chain of blocks.
struct Blocks<'a> {
    rest: &'a [u8],
    left: u8,
}

impl Iterator for Blocks<'_> {
    type Item = u8;
    fn next(&mut self) -> Option<u8> {
        let (&b, rest) = self.rest.split_first()?;
        self.rest = rest;
        if self.left == 0 {
            if b == 0 {
                self.rest = &[];
                return None;
            }
            self.left = b;
            return self.next();
        }
        self.left -= 1;
        Some(b)
    }
}

#[cfg(test)]
mod tests {
    extern crate std;
    use std::vec;
    use std::vec::Vec;

    use super::*;

    /// A GIF of `pixels`, packed with codes of one width, which a clear code
    /// before each run keeps.
    fn gif(w: u8, h: u8, screen: (u8, u8), at: (u8, u8), flags: u8, pixels: &[u8]) -> Vec<u8> {
        let mut f = b"GIF89a".to_vec();
        f.extend([screen.0, 0, screen.1, 0, 0x81, 3, 0]);
        f.extend([10, 11, 12, 20, 21, 22, 30, 31, 32, 40, 41, 42]);
        f.extend([0x21, 0xF9, 4, 0, 0, 0, 0, 0]);
        f.extend([0x2C, at.0, 0, at.1, 0, w, 0, h, 0, flags, 2]);
        let (mut held, mut have, mut data) = (0u32, 0, Vec::new());
        let mut code = |c: u32| {
            held |= c << have;
            have += 3;
            while have >= 8 {
                data.push(held as u8);
                held >>= 8;
                have -= 8;
            }
        };
        for two in pixels.chunks(2) {
            code(4);
            two.iter().for_each(|&p| code(p.into()));
        }
        code(5);
        (0..3).for_each(|_| code(0));
        for part in data.chunks(3) {
            f.push(part.len() as u8);
            f.extend(part);
        }
        f.extend([0, 0x3B]);
        f
    }

    fn rows(f: &[u8]) -> Vec<Vec<u8>> {
        let g = Gif::parse(f).unwrap();
        let mut out = vec![9; g.dib_size() as usize];
        g.dib(&mut out);
        let rows = out[DIB_HEAD..].chunks(g.stride()).rev();
        rows.map(|r| r[..g.width as usize].to_vec()).collect()
    }

    #[test]
    fn metafiles_are_told_apart() {
        let mut emf = [0; 44];
        emf[0] = 1;
        emf[40..].copy_from_slice(b" EMF");
        assert_eq!(kind(&emf), Some(Kind::Enhanced));
        assert_eq!([kind(&emf[..43]), kind(&[1, 0, 0, 0])], [None; 2]);
        assert_eq!(kind(&[0xD7, 0xCD, 0xC6, 0x9A]), Some(Kind::Placeable));
        assert_eq!([kind(&[1, 0, 9, 0, 0]), kind(&[2, 0, 9, 0])], [Some(Kind::Metafile); 2]);
    }

    #[test]
    fn a_gif_is_a_bitmap_of_its_colours() {
        let f = gif(3, 2, (3, 2), (0, 0), 0, &[0, 1, 2, 3, 2, 1]);
        assert_eq!(kind(&f), Some(Kind::Gif));
        assert_eq!(rows(&f), [[0, 1, 2], [3, 2, 1]]);
        let g = Gif::parse(&f).unwrap();
        let mut out = vec![0; g.dib_size() as usize];
        g.dib(&mut out);
        assert_eq!(out[..20], [40, 0, 0, 0, 3, 0, 0, 0, 2, 0, 0, 0, 1, 0, 8, 0, 0, 0, 0, 0]);
        assert_eq!(out[40..52], [12, 11, 10, 0, 22, 21, 20, 0, 32, 31, 30, 0]);
    }

    #[test]
    fn the_image_is_at_its_place_on_the_screen() {
        // One pixel at (1, 1) of three by three, and one that is half off it.
        assert_eq!(rows(&gif(1, 1, (3, 3), (1, 1), 0, &[1])), [[3, 3, 3], [3, 1, 3], [3, 3, 3]]);
        assert_eq!(rows(&gif(2, 1, (2, 1), (1, 0), 0, &[1, 2])), [[3, 1]]);
    }

    #[test]
    fn interlaced_rows_go_to_their_places() {
        let order: Vec<usize> = (0..10).map(|n| interlace(n, 10)).collect();
        assert_eq!(order, [0, 8, 4, 2, 6, 1, 3, 5, 7, 9]);
        assert_eq!(rows(&gif(1, 5, (1, 5), (0, 0), 0x40, &[0, 1, 2, 3, 0])), [[0], [3], [2], [0], [1]]);
    }

    #[test]
    fn longer_codes_and_the_code_of_itself() {
        // Clear, 1, 6 (made of 1 and itself: 1 1), 7 (1 1 1), end; then three
        // bits are four from the code 8 on.
        let mut f = gif(6, 1, (6, 1), (0, 0), 0, &[]);
        // The head, the colours, an extension, the image's own head.
        f.truncate(13 + 12 + 8 + 11);
        let codes: [(u32, u32); 5] = [(4, 3), (1, 3), (6, 3), (7, 3), (5, 4)];
        let (mut held, mut have) = (0, 0);
        for (c, n) in codes {
            held |= c << have;
            have += n;
        }
        let [a, b, ..] = held.to_le_bytes();
        f.extend([2, a, b, 0, 0x3B]);
        assert_eq!(rows(&f), [[1, 1, 1, 1, 1, 1]]);
    }

    #[test]
    fn damaged_gifs_are_refused_or_cut_short() {
        let f = gif(3, 2, (3, 2), (0, 0), 0, &[0, 1, 2, 3, 2, 1]);
        for n in 0..f.len() {
            if let Some(g) = Gif::parse(&f[..n]) {
                g.dib(&mut vec![0; g.dib_size() as usize]);
            }
        }
        let mut seed = 1u32;
        for _ in 0..20_000 {
            let mut g = f.clone();
            for _ in 0..3 {
                seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
                let i = (seed >> 8) as usize % g.len();
                g[i] = (seed >> 20) as u8;
            }
            if let Some(g) = Gif::parse(&g).filter(|g| g.dib_size() < 1 << 20) {
                g.dib(&mut vec![0; g.dib_size() as usize]);
            }
        }
    }

    fn icons(list: &[(u8, u16, u8)]) -> Vec<u8> {
        let mut f = vec![0, 0, 1, 0, list.len() as u8, 0];
        let first = 6 + 16 * list.len();
        for (i, &(side, _, _)) in list.iter().enumerate() {
            f.extend([side, side, 0, 0, 1, 0, 9, 0, 20, 0, 0, 0]);
            f.extend(((first + 20 * i) as u32).to_le_bytes());
        }
        for &(_, depth, mark) in list {
            let mut image = [mark; 20];
            image[14..16].copy_from_slice(&depth.to_le_bytes());
            f.extend(image);
        }
        f
    }

    #[test]
    fn the_best_icon_is_chosen() {
        let f = icons(&[(16, 32, 1), (32, 4, 2), (32, 32, 3), (32, 8, 4), (48, 8, 5), (0, 32, 6)]);
        let mark = |side, depth| choose(&f, side, side, depth).unwrap().image[0];
        assert_eq!([mark(16, 32), mark(32, 32), mark(32, 8), mark(32, 4)], [1, 3, 4, 2]);
        // Nothing of one bit: the fewest colours.
        assert_eq!([mark(32, 1), mark(40, 32), mark(300, 32)], [2, 5, 6]);
        let e = choose(&f, 256, 256, 32).unwrap();
        assert_eq!((e.width, e.height, e.depth, e.hot), (256, 256, 32, [1, 9]));
    }

    #[test]
    fn a_written_icon_is_read_again() {
        for (hot, k) in [(None, Kind::Icon), (Some([3, 5]), Kind::Cursor)] {
            let mut f = icon_head([32, 256], 24, hot, 7).to_vec();
            f.extend([7; 7]);
            assert_eq!(kind(&f), Some(k));
            let e = choose(&f, 32, 32, 32).unwrap();
            assert_eq!((e.width, e.height, e.depth, e.image.len()), (32, 256, 24, 47));
            assert_eq!(e.hot, hot.unwrap_or([1, 24]));
            assert_eq!(e.image[..16], [40, 0, 0, 0, 32, 0, 0, 0, 0, 2, 0, 0, 1, 0, 24, 0]);
            assert_eq!(e.image[16..40], [0; 24]);
        }
    }

    #[test]
    fn an_icon_outside_the_file_is_none() {
        let mut f = icons(&[(16, 32, 1), (32, 4, 2)]);
        let n = f.len();
        assert_eq!(choose(&f[..n - 1], 32, 32, 32).unwrap().image[0], 1);
        f[18] = 0xFF;
        f[19] = 0xFF;
        assert_eq!(choose(&f, 16, 16, 32).unwrap().image[0], 2);
        assert_eq!(choose(&f[..6], 16, 16, 32), None);
        assert_eq!(choose(&f[..3], 16, 16, 32), None);
    }
}
