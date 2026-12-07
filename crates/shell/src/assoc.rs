//! `AssocQueryStringW`'s registry walk (D740 item 5): which key under
//! `HKEY_CLASSES_ROOT` an association string names, and which verb a query
//! without one uses.

use crate::text::Text;

/// What `pszAssoc` names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// `.ext`: the class is the key's default value (its ProgID).
    Extension,
    /// `{GUID}`: `CLSID\{GUID}`.
    Clsid,
    /// An executable's name with `ASSOCF_OPEN_BYEXENAME`:
    /// `Applications\name`.
    Executable,
    /// Anything else: a ProgID, the class itself.
    ProgId,
}

pub const ASSOCF_OPEN_BYEXENAME: u32 = 0x2;
pub const ASSOCF_NOTRUNCATE: u32 = 0x20;
pub const ASSOCSTR_COMMAND: u32 = 1;
/// `HRESULT_FROM_WIN32(ERROR_NO_ASSOCIATION)`.
pub const NO_ASSOCIATION: u32 = 0x8007_0483;

/// The kind of `assoc` (doc: the four forms of `pszAssoc`).
pub fn kind(assoc: &(impl Text + ?Sized), flags: u32) -> Kind {
    if flags & ASSOCF_OPEN_BYEXENAME != 0 {
        Kind::Executable
    } else if assoc.at(0) == u16::from(b'.') {
        Kind::Extension
    } else if assoc.at(0) == u16::from(b'{') {
        Kind::Clsid
    } else {
        Kind::ProgId
    }
}

/// The first verb of a `shell` key's default value, a comma-separated
/// list (inferred): its length in units.
pub fn first_verb(list: &[u16]) -> usize {
    list.iter().position(|&c| c == u16::from(b',') || c == u16::from(b' ')).unwrap_or(list.len())
}

#[cfg(test)]
mod tests {
    use super::*;
    extern crate std;
    use std::vec::Vec;

    #[test]
    fn kinds_and_verbs() {
        let w = |s: &str| s.encode_utf16().collect::<Vec<u16>>();
        assert_eq!(kind(&w(".txt")[..], 0), Kind::Extension);
        assert_eq!(kind(&w("{00000000-0000-0000-0000-000000000000}")[..], 0), Kind::Clsid);
        assert_eq!(kind(&w("txtfile")[..], 0), Kind::ProgId);
        assert_eq!(kind(&w("notepad.exe")[..], ASSOCF_OPEN_BYEXENAME), Kind::Executable);
        assert_eq!(first_verb(&w("edit,open")), 4);
        assert_eq!(first_verb(&w("open")), 4);
    }
}
