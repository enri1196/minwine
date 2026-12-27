//! The formats against their specifications, and records that lie.

use crate::dib::Dib;
use crate::emf::{self, emr};
use crate::op::{Arc, Blt, BltKind, Chars, Image, Ints, Object, Op, PathOp, Point, Points, Poly, Rgn, State, Text};
use crate::wmf::{self, meta};
use crate::{Writer, embed, emf_record, wmf_record, wmf_region};
use std::alloc::Global;
use std::vec;
use std::vec::Vec;

type W = Writer<Global>;

fn one(kind: u32, fields: impl FnOnce(&mut W)) -> Vec<u8> {
    let mut w = Writer::new(Global);
    fields(w.emf(kind));
    w.end_emf();
    w.into_bytes()
}

fn word(kind: u16, fields: impl FnOnce(&mut W)) -> Vec<u8> {
    let mut w = Writer::new(Global);
    fields(w.wmf(kind));
    w.end_wmf();
    w.into_bytes()
}

/// A metafile of `middle` between a header and an end with one colour.
fn whole(middle: &[Vec<u8>]) -> Vec<u8> {
    let mut b = vec![0; emf::HEADER_3];
    middle.iter().for_each(|m| b.extend(m));
    b.extend(one(emr::EOF, |w| {
        w.u32(1).u32(16).u32(0x0011_2233).u32(24);
    }));
    let h = emf::Header {
        size: emf::HEADER_3 as u32,
        bounds: [1, 2, 3, 4],
        frame: [5, 6, 7, 8],
        bytes: b.len() as u32,
        records: middle.len() as u32 + 2,
        handles: 1,
        palette: 1,
        device: (1024, 768),
        millimeters: (270, 203),
        micrometers: (270_933, 203_200),
        ..emf::Header::default()
    };
    b[..emf::HEADER_3].copy_from_slice(&h.to_bytes());
    b
}

/// A DIB of 2 by 2 pixels of 32 bits, and its bits.
fn dib32(height: i32) -> (Vec<u8>, Vec<u8>) {
    let mut w = Writer::new(Global);
    w.u32(40).i32(2).i32(height).u16(1).u16(32).i32s(&[0; 6]);
    (w.into_bytes(), (0..16).collect())
}

#[test]
fn a_header_is_read_as_it_is_written() {
    let b = whole(&[one(emr::SAVEDC, |_| ())]);
    let h = emf::check(&b).unwrap();
    assert_eq!((h.bytes as usize, h.records, h.micrometers), (b.len(), 3, (270_933, 203_200)));
    assert_eq!(h.to_bytes()[..], b[..emf::HEADER_3]);
    let kinds: Vec<u32> = emf::records(&b).map(emf::kind).collect();
    assert_eq!(kinds, [emr::HEADER, emr::SAVEDC, emr::EOF]);
    let end = emf::records(&b).last().unwrap();
    assert_eq!(emf::palette(end, 1), Some(&[0x33, 0x22, 0x11, 0][..]));
    assert_eq!(emf::palette(end, 2), None);
    // What follows the end is not part of it, nor is a wrong count taken.
    let mut more = b.clone();
    more.extend([1, 2, 3, 4]);
    more[52] = 99;
    let h = emf::check(&more).unwrap();
    assert_eq!((h.bytes as usize, h.records), (b.len(), 3));
}

#[test]
fn bytes_that_are_no_enhanced_metafile() {
    let good = whole(&[one(emr::SAVEDC, |_| ())]);
    let bad = |at: usize, v: u32| {
        let mut b = good.clone();
        b[at..at + 4].copy_from_slice(&v.to_le_bytes());
        assert_eq!(emf::check(&b), None, "{v:#x} at {at}");
    };
    bad(0, 2);
    bad(40, 0);
    for size in [0, 84, 90, 1 << 20, u32::MAX] {
        bad(4, size);
    }
    for size in [0, 100, good.len() as u32 + 4, u32::MAX] {
        bad(48, size);
    }
    bad(56, 0);
    bad(68, 2);
    bad(68, u32::MAX);
    // The record in the middle: no type, no size, one of its own.
    bad(108, 0);
    for size in [0, 4, 7, 9, 1000, u32::MAX] {
        bad(112, size);
    }
    // No end.
    bad(116, 33);
    for n in 0..good.len() {
        assert_eq!(emf::check(&good[..n]), None);
    }
    assert_eq!(emf::check(&[]), None);
}

#[test]
fn a_description_lies_within_the_header() {
    let mut b = whole(&[]);
    let text: Vec<u8> = "a\0b\0\0".encode_utf16().flat_map(u16::to_le_bytes).collect();
    let mut h = emf::Header::read(&b).unwrap();
    h.size += 12;
    h.bytes += 12;
    h.description = (5, 108);
    b.splice(108..108, text.iter().copied().chain([0, 0]));
    b[..108].copy_from_slice(&h.to_bytes());
    let h = emf::check(&b).unwrap();
    assert_eq!(h.description(&b), Some(&text[..]));
    for d in [(5, 112), (7, 108), (u32::MAX, 108), (5, u32::MAX), (0, 108), (5, 0)] {
        let h = emf::Header { description: d, ..h };
        assert_eq!(h.description(&b), None, "{d:?}");
    }
    // One right after the first version's fields: the later ones are not.
    let h = emf::Header { description: (5, 88), ..h };
    b[..108].copy_from_slice(&h.to_bytes());
    assert_eq!(emf::Header::read(&b).unwrap().micrometers, (0, 0));
}

#[test]
fn enhanced_records_say_what_they_do() {
    let r = one(emr::POLYGON16, |w| {
        w.i32s(&[0; 4]).u32(2).words(&[1, -2, 3, 4]);
    });
    let Some(Op::Poly(Poly::Polygon, p)) = emf::decode(&r) else { panic!() };
    assert_eq!(p.iter().collect::<Vec<_>>(), [(1, -2), (3, 4)]);
    let r = one(emr::POLYDRAW, |w| {
        w.i32s(&[0; 4]).u32(1).i32s(&[7, 8]).put(&[6]);
    });
    assert!(matches!(emf::decode(&r), Some(Op::PolyDraw(p, [6])) if p.len() == 1));
    let polys = |counts: [i32; 2], total: i32| {
        one(emr::POLYPOLYLINE, |w| {
            w.i32s(&[0; 4]).i32s(&[2, total]).i32s(&counts).i32s(&[0; 8]);
        })
    };
    assert!(matches!(emf::decode(&polys([2, 2], 4)), Some(Op::PolyPoly { closed: false, .. })));
    for (counts, total) in [([2, 1], 4), ([4, 0], 4), ([5, -1], 4), ([3, 3], 6), ([i32::MAX, i32::MAX], -2)] {
        assert_eq!(emf::decode(&polys(counts, total)), None, "{counts:?} {total}");
    }
    let r = one(emr::SCALEWINDOWEXTEX, |w| {
        w.i32s(&[1, 2, 3, 4]);
    });
    assert_eq!(emf::decode(&r), Some(Op::Scale { window: true, num: (1, 3), den: (2, 4) }));
    let r = one(emr::EXTSELECTCLIPRGN, |w| {
        w.i32s(&[0, 5]);
    });
    assert_eq!(emf::decode(&r), Some(Op::SelectClip(None, 5)));
    let r = one(emr::GRADIENTFILL, |w| {
        w.i32s(&[0; 4]).i32s(&[2, 1, 0]).put(&[1; 32]).i32s(&[0, 1]);
    });
    assert!(
        matches!(emf::decode(&r), Some(Op::Gradient { vertices, mesh, .. }) if vertices.len() == 32 && mesh.len() == 8)
    );
    let r = one(200, |_| ());
    assert_eq!(emf::decode(&r), Some(Op::Unknown));
}

#[test]
fn text_records_have_their_text() {
    let text = |chars: u32, dx: u32, n: u32| {
        one(emr::EXTTEXTOUTW, |w| {
            w.i32s(&[0; 4]).u32(1).f32(2.0).f32(3.0).i32s(&[4, 5]).u32(n).u32(chars).u32(0).i32s(&[0; 4]).u32(dx);
            w.words(&[65, 66]).i32s(&[9, 10]);
        })
    };
    let r = text(76, 80, 2);
    let Some(Op::Text(t)) = emf::decode(&r) else { panic!() };
    assert_eq!((t.at, t.chars, t.mode, t.scale), ((4, 5), Chars::Wide(&[65, 0, 66, 0]), 1, (2.0, 3.0)));
    assert_eq!(t.dx.unwrap().iter().collect::<Vec<_>>(), [9, 10]);
    assert!(matches!(emf::decode(&text(76, 0, 2)), Some(Op::Text(t)) if t.dx.is_none()));
    for (chars, dx, n) in [(86, 0, 2), (76, 84, 2), (76, 0, 0x8000_0001), (u32::MAX, 0, 1), (76, u32::MAX, 1)] {
        assert_eq!(emf::decode(&text(chars, dx, n)), None, "{chars} {dx} {n}");
    }
    let r = one(emr::SMALLTEXTOUT, |w| {
        w.i32s(&[1, 2, 3, 0x300 | 2, 1]).f32(1.0).f32(1.0).put(b"abc");
    });
    assert!(matches!(emf::decode(&r), Some(Op::Text(t)) if t.chars == Chars::Low(b"abc") && t.options == 0));
    let r = one(emr::POLYTEXTOUTA, |w| {
        w.i32s(&[0; 4]).u32(1).f32(1.0).f32(1.0).u32(2);
        for at in [120, 122] {
            w.i32s(&[0, 0, 2, at, 0, 0, 0, 0, 0, 0]);
        }
        w.put(b"wxyz");
    });
    let Some(Op::PolyText(p)) = emf::decode(&r) else { panic!() };
    assert_eq!([0, 1].map(|i| p.get(i).unwrap().chars), [Chars::Ansi(b"wx"), Chars::Ansi(b"yz")]);
    assert_eq!(p.get(2), None);
}

#[test]
fn bitmaps_must_fit_their_records() {
    let (info, bits) = dib32(-2);
    let d = Dib::new(&info, &bits, 0).unwrap();
    assert_eq!((d.width, d.height, d.top_down, d.stride()), (2, 2, true, Some(8)));
    assert_eq!(Dib::new(&info, &bits[..15], 0), None);
    assert!(Dib::scans(&info, &bits[..8], 0, 1).is_some());
    assert_eq!(Dib::new(&info[..39], &bits, 0), None);
    let with = |at: usize, v: u32| {
        let mut i = info.clone();
        i[at..at + 4].copy_from_slice(&v.to_le_bytes());
        i
    };
    for (at, v) in [(0, 11), (0, 39), (0, u32::MAX), (4, 0), (4, u32::MAX), (4, 0x7FFF_FFFF), (8, 0), (8, 0x8000_0000)]
    {
        assert_eq!(Dib::new(&with(at, v), &bits, 0), None, "{v:#x} at {at}");
    }
    use crate::dib::sizes;
    assert_eq!((sizes(&info, 0, 9), sizes(&info, 0, 1)), (Some((40, 16)), Some((40, 8))));
    assert_eq!(
        (sizes(&with(12, 1 | 8 << 16), 0, 9), sizes(&with(12, 1 | 8 << 16), 1, 9)),
        (Some((1064, 8)), Some((552, 8)))
    );
    assert_eq!((sizes(&info[..35], 0, 9), sizes(&with(16, 1), 0, 9)), (None, Some((40, 0))));
    // Coded bits are as many as their header says, and that many are there: a
    // drawing on another metafile reads them by the header.
    let coded = |size: u32| {
        let mut i = with(12, 1 | 8 << 16);
        i[16..20].copy_from_slice(&1u32.to_le_bytes());
        i[20..24].copy_from_slice(&size.to_le_bytes());
        i.extend([0; 1024]);
        i
    };
    for (size, whole) in [(16, true), (3, true), (0, false), (17, false), (5000, false), (u32::MAX, false)] {
        assert_eq!(Dib::new(&coded(size), &bits, 0).is_some(), whole, "{size} coded");
    }
    // Another number of rows, in either header.
    let mut i = with(0, 0);
    crate::dib::set_height(&mut i, 7);
    assert_eq!(i[8..12], 7u32.to_le_bytes());
    let mut i = [12, 0, 0, 0, 5, 0, 9, 0, 1, 0, 24, 0];
    crate::dib::set_height(&mut i, 7);
    assert_eq!(i, [12, 0, 0, 0, 5, 0, 7, 0, 1, 0, 24, 0]);
    // A colour table of 256 where there is none.
    assert_eq!(Dib::new(&with(12, 1 | 8 << 16), &bits, 0), None);
    // The used count is not believed past the format's.
    let mut b = with(12, 1 | 1 << 16);
    b[32..36].copy_from_slice(&u32::MAX.to_le_bytes());
    b.extend([0; 8]);
    assert!(Dib::new(&b, &bits, 0).is_some());
    // BITMAPCOREHEADER with its table of three bytes a colour.
    let mut w = Writer::new(Global);
    w.u32(12).words(&[9, 1, 1, 1]).put(&[0; 6]).put(&[0xFF, 0x80, 0, 0]);
    let core = w.into_bytes();
    let d = Dib::packed(&core, 0).unwrap();
    assert_eq!((d.width, d.stride(), d.bits), (9, Some(4), &[0xFF, 0x80, 0, 0][..]));

    let blt = |offsets: [u32; 4]| {
        one(emr::BITBLT, |w| {
            w.i32s(&[0; 4]).i32s(&[1, 2, 3, 4]).u32(emf::SRCCOPY).i32s(&[5, 6]);
            w.i32s(&[0; 6]).u32(7).u32(0);
            offsets.into_iter().for_each(|o| {
                w.u32(o);
            });
            w.put(&info).put(&bits);
        })
    };
    let r = blt([100, 40, 140, 16]);
    let Some(Op::Blt(b)) = emf::decode(&r) else { panic!() };
    assert_eq!((b.at, b.size, b.from, b.from_size, b.bk), ((1, 2), (3, 4), (5, 6), (3, 4), 7));
    assert!(matches!(b.image, Some(Image::Dib(d)) if d.bits == bits));
    assert!(matches!(emf::decode(&blt([0; 4])), Some(Op::Blt(b)) if b.image.is_none()));
    for o in [[100, 41, 141, 16], [u32::MAX, 40, 140, 16], [100, 40, 140, u32::MAX], [100, 40, 0xFFFF_FFF0, 16]] {
        assert_eq!(emf::decode(&blt(o)), None, "{o:?}");
    }
}

#[test]
fn a_windows_metafile_has_words() {
    let mut b = wmf::Header { version: 0x300, size: 0, objects: 1, max_record: 0 }.to_bytes().to_vec();
    b.extend(word(meta::LINETO, |w| {
        w.words(&[-2, 1]);
    }));
    let eof = word(meta::EOF, |_| ());
    b.extend(&eof);
    assert_eq!(wmf::check(&b), Some(b.len()));
    let r: Vec<_> = wmf::records(&b).collect();
    assert_eq!((r.len(), wmf::decode(r[0])), (1, Some(Op::LineTo((1, -2)))));
    for n in 0..b.len() {
        assert_eq!(wmf::check(&b[..n]), None);
    }
    for (at, v) in [(0, 3), (2, 8), (4, 0x200), (18, 0), (18, 2), (18, 0xFFFF), (21, 0x80)] {
        let mut bad = b.clone();
        bad[at..at + 2].copy_from_slice(&u16::to_le_bytes(v));
        assert_eq!(wmf::check(&bad), None, "{v:#x} at {at}");
    }

    let text = word(meta::EXTTEXTOUT, |w| {
        w.words(&[2, 1, 3, 2, 10, 11, 12, 13]).put(b"abc\0").words(&[5, 6, 7]);
    });
    let Some(Op::Text(t)) = wmf::decode(&text) else { panic!() };
    assert_eq!((t.at, t.rect, t.chars), ((1, 2), [10, 11, 12, 13], Chars::Ansi(b"abc")));
    assert_eq!(t.dx.unwrap().iter().sum::<i32>(), 18);
    let text = word(meta::TEXTOUT, |w| {
        w.word(3).put(b"abc\0").words(&[2, 1]);
    });
    assert!(matches!(wmf::decode(&text), Some(Op::Text(t)) if t.at == (1, 2)));

    let polys = |counts: [i32; 2]| {
        word(meta::POLYPOLYGON, |w| {
            w.word(2).words(&counts).words(&[0; 8]);
        })
    };
    assert!(matches!(wmf::decode(&polys([2, 2])), Some(Op::PolyPoly { points, .. }) if points.len() == 4));
    for bad in [[2, 3], [0, 4], [-1, 4], [i32::from(i16::MAX), 2]] {
        assert_eq!(wmf::decode(&polys(bad)), None, "{bad:?}");
    }

    let arc = word(meta::ARC, |w| {
        w.words(&[8, 7, 6, 5, 4, 3, 2, 1]);
    });
    assert_eq!(wmf::decode(&arc), Some(Op::Arc(crate::op::Arc::Arc, [1, 2, 3, 4], (5, 6), (7, 8))));
    let color = word(meta::SETBKCOLOR, |w| {
        w.u32(0x0012_3456);
    });
    assert_eq!(wmf::decode(&color), Some(Op::State(State::BkColor, 0x12_3456)));
    let org = word(meta::SETWINDOWORG, |w| {
        w.words(&[2, 1]);
    });
    assert_eq!(wmf::decode(&org), Some(Op::Point(Point::WindowOrg, (1, 2))));
}

#[test]
fn a_blit_without_a_bitmap_has_a_spare_word() {
    let r = word(meta::DIBBITBLT, |w| {
        w.u32(0x0042).words(&[1, 2, 99, 3, 4, 5, 6]);
    });
    assert_eq!(r.len(), 2 * (9 + 3));
    let Some(Op::Blt(b)) = wmf::decode(&r) else { panic!() };
    assert_eq!((b.rop, b.from, b.size, b.at, b.image), (0x42, (2, 1), (4, 3), (6, 5), None));
    let (info, bits) = dib32(2);
    let r = word(meta::DIBSTRETCHBLT, |w| {
        w.u32(emf::SRCCOPY).words(&[1, 2, 3, 4, 5, 6, 7, 8]).put(&info).put(&bits);
    });
    let Some(Op::Blt(b)) = wmf::decode(&r) else { panic!() };
    assert_eq!((b.from_size, b.from, b.size, b.at), ((2, 1), (4, 3), (6, 5), (8, 7)));
    assert!(matches!(b.image, Some(Image::Dib(d)) if d.height == 2 && !d.top_down));
    // A Bitmap16 of 17 by 2 pixels: four bytes a row.
    let ddb = |stride: i32, len: usize| {
        word(meta::BITBLT, |w| {
            w.u32(emf::SRCCOPY).words(&[0, 0, 2, 17, 0, 0]).words(&[0, 17, 2, stride]).put(&[1, 1]).put(&vec![7; len]);
        })
    };
    assert!(
        matches!(wmf::decode(&ddb(4, 8)), Some(Op::Blt(b)) if matches!(b.image, Some(Image::Ddb { width: 17, .. })))
    );
    assert_eq!(wmf::decode(&ddb(4, 6)), None);
    assert_eq!(wmf::decode(&ddb(3, 8)), None);
}

#[test]
fn a_region_object_is_its_scans() {
    let region = |count: i32, last: i32| {
        word(meta::CREATEREGION, |w| {
            w.words(&[0, 6]).u32(0).words(&[0, count, 4, 0, 0, 9, 9]);
            w.words(&[4, 0, 3, 1, 2, 5, 6, 4]).words(&[2, 3, 9, 0, 9, last]);
        })
    };
    let r = region(2, 2);
    let Some(Op::Create(None, Object::Region(s))) = wmf::decode(&r) else { panic!() };
    assert_eq!(s.rects().collect::<Vec<_>>(), [[1, 0, 2, 3], [5, 0, 6, 3], [0, 3, 9, 9]]);
    assert_eq!(wmf::decode(&region(3, 2)), None);
    assert_eq!(wmf::decode(&region(-1, 2)), None);
    assert_eq!(wmf::decode(&region(2, 4)), None, "the second count");
    assert_eq!(
        wmf::decode(&word(meta::PAINTREGION, |w| {
            w.word(3);
        })),
        Some(Op::PaintRgn(Rgn::Index(3)))
    );
}

/// Read everything an operation points at.
fn walk(op: &Op) -> usize {
    1 + reached(op)
}

fn reached(op: &Op) -> usize {
    let text = |t: &crate::op::Text| t.chars.len() + t.dx.map_or(0, |d| d.iter().filter(|&v| v != 0).count());
    match op {
        Op::Poly(_, p) | Op::PolyDraw(p, _) => p.iter().filter(|p| p.0 != 0).count(),
        Op::PolyPoly { counts, points, .. } => {
            assert_eq!(counts.iter().map(|c| c as usize).sum::<usize>(), points.len());
            points.iter().count()
        }
        Op::Text(t) => text(t),
        Op::PolyText(p) => (0..p.count).filter_map(|i| p.get(i)).map(|t| text(&t)).sum(),
        Op::Create(_, Object::Region(s)) => s.rects().count(),
        Op::Create(_, Object::ExtPen { dashes, .. }) => dashes.iter().count(),
        _ => 0,
    }
}

/// Every record type with sizes cut anywhere and fields of any value: a
/// record decodes or it does not, and what it decodes to lies within it.
#[test]
fn no_record_reaches_outside_itself() {
    let mut seed = 0x9E37_79B9_7F4A_7C15u64;
    let mut next = move || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed
    };
    let mut decoded = 0;
    for round in 0..400u32 {
        let len = (next() % 60) as usize;
        let mut fields = Vec::new();
        for _ in 0..len {
            // Small numbers, sizes and offsets that may fit, extremes.
            let v = match next() % 8 {
                0 => next() as u32,
                1 => u32::MAX - (next() % 4) as u32,
                2 => 0x8000_0000,
                3 | 4 => (next() % 256) as u32,
                5 => 40,
                _ => (next() % 4) as u32,
            };
            fields.extend(v.to_le_bytes());
        }
        for kind in 0..=130 {
            let r = one(kind, |w| {
                w.put(&fields);
            });
            decoded += emf::decode(&r).map_or(0, |op| walk(&op));
        }
        for kind in 0..=0xFF {
            let r = word(kind | (round as u16 & 0xF) << 8, |w| {
                w.put(&fields);
            });
            decoded += wmf::decode(&r).map_or(0, |op| walk(&op));
        }
    }
    assert!(decoded > 10_000, "{decoded} records decoded");
}

fn le(v: &[i32]) -> Vec<u8> {
    v.iter().flat_map(|v| v.to_le_bytes()).collect()
}

fn le16(v: &[i16]) -> Vec<u8> {
    v.iter().flat_map(|v| v.to_le_bytes()).collect()
}

/// A RGNDATA of `rects` with their bounds.
fn region(rects: &[[i32; 4]]) -> Vec<u8> {
    let edge = |i: usize, f: fn(i32, i32) -> i32| rects.iter().map(|r| r[i]).reduce(f).unwrap_or(0);
    let bounds = [edge(0, i32::min), edge(1, i32::min), edge(2, i32::max), edge(3, i32::max)];
    let n = rects.len() as i32;
    [&[32, 1, n, 16 * n][..], &bounds, rects.as_flattened()].concat().iter().flat_map(|v| v.to_le_bytes()).collect()
}

const ID: [f32; 6] = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];

#[test]
fn an_enhanced_record_says_what_was_written() {
    let (info, bits) = dib32(2);
    let dib = Dib::new(&info, &bits, 0).unwrap();
    let mask_bits = [0x80, 0, 0, 0, 0x40, 0, 0, 0];
    let mut mask_info = info.clone();
    mask_info[14] = 1;
    mask_info.extend([0, 0, 0, 0, 255, 255, 255, 0]);
    let mask = Dib::new(&mask_info, &mask_bits, 0).unwrap();
    let (near, far) = (le16(&[1, -2, 3, 4]), le(&[1, -2, 70_000, 4]));
    let (near, far) = (Points::new(&near, true), Points::new(&far, false));
    let (counts, rgn) = (le(&[2]), region(&[[1, 2, 3, 4]]));
    let dx = le(&[5, 6, 7]);
    let blt = |kind, from_size, m: bool| {
        Op::Blt(Blt {
            kind,
            at: if matches!(kind, BltKind::Plg(_)) { (0, 0) } else { (1, 2) },
            size: if matches!(kind, BltKind::Plg(_)) { (0, 0) } else { (3, 4) },
            rop: emf::SRCCOPY,
            from: (5, 6),
            from_size,
            xform: [2.0, 0.0, 0.0, 1.0, 3.0, 4.0],
            bk: 0x123456,
            image: Some(Image::Dib(dib)),
            mask: m.then_some(((7, 8), mask)),
        })
    };
    let text = |chars, dx| {
        Op::Text(Text { at: (1, 2), options: 6, rect: [1, 2, 3, 4], chars, dx, mode: 2, scale: (1.5, 2.5) })
    };
    let ext = |dib, dashes| Object::ExtPen { style: 1, width: 2, brush: 3, color: 0, hatch: 5, dib, dashes };
    let raw = [7u8; 588];
    let ops = [
        Op::Comment(b"abcd"),
        Op::Comment(b""),
        Op::Save,
        Op::Restore(-1),
        Op::State(State::MiterLimit, 1.5f32.to_bits()),
        Op::State(State::ArcDirection, 2),
        Op::Point(Point::BrushOrg, (3, -4)),
        Op::Scale { window: false, num: (1, 2), den: (3, 4) },
        Op::World([1.0, 2.0, 3.0, 4.0, 5.0, 6.0]),
        Op::ModifyWorld(ID, 2),
        Op::ColorAdjust(&raw[..24]),
        Op::ExcludeClip([1, 2, 3, 4]),
        Op::IntersectClip([1, 2, 3, 4]),
        Op::OffsetClip((1, 2)),
        Op::MetaRgn,
        Op::SelectClip(None, 5),
        Op::SelectClip(Some(Rgn::Data(&rgn)), 1),
        Op::SelectClipPath(5),
        Op::Path(PathOp::Begin),
        Op::Path(PathOp::StrokeAndFill),
        Op::LineTo((1, 2)),
        Op::Rectangle([1, 2, 3, 4]),
        Op::RoundRect([1, 2, 3, 4], (5, 6)),
        Op::Arc(Arc::To, [1, 2, 3, 4], (5, 6), (7, 8)),
        Op::AngleArc { center: (1, 2), radius: 3, start: 4.0, sweep: 5.0 },
        Op::Poly(Poly::Polygon, near),
        Op::Poly(Poly::BezierTo, near),
        Op::Poly(Poly::Line, far),
        Op::PolyPoly { closed: true, counts: Ints::new(&counts, false), points: near },
        Op::PolyPoly { closed: false, counts: Ints::new(&counts, false), points: far },
        Op::PolyDraw(near, &[6, 2]),
        Op::PolyDraw(far, &[6, 2]),
        Op::SetPixel((1, 2), 3),
        Op::FloodFill { at: (1, 2), color: 3, mode: 1 },
        Op::FillRgn(Rgn::Data(&rgn), 3),
        Op::FrameRgn(Rgn::Data(&rgn), 3, (4, 5)),
        Op::InvertRgn(Rgn::Data(&rgn)),
        Op::PaintRgn(Rgn::Data(&rgn)),
        Op::Gradient { vertices: &raw[..48], mesh: &raw[..12], count: 1, mode: 2 },
        Op::Gradient { vertices: &raw[..32], mesh: &raw[..8], count: 1, mode: 1 },
        text(Chars::Wide(&[65, 0, 66, 0, 67, 0]), Some(Ints::new(&dx, false))),
        text(Chars::Ansi(b"abc"), None),
        blt(BltKind::Blt, (3, 4), false),
        blt(BltKind::Blt, (6, 8), false),
        blt(BltKind::Mask, (3, 4), true),
        blt(BltKind::Plg([(1, 2), (3, 4), (5, 6)]), (7, 8), true),
        blt(BltKind::Alpha, (6, 8), false),
        blt(BltKind::Transparent, (3, 4), false),
        Op::SetDibits { at: (1, 2), from: (3, 4), size: (5, 6), start: 0, lines: 2, dib },
        Op::StretchDib { at: (1, 2), size: (3, 4), from: (5, 6), from_size: (7, 8), rop: 9, dib },
        Op::Create(Some(1), Object::Pen { style: 1, width: 2, color: 3 }),
        Op::Create(Some(1), Object::Brush { style: 1, color: 2, hatch: 3 }),
        Op::Create(Some(1), ext(None, Ints::new(&dx, false))),
        Op::Create(Some(1), ext(Some(dib), Ints::new(&[], false))),
        Op::Create(Some(1), Object::Pattern { image: Image::Dib(mask), mono: true }),
        Op::Create(Some(1), Object::Pattern { image: Image::Dib(dib), mono: false }),
        Op::Create(Some(1), Object::FontW(&raw[..320])),
        Op::Create(Some(1), Object::Palette(&raw[..8])),
        Op::Create(Some(1), Object::ColorSpace { wide: true, data: &raw }),
        Op::Select(emf::STOCK | 5),
        Op::SelectPalette(1),
        Op::Delete(1),
        Op::SelectColorSpace(1),
        Op::DeleteColorSpace(1),
        Op::RealizePalette,
        Op::PaletteEntries { index: Some(1), start: 2, entries: &raw[..8], animate: false },
        Op::ResizePalette(Some(1), 5),
    ];
    let mut w = Writer::new(Global);
    for op in &ops {
        assert!(emf_record(&mut w, op, [1, 2, 3, 4]), "{op:?}");
    }
    let mut n = 0;
    for (r, op) in emf::records(w.bytes()).zip(&ops) {
        assert_eq!(emf::decode(r).as_ref(), Some(op));
        n += 1;
    }
    assert_eq!((n, w.records() as usize), (ops.len(), ops.len()));
    // What only the other format has.
    let before = w.bytes().len();
    for op in [
        Op::Nothing,
        Op::Justify { extra: 1, count: 1 },
        Op::State(State::CharExtra, 1),
        Op::Point(Point::OffsetWindowOrg, (1, 1)),
        Op::Create(None, Object::Pen { style: 0, width: 0, color: 0 }),
        Op::FillRgn(Rgn::Index(1), 1),
    ] {
        assert!(!emf_record(&mut w, &op, [0; 4]));
    }
    assert_eq!(w.bytes().len(), before);
}

#[test]
fn a_windows_record_says_what_was_written() {
    let (info, bits) = dib32(2);
    let dib = Dib::new(&info, &bits, 0).unwrap();
    let points = le16(&[1, -2, 3, 4]);
    let (points, counts, dx) = (Points::new(&points, true), le16(&[2]), le16(&[5, 6, 7]));
    let blt = |image, from, from_size| {
        Op::Blt(Blt {
            kind: BltKind::Blt,
            at: (1, 2),
            size: (3, 4),
            rop: 0x1234_5678,
            from,
            from_size,
            xform: ID,
            bk: 0xFF_FFFF,
            image,
            mask: None,
        })
    };
    let text = |options, dx| {
        let rect = if options == 0 { [0; 4] } else { [1, 2, 3, 4] };
        Op::Text(Text { at: (1, 2), options, rect, chars: Chars::Ansi(b"abc"), dx, mode: 1, scale: (0.0, 0.0) })
    };
    let raw = [7u8; 50];
    let ops = [
        Op::Escape(15, b"abcd"),
        Op::Save,
        Op::Restore(-1),
        Op::State(State::BkColor, 0x12_3456),
        Op::State(State::CharExtra, -2i32 as u32),
        Op::State(State::MapMode, 8),
        Op::Justify { extra: 3, count: 4 },
        Op::Point(Point::OffsetViewportOrg, (3, -4)),
        Op::Scale { window: true, num: (1, 2), den: (3, 4) },
        Op::ExcludeClip([1, 2, 3, 4]),
        Op::IntersectClip([1, 2, 3, 4]),
        Op::OffsetClip((1, 2)),
        Op::SelectClip(Some(Rgn::Index(3)), 5),
        Op::LineTo((1, 2)),
        Op::Rectangle([1, 2, 3, 4]),
        Op::Ellipse([1, 2, 3, 4]),
        Op::RoundRect([1, 2, 3, 4], (5, 6)),
        Op::Arc(Arc::Pie, [1, 2, 3, 4], (5, 6), (7, 8)),
        Op::Poly(Poly::Line, points),
        Op::PolyPoly { closed: true, counts: Ints::new(&counts, true), points },
        Op::SetPixel((1, 2), 3),
        Op::FloodFill { at: (1, 2), color: 3, mode: 1 },
        Op::FillRgn(Rgn::Index(1), 3),
        Op::FrameRgn(Rgn::Index(1), 3, (4, 5)),
        Op::InvertRgn(Rgn::Index(1)),
        Op::PaintRgn(Rgn::Index(1)),
        text(0, None),
        text(4, Some(Ints::new(&dx, true))),
        blt(None, (0, 0), (0, 0)),
        blt(Some(Image::Dib(dib)), (5, 6), (3, 4)),
        blt(Some(Image::Dib(dib)), (5, 6), (7, 8)),
        Op::SetDibits { at: (1, 2), from: (3, 4), size: (5, 6), start: 0, lines: 2, dib },
        Op::StretchDib { at: (1, 2), size: (3, 4), from: (5, 6), from_size: (7, 8), rop: 9, dib },
        Op::Create(None, Object::Pen { style: 1, width: 2, color: 3 }),
        Op::Create(None, Object::Brush { style: 1, color: 2, hatch: 3 }),
        Op::Create(None, Object::Pattern { image: Image::Dib(dib), mono: false }),
        Op::Create(None, Object::FontA(&raw)),
        Op::Create(None, Object::Palette(&raw[..8])),
        Op::Select(4),
        Op::SelectPalette(4),
        Op::Delete(4),
        Op::RealizePalette,
        Op::PaletteEntries { index: None, start: 2, entries: &raw[..8], animate: true },
        Op::ResizePalette(None, 5),
    ];
    let mut w = Writer::new(Global);
    w.put(&[0; wmf::HEADER]);
    for op in &ops {
        assert!(wmf_record(&mut w, op), "{op:?}");
    }
    let mut n = 0;
    for (r, op) in wmf::records(w.bytes()).zip(&ops) {
        assert_eq!(wmf::decode(r).as_ref(), Some(op));
        n += 1;
    }
    assert_eq!(n, ops.len());
    for op in [Op::MetaRgn, Op::World(ID), Op::Poly(Poly::Bezier, points), Op::Path(PathOp::Begin)] {
        assert!(!wmf_record(&mut w, &op));
    }
}

/// A WMF with one record.
fn windows(record: &Op) -> Vec<u8> {
    let mut w = Writer::new(Global);
    w.put(&[0; wmf::HEADER]);
    assert!(wmf_record(&mut w, record));
    w.wmf(meta::EOF).end_wmf();
    let h = wmf::Header { version: 0x300, size: (w.bytes().len() / 2) as u32, objects: 0, max_record: 5 };
    w.patch_file(0, &h.to_bytes());
    w.into_bytes()
}

#[test]
fn a_windows_metafile_within_an_enhanced_one() {
    let inner = windows(&Op::LineTo((3, 4)));
    let (mut head, mut w) = (whole(&[]), Writer::new(Global));
    head.truncate(emf::HEADER_3);
    w.copy(&head);
    w.embed_wmf(&inner);
    w.emf(emr::EOF).u32(0).u32(16).u32(20).end_emf();
    let (bytes, records) = (w.bytes().len() as u32, w.records());
    let h = emf::Header { size: 108, bytes, records, handles: 1, ..emf::Header::default() };
    w.patch_file(0, &h.to_bytes());
    assert_eq!(embed::wmf_in(w.bytes()), None);
    w.seal(108);
    assert_eq!(emf::check(w.bytes()), Some(h));
    assert_eq!(embed::wmf_in(w.bytes()), Some(&inner[..]));
    // Changed since; and a size that lies.
    let good = w.into_bytes();
    for at in (8..good.len() - 4).step_by(4) {
        let mut b = good.clone();
        b[at] ^= 0x55;
        assert_eq!(embed::wmf_in(&b), None, "{at}");
    }
    assert_eq!(embed::wmf_of(&good[120..good.len() - 60]), None);
}

#[test]
fn an_enhanced_metafile_within_a_windows_one() {
    let inner = whole(&[one(emr::GDICOMMENT, |w| {
        w.u32(20_000).put(&[7; 20_000]);
    })]);
    let mut w = Writer::new(Global);
    w.put(&[0; wmf::HEADER]);
    wmf_record(&mut w, &Op::Save);
    w.embed_emf(&inner);
    wmf_record(&mut w, &Op::Restore(-1));
    w.wmf(meta::EOF).end_wmf();
    w.patch_file(0, &wmf::Header { version: 0x300, ..wmf::Header::default() }.to_bytes());
    let good = w.into_bytes();
    assert_eq!(wmf::check(&good), Some(good.len()));
    assert_eq!(wmf::records(&good).count(), 5);
    assert!(embed::emf_in(&good, Global).as_deref() == Some(&inner[..]));
    // One field after another of the first and the second piece wrong.
    let first = wmf::HEADER + 6;
    let second = first + wmf::records(&good).nth(1).unwrap().len();
    for piece in [first, second] {
        for at in [10, 14, 22, 28, 32, 36, 40, 44, 60] {
            let mut b = good.clone();
            b[piece + at] ^= 1;
            assert!(embed::emf_in(&b, Global).is_none(), "{at}");
        }
    }
    assert_eq!(embed::emf_in(&windows(&Op::Save), Global), None);
}

#[test]
fn a_region_becomes_scans() {
    let rects = [[1, 0, 2, 3], [5, 0, 6, 3], [0, 3, 9, 9]];
    let mut w = Writer::new(Global);
    assert!(wmf_region(&mut w, &region(&rects)));
    let Some(Op::Create(None, Object::Region(s))) = wmf::decode(w.bytes()) else { panic!() };
    assert_eq!(s.rects().collect::<Vec<_>>(), rects);
    let mut w = Writer::new(Global);
    assert!(wmf_region(&mut w, &region(&[])));
    assert!(!wmf_region(&mut w, &region(&rects)[..60]));
    // More than the record's words count.
    let many: Vec<_> = (0..5000).map(|i| [0, 2 * i, 1, 2 * i + 1]).collect();
    assert!(!wmf_region(&mut w, &region(&many)));
}
