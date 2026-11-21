//! comctl32's image-list and property-sheet-page rules (D372, D398): where
//! an image sits in the list's bitmaps, how the bitmaps grow, which
//! indexes a call accepts, and which PROPSHEETPAGE sizes are known.

/// Image `i`'s top-left corner in the list's bitmaps: version 5 lays the
/// images out in one row, version 6 in one column (run r3
/// `cc-il-imageinfo-rect`: 16,0,32,16 and 0,16,16,32 for image 1 at 16 by
/// 16).
pub fn cell(i: usize, cx: i32, cy: i32, v6: bool) -> (i32, i32) {
    let i = i as i32;
    if v6 { (0, i * cy) } else { (i * cx, 0) }
}

/// The bitmaps' size for `capacity` images (at least one).
pub fn bitmap_size(capacity: usize, cx: i32, cy: i32, v6: bool) -> (i32, i32) {
    let n = capacity.max(1) as i32;
    if v6 { (cx, cy * n) } else { (cx * n, cy) }
}

/// The capacity after making room for `count + adding` images: unchanged
/// when they fit, else grown by `grow` steps (at least one image) until
/// they do.
pub fn grown(capacity: usize, count: usize, adding: usize, grow: usize) -> usize {
    let need = count + adding;
    let mut c = capacity;
    let step = grow.max(1);
    while c < need {
        c += step;
    }
    c
}

/// How many images a bitmap `width` pixels wide holds at `cx` (run r3
/// `cc-il-add-two-wide`: a 32-pixel bitmap is two 16-pixel images).
pub fn images_in(width: i32, cx: i32) -> usize {
    if cx <= 0 || width < cx { 0 } else { (width / cx) as usize }
}

/// ImageList_ReplaceIcon's target: -1 appends (the new index), an index
/// below the count replaces it; anything else is refused (run r3
/// `cc-il-replaceicon-*`: 4, 0 and -1).
pub fn replace_target(index: i32, count: usize) -> Option<(usize, bool)> {
    match index {
        -1 => Some((count, true)),
        i if i >= 0 && (i as usize) < count => Some((i as usize, false)),
        _ => None,
    }
}

/// A valid image index.
pub fn valid(index: i32, count: usize) -> bool {
    index >= 0 && (index as usize) < count
}

/// PROPSHEETPAGEW's sizes on x64: the V1 to V4 forms (D372, run r3
/// `cc-psp-create-bad-size 0`).
pub const PSP_SIZES: [u32; 4] = [72, 88, 96, 104];

pub fn psp_size_ok(size: u32) -> bool {
    PSP_SIZES.contains(&size)
}

/// AddMasked's mask bit for a 32-bit image pixel (0x00RRGGBB in memory as
/// B, G, R): set where the pixel is the key colour (a COLORREF, 0x00BBGGRR).
pub fn masked(pixel: u32, key: u32) -> bool {
    let rgb = pixel & 0xFF_FFFF;
    let as_colorref = ((rgb & 0xFF) << 16) | (rgb & 0xFF00) | ((rgb >> 16) & 0xFF);
    as_colorref == key & 0xFF_FFFF
}

/// A 1-bit-per-pixel row's stride in a DIB (rows padded to 32 bits).
pub fn mono_stride(width: i32) -> usize {
    (width.max(0) as usize).div_ceil(32) * 4
}
