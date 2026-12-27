//! ntdll's checksums, each continued from an earlier result, 0 for a new
//! one: `RtlComputeCrc32` (D1275), the CRC-32 of IEEE 802.3, zip and PNG;
//! `RtlCrc32`, the CRC-32C of iSCSI; `RtlCrc64`, the CRC-64 of NVM Express
//! (their polynomials from Windows' answers in run r1, D1330).

/// The byte-at-a-time table of a reflected polynomial.
const fn table(polynomial: u64) -> [u64; 256] {
    let mut t = [0; 256];
    let mut i = 0;
    while i < 256 {
        let mut c = i as u64;
        let mut k = 0;
        while k < 8 {
            c = if c & 1 != 0 { c >> 1 ^ polynomial } else { c >> 1 };
            k += 1;
        }
        t[i] = c;
        i += 1;
    }
    t
}

static IEEE: [u64; 256] = table(0xEDB8_8320);
static CASTAGNOLI: [u64; 256] = table(0x82F6_3B78);
static NVME: [u64; 256] = table(0x9A6C_9329_AC4B_C9B5);

fn step(t: &[u64; 256], start: u64, data: &[u8]) -> u64 {
    data.iter().fold(start, |c, &b| c >> 8 ^ t[usize::from(c as u8 ^ b)])
}

/// `RtlComputeCrc32`: the checksum of what `partial` is the checksum of, and
/// `data` behind it.
pub fn crc32(partial: u32, data: &[u8]) -> u32 {
    !step(&IEEE, u64::from(!partial), data) as u32
}

/// `RtlCrc32`.
pub fn crc32c(partial: u32, data: &[u8]) -> u32 {
    !step(&CASTAGNOLI, u64::from(!partial), data) as u32
}

/// `RtlCrc64`.
pub fn crc64(partial: u64, data: &[u8]) -> u64 {
    !step(&NVME, !partial, data)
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

    /// What Windows answered in run r1: from 0, all ones and 0x1234567.
    #[test]
    fn the_answers_of_run_r1() {
        let digits = b"123456789";
        assert_eq!([0, !0, 0x123_4567].map(|p| crc32c(p, digits)), [0xE306_9283, 0xA71C_05DF, 0x07FC_EB2E]);
        assert_eq!(
            [0, !0, 0x123_4567].map(|p| crc64(p, digits)),
            [0xAE8B_1486_0A79_9888, 0x87FF_3F9B_2B57_C87B, 0x3674_1A16_D071_906B]
        );
        assert_eq!((crc32c(77, b""), crc64(77, b"")), (77, 77));
    }
}
