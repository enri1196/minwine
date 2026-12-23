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

/// The group an elevated process's token has enabled besides (D1120):
/// S-1-5-32-544, BUILTIN\Administrators.
pub const ADMINISTRATORS: (u8, &[u32]) = (5, &[32, 544]);

/// Is the SID `sid` (its full bytes) one of [`ENABLED_GROUPS`], or, for an
/// `elevated` token, [`ADMINISTRATORS`]?
pub fn is_enabled_group(sid: &[u8], elevated: bool) -> bool {
    ENABLED_GROUPS.iter().chain(elevated.then_some(&ADMINISTRATORS)).any(|&(authority, subs)| {
        let (bytes, len) = encode([0, 0, 0, 0, 0, authority], subs);
        sid == &bytes[..len]
    })
}

/// A `WELL_KNOWN_SID_TYPE` (`winnt.h`) for `CreateWellKnownSid` (D802):
/// a SID of its own, or a RID of the account domain the caller names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WellKnown {
    /// `(authority, sub-authorities)`.
    Fixed(u8, &'static [u32]),
    /// A RID in the domain (`DomainSid`, or the computer's).
    Domain(u32),
}

/// `WELL_KNOWN_SID_TYPE` 0 to 99 (`winnt.h`'s values) as native run
/// 48735496584 showed them (D806): the SIDs of Learn's "Well-known SIDs".
/// `None` for the types Windows refused there with `ERROR_INVALID_PARAMETER`
/// and no domain: `WinLogonIdsSid` (21, a logon session's), 72, 73, 75,
/// 77, 80 and 83. From 100 on minwine lists nothing (`limit
/// well-known-sid-types`).
pub fn well_known(ty: u32) -> Option<WellKnown> {
    use WellKnown::{Domain, Fixed};
    const B: u32 = 32; // SECURITY_BUILTIN_DOMAIN_RID
    Some(match ty {
        0 => Fixed(0, &[0]),
        1 => Fixed(1, &[0]),
        2 => Fixed(2, &[0]),
        3 => Fixed(3, &[0]),
        4 => Fixed(3, &[1]),
        5 => Fixed(3, &[2]),
        6 => Fixed(3, &[3]),
        7 => Fixed(5, &[]),
        8 => Fixed(5, &[1]),
        9 => Fixed(5, &[2]),
        10 => Fixed(5, &[3]),
        11 => Fixed(5, &[4]),
        12 => Fixed(5, &[6]),
        13 => Fixed(5, &[7]),
        14 => Fixed(5, &[8]),
        15 => Fixed(5, &[9]),
        16 => Fixed(5, &[10]),
        17 => Fixed(5, &[11]),
        18 => Fixed(5, &[12]),
        19 => Fixed(5, &[13]),
        20 => Fixed(5, &[14]),
        22 => Fixed(5, &[18]),
        23 => Fixed(5, &[19]),
        24 => Fixed(5, &[20]),
        25 => Fixed(5, &[B]),
        26 => Fixed(5, &[B, 544]),
        27 => Fixed(5, &[B, 545]),
        28 => Fixed(5, &[B, 546]),
        29 => Fixed(5, &[B, 547]),
        30 => Fixed(5, &[B, 548]),
        31 => Fixed(5, &[B, 549]),
        32 => Fixed(5, &[B, 550]),
        33 => Fixed(5, &[B, 551]),
        34 => Fixed(5, &[B, 552]),
        35 => Fixed(5, &[B, 554]),
        36 => Fixed(5, &[B, 555]),
        37 => Fixed(5, &[B, 556]),
        38 => Domain(500),
        39 => Domain(501),
        40 => Domain(502),
        41 => Domain(512),
        42 => Domain(513),
        43 => Domain(514),
        44 => Domain(515),
        45 => Domain(516),
        46 => Domain(517),
        47 => Domain(518),
        48 => Domain(519),
        49 => Domain(520),
        50 => Domain(553),
        51 => Fixed(5, &[64, 10]),
        52 => Fixed(5, &[64, 21]),
        53 => Fixed(5, &[64, 14]),
        54 => Fixed(5, &[15]),
        55 => Fixed(5, &[1000]),
        56 => Fixed(5, &[B, 557]),
        57 => Fixed(5, &[B, 558]),
        58 => Fixed(5, &[B, 559]),
        59 => Fixed(5, &[B, 560]),
        60 => Fixed(5, &[B, 561]),
        61 => Fixed(5, &[B, 562]),
        62 => Fixed(5, &[B, 568]),
        63 => Fixed(5, &[17]),
        64 => Fixed(5, &[B, 569]),
        65 => Fixed(16, &[0]),
        66 => Fixed(16, &[0x1000]),
        67 => Fixed(16, &[0x2000]),
        68 => Fixed(16, &[0x3000]),
        69 => Fixed(16, &[0x4000]),
        70 => Fixed(5, &[33]),
        71 => Fixed(3, &[4]),
        74 => Fixed(5, &[22]),
        76 => Fixed(5, &[B, 573]),
        78 => Fixed(5, &[B, 574]),
        79 => Fixed(16, &[0x2100]),
        81 => Fixed(2, &[1]),
        82 => Fixed(5, &[65, 1]),
        84 => Fixed(15, &[2, 1]),
        85 => Fixed(15, &[3, 1]),
        86 => Fixed(15, &[3, 2]),
        87 => Fixed(15, &[3, 3]),
        88 => Fixed(15, &[3, 4]),
        89 => Fixed(15, &[3, 5]),
        90 => Fixed(15, &[3, 6]),
        91 => Fixed(15, &[3, 7]),
        92 => Fixed(15, &[3, 9]),
        93 => Fixed(15, &[3, 8]),
        94 => Fixed(15, &[3, 10]),
        95 => Fixed(5, &[B, 575]),
        96 => Fixed(5, &[B, 576]),
        97 => Fixed(5, &[B, 577]),
        98 => Fixed(5, &[84, 0, 0, 0, 0, 0]),
        99 => Fixed(5, &[B, 578]),
        _ => return None,
    })
}

/// A SID's identifier authority and sub-authorities (`count` of the
/// array used), from its bytes; `None` if the header is not valid or the
/// bytes are short.
pub fn decode(sid: &[u8]) -> Option<([u8; 6], [u32; MAX_SUB_AUTHORITIES as usize], usize)> {
    let header: &[u8; 8] = sid.first_chunk()?;
    if !valid_header(header) || sid.len() < length(header[1]) {
        return None;
    }
    let count = usize::from(header[1]);
    let mut subs = [0u32; MAX_SUB_AUTHORITIES as usize];
    for (v, c) in subs.iter_mut().zip(sid[8..].as_chunks::<4>().0.iter().take(count)) {
        *v = u32::from_le_bytes(*c);
    }
    let mut authority = [0u8; 6];
    authority.copy_from_slice(&header[2..8]);
    Some((authority, subs, count))
}

/// The SID of [`WellKnown`] `w`: a domain RID goes after the
/// sub-authorities of `domain` (`(authority, sub-authorities)`), which must
/// leave room for one more.
pub fn well_known_sid(
    w: WellKnown,
    domain: Option<([u8; 6], &[u32])>,
) -> Option<([u8; length(MAX_SUB_AUTHORITIES)], usize)> {
    match w {
        WellKnown::Fixed(authority, subs) => Some(encode([0, 0, 0, 0, 0, authority], subs)),
        WellKnown::Domain(rid) => {
            let (authority, subs) = domain?;
            if subs.len() >= MAX_SUB_AUTHORITIES as usize {
                return None;
            }
            let mut all = [0u32; MAX_SUB_AUTHORITIES as usize];
            all[..subs.len()].copy_from_slice(subs);
            all[subs.len()] = rid;
            Some(encode(authority, &all[..=subs.len()]))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn well_known_sids() {
        let users = well_known_sid(well_known(27).unwrap(), None).unwrap();
        assert_eq!(&users.0[..users.1], &[1, 2, 0, 0, 0, 0, 0, 5, 32, 0, 0, 0, 0x21, 2, 0, 0]);
        let system = well_known_sid(well_known(22).unwrap(), None).unwrap();
        assert_eq!(&system.0[..system.1], &[1, 1, 0, 0, 0, 0, 0, 5, 18, 0, 0, 0]);
        let nt = well_known_sid(well_known(7).unwrap(), None).unwrap();
        assert_eq!(nt.1, 8);
        assert_eq!(well_known(21), None);
        assert_eq!(well_known(72), None);
        assert_eq!(well_known(80), None);
        assert_eq!(well_known(100), None);
        let any_package = well_known_sid(well_known(84).unwrap(), None).unwrap();
        assert_eq!(&any_package.0[..any_package.1], &[1, 2, 0, 0, 0, 0, 0, 15, 2, 0, 0, 0, 1, 0, 0, 0]);
        assert_eq!(well_known_sid(well_known(98).unwrap(), None).unwrap().1, 32);
        assert_eq!(well_known_sid(WellKnown::Domain(500), None), None);
        let admin = well_known_sid(WellKnown::Domain(500), Some(([0, 0, 0, 0, 0, 5], &[21, 1, 2, 3]))).unwrap();
        assert_eq!(admin.1, 8 + 4 * 5);
        assert_eq!(&admin.0[24..28], &500u32.to_le_bytes());
        let (authority, subs, count) = decode(&admin.0[..admin.1]).unwrap();
        assert_eq!((authority, &subs[..count]), ([0, 0, 0, 0, 0, 5], &[21, 1, 2, 3, 500][..]));
        assert_eq!(decode(&[1, 2, 0, 0, 0, 0, 0, 5, 1, 0, 0, 0]), None, "short");
    }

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
        assert!(is_enabled_group(&sid(1, &[0]), false));
        assert!(is_enabled_group(&sid(5, &[32, 545]), false));
        assert!(is_enabled_group(&sid(5, &[11]), false));
        // Administrators, SYSTEM and the medium label are not enabled groups.
        assert!(!is_enabled_group(&sid(5, &[32, 544]), false));
        assert!(is_enabled_group(&sid(5, &[32, 544]), true));
        assert!(!is_enabled_group(&sid(5, &[18]), true));
        assert!(!is_enabled_group(&sid(5, &[18]), false));
        assert!(!is_enabled_group(&sid(16, &[0x2000]), false));
        // A prefix of a group's SID is not that group.
        assert!(!is_enabled_group(&sid(5, &[32]), false));
        assert!(!is_enabled_group(&[], false));
    }
}
