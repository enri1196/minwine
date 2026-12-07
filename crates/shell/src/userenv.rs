//! userenv's `GetUserProfileDirectoryW` buffer rule (M9 Task 46, D737),
//! from Learn: a NULL buffer, or one smaller than the path and its NUL,
//! fails and gets the size needed, NUL included; success gets the units
//! written, NUL included.

/// The answer for a profile path of `len` units (no NUL) and a caller's
/// buffer of `cch` units (`buffer_null` for none): `Ok(units)` to copy the
/// path and write `units` to `*lpcchSize`, or `Err(needed)` for
/// ERROR_INSUFFICIENT_BUFFER with `needed` written there.
pub fn profile_fit(buffer_null: bool, cch: u32, len: usize) -> Result<u32, u32> {
    let need = u32::try_from(len + 1).unwrap_or(u32::MAX);
    if buffer_null || cch < need { Err(need) } else { Ok(need) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_size_counts_the_nul_both_ways() {
        // "C:\Users\me" is 11 units.
        assert_eq!(profile_fit(true, 100, 11), Err(12), "a NULL buffer is a size query");
        assert_eq!(profile_fit(false, 11, 11), Err(12), "no room for the NUL");
        assert_eq!(profile_fit(false, 12, 11), Ok(12));
        assert_eq!(profile_fit(false, 0, 0), Err(1));
    }
}
