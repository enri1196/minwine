//! The rules of the LSA's policy database (M11, D1308): the access rights of
//! its objects, the account rights by name, and the references to domains
//! that the lookups share. The numbers are `ntsecapi.h`'s and `ntlsa.h`'s.

use crate::privilege;
use crate::secdesc::Mapping;
use crate::sid;

pub const VIEW_LOCAL_INFORMATION: u32 = 0x1;
pub const VIEW_AUDIT_INFORMATION: u32 = 0x2;
pub const GET_PRIVATE_INFORMATION: u32 = 0x4;
pub const TRUST_ADMIN: u32 = 0x8;
pub const CREATE_ACCOUNT: u32 = 0x10;
pub const CREATE_SECRET: u32 = 0x20;
pub const SET_AUDIT_REQUIREMENTS: u32 = 0x100;
pub const AUDIT_LOG_ADMIN: u32 = 0x200;
pub const SERVER_ADMIN: u32 = 0x400;
pub const LOOKUP_NAMES: u32 = 0x800;
pub const ACCOUNT_VIEW: u32 = 0x1;
pub const ACCOUNT_ADJUST_PRIVILEGES: u32 = 0x2;
pub const ACCOUNT_ADJUST_SYSTEM_ACCESS: u32 = 0x8;

/// `POLICY_READ`, `_WRITE`, `_EXECUTE`, `_ALL_ACCESS`.
pub const POLICY_MAPPING: Mapping = Mapping { read: 0x2_0006, write: 0x2_07F8, execute: 0x2_0801, all: 0xF_0FFF };
/// `ACCOUNT_READ`, `_WRITE`, `_EXECUTE`, `_ALL_ACCESS`.
pub const ACCOUNT_MAPPING: Mapping = Mapping { read: 0x2_0001, write: 0x2_000E, execute: 0x2_0000, all: 0xF_000F };

/// The account rights that are no privileges (Learn's "Account Rights
/// Constants"), and the `SECURITY_ACCESS_*` bit of each.
pub const LOGON_RIGHTS: [(&str, u32); 10] = [
    ("SeInteractiveLogonRight", 0x1),
    ("SeNetworkLogonRight", 0x2),
    ("SeBatchLogonRight", 0x4),
    ("SeServiceLogonRight", 0x10),
    ("SeDenyInteractiveLogonRight", 0x40),
    ("SeDenyNetworkLogonRight", 0x80),
    ("SeDenyBatchLogonRight", 0x100),
    ("SeDenyServiceLogonRight", 0x200),
    ("SeRemoteInteractiveLogonRight", 0x400),
    ("SeDenyRemoteInteractiveLogonRight", 0x800),
];
/// `SECURITY_ACCESS_PROXY_LOGON`, which no right names.
const PROXY_LOGON: u32 = 0x20;

/// The bits `LsaSetSystemAccessAccount` takes.
pub fn valid_system_access(bits: u32) -> bool {
    bits & !LOGON_RIGHTS.iter().fold(PROXY_LOGON, |all, r| all | r.1) == 0
}

/// What an account holds.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rights {
    /// Bit `n`: the privilege whose LUID is `n`.
    pub privileges: u64,
    /// `SECURITY_ACCESS_*`.
    pub access: u32,
}

impl Rights {
    /// The right named `name` (ASCII case ignored), if there is one.
    pub fn named(name: &[u16]) -> Option<Rights> {
        if let Some(luid) = privilege::lookup(name.iter().copied()) {
            return Some(Rights { privileges: 1 << luid, access: 0 });
        }
        let fold = |u: u16| u8::try_from(u).map_or(0, |b| b.to_ascii_lowercase());
        let same =
            |s: &str| s.len() == name.len() && s.bytes().zip(name).all(|(b, &u)| b.to_ascii_lowercase() == fold(u));
        LOGON_RIGHTS.iter().find(|r| same(r.0)).map(|r| Rights { privileges: 0, access: r.1 })
    }

    /// The privilege of a LUID that is one.
    pub fn luid(low: u32, high: u32) -> Option<Rights> {
        privilege::name(low, high as i32).map(|_| Rights { privileges: 1 << low, access: 0 })
    }

    pub fn union(self, o: Rights) -> Rights {
        Rights { privileges: self.privileges | o.privileges, access: self.access | o.access }
    }

    pub fn without(self, o: Rights) -> Rights {
        Rights { privileges: self.privileges & !o.privileges, access: self.access & !o.access }
    }

    pub fn has(self, o: Rights) -> bool {
        o.without(self).is_empty()
    }

    pub fn is_empty(self) -> bool {
        self == Rights::default()
    }

    /// The LUIDs of the privileges held.
    pub fn luids(self) -> impl Iterator<Item = u32> {
        privilege::PRIVILEGES.iter().map(|p| p.1).filter(move |&l| self.privileges >> l & 1 != 0)
    }

    /// The names of the rights held.
    pub fn names(self) -> impl Iterator<Item = &'static str> {
        let privileges = self.luids().filter_map(|l| privilege::name(l, 0));
        privileges.chain(LOGON_RIGHTS.iter().filter(move |r| self.access & r.1 != 0).map(|r| r.0))
    }

    /// As stored: the privileges' 8 bytes and the access's 4.
    pub fn to_bytes(self) -> [u8; 12] {
        let mut b = [0; 12];
        let stored = self.privileges.to_le_bytes().into_iter().chain(self.access.to_le_bytes());
        b.iter_mut().zip(stored).for_each(|(b, v)| *b = v);
        b
    }

    /// Bits that name nothing are dropped.
    pub fn from_bytes(b: &[u8]) -> Option<Rights> {
        let (p, a) = b.split_first_chunk::<8>()?;
        let all = privilege::PRIVILEGES.iter().fold(0, |all, p| all | 1 << p.1);
        let access = u32::from_le_bytes(*a.first_chunk()?);
        Some(Rights {
            privileges: u64::from_le_bytes(*p) & all,
            access: if valid_system_access(access) { access } else { 0 },
        })
    }
}

/// A SID without its last sub-authority, and that one (`RelativeId`): the
/// domain an account is in. A SID of a domain is its own.
pub fn domain_of(s: &[u8], is_domain: bool) -> Option<(crate::sidstr::Sid, u32)> {
    let (authority, subs, n) = sid::decode(s)?;
    let last = n.checked_sub(1)?;
    if is_domain {
        // No relative id (inferred: all bits set).
        return Some((sid::encode(authority, &subs[..n]), u32::MAX));
    }
    Some((sid::encode(authority, &subs[..last]), subs[last]))
}

/// The class of private data a key names (Learn's "Private Data Object" and
/// `LsaStorePrivateData`): `false` for machine objects, which only the
/// operating system reads.
pub fn private_data_is_ours(key: &[u16]) -> bool {
    let starts = |p: &str| {
        key.len() >= p.len()
            && p.bytes().zip(key).all(|(b, &u)| u8::try_from(u).is_ok_and(|u| u.eq_ignore_ascii_case(&b)))
    };
    !["M$", "NL$", "_SC_"].iter().any(|p| starts(p))
}

/// An enumeration in parts: from `start`, as many of the entries' `sizes`
/// as `preferred` bytes hold, but at least one. The end's index.
pub fn page(sizes: impl Iterator<Item = usize>, start: usize, preferred: usize) -> usize {
    let mut used = 0usize;
    let mut end = start;
    for s in sizes.skip(start) {
        used = used.saturating_add(s);
        if end != start && used > preferred {
            break;
        }
        end += 1;
    }
    end
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;
    use std::vec::Vec;

    fn u(s: &str) -> Vec<u16> {
        s.encode_utf16().collect()
    }

    #[test]
    fn rights_by_name() {
        let debug = Rights::named(&u("sedebugPrivilege")).unwrap();
        assert_eq!(debug, Rights { privileges: 1 << 20, access: 0 });
        let batch = Rights::named(&u("SeBatchLogonRight")).unwrap();
        assert_eq!(batch, Rights { privileges: 0, access: 4 });
        for bad in ["", "SeDebug", "SeBatchLogonRightX", "SeProxyLogonRight"] {
            assert_eq!(Rights::named(&u(bad)), None, "{bad}");
        }
        let both = debug.union(batch);
        assert_eq!(both.names().collect::<Vec<_>>(), ["SeDebugPrivilege", "SeBatchLogonRight"]);
        assert!(both.has(debug) && both.has(batch) && !debug.has(both));
        assert!(both.without(debug).without(batch).is_empty());
        assert_eq!(both.luids().collect::<Vec<_>>(), [20]);
        assert_eq!(Rights::luid(20, 0), Some(debug));
        assert!(Rights::luid(20, 1).is_none() && Rights::luid(0, 0).is_none() && Rights::luid(64, 0).is_none());
    }

    #[test]
    fn stored_rights() {
        let r = Rights { privileges: 1 << 36 | 1 << 2, access: 0xFC1 };
        assert_eq!(Rights::from_bytes(&r.to_bytes()), Some(r));
        assert_eq!(Rights::from_bytes(&[0xFF; 12]).unwrap().luids().count(), 35, "no LUID that is no privilege");
        assert_eq!(Rights::from_bytes(&[0xFF; 12]).unwrap().access, 0);
        assert_eq!(Rights::from_bytes(&[0; 11]), None);
    }

    #[test]
    fn system_access() {
        assert!(valid_system_access(0) && valid_system_access(0xFF7) && !valid_system_access(8));
        assert!(!valid_system_access(0x1000));
    }

    #[test]
    fn domains() {
        let (users, n) = sid::encode([0, 0, 0, 0, 0, 5], &[32, 545]);
        let (d, rid) = domain_of(&users[..n], false).unwrap();
        assert_eq!((d, rid), (sid::encode([0, 0, 0, 0, 0, 5], &[32]), 545));
        let (d, rid) = domain_of(&d.0[..d.1], true).unwrap();
        assert_eq!((d, rid), (sid::encode([0, 0, 0, 0, 0, 5], &[32]), u32::MAX));
        assert!(domain_of(&[1, 0, 0, 0, 0, 0, 0, 5], false).is_none());
        assert!(domain_of(&users[..5], false).is_none());
    }

    #[test]
    fn private_data() {
        assert!(private_data_is_ours(&u("L$mine")) && private_data_is_ours(&u("DefaultPassword")));
        for os in ["M$x", "m$x", "NL$KM", "_SC_Spooler", "_sc_x"] {
            assert!(!private_data_is_ours(&u(os)), "{os}");
        }
        assert!(private_data_is_ours(&u("M")) && private_data_is_ours(&[]));
    }

    #[test]
    fn pages() {
        let sizes = [10usize, 10, 10];
        let p = |start, preferred| page(sizes.iter().copied(), start, preferred);
        assert_eq!((p(0, 25), p(2, 25), p(3, 25)), (2, 3, 3));
        assert_eq!((p(0, 0), p(1, 5), p(0, usize::MAX)), (1, 2, 3));
        assert_eq!(p(9, 5), 9);
    }
}
