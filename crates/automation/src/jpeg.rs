//! JPEG pictures as device-independent bitmaps, by zune-jpeg (D1490).
//!
//! The only file that calls zune-jpeg, and so the only one whose code may use
//! the global allocator (`cargo xtask check-lints`): the decoder's own tables
//! and rows are in it. The pixels go into a block of the caller's.

use core::fmt;

use zune_jpeg::JpegDecoder;
use zune_jpeg::errors::DecodeErrors;
use zune_jpeg::zune_core::bytestream::ZCursor;
use zune_jpeg::zune_core::colorspace::ColorSpace;
use zune_jpeg::zune_core::options::DecoderOptions;

use crate::image::INFO;

/// The longest side that Windows takes (native run D24).
const SIDE: usize = 65_500;

/// The largest bitmap in bytes: one of 18,900 by 18,900 pixels. Windows takes
/// what is less than 2 GB, and answers `E_OUTOFMEMORY` to more (native run D24).
const MOST: u64 = 1 << 30;

/// Why a file is no picture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refused {
    /// The decoder found no memory, or the image is larger than any that a
    /// program shows.
    Memory,
    /// The file ends before its first pixel.
    Short,
    /// It has four colours (CMYK), which no bitmap has.
    Colours,
    /// Anything else is wrong with it.
    Damaged,
}

impl From<DecodeErrors> for Refused {
    fn from(e: DecodeErrors) -> Refused {
        match e {
            // How the decoder names every allocation that fails.
            DecodeErrors::FormatStatic(s) if s.starts_with("Could not allocate") => Refused::Memory,
            e if e.is_recoverable_eof() => Refused::Short,
            _ => Refused::Damaged,
        }
    }
}

/// A JPEG file whose headers are read.
pub struct Jpeg<'a> {
    decoder: JpegDecoder<ZCursor<&'a [u8]>>,
    width: usize,
    height: usize,
}

impl fmt::Debug for Jpeg<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Jpeg").field("width", &self.width).field("height", &self.height).finish_non_exhaustive()
    }
}

const COLOURS: usize = 3;
/// The marker at the end of an image.
const END: [u8; 2] = [0xFF, 0xD9];

impl<'a> Jpeg<'a> {
    pub fn parse(file: &'a [u8]) -> Result<Jpeg<'a>, Refused> {
        // The sizes of a JPEG are 16 bits; what they make together is checked
        // below, before any memory for the pixels is asked for.
        let options = DecoderOptions::default()
            .set_strict_mode(false)
            .set_max_width(u16::MAX.into())
            .set_max_height(u16::MAX.into())
            .jpeg_set_out_colorspace(ColorSpace::RGB);
        let mut decoder = JpegDecoder::new_with_options(ZCursor::new(file), options);
        decoder.decode_headers()?;
        let (width, height) = decoder.output_dimensions().ok_or(Refused::Damaged)?;
        match decoder.input_colorspace() {
            Some(ColorSpace::YCbCr | ColorSpace::RGB | ColorSpace::Luma) => {}
            Some(ColorSpace::CMYK | ColorSpace::YCCK) => return Err(Refused::Colours),
            _ => return Err(Refused::Damaged),
        }
        let frame = decoder.info().ok_or(Refused::Memory)?.sof;
        // Windows takes no lossless file, and no progressive one that is cut off
        // (native run D24).
        let whole = !frame.is_lossless() && (!frame.is_progressive() || file.windows(2).any(|w| w == END));
        if !whole || !(1..=SIDE).contains(&width) || !(1..=SIDE).contains(&height) {
            return Err(Refused::Damaged);
        }
        let jpeg = Jpeg { decoder, width, height };
        if jpeg.dib_size() <= MOST { Ok(jpeg) } else { Err(Refused::Memory) }
    }

    /// The bytes of a row, whose length is a multiple of four.
    fn stride(&self) -> usize {
        (self.width * COLOURS).next_multiple_of(4)
    }

    /// The size of the bitmap that [`dib`](Self::dib) fills in.
    pub fn dib_size(&self) -> u64 {
        u64::from(INFO) + self.stride() as u64 * self.height as u64
    }

    /// The image as a `CF_DIB` of 24 bits, in `out` of
    /// [`dib_size`](Self::dib_size) zero bytes. What a file that is cut off
    /// does not have is grey.
    pub fn dib(mut self, out: &mut [u8]) -> Result<(), Refused> {
        let (head, pixels) = out.split_at_mut(INFO as usize);
        let info = [INFO, self.width as u32, self.height as u32, 1 | 24 << 16];
        head.iter_mut().zip(info.iter().flat_map(|w| w.to_le_bytes())).for_each(|(o, b)| *o = b);
        let (packed, stride) = (self.width * COLOURS, self.stride());
        self.decoder.decode_into(&mut pixels[..packed * self.height])?;
        // The decoder gives no blue first for a grey file.
        pixels[..packed * self.height].as_chunks_mut::<COLOURS>().0.iter_mut().for_each(|p| p.swap(0, 2));
        // The rows lie close together, and the first is first: they are moved
        // to their places from the last on, and then the last comes first.
        for y in (0..self.height).rev() {
            pixels.copy_within(y * packed..(y + 1) * packed, y * stride);
            pixels[y * stride + packed..(y + 1) * stride].fill(0);
        }
        let (upper, lower) = pixels[..stride * self.height].split_at_mut(self.height / 2 * stride);
        for (first, last) in upper.chunks_exact_mut(stride).zip(lower.chunks_exact_mut(stride).rev()) {
            first.swap_with_slice(last);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    extern crate std;
    use std::vec;
    use std::vec::Vec;

    use super::*;

    /// The guest programs' files, which are the same bytes.
    const FILES: &str = include_str!("../../../tests/guest-progs/m11_typed_jpeg.h");
    /// What Windows made of them, row by row from the top (native run D12).
    const WINDOWS: &str = include_str!("../../../docs/m11-evidence/typed/D12/m11_typed_values_probe-stdout.txt");

    fn file(name: &str) -> Vec<u8> {
        let start = FILES.find(&std::format!("file_{name}[]")).unwrap();
        let (_, list) = FILES[start..].split_once('{').unwrap();
        let (list, _) = list.split_once('}').unwrap();
        list.split(',').map(str::trim).filter(|n| !n.is_empty()).map(number).collect()
    }

    fn number(n: &str) -> u8 {
        n.strip_prefix("0x").map_or_else(|| n.parse(), |h| u8::from_str_radix(h, 16)).unwrap()
    }

    fn dib(file: &[u8]) -> Result<Vec<u8>, Refused> {
        let jpeg = Jpeg::parse(file)?;
        let mut out = vec![0; jpeg.dib_size() as usize];
        jpeg.dib(&mut out)?;
        Ok(out)
    }

    /// The rows of a file's image from the top, as Windows' are printed: red,
    /// green, blue.
    fn rows(file: &[u8]) -> Vec<Vec<[u8; 3]>> {
        let out = dib(file).unwrap();
        let rows = out[INFO as usize..].chunks(60).rev();
        rows.map(|r| r[..57].as_chunks().0.iter().map(|&[b, g, r]| [r, g, b]).collect()).collect()
    }

    fn windows(name: &str) -> Vec<Vec<[u8; 3]>> {
        let title = std::format!("-- {name}");
        let pixel = |p: &str| u32::from_str_radix(p, 16).unwrap().to_be_bytes();
        let row = |l: &str| l.split_whitespace().map(pixel).map(|[_, r, g, b]| [r, g, b]).collect();
        WINDOWS.lines().skip_while(|l| *l != title).skip(4).take(13).map(row).collect()
    }

    #[test]
    fn the_pixels_are_those_of_windows() {
        for name in ["colour", "halved", "progressive", "grey", "spoilt"] {
            assert_eq!(rows(&file(name)), windows(name), "{name}");
        }
    }

    #[test]
    fn a_file_without_its_end_has_the_rows_before_it() {
        // Windows' other rows have one colour, which is not known to be a rule.
        for name in ["cut", "noend"] {
            assert_eq!(rows(&file(name))[..8], windows(name)[..8], "{name}");
        }
        assert_eq!(rows(&file("cut"))[8..].concat(), [[0x80; 3]; 5 * 19]);
        assert_eq!(rows(&file("noend")), rows(&file("colour")));
    }

    #[test]
    fn the_head_is_that_of_a_bitmap() {
        let out = dib(&file("colour")).unwrap();
        assert_eq!(out[..20], [40, 0, 0, 0, 19, 0, 0, 0, 13, 0, 0, 0, 1, 0, 24, 0, 0, 0, 0, 0]);
        assert_eq!(out[20..INFO as usize], [0; 20]);
        // What fills up a row is 0.
        assert!(out[INFO as usize..].chunks(60).all(|r| r[57..] == [0; 3]));
    }

    #[test]
    fn files_that_are_no_picture_are_refused() {
        for (name, why) in [
            ("cmyk", Refused::Colours),
            ("ycck", Refused::Colours),
            ("headless", Refused::Short),
            ("png", Refused::Damaged),
        ] {
            assert_eq!(dib(&file(name)), Err(why), "{name}");
        }
        assert_eq!(dib(&[]), Err(Refused::Short));
    }

    /// What Windows answers to a file cut off after each of its bytes, or with
    /// each byte of its head changed (native run D24): the parts of
    /// `m11_typed_picture_probe` named `part`, the `n`th list of runs.
    fn answers(part: &str, n: usize) -> Vec<u32> {
        const RUN: &str = include_str!("../../../docs/m11-evidence/typed/D24/m11_typed_picture_probe-stdout.txt");
        let title = std::format!("-- {part}");
        let lines = RUN.lines().skip_while(|l| *l != title).skip(1).take_while(|l| !l.starts_with("-- "));
        let mut lists: Vec<Vec<u32>> = Vec::new();
        for l in lines.filter(|l| l.contains(" to ")) {
            let (from, rest) = l.trim().split_once(" to ").unwrap();
            let (to, answer) = rest.split_once(": ").unwrap();
            let (from, to): (usize, usize) = (from.parse().unwrap(), to.parse().unwrap());
            if from == 0 {
                lists.push(Vec::new());
            }
            let answer = u32::from_str_radix(answer, 16).unwrap();
            lists.last_mut().unwrap().extend((from..=to).map(|_| answer));
        }
        lists.swap_remove(n)
    }

    fn answer(file: &[u8]) -> u32 {
        match dib(file) {
            Ok(_) => 0,
            Err(Refused::Short) => 0x8000_FFFF,
            Err(Refused::Memory) => 0x8007_000E,
            Err(Refused::Colours | Refused::Damaged) => 0x8000_4005,
        }
    }

    #[test]
    fn files_that_are_cut_off_are_answered_as_by_windows() {
        for (n, name) in ["colour", "progressive"].into_iter().enumerate() {
            let (f, windows) = (file(name), answers("cuts", n));
            assert_eq!(windows.len(), f.len() + 1);
            // Without its first two bytes it is no JPEG.
            for i in 2..=f.len() {
                assert_eq!(answer(&f[..i]), windows[i], "{name}, {i}");
            }
        }
    }

    /// Where a byte is changed in a file's head and the answer is not that of
    /// Windows: lengths of segments that are a little too large or too small, which
    /// each decoder forgives in its own way.
    const FORGIVEN: [&[usize]; 2] = [
        &[5, 177, 178, 201, 202, 245, 246, 249, 270, 271],
        &[23, 92, 177, 181, 201, 205, 245, 249, 270, 274, 334, 336],
    ];

    #[test]
    fn damaged_heads_are_answered_as_by_windows() {
        type Change = fn(u8) -> u8;
        let ways: [(&str, Change); 2] = [("damaged-0", |_| 0), ("damaged-2", |b| b ^ 1)];
        let f = file("colour");
        for ((part, change), forgiven) in ways.into_iter().zip(FORGIVEN) {
            let windows = answers(part, 0);
            for i in (2..windows.len()).filter(|i| !forgiven.contains(i)) {
                let mut g = f.clone();
                g[i] = change(g[i]);
                assert_eq!(answer(&g), windows[i], "{part}, {i}");
            }
        }
    }

    /// Where the head of the frame has the height, the width, and the number
    /// of components.
    fn frame(file: &[u8]) -> usize {
        file.windows(2).position(|w| w == [0xFF, 0xC0]).unwrap() + 5
    }

    #[test]
    fn a_size_that_is_too_large_is_refused_before_it_is_allocated() {
        let mut f = file("colour");
        let at = frame(&f);
        let mut sized = |h: u16, w: u16| {
            f[at..at + 2].copy_from_slice(&h.to_be_bytes());
            f[at + 2..at + 4].copy_from_slice(&w.to_be_bytes());
            Jpeg::parse(&f).map(|j| j.dib_size())
        };
        assert_eq!(sized(0xFFFF, 1), Err(Refused::Damaged));
        assert_eq!(sized(1, 0xFFFF), Err(Refused::Damaged));
        assert_eq!(sized(65_500, 65_500), Err(Refused::Memory));
        assert_eq!(sized(20_000, 20_000), Err(Refused::Memory));
        assert_eq!(sized(16_384, 16_384), Ok(40 + 3 * (1 << 28)));
        assert_eq!(sized(1, 65_500), Ok(40 + 196_500));
        assert_eq!(sized(13, 0), Err(Refused::Damaged));
        assert!(sized(0, 19).is_err());
    }

    #[test]
    fn damaged_files_are_refused_or_cut_short() {
        // `JPEG_ROUNDS` asks for more than a debug build has time for.
        let rounds = std::env::var("JPEG_ROUNDS").map_or(2_000, |n| n.parse().unwrap());
        let mut seed = 1u32;
        let mut random = || {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            (seed >> 8) as usize
        };
        for name in ["colour", "halved", "progressive", "grey", "cmyk", "ycck"] {
            let f = file(name);
            for n in 0..f.len() {
                let _ = dib(&f[..n]);
            }
            let scan = f.windows(2).position(|w| w == [0xFF, 0xDA]).unwrap();
            for round in 0..rounds {
                let mut g = f.clone();
                // Every second file is damaged in its tables and sizes alone.
                let within = if round % 2 == 0 { scan + 14 } else { g.len() };
                for _ in 0..=round % 4 {
                    g[random() % within] = random() as u8;
                }
                if random() % 8 == 0 {
                    g.truncate(random() % g.len());
                }
                if Jpeg::parse(&g).is_ok_and(|j| j.dib_size() < 1 << 20) {
                    let _ = dib(&g);
                }
            }
        }
    }
}
