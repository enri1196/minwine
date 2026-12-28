//! Checked FILETIME -> __time64_t conversion (D177). UTC only.
pub const UNIX_EPOCH: u64 = 116_444_736_000_000_000;
pub const TICKS_PER_SECOND: u64 = 10_000_000;
/// 3001-01-19 07:59:59 UTC, ucrtbase's `__time64_t` limit (native run C12; Learn says the
/// end of 3000).
pub const MAX_TIME64: i64 = 32_536_799_999;

pub fn filetime_to_time64(ticks: u64) -> Option<i64> {
    let seconds = ticks.checked_sub(UNIX_EPOCH)? / TICKS_PER_SECOND;
    (seconds <= MAX_TIME64 as u64).then_some(seconds as i64)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn epochs_leap_days_and_bounds() {
        // Independently fixed Unix calendar anchors, not live-clock goldens.
        for seconds in [0, 1, 951_782_400, 1_582_934_400, 2_147_483_647, 2_147_483_648, MAX_TIME64] {
            let ticks = UNIX_EPOCH + seconds as u64 * TICKS_PER_SECOND;
            assert_eq!(filetime_to_time64(ticks), Some(seconds));
            assert_eq!(filetime_to_time64(ticks + TICKS_PER_SECOND - 1), Some(seconds));
        }
        for ticks in [
            0,
            UNIX_EPOCH - 1,
            UNIX_EPOCH + (MAX_TIME64 as u64 + 1) * TICKS_PER_SECOND,
            i64::MAX as u64,
            1 << 63,
            u64::MAX,
        ] {
            assert_eq!(filetime_to_time64(ticks), None);
        }
    }
}
