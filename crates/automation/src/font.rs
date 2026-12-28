//! What a font object keeps and saves: a `StdFont` ([MS-OFORMS] 2.4.12), and
//! the size a point size has on a screen.

/// `CY`'s units in one, which a font's points are in.
const UNITS: i64 = 10_000;
const POINTS_PER_INCH: i64 = 72;
/// `HIMETRIC` units in an inch.
pub const HIMETRIC: i32 = 2540;

/// What a stream has of a font beside its name.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Saved {
    pub charset: i16,
    pub italic: bool,
    pub underline: bool,
    pub strike: bool,
    pub weight: i16,
    /// Ten-thousandths of a point.
    pub size: u32,
}

const VERSION: u8 = 1;
const ITALIC: u8 = 2;
const UNDERLINE: u8 = 4;
const STRIKE: u8 = 8;
/// The bytes before the name, its length the last.
pub const HEAD: usize = 11;
/// The longest name, in bytes.
pub const MAX_NAME: usize = 31;

impl Saved {
    /// The bytes before a name of `name` bytes.
    pub fn head(&self, name: u8) -> [u8; HEAD] {
        let flag = |set, f| if set { f } else { 0 };
        let flags = flag(self.italic, ITALIC) | flag(self.underline, UNDERLINE) | flag(self.strike, STRIKE);
        let ([c0, c1], [w0, w1]) = (self.charset.to_le_bytes(), self.weight.to_le_bytes());
        let [s0, s1, s2, s3] = self.size.to_le_bytes();
        [VERSION, c0, c1, flags, w0, w1, s0, s1, s2, s3, name]
    }

    /// The font and the length of its name, `None` for another version.
    pub fn read(head: [u8; HEAD]) -> Option<(Saved, u8)> {
        let [version, c0, c1, flags, w0, w1, s0, s1, s2, s3, name] = head;
        let saved = Saved {
            charset: i16::from_le_bytes([c0, c1]),
            italic: flags & ITALIC != 0,
            underline: flags & UNDERLINE != 0,
            strike: flags & STRIKE != 0,
            weight: i16::from_le_bytes([w0, w1]),
            size: u32::from_le_bytes([s0, s1, s2, s3]),
        };
        (version == VERSION).then_some((saved, name))
    }
}

/// Whether a weight counts as bold: above the average of `FW_NORMAL` and
/// `FW_BOLD` (Learn, `IFont::put_Weight`).
pub fn is_bold(weight: i16) -> bool {
    weight > 550
}

fn rounded(n: i128, d: i128) -> i64 {
    let (n, d) = if d < 0 { (-n, -d) } else { (n, d) };
    let r = if n < 0 { (n - d / 2) / d } else { (n + d / 2) / d };
    r.clamp(i64::MIN.into(), i64::MAX.into()) as i64
}

/// The size in logical units of `points` ten-thousandths of a point, by
/// `IFont::SetRatio`'s "(cyLogical / cyHimetric) * Size".
pub fn logical(points: i64, logical: i32, himetric: i32) -> i32 {
    let n = i128::from(points) * i128::from(HIMETRIC) * i128::from(logical);
    let d = i128::from(POINTS_PER_INCH * UNITS) * i128::from(himetric);
    rounded(n, d).clamp(-i64::from(i32::MAX), i32::MAX.into()) as i32
}

/// The height in logical units of a font of `points`, which is 1 at least (native
/// run D24), and 1 when a number of the ratio is below 0 (native run D25).
pub fn height(points: i64, by_logical: i32, by_himetric: i32) -> i32 {
    if by_logical < 0 || by_himetric < 0 { 1 } else { logical(points, by_logical, by_himetric).max(1) }
}

/// The size that a font of `points` really has: that of whole units, as 8 points
/// are 8.25 on a screen. A height of 1 says that it is of 2 (native run D24).
pub fn realized(points: i64, by_logical: i32, by_himetric: i32) -> i64 {
    if by_logical < 0 || by_himetric < 0 {
        return points;
    }
    let n = height(points, by_logical, by_himetric).max(2);
    let units = i128::from(n) * i128::from(POINTS_PER_INCH * UNITS) * i128::from(by_himetric);
    rounded(units, i128::from(HIMETRIC) * i128::from(by_logical))
}

/// Pixels as `HIMETRIC` units, at `dpi`.
pub fn himetric(pixels: i32, dpi: i32) -> i32 {
    rounded(i128::from(pixels) * i128::from(HIMETRIC), dpi.into()) as i32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_font_is_read_as_it_was_written() {
        let f = Saved { charset: 161, italic: true, underline: false, strike: true, weight: 700, size: 120_000 };
        let head = f.head(4);
        assert_eq!(head, [1, 161, 0, 0x0A, 0xBC, 2, 0xC0, 0xD4, 1, 0, 4]);
        assert_eq!(Saved::read(head), Some((f, 4)));
        // The bit for bold says nothing; the weight does.
        assert_eq!(Saved::read([1, 161, 0, 0x0B, 0xBC, 2, 0xC0, 0xD4, 1, 0, 4]), Some((f, 4)));
        assert_eq!(Saved::read([2, 161, 0, 0x0A, 0xBC, 2, 0xC0, 0xD4, 1, 0, 4]), None);
    }

    #[test]
    fn sizes_are_whole_pixels() {
        assert_eq!(logical(120_000, 96, HIMETRIC), 16);
        assert_eq!(logical(80_000, 96, HIMETRIC), 11);
        let on_screen = |points| (height(points, 96, HIMETRIC), realized(points, 96, HIMETRIC));
        assert_eq!([80_000, 120_000, 10_000_000].map(on_screen), [(11, 82_500), (16, 120_000), (1333, 9_997_500)]);
        // Native run D24: a pixel is the least, and is shown as two.
        assert_eq!([0, 1, 5000, 7501].map(on_screen), [(1, 15_000); 4]);
        assert_eq!(realized(75_300, 1440, HIMETRIC), 75_500);
        assert_eq!([(-96, HIMETRIC), (96, -HIMETRIC), (-96, -HIMETRIC)].map(|(a, b)| height(120_000, a, b)), [1; 3]);
        assert_eq!(logical(120_000, 1440, HIMETRIC), 240);
        assert_eq!(logical(-120_000, 96, HIMETRIC), -16);
        assert_eq!(logical(120_000, -96, HIMETRIC), -16);
        assert_eq!(logical(i64::MAX, i32::MAX, 1), i32::MAX);
        assert_eq!(logical(i64::MIN, i32::MAX, 1), -i32::MAX);
    }

    #[test]
    fn a_pixel_is_26_hundredths_of_a_millimetre() {
        assert_eq!([3, 2, 96, 0].map(|p| himetric(p, 96)), [79, 53, 2540, 0]);
    }
}
