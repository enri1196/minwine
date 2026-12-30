use super::*;

const COLOURS: [u32; 4] = [0xFFFF_0000, 0xFF00_FF00, 0xFF00_00FF, 0xFFFF_FFFF];

#[test]
fn every_format_gives_back_the_colours_it_can_hold() {
    let palette = COLOURS;
    for format in [INDEXED4, INDEXED8, RGB555, RGB565, ARGB1555, RGB24, RGB32, ARGB32, PARGB32] {
        for x in [0, 1, 3] {
            let (_, len) = span(format, x, 4).unwrap();
            let mut row = vec![0; len as usize];
            write(format, &mut row, x, &COLOURS, &palette);
            assert_eq!(read(format, &row, x, 4, &palette), COLOURS, "{format:#x} from {x}");
        }
    }
}

#[test]
fn one_bit_pixels_leave_their_neighbours() {
    let palette = [0xFF00_0000, 0xFFFF_FFFF];
    assert_eq!(span(INDEXED1, 6, 4), Some((0, 2)));
    let mut row = [0xFF, 0xFF];
    write(INDEXED1, &mut row, 6, &[palette[0]; 4], &palette);
    assert_eq!(row, [0xFC, 0x3F]);
    assert_eq!(read(INDEXED1, &row, 5, 3, &palette), [palette[1], palette[0], palette[0]]);
}

#[test]
fn alpha_is_kept_by_the_formats_that_have_it() {
    let half = 0x80FF_0000;
    let through = |format| {
        let mut row = [0; 4];
        let n = span(format, 0, 1).unwrap().1 as usize;
        write(format, &mut row[..n], 0, &[half], &[]);
        read(format, &row[..n], 0, 1, &[])[0]
    };
    assert_eq!(through(ARGB32), half);
    assert_eq!(through(PARGB32), half);
    assert_eq!(through(RGB24), 0xFFFF_0000);
    assert_eq!(through(ARGB1555), 0xFFFF_0000);
}

#[test]
fn unknown_formats_and_missing_colours_are_no_panic() {
    assert_eq!(span(0x0010_300C, 0, 1), None);
    assert!(read(0x0010_300C, &[1; 8], 0, 1, &[]).is_empty());
    assert_eq!(read(INDEXED8, &[9], 0, 1, &[]), [0xFF00_0000]);
}
