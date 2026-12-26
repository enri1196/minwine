//! `RtlMapSecurityErrorToNtStatus` (D1273, D1331): the SSPI errors of
//! `winerror.h` as the NTSTATUS Windows gives for each (the native run
//! 51923981536 asked for 0x80090300 to 0x80090369).

/// (`SEC_E_*`, NTSTATUS), in order.
const STATUSES: [(u32, u32); 22] = [
    (0x8009_0300, 0xC000_009A), // INSUFFICIENT_MEMORY: INSUFFICIENT_RESOURCES
    (0x8009_0301, 0xC000_0008), // INVALID_HANDLE
    (0x8009_0302, 0xC000_00BB), // UNSUPPORTED_FUNCTION: NOT_SUPPORTED
    (0x8009_0303, 0xC000_00BE), // TARGET_UNKNOWN: BAD_NETWORK_PATH
    (0x8009_0304, 0xC000_00E5), // INTERNAL_ERROR
    (0x8009_0305, 0xC000_00FE), // SECPKG_NOT_FOUND: NO_SUCH_PACKAGE
    (0x8009_0306, 0xC000_0061), // NOT_OWNER: PRIVILEGE_NOT_HELD
    (0x8009_0307, 0xC000_00FE), // CANNOT_INSTALL: NO_SUCH_PACKAGE
    (0x8009_0308, 0xC000_000D), // INVALID_TOKEN: INVALID_PARAMETER
    (0x8009_0309, 0xC000_000D), // CANNOT_PACK: INVALID_PARAMETER
    (0x8009_030A, 0xC000_00BB), // QOP_NOT_SUPPORTED: NOT_SUPPORTED
    (0x8009_030B, 0xC000_010D), // NO_IMPERSONATION: CANNOT_IMPERSONATE
    (0x8009_030C, 0xC000_006D), // LOGON_DENIED: LOGON_FAILURE
    (0x8009_030D, 0xC000_005F), // UNKNOWN_CREDENTIALS: NO_SUCH_LOGON_SESSION
    (0x8009_030E, 0xC000_005F), // NO_CREDENTIALS: NO_SUCH_LOGON_SESSION
    (0x8009_030F, 0xC000_0022), // MESSAGE_ALTERED: ACCESS_DENIED
    (0x8009_0310, 0xC000_0022), // OUT_OF_SEQUENCE: ACCESS_DENIED
    (0x8009_0311, 0xC000_005E), // NO_AUTHENTICATING_AUTHORITY: NO_LOGON_SERVERS
    (0x8009_0316, 0xC000_00FE), // BAD_PKGID: NO_SUCH_PACKAGE
    (0x8009_0324, 0xC000_0133), // TIME_SKEW: TIME_DIFFERENCE_AT_DC
    (0x8009_0331, 0xC000_00BB), // ALGORITHM_MISMATCH: NOT_SUPPORTED
    (0x8009_035D, 0xC000_000D), // INVALID_PARAMETER
];

/// The NTSTATUS for `error`; a code with none, success among them, is
/// returned as it is.
pub fn to_status(error: u32) -> u32 {
    STATUSES.iter().find(|&&(e, _)| e == error).map_or(error, |&(_, s)| s)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mapped_and_passed_through() {
        assert_eq!(to_status(0x8009_030C), 0xC000_006D);
        assert_eq!(to_status(0x8009_030F), 0xC000_0022);
        assert_eq!(to_status(0x8009_0321), 0x8009_0321, "BUFFER_TOO_SMALL has no status there");
        assert_eq!((to_status(0), to_status(0xC000_0022)), (0, 0xC000_0022));
        assert!(STATUSES.windows(2).all(|w| w[0].0 < w[1].0));
    }
}
