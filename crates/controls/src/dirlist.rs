//! The directory lists of list boxes and combo boxes (D1314): which files a
//! set of DDL_* flags lists, how DlgDirList's path is split, and how an entry
//! of the list goes back to a name. Learn's pages of DlgDirList, LB_DIR and
//! DlgDirSelectEx, but for what is marked as inferred.

use core::ops::Range;

pub const DDL_READONLY: u32 = 0x1;
pub const DDL_HIDDEN: u32 = 0x2;
pub const DDL_SYSTEM: u32 = 0x4;
pub const DDL_DIRECTORY: u32 = 0x10;
pub const DDL_ARCHIVE: u32 = 0x20;
pub const DDL_POSTMSGS: u32 = 0x2000;
pub const DDL_DRIVES: u32 = 0x4000;
pub const DDL_EXCLUSIVE: u32 = 0x8000;

/// The flags that are FILE_ATTRIBUTE_* values.
const ATTRIBUTES: u32 = DDL_READONLY | DDL_HIDDEN | DDL_SYSTEM | DDL_DIRECTORY | DDL_ARCHIVE;

/// Is a file or directory with `attributes` in the list for `flags`? One that
/// is hidden, a system file or a directory has to be asked for; others are
/// listed unless DDL_EXCLUSIVE asks for "only files with the specified
/// attributes". Neither the archive attribute, which most files have, nor the
/// read-only one keeps a file out without DDL_EXCLUSIVE, although Learn has
/// DDL_READWRITE list "read/write files with no additional attributes" (native
/// run r2, D1419). DDL_DRIVES alone lists drives alone, with DDL_EXCLUSIVE and
/// without it (the same run).
pub fn listed(attributes: u32, flags: u32) -> bool {
    let has = attributes & ATTRIBUTES;
    let asked = flags & ATTRIBUTES;
    let special = has & !DDL_ARCHIVE;
    let exclusive = flags & DDL_EXCLUSIVE != 0;
    let free = if exclusive { 0 } else { DDL_READONLY };
    if special & !(asked | free) != 0 || (asked == 0 && flags & DDL_DRIVES != 0) {
        return false;
    }
    !exclusive || (asked == 0 && special == 0) || has & asked != 0
}

/// Where the file name of `path` starts, when it has a wildcard; `None` when
/// the whole of it names a directory.
pub fn filter_at(path: &[u16]) -> Option<usize> {
    let separator = |u: &u16| b"\\/:".map(u16::from).contains(u);
    let name = path.iter().rposition(separator).map_or(0, |i| i + 1);
    path[name..].iter().any(|u| b"*?".map(u16::from).contains(u)).then_some(name)
}

/// The name in an entry's text, and what goes after it to make the start of a
/// path of it: `[-c-]` is the drive `c:`, `[name]` the directory `name\`,
/// anything else a file. Learn has the brackets and hyphens removed "so that
/// the name is ready to be inserted into a new path"; the colon and the
/// backslash are inferred from that.
pub fn name(entry: &[u16]) -> (Range<usize>, Option<char>) {
    let [first, inner @ .., last] = entry else { return (0..entry.len(), None) };
    if (*first, *last) != (u16::from(b'['), u16::from(b']')) || inner.is_empty() {
        return (0..entry.len(), None);
    }
    let hyphen = u16::from(b'-');
    match inner {
        [a, _, b] if *a == hyphen && *b == hyphen => (2..3, Some(':')),
        _ => (1..entry.len() - 1, Some('\\')),
    }
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;
    use std::string::String;
    use std::vec::Vec;

    const FILE: u32 = DDL_ARCHIVE;

    #[test]
    fn plain_files_are_listed_by_default_and_others_when_asked_for() {
        assert!(listed(0x80, 0) && listed(FILE, 0) && listed(FILE, DDL_DIRECTORY));
        // Read-only ones too (native run r2, D1419).
        assert!(listed(DDL_READONLY | FILE, 0) && listed(DDL_READONLY, DDL_DIRECTORY));
        for a in [DDL_HIDDEN, DDL_SYSTEM, DDL_DIRECTORY] {
            assert!(!listed(a, 0));
            assert!(!listed(a | FILE, DDL_ARCHIVE));
            assert!(listed(a, a) && listed(a | FILE, a));
        }
        assert!(!listed(DDL_HIDDEN | DDL_SYSTEM, DDL_HIDDEN));
        assert!(listed(DDL_HIDDEN | DDL_DIRECTORY, DDL_HIDDEN | DDL_DIRECTORY));
    }

    #[test]
    fn exclusive_lists_only_what_has_an_attribute_asked_for() {
        let only = |a| a | DDL_EXCLUSIVE;
        assert!(listed(DDL_DIRECTORY, only(DDL_DIRECTORY)));
        assert!(!listed(FILE, only(DDL_DIRECTORY)));
        assert!(!listed(0, only(DDL_READONLY)));
        assert!(listed(FILE, only(DDL_ARCHIVE)) && !listed(0x80, only(DDL_ARCHIVE)));
        // DDL_READWRITE is 0: the plain files.
        assert!(listed(FILE, only(0)) && !listed(DDL_READONLY, only(0)));
        assert!(!listed(FILE, only(DDL_DRIVES)));
    }

    #[test]
    fn drives_alone_are_listed_without_files() {
        // Native run r2, D1419.
        assert!(!listed(FILE, DDL_DRIVES) && !listed(DDL_READONLY, DDL_DRIVES));
        assert!(listed(FILE, DDL_DRIVES | DDL_DIRECTORY) && listed(DDL_DIRECTORY, DDL_DRIVES | DDL_DIRECTORY));
    }

    fn units(s: &str) -> Vec<u16> {
        s.encode_utf16().collect()
    }

    #[test]
    fn a_name_with_a_wildcard_is_the_filter() {
        let at = |s| filter_at(&units(s));
        assert_eq!(at("*.txt"), Some(0));
        assert_eq!(at(r"C:\a\b?.c"), Some(5));
        assert_eq!(at("c:*"), Some(2));
        assert_eq!(at("a/*"), Some(2));
        for s in ["", r"C:\a", r"C:\", "c:", r"a*\b"] {
            assert_eq!(at(s), None, "{s}");
        }
    }

    #[test]
    fn entries_give_their_names_back() {
        let of = |s: &str| {
            let u = units(s);
            let (r, end) = name(&u);
            (String::from_utf16_lossy(&u[r]), end)
        };
        assert_eq!(of("[-c-]"), ("c".into(), Some(':')));
        assert_eq!(of("[sub dir]"), ("sub dir".into(), Some('\\')));
        assert_eq!(of("[..]"), ("..".into(), Some('\\')));
        assert_eq!(of("[--]"), ("--".into(), Some('\\')));
        for s in ["", "[", "]", "[]", "a.txt", "[a", "a]"] {
            assert_eq!(of(s), (s.into(), None), "{s}");
        }
    }
}
