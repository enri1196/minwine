//! Paths as text (D1167): the length without the last element, an NT path's
//! DOS form, the system directory of a machine. phnt has the functions and
//! what they are for; what it leaves open is inferred and said so.

const BACKSLASH: u16 = b'\\' as u16;

fn separates(u: u16) -> bool {
    u == BACKSLASH || u == b'/' as u16
}

/// `RtlGetLengthWithoutTrailingPathSeperators`: both slashes are taken away,
/// a root's too (phnt).
pub fn without_trailing_separators(path: &[u16]) -> usize {
    path.iter().rposition(|&u| !separates(u)).map_or(0, |i| i + 1)
}

/// `RtlGetLengthWithoutLastFullDosOrNtPathElement`: up to and with the
/// separator before the last element; 0 when nothing but a root or one
/// element is there *(inferred)*.
pub fn without_last_element(path: &[u16]) -> usize {
    let end = without_trailing_separators(path);
    if end <= root(path) {
        return 0;
    }
    path[..end].iter().rposition(|&u| separates(u)).map_or(0, |i| i + 1).max(root(path))
}

fn starts_with(path: &[u16], prefix: &str) -> bool {
    path.len() >= prefix.len()
        && path
            .iter()
            .zip(prefix.bytes())
            .all(|(&u, b)| u == u16::from(b) || u8::try_from(u).is_ok_and(|u| u.eq_ignore_ascii_case(&b)))
}

/// The length of the part no element can be taken from: `\??\`, `\\?\`, a
/// drive, or a share's `\\server\share`, each with its separator.
fn root(path: &[u16]) -> usize {
    let after = |from: usize, elements: usize| {
        let ends = path[from..].iter().enumerate().filter(|&(_, &u)| separates(u)).map(|(i, _)| from + i + 1);
        ends.take(elements).last().filter(|_| path[from..].iter().filter(|&&u| separates(u)).count() >= elements)
    };
    let drive = |from: usize| match path[from..] {
        [_, c, ..] if c == u16::from(b':') => Some((from + 3).min(path.len())),
        _ => None,
    };
    let share = |from: usize| after(from, 2).unwrap_or(path.len());
    for prefix in [r"\??\", r"\\?\"] {
        if starts_with(path, prefix) {
            if starts_with(&path[4..], r"UNC\") {
                return share(8);
            }
            return drive(4).unwrap_or(4);
        }
    }
    if starts_with(path, r"\\") { share(2) } else { drive(0).unwrap_or(0) }
}

/// The DOS form of an NT path, `RtlNtPathNameToDosPathName`'s: `\??\C:\x` is
/// `C:\x`, `\??\UNC\server\share` is `\\server\share`; `None` for a path that
/// has none, which stays as it is *(inferred)*. A `\` goes before the slice
/// when the flag says so.
pub fn dos_form(path: &[u16]) -> Option<(bool, &[u16])> {
    if !starts_with(path, r"\??\") {
        return None;
    }
    let rest = &path[4..];
    if starts_with(rest, r"UNC\") {
        return Some((true, &rest[3..]));
    }
    let drive = matches!(rest, [_, c] if *c == u16::from(b':'))
        || matches!(rest, [_, c, s, ..] if *c == u16::from(b':') && *s == BACKSLASH);
    drive.then_some((false, rest))
}

/// `IMAGE_FILE_MACHINE_*`.
pub mod machine {
    pub const TARGET_HOST: u16 = 1;
    pub const I386: u16 = 0x14C;
    pub const AMD64: u16 = 0x8664;
}

/// The system directory's name for the programs of `machine`.
fn system_directory(machine: u16) -> Option<&'static str> {
    match machine {
        machine::TARGET_HOST | machine::AMD64 => Some("System32"),
        machine::I386 => Some("SysWOW64"),
        _ => None,
    }
}

/// `RtlReplaceSystemDirectoryInPath`: in `path`, `machine`'s system directory
/// of the Windows directory `windows` becomes `target`'s, whose name has the
/// same length; `separator` asks for a `\` after it *(inferred: phnt has the
/// arguments and the result, a length)*. Whether it did.
pub fn replace_system_directory(path: &mut [u16], windows: &[u16], machine: u16, target: u16, separator: bool) -> bool {
    let (Some(from), Some(to)) = (system_directory(machine), system_directory(target)) else { return false };
    let same = |a: &[u16], b: &[u16]| a.iter().zip(b).all(|(&a, &b)| crate::case::upcase(a) == crate::case::upcase(b));
    let at = windows.len() + 1;
    let end = at + from.len();
    if path.len() < end || !same(windows, path) || !separates(path[at - 1]) || !starts_with(&path[at..], from) {
        return false;
    }
    match path.get(end) {
        Some(&u) if separates(u) => {}
        None if !separator => {}
        _ => return false,
    }
    for (o, b) in path[at..end].iter_mut().zip(to.bytes()) {
        *o = b.into();
    }
    true
}

#[cfg(test)]
mod tests {
    extern crate std;
    use std::string::String;
    use std::vec::Vec;

    use super::*;

    fn w(s: &str) -> Vec<u16> {
        s.encode_utf16().collect()
    }

    #[test]
    fn trailing_separators_go_both_kinds_and_a_roots() {
        for (path, n) in [(r"C:\a\", 4), (r"C:\a\/\", 4), ("C:/", 2), (r"\\", 0), ("", 0), ("a", 1)] {
            assert_eq!(without_trailing_separators(&w(path)), n, "{path}");
        }
    }

    #[test]
    fn the_last_element_goes_and_a_root_stays() {
        for (path, left) in [
            (r"C:\dir\file.txt", r"C:\dir\"),
            (r"C:\dir\sub\", r"C:\dir\"),
            (r"C:\file", r"C:\"),
            (r"C:\", ""),
            ("C:", ""),
            (r"dir\file", r"dir\"),
            ("file", ""),
            ("", ""),
            (r"\??\C:\dir\file", r"\??\C:\dir\"),
            (r"\??\C:\file", r"\??\C:\"),
            (r"\??\C:\", ""),
            (r"\\server\share\dir", r"\\server\share\"),
            (r"\\server\share\", ""),
            (r"\\server\share", ""),
            (r"\??\UNC\server\share\dir\x", r"\??\UNC\server\share\dir\"),
            (r"\??\UNC\server\share\dir", r"\??\UNC\server\share\"),
            (r"\Device\Disk\x", r"\Device\Disk\"),
        ] {
            let p = w(path);
            assert_eq!(String::from_utf16_lossy(&p[..without_last_element(&p)]), left, "{path}");
        }
    }

    #[test]
    fn nt_paths_have_dos_forms() {
        let form = |s: &str| {
            let p = w(s);
            dos_form(&p)
                .map(|(slash, r)| std::format!("{}{}", if slash { "\\" } else { "" }, String::from_utf16_lossy(r)))
        };
        assert_eq!(form(r"\??\C:\dir").as_deref(), Some(r"C:\dir"));
        assert_eq!(form(r"\??\c:").as_deref(), Some("c:"));
        assert_eq!(form(r"\??\UNC\server\share\x").as_deref(), Some(r"\\server\share\x"));
        assert_eq!(form(r"\??\unc\s\t").as_deref(), Some(r"\\s\t"));
        for none in [r"\Device\x", r"\??\pipe\x", r"C:\x", "", r"\??\", r"\??\C:x"] {
            assert_eq!(form(none), None, "{none}");
        }
    }

    #[test]
    fn the_system_directory_follows_the_machine() {
        use machine::{AMD64, I386, TARGET_HOST};
        let run = |path: &str, from, to, separator| {
            let mut p = w(path);
            replace_system_directory(&mut p, &w(r"C:\Windows"), from, to, separator)
                .then(|| String::from_utf16_lossy(&p))
        };
        assert_eq!(
            run(r"c:\WINDOWS\system32\a.dll", TARGET_HOST, I386, true).as_deref(),
            Some(r"c:\WINDOWS\SysWOW64\a.dll")
        );
        assert_eq!(run(r"C:\Windows\SysWOW64", I386, AMD64, false).as_deref(), Some(r"C:\Windows\System32"));
        assert_eq!(run(r"C:\Windows\SysWOW64", I386, AMD64, true), None, "a separator is asked for");
        for path in [r"C:\Windows\System3", r"C:\Windows\System32x\a", r"D:\Windows\System32\a", ""] {
            assert_eq!(run(path, AMD64, I386, false), None, "{path}");
        }
        assert_eq!(run(r"C:\Windows\System32\a", I386, AMD64, false), None);
        assert_eq!(run(r"C:\Windows\System32\a", AMD64, 0x1C4, false), None);
    }
}
