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

/// A SID's header (its first 8 bytes) is valid, by [`well_formed`]
/// (`IsValidSid`'s rule).
pub fn valid_header(header: &[u8; 8]) -> bool {
    well_formed(header[0], header[1])
}

/// `RtlValidSid`'s rule for the first two bytes: phnt's remark takes any
/// revision whose low four bits are 1. Only a SID's string form needs 1
/// itself.
pub fn well_formed(revision: u8, count: u8) -> bool {
    revision & 0xF == REVISION && count <= MAX_SUB_AUTHORITIES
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

/// The group an elevated process's token has enabled besides (D1138):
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

// ---------------------------------------------------------------------------
// ntdll's SID functions (D1163).

/// `SECURITY_MANDATORY_LABEL_AUTHORITY` and
/// `SECURITY_PROCESS_TRUST_AUTHORITY` (`winnt.h`).
pub const LABEL_AUTHORITY: [u8; 6] = [0, 0, 0, 0, 0, 16];
pub const TRUST_AUTHORITY: [u8; 6] = [0, 0, 0, 0, 0, 19];
/// `SECURITY_NT_AUTHORITY`.
pub const NT_AUTHORITY: [u8; 6] = [0, 0, 0, 0, 0, 5];
/// S-1-1-0, Everyone; S-1-5-7, Anonymous; S-1-5-18, LocalSystem;
/// S-1-5-32-544, Administrators.
pub const EVERYONE: [u8; 12] = [1, 1, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0];
pub const ANONYMOUS: [u8; 12] = [1, 1, 0, 0, 0, 0, 0, 5, 7, 0, 0, 0];
pub const LOCAL_SYSTEM: [u8; 12] = [1, 1, 0, 0, 0, 0, 0, 5, 18, 0, 0, 0];
pub const BUILTIN_ADMINISTRATORS: [u8; 16] = [1, 2, 0, 0, 0, 0, 0, 5, 32, 0, 0, 0, 0x20, 2, 0, 0];
/// `SECURITY_SERVICE_ID_BASE_RID` and `SECURITY_MAX_BASE_RID`: the first
/// sub-authorities `RtlCreateVirtualAccountSid` makes SIDs of.
pub const SERVICE_BASE: u32 = 80;
pub const MAX_BASE: u32 = 111;
/// A service SID's length: the base RID and the five words of the name's
/// SHA-1.
pub const SERVICE_SID_LENGTH: usize = length(6);

/// `RtlLengthRequiredSid(count)`: `8 + 4 * count`, all ones for a count
/// above 0x3FFFFFF7 (phnt's note); the limit of 15 is not enforced.
pub const fn length_required(count: u32) -> u32 {
    if count > 0x3FFF_FFF7 { u32::MAX } else { 8 + 4 * count }
}

/// The SID at the start of `b`, cut to its length; `None` if its header is
/// not valid or `b` is short.
pub fn first(b: &[u8]) -> Option<&[u8]> {
    let header: &[u8; 8] = b.first_chunk()?;
    if !valid_header(header) { None } else { b.get(..length(header[1])) }
}

/// `RtlEqualPrefixSid`: two valid SIDs with as many sub-authorities, equal
/// but for the last one (Learn's `EqualPrefixSid`). phnt mentions a special
/// case for authority 11 with 11 sub-authorities without saying what it is:
/// such SIDs are compared as any other (D1164).
pub fn equal_prefix(a: &[u8], b: &[u8]) -> bool {
    match (first(a), first(b)) {
        (Some(a), Some(b)) => a.len() == b.len() && a[..(a.len() - 4).max(8)] == b[..(b.len() - 4).max(8)],
        _ => false,
    }
}

/// The level of a mandatory label's SID (S-1-16-level); `None` for another
/// SID.
pub fn label_level(sid: &[u8]) -> Option<u32> {
    let (authority, subs, count) = decode(sid)?;
    (authority == LABEL_AUTHORITY && count > 0).then_some(subs[0])
}

/// The (type, level) of a process trust label's SID (S-1-19-type-level).
fn trust_label(sid: &[u8]) -> Option<(u32, u32)> {
    let (authority, subs, count) = decode(sid)?;
    (authority == TRUST_AUTHORITY && count == 2).then_some((subs[0], subs[1]))
}

/// `RtlSidDominatesForTrust`: `a`'s type and level are both at least `b`'s.
/// No label (`None`) is the lowest one, S-1-19-0-0, so anything dominates
/// it (phnt's note). `None` when a SID given is no trust label.
pub fn trust_dominates(a: Option<&[u8]>, b: Option<&[u8]>) -> Option<bool> {
    let part = |s: Option<&[u8]>| s.map_or(Some((0, 0)), trust_label);
    let (a, b) = (part(a)?, part(b)?);
    Some(a.0 >= b.0 && a.1 >= b.1)
}

/// `RtlCreateServiceSid` and `RtlCreateVirtualAccountSid`: S-1-5-`base` and
/// the SHA-1 of the upcased UTF-16 name as five little-endian words, which
/// is what `sc showsid` prints for base 80.
pub fn service(name: impl Iterator<Item = u16>, base: u32) -> ([u8; length(MAX_SUB_AUTHORITIES)], usize) {
    use sha1::{Digest, Sha1};
    let mut h = Sha1::new();
    for u in name {
        Digest::update(&mut h, crate::case::upcase(u).to_le_bytes());
    }
    let digest = h.finalize();
    let mut subs = [base, 0, 0, 0, 0, 0];
    for (s, c) in subs[1..].iter_mut().zip(digest.as_chunks::<4>().0) {
        *s = u32::from_le_bytes(*c);
    }
    encode(NT_AUTHORITY, &subs)
}

/// `SE_GROUP_USE_FOR_DENY_ONLY`, `SE_GROUP_INTEGRITY`.
const USE_FOR_DENY_ONLY: u32 = 0x10;
const GROUP_INTEGRITY: u32 = 0x20;

/// The RIDs of the groups whose entry in Learn's "Security identifiers"
/// says that members administer or change a domain, a directory, accounts or
/// the machine: Domain Admins, Cert Publishers, Schema Admins, Enterprise
/// Admins, Group Policy Creator Owners, the two Key Admins; BUILTIN's
/// Administrators, Power Users, Account, Server, Print and Backup Operators,
/// Network Configuration Operators and Hyper-V Administrators. Which RIDs
/// Windows' own list has is documented nowhere (D1164).
const ELEVATED_RIDS: [u32; 15] = [512, 517, 518, 519, 520, 526, 527, 544, 547, 548, 549, 550, 551, 556, 578];

/// `RtlIsElevatedRid`: the last sub-authority is one of [`ELEVATED_RIDS`].
/// A deny-only group, an integrity label and a SID of a service or virtual
/// account base (80 to 111) are not (phnt's note; the list is inferred).
pub fn is_elevated(sid: &[u8], attributes: u32) -> bool {
    let Some((_, subs, count)) = decode(sid).filter(|&(_, _, n)| n > 0) else { return false };
    attributes & (USE_FOR_DENY_ONLY | GROUP_INTEGRITY) == 0
        && !(SERVICE_BASE..=MAX_BASE).contains(&subs[0])
        && ELEVATED_RIDS.contains(&subs[count - 1])
}

/// `RtlLengthSidAsUnicodeString`: a bound on the string's bytes, by the
/// authority's form and the sub-authority count (phnt's note).
pub fn string_capacity(header: &[u8; 8]) -> u32 {
    let base = if header[2] != 0 || header[3] != 0 { 36 } else { 28 };
    base + 22 * u32::from(header[1])
}

/// `SID_HASH_SIZE` (`winnt.h`): the words of a `SID_AND_ATTRIBUTES_HASH`.
pub const HASH_SIZE: usize = 32;

/// The word of the hash that has a bit for a SID: by its last
/// sub-authority. `winnt.h` gives the structure alone, and phnt says which
/// entries are in it, so the choice of the word is minwine's (D1164): a hash
/// is good only for the ntdll that made it.
pub fn hash_slot(sid: &[u8]) -> usize {
    match sid.len() {
        12.. => usize::from(sid[sid.len() - 4]) % HASH_SIZE,
        _ => 0,
    }
}

/// `SECURITY_NT_NON_UNIQUE` and `SECURITY_BUILTIN_DOMAIN_RID`.
const ACCOUNT_DOMAIN: u32 = 21;
const BUILTIN_DOMAIN: u32 = 32;
/// `SECURITY_LOGON_IDS_RID`, and `WinLogonIdsSid`.
const LOGON_IDS: u32 = 5;
const WIN_LOGON_IDS_SID: u32 = 21;

/// `GetWindowsAccountDomainSid`: the domain's SID, S-1-5-21-a-b-c, of an
/// account's SID or of the domain's own; `None` for any other SID.
pub fn account_domain(sid: &[u8]) -> Option<([u8; length(MAX_SUB_AUTHORITIES)], usize)> {
    let (authority, subs, n) = decode(sid)?;
    (authority == NT_AUTHORITY && n >= 4 && subs[0] == ACCOUNT_DOMAIN).then(|| encode(authority, &subs[..4]))
}

/// `EqualDomainSid`: are two SIDs of one domain? An account's domain is
/// [`account_domain`], a BUILTIN one's S-1-5-32. `None` when either is
/// neither.
pub fn equal_domain(a: &[u8], b: &[u8]) -> Option<bool> {
    let domain = |s: &[u8]| {
        account_domain(s).or_else(|| {
            let (authority, subs, n) = decode(s)?;
            (authority == NT_AUTHORITY && n >= 1 && subs[0] == BUILTIN_DOMAIN).then(|| encode(authority, &subs[..1]))
        })
    };
    Some(domain(a)? == domain(b)?)
}

/// `IsWellKnownSid`: is `sid` the one of the `WELL_KNOWN_SID_TYPE` `ty`? A
/// domain's account matches in every domain, and `WinLogonIdsSid` any logon
/// session's S-1-5-5-x-y (both inferred: the caller names no domain).
pub fn is_well_known(sid: &[u8], ty: u32) -> bool {
    let Some((authority, subs, n)) = decode(sid) else { return false };
    match well_known(ty) {
        Some(WellKnown::Fixed(a, s)) => authority == [0, 0, 0, 0, 0, a] && subs[..n] == *s,
        Some(WellKnown::Domain(rid)) => n == 5 && subs[4] == rid && account_domain(sid).is_some(),
        None => ty == WIN_LOGON_IDS_SID && authority == NT_AUTHORITY && n == 3 && subs[0] == LOGON_IDS,
    }
}

#[cfg(test)]
mod tests {
    extern crate std;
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
        // The low four bits of the revision alone count.
        assert!(valid_header(&[0x11, 1, 0, 0, 0, 0, 0, 5]) && valid_header(&[0xF1, 1, 0, 0, 0, 0, 0, 5]));
        assert!(!valid_header(&[0x10, 1, 0, 0, 0, 0, 0, 5]) && !valid_header(&[0x12, 1, 0, 0, 0, 0, 0, 5]));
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

    fn of(authority: u8, subs: &[u32]) -> std::vec::Vec<u8> {
        let (b, n) = encode([0, 0, 0, 0, 0, authority], subs);
        b[..n].to_vec()
    }

    #[test]
    fn lengths_and_prefixes() {
        assert_eq!((length_required(0), length_required(15), length_required(16)), (8, 68, 72));
        assert_eq!(length_required(0x3FFF_FFF7), 0xFFFF_FFE4);
        assert_eq!(length_required(0x3FFF_FFF8), u32::MAX);
        assert!(equal_prefix(&of(5, &[21, 1, 2, 3, 500]), &of(5, &[21, 1, 2, 3, 501])));
        assert!(!equal_prefix(&of(5, &[21, 1, 2, 3, 500]), &of(5, &[21, 1, 2, 4, 500])));
        assert!(!equal_prefix(&of(5, &[21, 1]), &of(5, &[21])));
        assert!(equal_prefix(&of(5, &[1]), &of(5, &[2])));
        assert!(equal_prefix(&of(5, &[]), &of(5, &[])));
        assert!(!equal_prefix(&of(5, &[]), &of(1, &[])));
        assert!(!equal_prefix(&[2, 0, 0, 0, 0, 0, 0, 5], &[2, 0, 0, 0, 0, 0, 0, 5]), "invalid");
        assert_eq!(first(&[1, 1, 0, 0, 0, 0, 0, 5]), None, "short");
        assert_eq!(first(&[1, 0, 0, 0, 0, 0, 0, 5, 9]).map(<[u8]>::len), Some(8));
    }

    #[test]
    fn labels_and_trust() {
        assert_eq!(label_level(&of(16, &[0x2000])), Some(0x2000));
        assert_eq!(label_level(&of(16, &[])), None);
        assert_eq!(label_level(&of(5, &[18])), None);
        let (light, full) = (of(19, &[512, 4096]), of(19, &[1024, 8192]));
        assert_eq!(trust_dominates(Some(&full), Some(&light)), Some(true));
        assert_eq!(trust_dominates(Some(&light), Some(&full)), Some(false));
        assert_eq!(trust_dominates(Some(&light), None), Some(true));
        assert_eq!(trust_dominates(None, Some(&light)), Some(false));
        assert_eq!(trust_dominates(None, None), Some(true));
        assert_eq!(trust_dominates(Some(&of(16, &[1])), None), None);
        assert_eq!(trust_dominates(None, Some(&of(19, &[1]))), None);
    }

    #[test]
    fn service_sids_are_the_upcased_names_sha1() {
        // The five words of the SHA-1 of "MINWINEPROBE" in UTF-16LE, computed
        // with Python's hashlib.
        let want = of(5, &[80, 3810512616, 2727604695, 748812486, 1147180362, 3271995390]);
        for name in ["MinwineProbe", "minwineprobe"] {
            let (b, n) = service(name.encode_utf16(), SERVICE_BASE);
            assert_eq!((&b[..n], n), (&want[..], SERVICE_SID_LENGTH));
        }
        assert_eq!(service("x".encode_utf16(), 83).0[8], 83);
    }

    #[test]
    fn elevated_rids() {
        assert!(is_elevated(&of(5, &[32, 544]), 7));
        assert!(is_elevated(&of(5, &[21, 40, 50, 60, 519]), 7));
        assert!(!is_elevated(&of(5, &[21, 40, 50, 60, 513]), 7));
        assert!(!is_elevated(&of(5, &[32, 545]), 7));
        assert!(!is_elevated(&of(5, &[32, 544]), 0x10));
        assert!(!is_elevated(&of(5, &[32, 544]), 0x20));
        assert!(!is_elevated(&of(5, &[80, 544]), 7));
        assert!(!is_elevated(&of(5, &[]), 7));
        assert!(!is_elevated(&[], 7));
    }

    #[test]
    fn hashes_and_capacities() {
        assert_eq!((hash_slot(&of(5, &[32, 0x247])), hash_slot(&of(5, &[0x1F]))), (7, 31));
        assert_eq!(hash_slot(&of(5, &[])), 0);
        assert_eq!(string_capacity(&[1, 2, 0, 0, 0, 0, 0, 5]), 28 + 44);
        assert_eq!(string_capacity(&[1, 15, 0, 1, 0, 0, 0, 5]), 36 + 330);
        for (s, h) in [(&EVERYONE[..], "S-1-1-0"), (&BUILTIN_ADMINISTRATORS, "S-1-5-32-544")] {
            let mut t = std::string::String::new();
            crate::sidstr::format(s, &mut |u| t.push(char::from(u as u8))).unwrap();
            assert_eq!(t, h);
        }
    }

    fn sid(authority: u8, subs: &[u32]) -> std::vec::Vec<u8> {
        let (b, n) = encode([0, 0, 0, 0, 0, authority], subs);
        b[..n].to_vec()
    }

    #[test]
    fn account_domains() {
        let account = sid(5, &[21, 7, 8, 9, 1005]);
        let domain = sid(5, &[21, 7, 8, 9]);
        let of = |s: &[u8]| account_domain(s).map(|(b, n)| b[..n].to_vec());
        assert_eq!(of(&account), Some(domain.clone()));
        assert_eq!(of(&domain), Some(domain.clone()));
        assert_eq!(of(&sid(5, &[21, 7, 8])), None);
        assert_eq!(of(&sid(5, &[32, 544])), None);
        assert_eq!(of(&sid(1, &[21, 7, 8, 9])), None);
        assert_eq!(of(&account[..20]), None, "short");

        assert_eq!(equal_domain(&account, &domain), Some(true));
        assert_eq!(equal_domain(&account, &sid(5, &[21, 7, 8, 10, 1005])), Some(false));
        assert_eq!(equal_domain(&sid(5, &[32, 544]), &sid(5, &[32, 545])), Some(true));
        assert_eq!(equal_domain(&sid(5, &[32, 544]), &account), Some(false));
        assert_eq!(equal_domain(&account, &EVERYONE), None);
        assert_eq!(equal_domain(&LOCAL_SYSTEM, &account), None);
    }

    #[test]
    fn well_known_types_recognised() {
        assert!(is_well_known(&EVERYONE, 1));
        assert!(!is_well_known(&EVERYONE, 22));
        assert!(is_well_known(&LOCAL_SYSTEM, 22));
        assert!(is_well_known(&BUILTIN_ADMINISTRATORS, 26));
        // WinAccountAdministratorSid, of any domain.
        assert!(is_well_known(&sid(5, &[21, 7, 8, 9, 500]), 38));
        assert!(!is_well_known(&sid(5, &[21, 7, 8, 9, 501]), 38));
        assert!(!is_well_known(&sid(5, &[21, 7, 8, 500]), 38));
        assert!(is_well_known(&sid(5, &[5, 0, 99]), 21));
        assert!(!is_well_known(&sid(5, &[5, 0]), 21));
        assert!(!is_well_known(&EVERYONE, 5000));
        assert!(!is_well_known(&[9, 1, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0], 1));
    }
}
