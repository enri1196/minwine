use super::*;

/// A BMP file of `rows`, the last one first.
fn file(width: i32, height: i32, depth: u16, packing: u32, colours: &[u32], rows: &[u8]) -> Vec<u8> {
    let at = 54 + 4 * colours.len() as u32;
    let mut b = b"BM".to_vec();
    b.extend([at + rows.len() as u32, 0, at, 40, width as u32, height as u32].iter().flat_map(|v| v.to_le_bytes()));
    b.extend([1, depth].iter().flat_map(|v| v.to_le_bytes()));
    b.extend([packing, 0, 3780, 3780, colours.len() as u32, 0].iter().flat_map(|v| v.to_le_bytes()));
    b.extend(colours.iter().flat_map(|v| v.to_le_bytes()));
    b.extend(rows);
    b
}

#[test]
fn a_bitmap_file_keeps_its_format_and_its_first_row_is_the_top() {
    let p = decode(&file(1, 2, 24, 0, &[], &[1, 2, 3, 0, 4, 5, 6, 0])).unwrap();
    assert_eq!((p.width, p.height, p.format, p.kind), (1, 2, RGB24, kind::BMP));
    assert_eq!(p.colours(), [0xFF06_0504, 0xFF03_0201]);
    assert!((p.dpi.0 - 96.0).abs() < 0.1);
    let down = decode(&file(1, -2, 24, 0, &[], &[1, 2, 3, 0, 4, 5, 6, 0])).unwrap();
    assert_eq!(down.colours(), [0xFF03_0201, 0xFF06_0504]);
}

#[test]
fn run_lengths_are_unpacked() {
    // Three of colour 1; two as they are and a byte that fills the word.
    let rows = [3, 1, 0, 0, 0, 3, 1, 0, 1, 0, 0, 1];
    let p = decode(&file(3, 2, 8, 1, &[0xFF, 0xFF00], &rows)).unwrap();
    assert_eq!(p.format, INDEXED8);
    assert_eq!(p.colours(), [0xFF00_FF00, 0xFF00_00FF, 0xFF00_FF00, 0xFF00_FF00, 0xFF00_FF00, 0xFF00_FF00]);
}

#[test]
fn a_png_of_this_crates_own_comes_back() {
    let rows = [1, 2, 3, 128, 4, 5, 6, 255];
    let p = decode(&crate::png::encode(&rows, 2, 1, ARGB32).unwrap()).unwrap();
    assert_eq!((p.format, p.kind, p.colours()), (ARGB32, kind::PNG, vec![0x8003_0201, 0xFF06_0504]));
    let p = decode(&crate::png::encode(&[1, 2, 3], 1, 1, RGB24).unwrap()).unwrap();
    assert_eq!((p.format, p.colours()), (RGB24, vec![0xFF03_0201]));
}

#[test]
fn an_icons_mask_hides() {
    let mut b = vec![0, 0, 1, 0, 1, 0, 2, 1, 0, 0, 1, 0, 24, 0];
    b.extend([40u32 + 8 + 4, 22].iter().flat_map(|v| v.to_le_bytes()));
    b.extend([40u32, 2, 2].iter().flat_map(|v| v.to_le_bytes()));
    b.extend([1, 0, 24, 0]);
    b.extend([0; 24]);
    b.extend([1, 2, 3, 4, 5, 6, 0, 0]);
    b.extend([0x40, 0, 0, 0]);
    let p = decode(&b).unwrap();
    assert_eq!((p.kind, p.colours()), (kind::ICON, vec![0xFF03_0201, 0]));
}

#[test]
fn what_is_cut_off_or_no_picture_is_none() {
    let whole = file(1, 2, 24, 0, &[], &[1, 2, 3, 0, 4, 5, 6, 0]);
    for n in 0..whole.len() {
        assert_eq!(decode(&whole[..n]), None, "{n} bytes");
    }
    assert_eq!(decode(b"not a picture at all"), None);
    assert_eq!(decode(&file(70_000, 1, 24, 0, &[], &[])), None);
}
