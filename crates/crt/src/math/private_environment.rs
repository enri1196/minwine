//! D160 explicitly candidate opaque SSE environment encoding.
//! Actual Windows byte encoding and x87 object scope remain unverified.
use super::control;

const COOKIE: u32 = 0x3f00_0000;

pub fn encode(mxcsr: u32) -> [u32; 2] {
    [COOKIE | ((mxcsr >> 7) & 0xff) | ((mxcsr & 0x40) << 2) | ((mxcsr & 0x8000) >> 6), mxcsr & 63]
}

/// Return only documented portable controls/status for the constrained boundary.
pub fn decode(environment: [u32; 2]) -> Option<(u32, u32)> {
    let [encoded, status] = environment;
    if encoded & !0x3ff != COOKIE || status & !63 != 0 {
        return None;
    }
    let raw = ((encoded & 0xff) << 7) | ((encoded & 0x100) >> 2) | ((encoded & 0x200) << 6);
    Some((control::word(raw), control::status(status)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn candidate_environment_exhaustive_and_default() {
        assert_eq!(encode(0x1f80), [0x3f00_003f, 0]);
        for raw in 0..=0xffff {
            assert_eq!(decode(encode(raw)), Some((control::word(raw), control::status(raw))));
        }
        for invalid in [[0, 0], [0x3f00_0400, 0], [0x3f00_003f, 64], [0xff00_003f, 0]] {
            assert_eq!(decode(invalid), None);
        }
    }
}
