//! One-line layout with made-up measures: ten-pixel units, an eight-pixel
//! ellipsis, a 12-pixel em (padding 2) and a 15-pixel line.

use super::*;

const UNITS: [u16; 5] = [b'a' as u16, b'b' as u16, b' ' as u16, b'c' as u16, b'd' as u16];
const EXTENTS: [i32; 5] = [10, 20, 30, 40, 50];

fn m() -> Measures<'static> {
    Measures { extents: &EXTENTS, width: 50, ellipsis: 8, em: 12.0, line: 15.0 }
}

fn fmt(flags: u32, align: u32, line_align: u32, trimming: u32) -> Format {
    Format { flags, align, line_align, trimming }
}

#[test]
fn a_line_that_fits_is_placed_by_its_alignments() {
    let r = (100.0, 10.0, 80.0, 25.0);
    let near = line(&UNITS, &m(), r, fmt(0, 0, 0, 1)).unwrap();
    assert_eq!((near.keep, near.ellipsis, near.x, near.y), (5, false, 102.0, 10.0));
    assert_eq!(near.clip, Some((100.0, 10.0, 180.0, 35.0)));
    let centre = line(&UNITS, &m(), r, fmt(0, 1, 1, 1)).unwrap();
    assert_eq!((centre.x, centre.y), (115.0, 15.0));
    let far = line(&UNITS, &m(), r, fmt(0, 2, 2, 1)).unwrap();
    assert_eq!((far.x, far.y), (128.0, 20.0));
}

#[test]
fn ellipsis_character_keeps_what_fits_with_the_ellipsis() {
    // 40 - 2 * 2 = 36 available; 36 - 8 = 28 for the text: "ab", then the
    // space before the ellipsis goes.
    let l =
        line(&UNITS, &m(), (0.0, 0.0, 40.0, 15.0), fmt(flags::NO_WRAP, 0, 1, trimming::ELLIPSIS_CHARACTER)).unwrap();
    assert_eq!((l.keep, l.ellipsis, l.x), (2, true, 2.0));
    // 47 - 4 - 8 = 35: "ab " then the space dropped.
    let l =
        line(&UNITS, &m(), (0.0, 0.0, 47.0, 15.0), fmt(flags::NO_WRAP, 0, 0, trimming::ELLIPSIS_CHARACTER)).unwrap();
    assert_eq!((l.keep, l.ellipsis), (2, true));
    // 52 - 4 - 8 = 40: "ab c".
    let l =
        line(&UNITS, &m(), (0.0, 0.0, 52.0, 15.0), fmt(flags::NO_WRAP, 1, 0, trimming::ELLIPSIS_CHARACTER)).unwrap();
    assert_eq!((l.keep, l.ellipsis), (4, true));
    // Centred: the drawn width is 40 + 8.
    assert_eq!(l.x, (52.0 - 48.0) / 2.0);
}

#[test]
fn the_other_trimmings() {
    let r = (0.0, 0.0, 45.0, 15.0);
    let l = line(&UNITS, &m(), r, fmt(flags::NO_WRAP, 0, 0, trimming::CHARACTER)).unwrap();
    assert_eq!((l.keep, l.ellipsis), (5 - 1, false));
    let l = line(&UNITS, &m(), r, fmt(flags::NO_WRAP, 0, 0, trimming::WORD)).unwrap();
    assert_eq!((l.keep, l.ellipsis), (2, false));
    let l = line(&UNITS, &m(), r, fmt(flags::NO_WRAP, 0, 0, trimming::ELLIPSIS_WORD)).unwrap();
    assert_eq!((l.keep, l.ellipsis), (2, true));
    let l = line(&UNITS, &m(), r, fmt(flags::NO_WRAP, 0, 0, trimming::NONE)).unwrap();
    assert_eq!((l.keep, l.ellipsis), (5, false));
    // Nothing fits: the ellipsis alone.
    let l = line(&UNITS, &m(), (0.0, 0.0, 6.0, 15.0), fmt(flags::NO_WRAP, 0, 0, trimming::ELLIPSIS_CHARACTER)).unwrap();
    assert_eq!((l.keep, l.ellipsis), (0, true));
}

#[test]
fn what_needs_more_than_one_line_is_refused() {
    let wrap = fmt(0, 0, 0, trimming::ELLIPSIS_CHARACTER);
    assert_eq!(line(&UNITS, &m(), (0.0, 0.0, 40.0, 15.0), wrap), Err(Refused::MultiLine));
    let nl = [b'a' as u16, 0x0A, b'b' as u16];
    assert_eq!(line(&nl, &m(), (0.0, 0.0, 400.0, 15.0), fmt(flags::NO_WRAP, 0, 0, 0)), Err(Refused::MultiLine));
    let rtl = fmt(flags::DIRECTION_RIGHT_TO_LEFT, 0, 0, 0);
    assert_eq!(line(&UNITS, &m(), (0.0, 0.0, 400.0, 15.0), rtl), Err(Refused::Direction));
}

#[test]
fn no_clip_and_a_point_rectangle() {
    let l = line(&UNITS, &m(), (0.0, 0.0, 400.0, 15.0), fmt(flags::NO_CLIP, 0, 0, 0)).unwrap();
    assert_eq!(l.clip, None);
    // A point: no clip, no trimming, placed by its corner.
    let l = line(&UNITS, &m(), (30.0, 40.0, 0.0, 0.0), fmt(0, 0, 0, trimming::ELLIPSIS_CHARACTER)).unwrap();
    assert_eq!((l.keep, l.x, l.y, l.clip), (5, 32.0, 40.0, None));
    let l = line(&UNITS, &m(), (30.0, 40.0, 0.0, 0.0), fmt(0, 1, 1, 0)).unwrap();
    assert_eq!((l.x, l.y), (5.0, 32.5));
}

#[test]
fn a_surrogate_pair_is_not_split() {
    let units = [b'a' as u16, 0xD83D, 0xDE00, b'b' as u16];
    let ext = [10, 20, 30, 40];
    let mm = Measures { extents: &ext, width: 40, ellipsis: 8, em: 12.0, line: 15.0 };
    // 4 + 8 + 20 = 32 wide: 20 for the text, which would end inside the pair.
    let l = line(&units, &mm, (0.0, 0.0, 32.0, 15.0), fmt(flags::NO_WRAP, 0, 0, trimming::ELLIPSIS_CHARACTER)).unwrap();
    assert_eq!(l.keep, 1);
}
