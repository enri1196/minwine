//! SIDs for `AllocateAndInitializeSid` and `CheckTokenMembership` (M9
//! Task 46 step 2, D738 item 12): the binary layout (`winnt.h` `SID`:
//! revision 1, the sub-authority count, the six-byte big-endian identifier
//! authority, then the sub-authorities as little-endian `DWORD`s) and the
//! groups minwine's process token has enabled.

/// `SID_REVISION`.
pub const REVISION: u8 = 1;
/// `SID_MAX_SUB_AUTHORITIES`.
pub const MAX_SUB_AUTHORITIES: u8 = 15;
/// The most sub-authorities `AllocateAndInitializeSid` takes (Learn: 1 to
/// 8 values; its parameters stop at `nSubAuthority7`).
pub const MAX_ALLOCATE_SUB_AUTHORITIES: u8 = 8;

/// `GetSidLengthRequired(count)`: 8 bytes of header and 4 per sub-authority.
pub const fn length(count: u8) -> usize {
    8 + 4 * count as usize
}

/// A SID's header (its first 8 bytes) is valid: revision 1 and at most 15
/// sub-authorities (`IsValidSid`'s rule).
pub fn valid_header(header: &[u8; 8]) -> bool {
    header[0] == REVISION && header[1] <= MAX_SUB_AUTHORITIES
}

/// The bytes of a SID with `authority` and `subs` (`count` of them used).
pub fn encode(authority: [u8; 6], subs: &[u32]) -> ([u8; length(MAX_SUB_AUTHORITIES)], usize) {
    let mut out = [0u8; length(MAX_SUB_AUTHORITIES)];
    let n = subs.len().min(MAX_SUB_AUTHORITIES as usize);
    out[0] = REVISION;
    out[1] = n as u8;
    out[2..8].copy_from_slice(&authority);
    for (chunk, s) in out[8..].as_chunks_mut::<4>().0.iter_mut().zip(&subs[..n]) {
        chunk.copy_from_slice(&s.to_le_bytes());
    }
    (out, length(n as u8))
}

/// The groups minwine's process token has enabled (D738 item 12, amending
/// D543's token): those of an interactive logon of a standard user, at the
/// medium integrity level every minwine process runs at (inferred: no
/// native token was read). As `(authority, sub-authorities)`.
/// BUILTIN\Administrators (S-1-5-32-544) is not among them: at the medium
/// level Windows' filtered token has it deny-only or not at all, so
/// `CheckTokenMembership` answers FALSE for it (Learn's `IsUserAdmin`
/// example). The token's user is the prefix's user SID, which
/// `CheckTokenMembership` also counts (D794); its logon SID is not
/// modelled.
pub const ENABLED_GROUPS: [(u8, &[u32]); 7] = [
    (1, &[0]),       // S-1-1-0, Everyone
    (2, &[0]),       // S-1-2-0, LOCAL
    (2, &[1]),       // S-1-2-1, CONSOLE LOGON
    (5, &[4]),       // S-1-5-4, INTERACTIVE
    (5, &[11]),      // S-1-5-11, Authenticated Users
    (5, &[15]),      // S-1-5-15, This Organization
    (5, &[32, 545]), // S-1-5-32-545, BUILTIN\Users
];

/// Is the SID `sid` (its full bytes) one of [`ENABLED_GROUPS`]?
pub fn is_enabled_group(sid: &[u8]) -> bool {
    ENABLED_GROUPS.iter().any(|&(authority, subs)| {
        let (bytes, len) = encode([0, 0, 0, 0, 0, authority], subs);
        sid == &bytes[..len]
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layout() {
        assert_eq!(length(0), 8);
        assert_eq!(length(2), 16);
        let (b, n) = encode([0, 0, 0, 0, 0, 5], &[32, 544]);
        assert_eq!(&b[..n], &[1, 2, 0, 0, 0, 0, 0, 5, 32, 0, 0, 0, 0x20, 2, 0, 0]);
        assert!(valid_header(&[1, 15, 0, 0, 0, 0, 0, 5]));
        assert!(!valid_header(&[1, 16, 0, 0, 0, 0, 0, 5]));
        assert!(!valid_header(&[2, 1, 0, 0, 0, 0, 0, 5]));
    }

    #[test]
    fn groups() {
        let sid = |a: u8, s: &[u32]| {
            let (b, n) = encode([0, 0, 0, 0, 0, a], s);
            b[..n].to_vec()
        };
        assert!(is_enabled_group(&sid(1, &[0])));
        assert!(is_enabled_group(&sid(5, &[32, 545])));
        assert!(is_enabled_group(&sid(5, &[11])));
        // Administrators, SYSTEM and the medium label are not enabled groups.
        assert!(!is_enabled_group(&sid(5, &[32, 544])));
        assert!(!is_enabled_group(&sid(5, &[18])));
        assert!(!is_enabled_group(&sid(16, &[0x2000])));
        // A prefix of a group's SID is not that group.
        assert!(!is_enabled_group(&sid(5, &[32])));
        assert!(!is_enabled_group(&[]));
    }
}
