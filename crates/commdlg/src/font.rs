//! The font dialog's sizes and units (D753 §7).

/// The sizes listed for a scalable face, in points: the classic TrueType
/// list (inferred).
pub const SIZES: [u16; 16] = [8, 9, 10, 11, 12, 14, 16, 18, 20, 22, 24, 26, 28, 36, 48, 72];

/// The sizes of [`SIZES`] inside `min..=max` (`CF_LIMITSIZE`, doc); all of
/// them when `limit` is false.
pub fn sizes(limit: bool, min: i32, max: i32) -> impl Iterator<Item = u16> {
    SIZES.into_iter().filter(move |&s| !limit || (min..=max).contains(&i32::from(s)))
}

/// `a * b / c`, rounded half away from zero, as `MulDiv` does; -1 when `c`
/// is 0.
pub fn mul_div(a: i32, b: i32, c: i32) -> i32 {
    if c == 0 {
        return -1;
    }
    let p = i64::from(a) * i64::from(b);
    let c = i64::from(c);
    let q = if (p < 0) == (c < 0) { (p.abs() + c.abs() / 2) / c.abs() } else { -((p.abs() + c.abs() / 2) / c.abs()) };
    q.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32
}

/// `LOGFONT.lfHeight` for a size of `tenths` tenths of a point at `dpi`:
/// a character height, negative (doc: "the font mapper... matches its
/// absolute value against the character height").
pub fn height_of(tenths: i32, dpi: i32) -> i32 {
    -mul_div(tenths, dpi, 720)
}

/// The size in tenths of a point of `lfHeight` `height` at `dpi`. A
/// positive (cell) height is read as a character height too (inferred:
/// the dialog does not know the face's internal leading here); 0 gives 0.
pub fn tenths_of(height: i32, dpi: i32) -> i32 {
    mul_div(height.abs(), 720, dpi)
}

/// The face names a dialog lists from `EnumFontFamiliesEx`'s answers: a
/// vertical (`@`) face is left out under `CF_NOVERTFONTS` (doc).
pub fn listed(face: &[u16], no_vert: bool) -> bool {
    !face.is_empty() && !(no_vert && face[0] == u16::from(b'@'))
}

/// The four styles of a face, as `(name, weight, italic)`.
pub const STYLES: [(&str, i32, bool); 4] =
    [("Regular", 400, false), ("Italic", 400, true), ("Bold", 700, false), ("Bold Italic", 700, true)];

/// The style index of a weight and italic flag: bold from weight 600
/// (inferred: FW_SEMIBOLD and up show as Bold).
pub fn style_of(weight: i32, italic: bool) -> usize {
    usize::from(weight >= 600) * 2 + usize::from(italic)
}
