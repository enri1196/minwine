//! The account names of the well-known SIDs a trustee may name (D844):
//! the English names Learn's "Well-known SIDs" gives them, alone or after
//! their domain (`NT AUTHORITY\`, `BUILTIN\`), ASCII case ignored, as
//! `LookupAccountNameW` finds them on an English Windows. Windows
//! translates these names; minwine's are the English ones only (`limit
//! account-names`).

use crate::secdesc::Sid;
use crate::sid;

/// (domain, name, identifier authority, sub-authorities).
const NAMES: &[(&str, &str, u8, &[u32])] = &[
    ("", "Everyone", 1, &[0]),
    ("", "CREATOR OWNER", 3, &[0]),
    ("", "CREATOR GROUP", 3, &[1]),
    ("NT AUTHORITY", "SYSTEM", 5, &[18]),
    ("NT AUTHORITY", "LOCAL SERVICE", 5, &[19]),
    ("NT AUTHORITY", "NETWORK SERVICE", 5, &[20]),
    ("NT AUTHORITY", "Authenticated Users", 5, &[11]),
    ("NT AUTHORITY", "INTERACTIVE", 5, &[4]),
    ("BUILTIN", "Administrators", 5, &[32, 544]),
    ("BUILTIN", "Users", 5, &[32, 545]),
    ("BUILTIN", "Guests", 5, &[32, 546]),
];

/// Does `units` equal `text`, ASCII case ignored?
fn eq(units: &[u16], text: &str) -> bool {
    units.len() == text.len()
        && units.iter().zip(text.bytes()).all(|(&u, b)| u < 0x80 && (u as u8).eq_ignore_ascii_case(&b))
}

/// The SID of the well-known account `name` (UTF-16 units, no
/// terminator), if it is one.
pub fn well_known(name: &[u16]) -> Option<Sid> {
    let (domain, account) = match name.iter().position(|&c| c == u16::from(b'\\')) {
        Some(i) => (Some(&name[..i]), &name[i + 1..]),
        None => (None, name),
    };
    NAMES.iter().find_map(|&(d, n, authority, subs)| {
        let domain_ok = domain.is_none_or(|x| eq(x, d) && !d.is_empty());
        (domain_ok && eq(account, n)).then(|| sid::encode([0, 0, 0, 0, 0, authority], subs))
    })
}

// ---------------------------------------------------------------------------
// LookupAccountSidW and LookupAccountNameW (M11, D951).

/// `SID_NAME_USE` values.
pub const USE_USER: u8 = 1;
pub const USE_GROUP: u8 = 2;
pub const USE_DOMAIN: u8 = 3;
pub const USE_ALIAS: u8 = 4;
pub const USE_WELL_KNOWN_GROUP: u8 = 5;
pub const USE_LABEL: u8 = 10;

/// How `LookupAccountNameW` finds an entry: by its name alone, after its
/// domain, both, or neither (the SID-to-name direction only).
const ALONE: u8 = 1;
const QUALIFIED: u8 = 2;
const BOTH: u8 = ALONE | QUALIFIED;

/// An account `LookupAccountSidW` names: (domain, name, use, how names
/// find it, authority, sub-authorities). The names, domains and uses are
/// those native run 50122810967 gave (`names.sid` lines, an English
/// Windows Server 2025 in no domain). Its `names.name` lines showed that
/// `ALL APPLICATION PACKAGES` is found alone but not after its domain,
/// `NT SERVICE\TrustedInstaller` only after it, and that `BUILTIN` (and
/// the empty name) is the domain `S-1-5-32`; how the entries the run did
/// not look up by name are found is inferred (alone and after the domain).
/// `S-1-5-32-548`, 549, 554, 557, 560 and 561 had no name on that machine,
/// so they have none here.
/// (domain, name, use, how names find it, authority, sub-authorities).
type Entry = (&'static str, &'static str, u8, u8, u8, &'static [u32]);

#[rustfmt::skip]
const ACCOUNTS: &[Entry] = &[
    ("", "NULL SID", USE_WELL_KNOWN_GROUP, BOTH, 0, &[0]),
    ("", "Everyone", USE_WELL_KNOWN_GROUP, ALONE, 1, &[0]),
    ("", "LOCAL", USE_WELL_KNOWN_GROUP, ALONE, 2, &[0]),
    ("", "CONSOLE LOGON", USE_WELL_KNOWN_GROUP, ALONE, 2, &[1]),
    ("", "CREATOR OWNER", USE_WELL_KNOWN_GROUP, ALONE, 3, &[0]),
    ("", "CREATOR GROUP", USE_WELL_KNOWN_GROUP, ALONE, 3, &[1]),
    ("", "CREATOR OWNER SERVER", USE_WELL_KNOWN_GROUP, ALONE, 3, &[2]),
    ("", "CREATOR GROUP SERVER", USE_WELL_KNOWN_GROUP, ALONE, 3, &[3]),
    ("", "OWNER RIGHTS", USE_WELL_KNOWN_GROUP, ALONE, 3, &[4]),
    ("NT Pseudo Domain", "NT Pseudo Domain", USE_DOMAIN, 0, 5, &[]),
    ("NT AUTHORITY", "DIALUP", USE_WELL_KNOWN_GROUP, BOTH, 5, &[1]),
    ("NT AUTHORITY", "NETWORK", USE_WELL_KNOWN_GROUP, BOTH, 5, &[2]),
    ("NT AUTHORITY", "BATCH", USE_WELL_KNOWN_GROUP, BOTH, 5, &[3]),
    ("NT AUTHORITY", "INTERACTIVE", USE_WELL_KNOWN_GROUP, BOTH, 5, &[4]),
    ("NT AUTHORITY", "SERVICE", USE_WELL_KNOWN_GROUP, BOTH, 5, &[6]),
    ("NT AUTHORITY", "ANONYMOUS LOGON", USE_WELL_KNOWN_GROUP, BOTH, 5, &[7]),
    ("NT AUTHORITY", "PROXY", USE_WELL_KNOWN_GROUP, BOTH, 5, &[8]),
    ("NT AUTHORITY", "ENTERPRISE DOMAIN CONTROLLERS", USE_WELL_KNOWN_GROUP, BOTH, 5, &[9]),
    ("NT AUTHORITY", "SELF", USE_WELL_KNOWN_GROUP, BOTH, 5, &[10]),
    ("NT AUTHORITY", "Authenticated Users", USE_WELL_KNOWN_GROUP, BOTH, 5, &[11]),
    ("NT AUTHORITY", "RESTRICTED", USE_WELL_KNOWN_GROUP, BOTH, 5, &[12]),
    ("NT AUTHORITY", "TERMINAL SERVER USER", USE_WELL_KNOWN_GROUP, BOTH, 5, &[13]),
    ("NT AUTHORITY", "REMOTE INTERACTIVE LOGON", USE_WELL_KNOWN_GROUP, BOTH, 5, &[14]),
    ("NT AUTHORITY", "This Organization", USE_WELL_KNOWN_GROUP, BOTH, 5, &[15]),
    ("NT AUTHORITY", "IUSR", USE_WELL_KNOWN_GROUP, BOTH, 5, &[17]),
    ("NT AUTHORITY", "SYSTEM", USE_WELL_KNOWN_GROUP, BOTH, 5, &[18]),
    ("NT AUTHORITY", "LOCAL SERVICE", USE_WELL_KNOWN_GROUP, BOTH, 5, &[19]),
    ("NT AUTHORITY", "NETWORK SERVICE", USE_WELL_KNOWN_GROUP, BOTH, 5, &[20]),
    ("NT AUTHORITY", "ENTERPRISE READ-ONLY DOMAIN CONTROLLERS BETA", USE_WELL_KNOWN_GROUP, BOTH, 5, &[22]),
    ("NT AUTHORITY", "WRITE RESTRICTED", USE_WELL_KNOWN_GROUP, BOTH, 5, &[33]),
    ("BUILTIN", "BUILTIN", USE_DOMAIN, ALONE, 5, &[32]),
    ("BUILTIN", "Administrators", USE_ALIAS, BOTH, 5, &[32, 544]),
    ("BUILTIN", "Users", USE_ALIAS, BOTH, 5, &[32, 545]),
    ("BUILTIN", "Guests", USE_ALIAS, BOTH, 5, &[32, 546]),
    ("BUILTIN", "Power Users", USE_ALIAS, BOTH, 5, &[32, 547]),
    ("BUILTIN", "Print Operators", USE_ALIAS, BOTH, 5, &[32, 550]),
    ("BUILTIN", "Backup Operators", USE_ALIAS, BOTH, 5, &[32, 551]),
    ("BUILTIN", "Replicator", USE_ALIAS, BOTH, 5, &[32, 552]),
    ("BUILTIN", "Remote Desktop Users", USE_ALIAS, BOTH, 5, &[32, 555]),
    ("BUILTIN", "Network Configuration Operators", USE_ALIAS, BOTH, 5, &[32, 556]),
    ("BUILTIN", "Performance Monitor Users", USE_ALIAS, BOTH, 5, &[32, 558]),
    ("BUILTIN", "Performance Log Users", USE_ALIAS, BOTH, 5, &[32, 559]),
    ("BUILTIN", "Distributed COM Users", USE_ALIAS, BOTH, 5, &[32, 562]),
    ("BUILTIN", "IIS_IUSRS", USE_ALIAS, BOTH, 5, &[32, 568]),
    ("BUILTIN", "Cryptographic Operators", USE_ALIAS, BOTH, 5, &[32, 569]),
    ("BUILTIN", "Event Log Readers", USE_ALIAS, BOTH, 5, &[32, 573]),
    ("BUILTIN", "Certificate Service DCOM Access", USE_ALIAS, BOTH, 5, &[32, 574]),
    ("BUILTIN", "RDS Remote Access Servers", USE_ALIAS, BOTH, 5, &[32, 575]),
    ("BUILTIN", "RDS Endpoint Servers", USE_ALIAS, BOTH, 5, &[32, 576]),
    ("BUILTIN", "RDS Management Servers", USE_ALIAS, BOTH, 5, &[32, 577]),
    ("BUILTIN", "Hyper-V Administrators", USE_ALIAS, BOTH, 5, &[32, 578]),
    ("BUILTIN", "Access Control Assistance Operators", USE_ALIAS, BOTH, 5, &[32, 579]),
    ("BUILTIN", "Remote Management Users", USE_ALIAS, BOTH, 5, &[32, 580]),
    ("BUILTIN", "System Managed Accounts Group", USE_ALIAS, BOTH, 5, &[32, 581]),
    ("BUILTIN", "Storage Replica Administrators", USE_ALIAS, BOTH, 5, &[32, 582]),
    ("BUILTIN", "Device Owners", USE_ALIAS, BOTH, 5, &[32, 583]),
    ("BUILTIN", "User Mode Hardware Operators", USE_ALIAS, BOTH, 5, &[32, 584]),
    ("NT AUTHORITY", "NTLM Authentication", USE_WELL_KNOWN_GROUP, BOTH, 5, &[64, 10]),
    ("NT AUTHORITY", "SChannel Authentication", USE_WELL_KNOWN_GROUP, BOTH, 5, &[64, 14]),
    ("NT AUTHORITY", "Digest Authentication", USE_WELL_KNOWN_GROUP, BOTH, 5, &[64, 21]),
    ("NT AUTHORITY", "This Organization Certificate", USE_WELL_KNOWN_GROUP, BOTH, 5, &[65, 1]),
    ("NT SERVICE", "ALL SERVICES", USE_WELL_KNOWN_GROUP, QUALIFIED, 5, &[80, 0]),
    ("NT SERVICE", "TrustedInstaller", USE_WELL_KNOWN_GROUP, QUALIFIED, 5,
        &[80, 956_008_885, 3_418_522_649, 1_831_038_044, 1_853_292_631, 2_271_478_464]),
    ("NT VIRTUAL MACHINE", "Virtual Machines", USE_WELL_KNOWN_GROUP, QUALIFIED, 5, &[83, 0]),
    ("NT AUTHORITY", "USER MODE DRIVERS", USE_WELL_KNOWN_GROUP, BOTH, 5, &[84, 0, 0, 0, 0, 0]),
    ("Window Manager", "Window Manager Group", USE_WELL_KNOWN_GROUP, QUALIFIED, 5, &[90, 0]),
    ("RESTRICTED SERVICES", "RESTRICTED SERVICES", USE_DOMAIN, 0, 5, &[99]),
    ("NT AUTHORITY", "Local account", USE_WELL_KNOWN_GROUP, BOTH, 5, &[113]),
    ("NT AUTHORITY", "Local account and member of Administrators group", USE_WELL_KNOWN_GROUP, BOTH, 5, &[114]),
    ("NT AUTHORITY", "Other Organization", USE_WELL_KNOWN_GROUP, BOTH, 5, &[1000]),
    ("APPLICATION PACKAGE AUTHORITY", "ALL APPLICATION PACKAGES", USE_WELL_KNOWN_GROUP, ALONE, 15, &[2, 1]),
    ("APPLICATION PACKAGE AUTHORITY", "ALL RESTRICTED APPLICATION PACKAGES", USE_WELL_KNOWN_GROUP, ALONE, 15, &[2, 2]),
    ("APPLICATION PACKAGE AUTHORITY", "Your Internet connection", USE_WELL_KNOWN_GROUP, ALONE, 15, &[3, 1]),
    ("APPLICATION PACKAGE AUTHORITY", "Your Internet connection, including incoming connections from the Internet",
        USE_WELL_KNOWN_GROUP, ALONE, 15, &[3, 2]),
    ("APPLICATION PACKAGE AUTHORITY", "Your home or work networks", USE_WELL_KNOWN_GROUP, ALONE, 15, &[3, 3]),
    ("APPLICATION PACKAGE AUTHORITY", "Your pictures library", USE_WELL_KNOWN_GROUP, ALONE, 15, &[3, 4]),
    ("APPLICATION PACKAGE AUTHORITY", "Your videos library", USE_WELL_KNOWN_GROUP, ALONE, 15, &[3, 5]),
    ("APPLICATION PACKAGE AUTHORITY", "Your music library", USE_WELL_KNOWN_GROUP, ALONE, 15, &[3, 6]),
    ("APPLICATION PACKAGE AUTHORITY", "Your documents library", USE_WELL_KNOWN_GROUP, ALONE, 15, &[3, 7]),
    ("APPLICATION PACKAGE AUTHORITY", "Your Windows credentials", USE_WELL_KNOWN_GROUP, ALONE, 15, &[3, 8]),
    ("APPLICATION PACKAGE AUTHORITY", "Software and hardware certificates or a smart card",
        USE_WELL_KNOWN_GROUP, ALONE, 15, &[3, 9]),
    ("APPLICATION PACKAGE AUTHORITY", "Removable storage", USE_WELL_KNOWN_GROUP, ALONE, 15, &[3, 10]),
    ("APPLICATION PACKAGE AUTHORITY", "Your Appointments", USE_WELL_KNOWN_GROUP, ALONE, 15, &[3, 11]),
    ("APPLICATION PACKAGE AUTHORITY", "Your Contacts", USE_WELL_KNOWN_GROUP, ALONE, 15, &[3, 12]),
    ("Mandatory Label", "Untrusted Mandatory Level", USE_LABEL, BOTH, 16, &[0]),
    ("Mandatory Label", "Low Mandatory Level", USE_LABEL, BOTH, 16, &[4096]),
    ("Mandatory Label", "Medium Mandatory Level", USE_LABEL, BOTH, 16, &[8192]),
    ("Mandatory Label", "Medium Plus Mandatory Level", USE_LABEL, BOTH, 16, &[8448]),
    ("Mandatory Label", "High Mandatory Level", USE_LABEL, BOTH, 16, &[12288]),
    ("Mandatory Label", "System Mandatory Level", USE_LABEL, BOTH, 16, &[16384]),
    ("Mandatory Label", "Protected Process Mandatory Level", USE_LABEL, BOTH, 16, &[20480]),
    ("", "Authentication authority asserted identity", USE_WELL_KNOWN_GROUP, ALONE, 18, &[1]),
    ("", "Service asserted identity", USE_WELL_KNOWN_GROUP, ALONE, 18, &[2]),
    ("", "Fresh public key identity", USE_WELL_KNOWN_GROUP, ALONE, 18, &[3]),
    ("", "Key trust identity", USE_WELL_KNOWN_GROUP, ALONE, 18, &[4]),
    ("", "Key property multi-factor authentication", USE_WELL_KNOWN_GROUP, ALONE, 18, &[5]),
    ("", "Key property attestation", USE_WELL_KNOWN_GROUP, ALONE, 18, &[6]),
];

/// An account's names and use.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Account {
    pub domain: &'static str,
    pub name: &'static str,
    pub use_: u8,
}

/// The account of a well-known SID (`sid` its bytes), if the table has it.
pub fn by_sid(s: &[u8]) -> Option<Account> {
    ACCOUNTS.iter().find_map(|&(domain, name, use_, _, authority, subs)| {
        let (b, n) = sid::encode([0, 0, 0, 0, 0, authority], subs);
        (b[..n] == *s).then_some(Account { domain, name, use_ })
    })
}

/// The SID and account of the well-known account `name` (UTF-16 units, no
/// terminator): `name`, `domain\name` or `\name`, ASCII case ignored, as
/// run 50122810967 found them; the empty name is `BUILTIN`'s domain. A
/// space before or after, and a domain alone other than `BUILTIN`, find
/// nothing (observed).
pub fn by_name(name: &[u16]) -> Option<(Sid, Account)> {
    let (domain, account) = match name.iter().position(|&c| c == u16::from(b'\\')) {
        Some(i) => (Some(&name[..i]), &name[i + 1..]),
        None => (None, name),
    };
    let (domain, account) = match (domain, account) {
        // `\name`: no domain given.
        (Some([]), a) => (None, a),
        (None, []) => (None, &[u16::from(b'B'), 0x55, 0x49, 0x4C, 0x54, 0x49, 0x4E][..]),
        da => da,
    };
    ACCOUNTS.iter().find_map(|&(d, n, use_, how, authority, subs)| {
        let ok = match domain {
            None => how & ALONE != 0,
            Some(x) => how & QUALIFIED != 0 && eq(x, d),
        };
        (ok && eq(account, n))
            .then(|| (sid::encode([0, 0, 0, 0, 0, authority], subs), Account { domain: d, name: n, use_ }))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    extern crate std;
    use std::vec::Vec;

    #[test]
    fn sids_and_names_as_run_50122810967_gave_them() {
        let s = |a: u8, subs: &[u32]| {
            let (b, n) = sid::encode([0, 0, 0, 0, 0, a], subs);
            b[..n].to_vec()
        };
        let users = by_sid(&s(5, &[32, 545])).unwrap();
        assert_eq!((users.domain, users.name, users.use_), ("BUILTIN", "Users", USE_ALIAS));
        assert_eq!(by_sid(&s(1, &[0])).unwrap().domain, "");
        assert_eq!(by_sid(&s(5, &[99])).unwrap().use_, USE_DOMAIN);
        assert_eq!(by_sid(&s(16, &[12288])).unwrap().name, "High Mandatory Level");
        assert!(by_sid(&s(5, &[32, 548])).is_none(), "no name on that machine");
        assert!(by_sid(&s(16, &[28672])).is_none());
        let found = |n: &str| by_name(&w(n)).map(|(sid, a)| (sid.0[..sid.1].to_vec(), a.use_));
        assert_eq!(found("users"), Some((s(5, &[32, 545]), USE_ALIAS)));
        assert_eq!(found("builtin\\users"), Some((s(5, &[32, 545]), USE_ALIAS)));
        assert_eq!(found("\\Everyone"), Some((s(1, &[0]), USE_WELL_KNOWN_GROUP)));
        assert_eq!(found(""), Some((s(5, &[32]), USE_DOMAIN)));
        assert_eq!(found("BUILTIN"), Some((s(5, &[32]), USE_DOMAIN)));
        assert_eq!(found("ALL APPLICATION PACKAGES"), Some((s(15, &[2, 1]), USE_WELL_KNOWN_GROUP)));
        assert_eq!(found("NT SERVICE\\TrustedInstaller").map(|x| x.1), Some(USE_WELL_KNOWN_GROUP));
        assert_eq!(found("Mandatory Label\\High Mandatory Level"), Some((s(16, &[12288]), USE_LABEL)));
        for none in [
            "NT AUTHORITY",
            "APPLICATION PACKAGE AUTHORITY\\ALL APPLICATION PACKAGES",
            "TrustedInstaller",
            "S-1-5-32-545",
            "*S-1-5-32-545",
            "Users ",
            " Users",
            "NT AUTHORITY\\",
            "NoSuchUser123",
            "BUILTIN\\NoSuchUser123",
        ] {
            assert_eq!(found(none), None, "{none:?}");
        }
    }

    fn w(s: &str) -> Vec<u16> {
        s.encode_utf16().collect()
    }

    #[test]
    fn names_alone_or_with_their_domain() {
        let everyone = well_known(&w("everyone")).unwrap();
        assert_eq!(&everyone.0[..everyone.1], &[1, 1, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0]);
        let admins = well_known(&w("BUILTIN\\Administrators")).unwrap();
        assert_eq!(admins.1, 16);
        assert_eq!(well_known(&w("Administrators")), Some(admins));
        assert!(well_known(&w("nt authority\\system")).is_some());
        assert!(well_known(&w("BUILTIN\\SYSTEM")).is_none(), "the wrong domain");
        assert!(well_known(&w("\\Everyone")).is_none(), "Everyone has no domain");
        assert!(well_known(&w("SomeoneElse")).is_none());
        assert!(well_known(&w("Everyon")).is_none());
    }
}
