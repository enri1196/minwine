//! Ternary raster operations. Windows uses only bits 16 to 23 of a ROP
//! code, the operation's truth table over pattern, source and destination;
//! the low word and the CAPTUREBLT/NOMIRRORBITMAP flags change nothing
//! (run r1: bitblt-17 0x00CC1234, bitblt-18 CAPTUREBLT, bitblt-19
//! NOMIRRORBITMAP, bitblt-21 bit 24 and bitblt-22 a zero low word all
//! copy as SRCCOPY).

pub const SRCCOPY: u32 = 0x00CC0020;
pub const PATCOPY: u32 = 0x00F00021;
pub const BLACKNESS: u32 = 0x00000042;
pub const WHITENESS: u32 = 0x00FF0062;

/// The truth table of a ROP code.
pub fn index(rop: u32) -> u8 {
    (rop >> 16) as u8
}

/// Whether the operation reads the source (PatBlt refuses those, run r1
/// patblt-7; BitBlt without a source DC too, bitblt-nosrc-srccopy).
pub fn uses_source(r: u8) -> bool {
    ((r >> 2) ^ r) & 0x33 != 0
}

pub fn uses_pattern(r: u8) -> bool {
    ((r >> 4) ^ r) & 0x0F != 0
}

pub fn uses_destination(r: u8) -> bool {
    ((r >> 1) ^ r) & 0x55 != 0
}

/// Apply truth table `r` bit by bit: bit `4P + 2S + D` of `r` is the
/// result for pattern bit P, source bit S, destination bit D.
pub fn apply(r: u8, p: u32, s: u32, d: u32) -> u32 {
    match r {
        0xCC => s,
        0xF0 => p,
        0x00 => 0,
        0xFF => u32::MAX,
        0x55 => !d,
        0x66 => s ^ d,
        0x5A => p ^ d,
        0x88 => s & d,
        0xEE => s | d,
        _ => {
            let mut out = 0;
            for k in 0..8u32 {
                if r >> k & 1 == 0 {
                    continue;
                }
                let pp = if k & 4 != 0 { p } else { !p };
                let ss = if k & 2 != 0 { s } else { !s };
                let dd = if k & 1 != 0 { d } else { !d };
                out |= pp & ss & dd;
            }
            out
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn named_operations_and_their_inputs() {
        let (p, s, d) = (0x00996633u32, 0x55097759u32, 0xAA946CD4u32);
        assert_eq!(apply(0xCC, p, s, d), s);
        assert_eq!(apply(0x33, p, s, d), !s);
        assert_eq!(apply(0xBB, p, s, d), !s | d);
        assert_eq!(apply(0xC0, p, s, d), p & s);
        assert_eq!(apply(0xE2, p, s, d), (d & !s) | (p & s));
        assert!(uses_source(0xCC) && !uses_source(0xF0) && !uses_source(0x55) && uses_source(0xE2));
        assert!(uses_pattern(0xF0) && !uses_pattern(0xCC) && uses_pattern(0x5A));
        assert!(uses_destination(0x55) && !uses_destination(0xCC));
        // Run r1, patblt-1 (PATINVERT): 0xAA97E947 ^ 0x00996633 in the top byte too.
        assert_eq!(apply(0x5A, 0x00996633, 0, 0xAABC447C), 0xAA25224F);
    }
}
