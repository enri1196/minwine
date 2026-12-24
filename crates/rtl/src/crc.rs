//! `RtlComputeCrc32` (D1165): the CRC-32 of IEEE 802.3, zip and PNG
//! (reflected polynomial 0xEDB88320), continued from an earlier result.

const TABLE: [u32; 256] = {
    let mut t = [0u32; 256];
    let mut i = 0;
    while i < 256 {
        let mut c = i as u32;
        let mut k = 0;
        while k < 8 {
            c = if c & 1 != 0 { c >> 1 ^ 0xEDB8_8320 } else { c >> 1 };
            k += 1;
        }
        t[i] = c;
        i += 1;
    }
    t
};

/// The checksum of what `partial` is the checksum of, and `data` behind it.
/// `partial` is 0 for a new one.
pub fn crc32(partial: u32, data: &[u8]) -> u32 {
    !data.iter().fold(!partial, |c, &b| c >> 8 ^ TABLE[usize::from(c as u8 ^ b)])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn check_value_and_continuation() {
        assert_eq!(crc32(0, b"123456789"), 0xCBF4_3926);
        assert_eq!(crc32(crc32(0, b"1234"), b"56789"), 0xCBF4_3926);
        assert_eq!((crc32(0, b""), crc32(77, b"")), (0, 77));
    }
}
