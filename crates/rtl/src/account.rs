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

#[cfg(test)]
mod tests {
    use super::*;

    extern crate std;
    use std::vec::Vec;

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
