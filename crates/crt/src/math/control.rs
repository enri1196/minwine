//! Windows x64 control/status encoding, D135. No processor access.

pub const EXCEPTIONS: u32 = 0x0008_001f;
pub const ROUNDING: u32 = 0x300;
pub const DENORMALS: u32 = 0x0300_0000;
const PRECISION: u32 = 0x30000;
const FLAGS: [u32; 6] = [0x10, 0x80000, 8, 4, 2, 1];

/// Windows status bits corresponding to the six MXCSR exception flags.
pub fn status(mxcsr: u32) -> u32 {
    let mut result = 0;
    for (bit, flag) in FLAGS.iter().enumerate() {
        if mxcsr & (1 << bit) != 0 {
            result |= flag;
        }
    }
    result
}

/// Hardware exception status bits selected by portable Windows flags.
pub fn exception_bits(flags: u32) -> u32 {
    let mut result = 0;
    for (bit, flag) in FLAGS.iter().enumerate() {
        if flags & flag != 0 {
            result |= 1 << bit;
        }
    }
    result
}

/// Portable Windows control word for the x64 SSE unit.
pub fn word(mxcsr: u32) -> u32 {
    let denormal = match mxcsr & 0x8040 {
        0x8040 => 1,
        0x0040 => 2,
        0x8000 => 3,
        _ => 0,
    };
    status(mxcsr >> 7) | ((mxcsr >> 5) & ROUNDING) | (denormal << 24)
}

/// Apply a portable control update to a captured hardware word. Unsupported
/// precision control and non-control values fail before any hardware change.
/// This function performs integer arithmetic only; the instruction boundary
/// must additionally restrict the result to the processor's MXCSR_MASK.
pub fn update(mxcsr: u32, value: u32, mut mask: u32, preserve_denormal_exception: bool) -> Option<u32> {
    if mask & PRECISION != 0 || value & mask & !(EXCEPTIONS | ROUNDING | DENORMALS) != 0 {
        return None;
    }
    if preserve_denormal_exception {
        mask &= !0x80000;
    }
    let desired = (word(mxcsr) & !mask) | (value & mask);
    let mut result = mxcsr & !0xffc0;
    for (bit, flag) in FLAGS.iter().enumerate() {
        if desired & flag != 0 {
            result |= 1 << (bit + 7);
        }
    }
    result |= (desired & ROUNDING) << 5;
    result |= match (desired & DENORMALS) >> 24 {
        1 => 0x8040,
        2 => 0x0040,
        3 => 0x8000,
        _ => 0,
    };
    Some(result)
}

/// The x87 unit, which 32-bit code uses beside the SSE one (D1150): its
/// control and status words, the exception bits of both numbered as
/// MXCSR's, as Windows' own `_control87` reports them on x86.
pub mod x87 {
    use super::{EXCEPTIONS, FLAGS, PRECISION, ROUNDING};

    /// `_MCW_IC`, the infinity control (`_IC_AFFINE`).
    pub const INFINITY: u32 = 0x40000;
    /// `_EM_AMBIGUOUS`: the two units' controls differ.
    pub const AMBIGUOUS: u32 = 0x8000_0000;
    /// What the x86 forms change.
    pub const ALL: u32 = EXCEPTIONS | ROUNDING | super::DENORMALS | PRECISION | INFINITY;

    /// The Windows control word of the hardware word `cw`.
    pub fn word(cw: u16) -> u32 {
        let cw = u32::from(cw);
        let precision = match cw & 0x300 {
            0x300 => 0,
            0x200 => 0x10000,
            _ => 0x20000,
        };
        super::status(cw) | (cw >> 2 & ROUNDING) | precision | ((cw >> 12 & 1) * INFINITY)
    }

    /// `cw` with the controls `mask` selects taken from `value`; `_MCW_DN`
    /// has no x87 counterpart.
    pub fn update(cw: u16, value: u32, mask: u32) -> u16 {
        let desired = (word(cw) & !mask) | (value & mask);
        let mut result = u32::from(cw) & !0x1F3F;
        for (bit, flag) in FLAGS.iter().enumerate() {
            if desired & flag != 0 {
                result |= 1 << bit;
            }
        }
        result |= (desired & ROUNDING) << 2;
        result |= match desired & PRECISION {
            0 => 0x300,
            0x10000 => 0x200,
            _ => 0,
        };
        if desired & INFINITY != 0 {
            result |= 0x1000;
        }
        result as u16
    }

    /// Both units' controls as one word: the bits of either, with
    /// [`AMBIGUOUS`] where the exception masks or the rounding differ.
    pub fn combined(x87: u32, sse: u32) -> u32 {
        let differ = (x87 ^ sse) & (EXCEPTIONS | ROUNDING) != 0;
        x87 | sse | if differ { AMBIGUOUS } else { 0 }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn the_default_word_is_cw_default() {
            // 0x27F is `_CW_DEFAULT` 0x9001F with `_EM_DENORMAL`.
            assert_eq!(word(0x27F), 0x9001F);
            assert_eq!(combined(word(0x27F), super::super::word(0x1F80)), 0x9001F);
        }

        #[test]
        fn precision_rounding_and_masks_go_both_ways() {
            assert_eq!(update(0x27F, 0x20000, PRECISION), 0x07F);
            assert_eq!(update(0x27F, 0, PRECISION), 0x37F);
            assert_eq!(update(0x27F, 0x300, ROUNDING), 0xE7F);
            assert_eq!(update(0x27F, 0, 0x10 | 8), 0x27A);
            assert_eq!(update(0x27F, INFINITY, INFINITY), 0x127F);
            for cw in [0x27F, 0x07F, 0x37F, 0xE7F, 0x127F, 0x240] {
                assert_eq!(update(cw, word(cw), ALL), cw);
            }
        }

        #[test]
        fn differing_units_are_ambiguous() {
            assert_eq!(combined(0x9001F, 0x8001E), 0x9001F | AMBIGUOUS);
            // The precision is the x87 unit's alone.
            assert_eq!(combined(0xA001F, 0x8001F), 0xA001F);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn documented_state_truth_table() {
        // Independent table: Windows exception order is the reverse of the
        // hardware order except that denormal occupies Windows bit 19.
        let hardware = [0x1000, 0x0800, 0x0400, 0x0200, 0x0080, 0x0100];
        let windows = [1, 2, 4, 8, 16, 0x80000];
        for flags in 0..64 {
            let mut raw = 0;
            let mut expected = 0;
            for bit in 0..6 {
                if flags & (1 << bit) != 0 {
                    raw |= hardware[bit];
                    expected |= windows[bit];
                }
            }
            assert_eq!(status(raw >> 7), expected);
            assert_eq!(exception_bits(expected), raw >> 7);
            for (dn, mx_dn) in [0, 0x8040, 0x40, 0x8000].into_iter().enumerate() {
                for rounding in 0..4 {
                    let original = raw | mx_dn | (rounding << 13) | 0x21;
                    let portable = expected | ((dn as u32) << 24) | (rounding << 8);
                    assert_eq!(word(original), portable);
                    assert_eq!(update(original, 0, 0, false), Some(original));
                    assert_eq!(update(original, portable, EXCEPTIONS | ROUNDING | DENORMALS, false), Some(original));
                    assert_eq!(update(original, 0, EXCEPTIONS, false), Some(original & !0x1f80));
                    assert_eq!(update(original, 0, EXCEPTIONS, true), Some((original & !0x1f80) | (original & 0x100)));
                }
            }
        }
        for precision in [0x10000, 0x20000, 0x30000] {
            assert_eq!(update(0x1f80, 0, precision, false), None);
        }
        assert_eq!(update(0x1f80, 0x8000_0000, 0x8000_0000, false), None);
    }
}
