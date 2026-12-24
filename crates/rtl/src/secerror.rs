//! `RtlMapSecurityErrorToNtStatus` (D1163): the SSPI errors of `winerror.h`
//! as the NTSTATUS that says the same.

/// (`SEC_E_*`, NTSTATUS). Microsoft documents neither the function nor the
/// pairs: they are matched by name and by the two codes' descriptions
/// (inferred).
const MAP: [(u32, u32); 21] = [
    // INSUFFICIENT_MEMORY: STATUS_NO_MEMORY.
    (0x8009_0300, 0xC000_0017),
    // INVALID_HANDLE: STATUS_INVALID_HANDLE.
    (0x8009_0301, 0xC000_0008),
    // UNSUPPORTED_FUNCTION: STATUS_NOT_SUPPORTED.
    (0x8009_0302, 0xC000_00BB),
    // TARGET_UNKNOWN: STATUS_BAD_NETWORK_PATH.
    (0x8009_0303, 0xC000_00BE),
    // INTERNAL_ERROR: STATUS_INTERNAL_ERROR.
    (0x8009_0304, 0xC000_00E5),
    // SECPKG_NOT_FOUND, CANNOT_INSTALL, BAD_PKGID: STATUS_NO_SUCH_PACKAGE.
    (0x8009_0305, 0xC000_00FE),
    (0x8009_0307, 0xC000_00FE),
    (0x8009_0316, 0xC000_00FE),
    // NOT_OWNER: STATUS_INVALID_OWNER.
    (0x8009_0306, 0xC000_005A),
    // INVALID_TOKEN, CANNOT_PACK, UNKNOWN_CREDENTIALS:
    // STATUS_INVALID_PARAMETER.
    (0x8009_0308, 0xC000_000D),
    (0x8009_0309, 0xC000_000D),
    (0x8009_030D, 0xC000_000D),
    // QOP_NOT_SUPPORTED: STATUS_NOT_SUPPORTED.
    (0x8009_030A, 0xC000_00BB),
    // NO_IMPERSONATION: STATUS_CANNOT_IMPERSONATE.
    (0x8009_030B, 0xC000_010D),
    // LOGON_DENIED: STATUS_LOGON_FAILURE.
    (0x8009_030C, 0xC000_006D),
    // NO_CREDENTIALS: STATUS_NO_SUCH_LOGON_SESSION.
    (0x8009_030E, 0xC000_005F),
    // MESSAGE_ALTERED, OUT_OF_SEQUENCE: STATUS_ACCESS_DENIED.
    (0x8009_030F, 0xC000_0022),
    (0x8009_0310, 0xC000_0022),
    // NO_AUTHENTICATING_AUTHORITY: STATUS_NO_LOGON_SERVERS.
    (0x8009_0311, 0xC000_005E),
    // BUFFER_TOO_SMALL: STATUS_BUFFER_TOO_SMALL.
    (0x8009_0321, 0xC000_0023),
    // TIME_SKEW: STATUS_TIME_DIFFERENCE_AT_DC.
    (0x8009_0324, 0xC000_0133),
];

/// The NTSTATUS for `error`; a code with none, success among them, is
/// returned as it is (inferred).
pub fn to_status(error: u32) -> u32 {
    MAP.iter().find(|&&(e, _)| e == error).map_or(error, |&(_, s)| s)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mapped_and_passed_through() {
        assert_eq!(to_status(0x8009_030C), 0xC000_006D);
        assert_eq!(to_status(0x8009_0300), 0xC000_0017);
        assert_eq!((to_status(0), to_status(0xC000_0022)), (0, 0xC000_0022));
        let mut seen = MAP.map(|(e, _)| e);
        seen.sort_unstable();
        assert!(seen.windows(2).all(|w| w[0] != w[1]));
    }
}
