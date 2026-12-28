//! shlwapi's user-specific registry keys (`SHReg*US*`, M11, D1324): the
//! `HUSKEY` block that kernelbase's and shlwapi's functions share, and which
//! of `HKEY_CURRENT_USER` and `HKEY_LOCAL_MACHINE` their flags name.

use nt_types::{Ptr, SPtr};

use crate::text::{Text, upper};

pub const HKEY_CURRENT_USER: u64 = 0xFFFF_FFFF_8000_0001;
pub const HKEY_LOCAL_MACHINE: u64 = 0xFFFF_FFFF_8000_0002;

/// What an `HUSKEY` points to. Windows does not document its own.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct UsKey {
    /// [`UsKey::MAGIC`], for telling a stale or foreign handle.
    pub magic: u32,
    /// The key under each root, 0 when it is not there.
    pub user: SPtr,
    pub machine: SPtr,
    /// The path below the roots, in UTF-16 with a terminator. A write makes
    /// the key that is not there from it.
    pub path: Ptr,
}

impl UsKey {
    pub const MAGIC: u32 = 0x4B53_5548;
}

/// `SHREGSET_*`.
pub mod set {
    pub const HKCU: u32 = 1;
    pub const FORCE_HKCU: u32 = 2;
    pub const HKLM: u32 = 4;
    pub const FORCE_HKLM: u32 = 8;
}

/// The roots that `SHREGSET_*` flags write to, and whether a value that exists
/// is overwritten there. `None` for no root.
pub fn writes(flags: u32) -> Option<[Option<(u64, bool)>; 2]> {
    let one = |root, soft: u32, force: u32| (flags & (soft | force) != 0).then_some((root, flags & force != 0));
    let roots =
        [one(HKEY_CURRENT_USER, set::HKCU, set::FORCE_HKCU), one(HKEY_LOCAL_MACHINE, set::HKLM, set::FORCE_HKLM)];
    roots.iter().any(Option::is_some).then_some(roots)
}

/// A root by `SHREGDEL_*` or `SHREGENUM_*`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Roots {
    /// The user's, or the machine's when the item is not there.
    Either,
    User,
    Machine,
    Both,
}

pub fn roots(flags: u32) -> Option<Roots> {
    match flags {
        0 => Some(Roots::Either),
        0x01 => Some(Roots::User),
        0x10 => Some(Roots::Machine),
        0x11 => Some(Roots::Both),
        _ => None,
    }
}

/// The key a `SHREGENUM_*` function reads: the user's when it is there, else
/// the machine's (that "not found" is about the key is inferred).
/// `SHREGENUM_BOTH` is "not used" (Learn).
pub fn reads(flags: u32, user: u64, machine: u64) -> Option<u64> {
    match roots(flags)? {
        Roots::Either => Some(if user != 0 { user } else { machine }),
        Roots::User => Some(user),
        Roots::Machine => Some(machine),
        Roots::Both => None,
    }
}

/// Delete an item by `SHREGDEL_*`: `user` and `machine` delete it below one root and answer the
/// error. `None` for flags without a root. Windows takes the bits, not the four values: the
/// machine's is deleted for its bit, and for the others when the user's could not be; the last
/// that was tried answers (run 52349965858, D1467).
pub fn delete(flags: u32, user: impl FnOnce() -> u32, machine: impl FnOnce() -> u32) -> Option<u32> {
    let user = (flags == 0 || flags & 0x01 != 0).then(user);
    match user {
        Some(0) if flags & 0x10 == 0 => Some(0),
        None if flags & 0x10 == 0 => None,
        _ => Some(machine()),
    }
}

/// The truth of a registry string: "yes", "true" and a number that is not 0,
/// or "no", "false" and 0 (inferred; Learn only says "a Boolean value").
pub fn truth(t: &(impl Text + ?Sized)) -> Option<bool> {
    let is = |s: &str| t.len() == s.len() && s.bytes().enumerate().all(|(i, b)| upper(t.at(i)) == u16::from(b));
    if is("YES") || is("TRUE") {
        return Some(true);
    }
    if is("NO") || is("FALSE") {
        return Some(false);
    }
    let n = t.len();
    let digits = n > 0 && (0..n).all(|i| (0x30..0x3A).contains(&t.at(i)));
    digits.then(|| (0..n).any(|i| t.at(i) != 0x30))
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;
    use std::vec::Vec;

    #[test]
    fn flags() {
        assert_eq!(writes(6), Some([Some((HKEY_CURRENT_USER, true)), Some((HKEY_LOCAL_MACHINE, false))]));
        assert_eq!(writes(1), Some([Some((HKEY_CURRENT_USER, false)), None]));
        assert_eq!(writes(8), Some([None, Some((HKEY_LOCAL_MACHINE, true))]));
        assert_eq!(writes(0), None);
        assert_eq!(roots(0x11), Some(Roots::Both));
        assert_eq!(roots(2), None);
        assert_eq!(reads(0, 5, 6), Some(5));
        assert_eq!(reads(0, 0, 6), Some(6));
        assert_eq!(reads(1, 0, 6), Some(0));
        assert_eq!(reads(0x10, 5, 0), Some(0));
        assert_eq!(reads(0x11, 5, 6), None);
    }

    #[test]
    fn truths() {
        let t = |s: &str| truth(&s.encode_utf16().collect::<Vec<_>>()[..]);
        assert_eq!([t("Yes"), t("true"), t("1"), t("010")], [Some(true); 4]);
        assert_eq!([t("no"), t("FALSE"), t("0")], [Some(false); 3]);
        assert_eq!([t(""), t("maybe"), t("-1")], [None; 3]);
    }
}
