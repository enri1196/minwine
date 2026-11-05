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
/// little-endian `unsigned short` words). D184's literal reading of Learn:
/// a subnormal's fraction is shifted left until its leading one reaches
/// the implicit-bit position, that bit is dropped, the sign is kept and the
/// characteristic field stays 0 (the adjusted characteristic `1 - shift`
/// does not fit in it). Zero, normal, infinite and NaN values are left
/// unchanged. The return is `fpclassify` of the output (of the input for a
/// NaN or infinity, which is the same value). Pure integer work: no flags.
pub fn normalize(format: Format, bits: u64) -> (u64, i16) {
    let out = if format.is_subnormal(bits) {
        let fraction = bits & format.fraction_mask();
        // The leading one is at bit `top`; it moves to bit `fraction()`.
        let top = 63 - fraction.leading_zeros();
        let shift = format.fraction() - top;
        (bits & format.sign()) | ((fraction << shift) & format.fraction_mask())
    } else {
        bits
    };
    (out, super::private_class::classify(format, out))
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
        // 2^-1074: the only bit becomes the implicit one; nothing remains.
        assert_eq!(normalize(f, 1), (0, 0));
        assert_eq!(normalize(f, 0x8000_0000_0000_0001), (0x8000_0000_0000_0000, 0));
        // 0x0008...: top fraction bit 51 moves to 52.
        assert_eq!(normalize(f, 0x0008_0000_0000_0000), (0, 0));
        assert_eq!(normalize(f, 0x000c_0000_0000_0000), (0x0008_0000_0000_0000, -2));
        assert_eq!(normalize(f, 0x000f_ffff_ffff_ffff), (0x000f_ffff_ffff_fffe, -2));
        assert_eq!(normalize(f, 0x8000_0000_0000_0003), (0x8008_0000_0000_0000, -2));
        // Not underflowed: unchanged.
        for bits in [0, 0x8000_0000_0000_0000, 0x3ff0_0000_0000_0000, 0x7ff0_0000_0000_0000, 0x7ff8_0000_0000_0001] {
            assert_eq!(normalize(f, bits).0, bits);
        }
        assert_eq!(normalize(f, 0x7ff0_0000_0000_0001).1, 2);
        let g = Format::Binary32;
        assert_eq!(normalize(g, 1), (0, 0));
        assert_eq!(normalize(g, 0x0060_0000), (0x0040_0000, -2));
        assert_eq!(normalize(g, 0x8000_0005), (0x8020_0000, -2));
        assert_eq!(normalize(g, 0x3f80_0000), (0x3f80_0000, -1));
    }
}
