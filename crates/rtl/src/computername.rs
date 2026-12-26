//! The names a program may give the computer (`SetComputerName` ...), and
//! where the registry keeps them (D1305).
//!
//! The rules are Learn's (`SetComputerName`, `SetComputerNameEx`, "Computer
//! Names"); what it leaves open is marked *(inferred)*.

/// `MAX_COMPUTERNAME_LENGTH`.
pub const NETBIOS: usize = 15;
/// The longest label and name of the DNS (RFC 1035).
pub const LABEL: usize = 63;
pub const DNS: usize = 255;

/// The registry keys, below `CurrentControlSet`: the names of the next start,
/// the names of this one (a volatile key, as on Windows), and the DNS' values.
pub const NEXT: &str = r"Control\ComputerName\ComputerName";
pub const ACTIVE: &str = r"Control\ComputerName\ActiveComputerName";
pub const TCPIP: &str = r"Services\Tcpip\Parameters";
pub const ALTERNATES: &str = r"Services\Dnscache\Parameters";

const DOT: u16 = b'.' as u16;
const SPACE: u16 = b' ' as u16;

/// `SetComputerName`: one to 15 letters, digits and symbols of Learn's
/// standard set. That only ASCII letters are in it is *(inferred)*.
pub fn standard(name: &[u16]) -> bool {
    let known = |&c: &u16| u8::try_from(c).is_ok_and(|c| c.is_ascii_alphanumeric() || b"!@#$%^&')(.-_{}~".contains(&c));
    (1..=NETBIOS).contains(&name.len()) && name.iter().all(known)
}

/// `SetComputerNameEx`: no control character, no space at either end and
/// none of the characters it lists. An empty name is none *(inferred)*.
fn plain(name: &[u16]) -> bool {
    let bad = |&c: &u16| c < 0x20 || c == 0x7F || u8::try_from(c).is_ok_and(|c| b"\"/\\[]:|<>+=;,?".contains(&c));
    !name.is_empty() && name.first() != Some(&SPACE) && name.last() != Some(&SPACE) && !name.iter().any(bad)
}

/// A name for `ComputerNamePhysicalNetBIOS`.
pub fn netbios(name: &[u16]) -> bool {
    plain(name) && name.len() <= NETBIOS
}

/// A name for `ComputerNamePhysicalDnsHostname`: one label, as "it cannot set
/// a fully qualified DNS name in one call".
pub fn host(name: &[u16]) -> bool {
    plain(name) && name.len() <= LABEL && !name.contains(&DOT)
}

/// Labels with a period between each two.
pub fn full(name: &[u16]) -> bool {
    name.len() <= DNS && name.split(|&c| c == DOT).all(host)
}

/// A name for `ComputerNamePhysicalDnsDomain`: a DNS name, or an empty one,
/// which takes the suffix away *(inferred)*.
pub fn domain(name: &[u16]) -> bool {
    name.is_empty() || full(name)
}

/// A full name's host and domain.
pub fn split(full: &[u16]) -> (&[u16], &[u16]) {
    match full.iter().position(|&c| c == DOT) {
        Some(i) => (&full[..i], &full[i + 1..]),
        None => (full, &[]),
    }
}

/// Are two DNS names the same: the case of ASCII letters plays no part.
pub fn same(a: &[u16], b: &[u16]) -> bool {
    let fold = |c: u16| u8::try_from(c).map_or(c, |c| c.to_ascii_lowercase().into());
    a.len() == b.len() && a.iter().zip(b).all(|(&a, &b)| fold(a) == fold(b))
}

/// The strings of a `REG_MULTI_SZ` value, whatever its end looks like.
pub fn strings(value: &[u16]) -> impl Iterator<Item = &[u16]> {
    value.split(|&c| c == 0).filter(|s| !s.is_empty())
}

#[cfg(test)]
mod tests {
    extern crate std;
    use std::vec::Vec;

    use super::*;

    fn w(s: &str) -> Vec<u16> {
        s.encode_utf16().collect()
    }

    #[test]
    fn names_of_each_kind() {
        for (name, is_standard, is_netbios, is_host, is_full) in [
            ("LATHE", true, true, true, true),
            ("a-15-char-name1", true, true, true, true),
            ("a-16-char-name12", false, false, true, true),
            ("!@#$%^&')(.-_{}", true, true, false, true),
            ("lathe.shop", true, true, false, true),
            ("two words", false, true, true, true),
            ("é", false, true, true, true),
            (" a", false, false, false, false),
            ("a ", false, false, false, false),
            ("", false, false, false, false),
            ("a\tb", false, false, false, false),
            ("a*b", false, true, true, true),
            ("a..b", true, true, false, false),
            (".a", true, true, false, false),
            ("a.", true, true, false, false),
        ] {
            let n = w(name);
            let got = (standard(&n), netbios(&n), host(&n), full(&n));
            assert_eq!(got, (is_standard, is_netbios, is_host, is_full), "{name:?}");
        }
        for c in "\"/\\[]:|<>+=;,?".encode_utf16() {
            let n = [b'a'.into(), c, b'b'.into()];
            assert!(!standard(&n) && !netbios(&n) && !host(&n) && !full(&n), "{c}");
        }
    }

    #[test]
    fn lengths() {
        let long = |n: usize| std::vec![u16::from(b'x'); n];
        assert!(host(&long(LABEL)) && !host(&long(LABEL + 1)));
        assert!(full(&long(LABEL)) && !full(&long(LABEL + 1)));
        let mut name = [long(LABEL), long(LABEL), long(LABEL), long(LABEL)].join(&DOT);
        assert_eq!(name.len(), DNS);
        assert!(full(&name) && domain(&name));
        name.push(b'x'.into());
        assert!(!domain(&name));
        assert!(domain(&[]) && !full(&[]));
    }

    #[test]
    fn parts_and_lists() {
        assert_eq!(split(&w("lathe.shop.test")), (&w("lathe")[..], &w("shop.test")[..]));
        assert_eq!(split(&w("lathe")), (&w("lathe")[..], &[][..]));
        assert!(same(&w("Lathe.Shop"), &w("lathe.sHOP")) && !same(&w("lathe"), &w("lathes")));
        assert!(!same(&w("É"), &w("é")));
        let list = |s: &str| strings(&w(s)).map(<[u16]>::to_vec).collect::<Vec<_>>();
        for s in ["a\0bc\0\0", "a\0bc\0", "a\0bc", "\0a\0\0bc"] {
            assert_eq!(list(s), [w("a"), w("bc")], "{s:?}");
        }
        assert!(list("\0\0").is_empty() && list("").is_empty());
    }
}
