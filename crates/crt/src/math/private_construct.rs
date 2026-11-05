//! `_dexp`/`_fdexp`/`_ldexp` and `_dnorm`/`_fdnorm`: the documented
//! construction and normalization primitives (D184).
use super::{Environment, Format, Outcome};

/// `_dexp(px, y, exp)`: the value `y * 2^exp` for `*px` and the returned
/// class, `fpclassify` of `y` when it is a NaN or infinity and of the
/// result otherwise (Learn). The arithmetic is D156's `_dscale` candidate
/// applied to `y`, so rounding, DAZ/FTZ, flags and errors match it.
pub fn construct(format: Format, y: u64, exponent: i32, environment: Environment) -> (Outcome, i16) {
    let outcome = super::private_scale::scale(format, y, exponent, environment);
    (outcome, construct_class(format, y, outcome.bits))
}

/// `_dexp`'s return for argument `y` and the value `stored` in `*px`.
pub fn construct_class(format: Format, y: u64, stored: u64) -> i16 {
    super::private_class::classify(format, if format.magnitude(y) >= format.infinity() { y } else { stored })
}

/// `_dnorm`/`_fdnorm` over the value's bits (the caller assembles the
/// little-endian `unsigned short` words). Native Windows 26100.33674
/// normalizes the fraction regardless of the exponent, clears the exponent,
/// keeps the sign and returns the adjusted characteristic `1 - shift`.
/// A zero fraction returns 1. This corrects D184's fpclassify hypothesis
/// (D187). Pure integer work: no floating-point state or errno effects.
pub fn normalize(format: Format, bits: u64) -> (u64, i16) {
    let fraction = bits & format.fraction_mask();
    let shift = if fraction == 0 { 0 } else { format.fraction() - (63 - fraction.leading_zeros()) };
    let out = (bits & format.sign()) | ((fraction << shift) & format.fraction_mask());
    (out, 1 - shift as i16)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::{INEXACT, OVERFLOW, Rounding, UNDERFLOW};

    #[test]
    fn construct_scales_y_and_classifies() {
        let e = Environment::NEAREST;
        let (o, c) = construct(Format::Binary64, 0x3ff0_0000_0000_0000, 1, e);
        assert_eq!((o.bits, c, o.flags), (0x4000_0000_0000_0000, -1, 0));
        let (o, c) = construct(Format::Binary64, 0x3ff0_0000_0000_0000, -1074, e);
        assert_eq!((o.bits, c, o.flags), (1, -2, 0));
        let (o, c) = construct(Format::Binary64, 0x3ff0_0000_0000_0000, -1075, e);
        assert_eq!((o.bits, c), (0, 0));
        assert_eq!(o.flags, UNDERFLOW | INEXACT);
        let (o, c) = construct(Format::Binary64, 0x7fef_ffff_ffff_ffff, 1, e);
        assert_eq!((o.bits, c), (0x7ff0_0000_0000_0000, 1));
        assert_eq!(o.flags, OVERFLOW | INEXACT);
        let toward_zero = Environment { rounding: Rounding::TowardZero, ..e };
        let (o, _) = construct(Format::Binary64, 0x7fef_ffff_ffff_ffff, 1, toward_zero);
        assert_eq!(o.bits, 0x7fef_ffff_ffff_ffff);
        // A NaN or infinite y is classified as given.
        let (o, c) = construct(Format::Binary64, 0xfff0_0000_0000_0000, -5, e);
        assert_eq!((o.bits, c), (0xfff0_0000_0000_0000, 1));
        let (_, c) = construct(Format::Binary64, 0x7ff8_0000_0000_0000, 3, e);
        assert_eq!(c, 2);
        let (o, c) = construct(Format::Binary32, 0xbfc0_0000, 2, e);
        assert_eq!((o.bits, c), (0xc0c0_0000, -1));
        let (o, c) = construct(Format::Binary32, 0x3f80_0000, -149, e);
        assert_eq!((o.bits, c), (1, -2));
        let (o, c) = construct(Format::Binary64, 0x8000_0000_0000_0000, 9, e);
        assert_eq!((o.bits, c), (0x8000_0000_0000_0000, 0));
    }

    #[test]
    fn normalize_shifts_subnormal_fractions() {
        let f = Format::Binary64;
        // Windows artifact target/m8b/task21/windows-run/probe_math-stdout.txt:38-39:
        // the only bit becomes implicit; adjusted characteristic is -51.
        assert_eq!(normalize(f, 1), (0, -51));
        assert_eq!(normalize(f, 0x8000_0000_0000_0001), (0x8000_0000_0000_0000, -51));
        // 0x0008...: top fraction bit 51 moves to 52.
        assert_eq!(normalize(f, 0x0008_0000_0000_0000), (0, 0));
        // Uncaptured legacy assertion (0x000c000000000000 -> (0x0008000000000000,-2))
        // is preserved here as an unverified historical claim, not replaced
        // with a guessed value. NEXT norm captures this exact input (D188).
        // Captured adjacent fraction: artifact line41.
        assert_eq!(normalize(f, 3), (0x0008_0000_0000_0000, -50));
        // Artifact line 45 (maximum subnormal); line 105 (negative three).
        assert_eq!(normalize(f, 0x000f_ffff_ffff_ffff), (0x000f_ffff_ffff_fffe, 0));
        assert_eq!(normalize(f, 0x8000_0000_0000_0003), (0x8008_0000_0000_0000, -50));
        // Captured output words, including exponent removal: artifact lines 26-34.
        // Remaining absent-input assertions await the next probe (D188).
        for bits in [0, 0x8000_0000_0000_0000] {
            assert_eq!(normalize(f, bits).0, bits);
        }
        // Artifact line 34.
        assert_eq!(normalize(f, 0x7ff0_0000_0000_0001), (0, -51));
        // Artifact lines 29 and 31.
        assert_eq!(normalize(f, 0x3ff0_0000_0000_0000), (0, 1));
        assert_eq!(normalize(f, 0x7ff0_0000_0000_0000), (0, 1));
        // Artifact lines 609 and 599.
        let g = Format::Binary32;
        assert_eq!(normalize(g, 1), (0, -22));
        // Uncaptured legacy assertions (not corrected without evidence):
        // normalize64(0x7ff8000000000001).0 == 0x7ff8000000000001;
        // normalize32(0x00600000) == (0x00400000,-2);
        // normalize32(0x80000005) == (0x80200000,-2).
        // The next probe records these; captured neighbors are lines612/615.
        assert_eq!(normalize(g, 3), (0x0040_0000, -21));
        assert_eq!(normalize(g, 0x007f_ffff), (0x007f_fffe, 0));
        assert_eq!(normalize(g, 0x3f80_0000), (0, 1));
    }
}
