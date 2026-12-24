//! `RtlMapSecurityErrorToNtStatus` (D1163, D1164): the SSPI errors of
//! `winerror.h` as the NTSTATUS that says the same. phnt documents the
//! function, nobody the pairs, so the tables are made by a rule.

/// (`SEC_E_*`, NTSTATUS): every `SEC_E_X` of the SDK's `winerror.h` for which
/// its `ntstatus.h` has a `STATUS_X`.
const SAME_NAME: [(u32, u32); 36] = [
    (0x8009_0301, 0xC000_0008), // INVALID_HANDLE
    (0x8009_0304, 0xC000_00E5), // INTERNAL_ERROR
    (0x8009_0321, 0xC000_0023), // BUFFER_TOO_SMALL
    (0x8009_0333, 0xC000_02EE), // UNFINISHED_CONTEXT_DELETED
    (0x8009_0334, 0xC000_02EF), // NO_TGT_REPLY
    (0x8009_0335, 0xC000_02F1), // NO_IP_ADDRESSES
    (0x8009_0336, 0xC000_02F2), // WRONG_CREDENTIAL_HANDLE
    (0x8009_0337, 0xC000_02F3), // CRYPTO_SYSTEM_INVALID
    (0x8009_0338, 0xC000_02F4), // MAX_REFERRALS_EXCEEDED
    (0x8009_0339, 0xC000_02F5), // MUST_BE_KDC
    (0x8009_033A, 0xC000_02F6), // STRONG_CRYPTO_NOT_SUPPORTED
    (0x8009_033B, 0xC000_02F7), // TOO_MANY_PRINCIPALS
    (0x8009_033C, 0xC000_02F8), // NO_PA_DATA
    (0x8009_033D, 0xC000_02F9), // PKINIT_NAME_MISMATCH
    (0x8009_033E, 0xC000_02FA), // SMARTCARD_LOGON_REQUIRED
    (0x8009_033F, 0xC000_02FE), // SHUTDOWN_IN_PROGRESS
    (0x8009_0340, 0xC000_02FB), // KDC_INVALID_REQUEST
    (0x8009_0341, 0xC000_02FC), // KDC_UNABLE_TO_REFER
    (0x8009_0342, 0xC000_02FD), // KDC_UNKNOWN_ETYPE
    (0x8009_0343, 0xC000_0351), // UNSUPPORTED_PREAUTH
    (0x8009_0346, 0xC000_035B), // BAD_BINDINGS
    (0x8009_0348, 0xC000_0322), // NO_KERB_KEY
    (0x8009_0350, 0xC000_0388), // DOWNGRADE_DETECTED
    (0x8009_0351, 0xC000_0389), // SMARTCARD_CERT_REVOKED
    (0x8009_0352, 0xC000_038A), // ISSUING_CA_UNTRUSTED
    (0x8009_0353, 0xC000_038B), // REVOCATION_OFFLINE_C
    (0x8009_0354, 0xC000_038C), // PKINIT_CLIENT_FAILURE
    (0x8009_0355, 0xC000_038D), // SMARTCARD_CERT_EXPIRED
    (0x8009_0356, 0xC000_040A), // NO_S4U_PROT_SUPPORT
    (0x8009_0357, 0xC000_040B), // CROSSREALM_DELEGATION_FAILURE
    (0x8009_0358, 0xC000_040C), // REVOCATION_OFFLINE_KDC
    (0x8009_0359, 0xC000_040D), // ISSUING_CA_UNTRUSTED_KDC
    (0x8009_035A, 0xC000_040E), // KDC_CERT_EXPIRED
    (0x8009_035B, 0xC000_040F), // KDC_CERT_REVOKED
    (0x8009_035D, 0xC000_000D), // INVALID_PARAMETER
    (0x8009_0362, 0xC000_042E), // PKU2U_CERT_FAILURE
];

/// The others whose name, or description in Learn's "SSPI Status Codes",
/// says what an NTSTATUS of another name does (inferred). An error with no
/// such status, `SEC_E_MESSAGE_ALTERED` for one, is in neither table.
const SAME_MEANING: [(u32, u32); 9] = [
    (0x8009_0300, 0xC000_0017), // INSUFFICIENT_MEMORY: NO_MEMORY
    (0x8009_0302, 0xC000_00BB), // UNSUPPORTED_FUNCTION: NOT_SUPPORTED
    (0x8009_0305, 0xC000_00FE), // SECPKG_NOT_FOUND: NO_SUCH_PACKAGE
    (0x8009_030A, 0xC000_00BB), // QOP_NOT_SUPPORTED: NOT_SUPPORTED
    (0x8009_030C, 0xC000_006D), // LOGON_DENIED: LOGON_FAILURE
    (0x8009_0311, 0xC000_005E), // NO_AUTHENTICATING_AUTHORITY: NO_LOGON_SERVERS
    (0x8009_0316, 0xC000_00FE), // BAD_PKGID: NO_SUCH_PACKAGE
    (0x8009_0324, 0xC000_0133), // TIME_SKEW: TIME_DIFFERENCE_AT_DC
    (0x8009_0363, 0xC000_02C3), // MUTUAL_AUTH_FAILED: MUTUAL_AUTHENTICATION_FAILED
];

/// The NTSTATUS for `error`; a code with none, success among them, is
/// returned as it is (inferred).
pub fn to_status(error: u32) -> u32 {
    SAME_NAME.iter().chain(&SAME_MEANING).find(|&&(e, _)| e == error).map_or(error, |&(_, s)| s)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mapped_and_passed_through() {
        assert_eq!(to_status(0x8009_030C), 0xC000_006D);
        assert_eq!(to_status(0x8009_0321), 0xC000_0023);
        assert_eq!(to_status(0x8009_030F), 0x8009_030F, "no status says the same");
        assert_eq!((to_status(0), to_status(0xC000_0022)), (0, 0xC000_0022));
        assert!(SAME_NAME.windows(2).all(|w| w[0].0 < w[1].0));
        assert!(SAME_MEANING.iter().all(|&(e, _)| SAME_NAME.iter().all(|&(s, _)| s != e)));
    }
}
