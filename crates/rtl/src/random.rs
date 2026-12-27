//! ntdll's random numbers (D1330).

/// `2^31 - 1`.
const MODULUS: u64 = 0x7FFF_FFFF;

/// `RtlUniform`: the seed after `seed`, which is also its answer. The numbers
/// of a linear congruence follow from two answers of Windows in run r1: from 0
/// 0x7FFFFFC3, the increment, and from 1 0x7FFFFFB1, 18 less. The run's other
/// 26 answers agree.
pub fn uniform(seed: u32) -> u32 {
    ((u64::from(seed) * (MODULUS - 18) + 0x7FFF_FFC3) % MODULUS) as u32
}

/// `SplitMix64`'s last step (Steele, Lea and Flood 2014): every bit of the
/// result depends on every bit of `x`.
pub fn mix(x: u64) -> u64 {
    let x = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let x = (x ^ x >> 30).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    let x = (x ^ x >> 27).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^ x >> 31
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every seed and the four answers after it of run r1.
    #[test]
    fn the_answers_of_run_r1() {
        for (seed, want) in [
            (0, [0x7FFF_FFC3, 0x3FC, 0x7FFF_B80B, 0x5_0EEC]),
            (1, [0x7FFF_FFB1, 0x540, 0x7FFF_A143, 0x6_A8FC]),
            (0x3039, [0x7FFC_9BC1, 0x3D_0C20, 0x7BB5_2583, 0x4D43_5C7C]),
            (0x7FFF_FFFE, [0x7FFF_FFD5, 0x2B8, 0x7FFF_CED3, 0x3_74DC]),
            (0x7FFF_FFFF, [0x7FFF_FFC3, 0x3FC, 0x7FFF_B80B, 0x5_0EEC]),
            (0x8000_0000, [0x7FFF_FFB1, 0x540, 0x7FFF_A143, 0x6_A8FC]),
            (0xFFFF_FFFF, [0x7FFF_FFB1, 0x540, 0x7FFF_A143, 0x6_A8FC]),
        ] {
            let mut s = seed;
            assert_eq!(
                want.map(|_| {
                    s = uniform(s);
                    s
                }),
                want,
                "{seed:x}"
            );
        }
    }
}
