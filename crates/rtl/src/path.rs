//! DOS paths, as Windows 10 handles them (D56): `RtlDetermineDosPathNameType_U`,
//! `RtlIsDosDeviceName_U`, `RtlGetFullPathName_U` and
//! `RtlDosPathNameToNtPathName_U`. The rules were checked under the
//! oracle; the few places where Wine differs from Windows are noted in the
//! tests.
//!
//! - `/` and `\` are both separators; runs of them collapse.
//! - `.` components go, `..` removes the previous component but never the
//!   root: `C:\`, `\\server\share\`, `\\.\` or `\\?\`.
//! - The final component loses its trailing dots and spaces; another
//!   component that ends in a single dot (`b.`, not `b..`) loses that dot.
//! - The DOS device names (`CON`, `CONIN$`, `CONOUT$`, `NUL`, `AUX`,
//!   `PRN`, `COM1`-`COM9`, `LPT1`-`LPT9`) are devices only as a bare name,
//!   optionally followed by a colon or trailing spaces; with an extension
//!   they are ordinary files, and in a directory only `NUL` stays the
//!   device (`C:\Windows\NUL` is `\\.\NUL`, `C:\Windows\AUX` a file), as
//!   26100 answers (D651 item 2, D658 item 2; r1 `handles-rtl-*`, r2
//!   `dosnames-rtl-*`).
//! - `\\?\` paths reach the NT namespace unchanged (`\??\`); `\\.\` paths
//!   are normalized first; UNC paths become `\??\UNC\`.
//!
//! No allocation: results go into a caller-provided buffer, which must
//! hold [`scratch_len`] units.

/// `RTL_PATH_TYPE`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum PathType {
    Unknown = 0,
    UncAbsolute = 1,
    DriveAbsolute = 2,
    DriveRelative = 3,
    Rooted = 4,
    Relative = 5,
    LocalDevice = 6,
    RootLocalDevice = 7,
}

/// Why a conversion failed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PathError {
    /// An empty name, or one whose full path does not fit `UNICODE_STRING`
    /// (`STATUS_OBJECT_NAME_INVALID`).
    Invalid,
    /// The name itself, or its NT path, does not (`STATUS_NAME_TOO_LONG`).
    TooLong,
    /// The output buffer is shorter than [`scratch_len`].
    Scratch,
}

/// Longest result, in UTF-16 units: what fits a `UNICODE_STRING` with its
/// NUL.
pub const MAX_PATH_UNITS: usize = 32766;

const BS: u16 = b'\\' as u16;
const FS: u16 = b'/' as u16;
const DOT: u16 = b'.' as u16;
const COLON: u16 = b':' as u16;
const SPACE: u16 = b' ' as u16;
const QM: u16 = b'?' as u16;

fn sep(c: u16) -> bool {
    c == BS || c == FS
}

/// The type of the path `p`.
pub fn path_type(p: &[u16]) -> PathType {
    type_of(p.iter().copied())
}

/// `RtlDetermineDosPathNameType_U`: the type of the path that starts with
/// `units`, of which it takes no more than it needs. They may end, or go on
/// after a NUL.
pub fn type_of(units: impl IntoIterator<Item = u16>) -> PathType {
    let mut units = units.into_iter().take_while(|&u| u != 0);
    let mut next = || units.next().unwrap_or(0);
    let first = next();
    if sep(first) {
        if !sep(next()) {
            return PathType::Rooted;
        }
        if matches!(next(), DOT | QM) {
            match next() {
                0 => return PathType::RootLocalDevice,
                u if sep(u) => return PathType::LocalDevice,
                _ => {}
            }
        }
        return PathType::UncAbsolute;
    }
    if first != 0 && next() == COLON {
        return if sep(next()) { PathType::DriveAbsolute } else { PathType::DriveRelative };
    }
    PathType::Relative
}

/// Is `name` a bare file name: no `\`, no `/` and no `:` (so no drive)?
/// Only such a name gets a directory search; any other name is opened as
/// it is (D902).
pub fn is_bare_name(name: impl IntoIterator<Item = u16>) -> bool {
    name.into_iter().all(|c| !sep(c) && c != COLON)
}

/// A directory of a file search.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SearchDir {
    /// The directory of the process's executable.
    Application,
    /// The current directory.
    Current,
    /// System32.
    System,
    /// The Windows directory.
    Windows,
    /// Each `;`-separated directory of the `PATH` variable.
    Path,
}

/// `SearchPathW`'s order when it is given no path.
pub const SEARCH_PATH_ORDER: [SearchDir; 5] =
    [SearchDir::Application, SearchDir::Current, SearchDir::System, SearchDir::Windows, SearchDir::Path];

/// The standard (safe) search order Microsoft documents for `LoadLibrary`,
/// which `GetFileVersionInfo` uses for a bare name (D902): the application
/// directory before the current directory and System32 (observed, native
/// run 49818248262); System32, then the Windows directory, then the
/// current directory, then `PATH` (inferred from the documentation).
pub const STANDARD_SEARCH_ORDER: [SearchDir; 5] =
    [SearchDir::Application, SearchDir::System, SearchDir::Windows, SearchDir::Current, SearchDir::Path];

/// The whole `;`-separated entries of `list` that fit `room` units: all of
/// it, or what comes before the last `;` inside the room (the DLL search
/// string's end, D1210).
pub fn list_within(list: &[u16], room: usize) -> &[u16] {
    if list.len() <= room {
        return list;
    }
    // A `;` right after the room still ends an entry inside it.
    let end = list[..=room].iter().rposition(|&c| c == b';' as u16).unwrap_or(0);
    &list[..end]
}

fn ascii_upper(c: u16) -> u16 {
    if (b'a' as u16..=b'z' as u16).contains(&c) { c - 32 } else { c }
}

fn eq_ascii(a: &[u16], b: &str) -> bool {
    a.len() == b.len() && a.iter().zip(b.bytes()).all(|(&x, y)| ascii_upper(x) == y as u16)
}

/// `s` without its trailing spaces.
fn trim_spaces(mut s: &[u16]) -> &[u16] {
    while s.last() == Some(&SPACE) {
        s = &s[..s.len() - 1];
    }
    s
}

/// `RtlIsDosDeviceName_U` as 26100 answers it (D651 item 2, D658 item 2):
/// the device name in `p`, as (offset, length) in units. A name is a
/// device only as the whole final component, optionally followed by
/// trailing spaces or one colon (`NUL:` and `COM1 ` are devices; `NUL.txt`
/// and `COM0` are not). Only `NUL` is a device in a directory or after a
/// drive (`C:\Windows\NUL`); every other name is a device only as the
/// whole of `p`.
pub fn dos_device(p: &[u16]) -> Option<(usize, usize)> {
    let ty = path_type(p);
    if matches!(ty, PathType::UncAbsolute | PathType::LocalDevice | PathType::RootLocalDevice | PathType::Unknown) {
        return None;
    }
    let start = match p.iter().rposition(|&c| sep(c)) {
        Some(i) => i + 1,
        None if ty == PathType::DriveRelative => 2,
        None => 0,
    };
    let mut name = trim_spaces(&p[start..]);
    if name.last() == Some(&COLON) {
        name = trim_spaces(&name[..name.len() - 1]);
    }
    let numbered = |prefix: &str| {
        name.len() == 4 && eq_ascii(&name[..3], prefix) && (b'1' as u16..=b'9' as u16).contains(&name[3])
    };
    if eq_ascii(name, "NUL") {
        return Some((start, name.len()));
    }
    let device = ["AUX", "PRN", "CON", "CONIN$", "CONOUT$"].iter().any(|d| eq_ascii(name, d))
        || numbered("COM")
        || numbered("LPT");
    (device && start == 0 && ty == PathType::Relative).then_some((0, name.len()))
}

/// Room [`full_path`] needs beyond the name and the current directory: a
/// prefix and separators.
const FULL_SLACK: usize = 8;

/// Room [`nt_path`] adds for the `\??\UNC\` prefix.
const NT_SLACK: usize = 8;

/// Units the output buffer needs for `name` with `cwd`.
pub fn scratch_len(name: &[u16], cwd: &[u16]) -> usize {
    name.len() + cwd.len() + FULL_SLACK + NT_SLACK
}

/// A full DOS path in the output buffer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Full {
    /// Units used.
    pub len: usize,
    /// Where the file name starts, if the path names one.
    pub file_part: Option<usize>,
    /// The path is a DOS device (`\\.\NUL`).
    pub device: bool,
}

struct Out<'a> {
    buf: &'a mut [u16],
    len: usize,
}

impl Out<'_> {
    fn push(&mut self, c: u16) {
        self.buf[self.len] = c;
        self.len += 1;
    }
    fn extend(&mut self, s: &[u16]) {
        self.buf[self.len..self.len + s.len()].copy_from_slice(s);
        self.len += s.len();
    }
    fn ends_with_sep(&self) -> bool {
        self.len > 0 && self.buf[self.len - 1] == BS
    }
}

/// `RtlGetFullPathName_U`: `name` made absolute against the current
/// directory `cwd` (a DOS path ending in `\`, as
/// `RTL_USER_PROCESS_PARAMETERS.CurrentDirectory` holds it), into `out`. A name
/// of spaces is as bad as an empty one (native run 52290304004), and so is one
/// that is too long only once it is made absolute (native run 52300446164).
pub fn full_path(name: &[u16], cwd: &[u16], out: &mut [u16]) -> Result<Full, PathError> {
    if trim_spaces(name).is_empty() {
        return Err(PathError::Invalid);
    }
    if name.len() > MAX_PATH_UNITS {
        return Err(PathError::TooLong);
    }
    if out.len() < name.len() + cwd.len() + FULL_SLACK {
        return Err(PathError::Scratch);
    }
    let mut o = Out { buf: out, len: 0 };
    if let Some((start, len)) = dos_device(name) {
        o.extend(&[BS, BS, DOT, BS]);
        o.extend(&name[start..start + len]);
        return Ok(Full { len: o.len, file_part: None, device: true });
    }
    let cwd_drive = cwd.len() >= 3 && cwd[1] == COLON;
    // The root, which `..` never removes, and the rest to walk.
    let (rest, mut root, unc) = match path_type(name) {
        PathType::DriveAbsolute => {
            o.extend(&[name[0], COLON, BS]);
            (&name[3..], 3, false)
        }
        PathType::DriveRelative => {
            if cwd_drive && ascii_upper(name[0]) == ascii_upper(cwd[0]) {
                o.extend(cwd);
                // `C:` alone is the directory without its separator.
                if name.len() == 2 {
                    o.len -= usize::from(o.len > 3 && o.ends_with_sep());
                } else if !o.ends_with_sep() {
                    o.push(BS);
                }
            } else {
                // Another drive's current directory is its root: there
                // are no `=X:` variables (Wine sets none either).
                o.extend(&[name[0], COLON, BS]);
            }
            (&name[2..], 3, false)
        }
        PathType::Rooted => {
            if cwd_drive {
                o.extend(&[cwd[0], COLON, BS]);
            } else {
                o.extend(&[cwd.first().copied().unwrap_or(b'C' as u16), COLON, BS]);
            }
            (&name[1..], 3, false)
        }
        PathType::Relative => {
            o.extend(cwd);
            if !o.ends_with_sep() {
                o.push(BS);
            }
            (name, 3, false)
        }
        PathType::UncAbsolute => {
            o.extend(&[BS, BS]);
            (&name[2..], 2, true)
        }
        PathType::LocalDevice => {
            o.extend(&[BS, BS, name[2], BS]);
            (&name[4..], 4, false)
        }
        PathType::RootLocalDevice | PathType::Unknown => {
            o.extend(&[BS, BS, DOT, BS]);
            return Ok(Full { len: o.len, file_part: None, device: false });
        }
    };
    let ends_with_sep = rest.last().is_some_and(|&c| sep(c));
    let mut comps = rest.split(|&c| sep(c)).filter(|c| !c.is_empty()).peekable();
    let mut unc_parts = 0;
    let mut last_was_dot = false;
    while let Some(c) = comps.next() {
        let is_last = comps.peek().is_none();
        last_was_dot = false;
        if c == [DOT] {
            last_was_dot = true;
            continue;
        }
        if c == [DOT, DOT] {
            last_was_dot = true;
            // Back to just after the previous separator, never into the root.
            let prev = o.buf[root..o.len.saturating_sub(1).max(root)].iter().rposition(|&x| x == BS);
            o.len = match prev {
                Some(i) => root + i + 1,
                None => root,
            };
            continue;
        }
        if !o.ends_with_sep() && o.len > 0 && !(unc && o.len == 2) {
            o.push(BS);
        }
        let mut c = c;
        if is_last && !ends_with_sep {
            while matches!(c.last(), Some(&DOT) | Some(&SPACE)) {
                c = &c[..c.len() - 1];
            }
        } else if c.len() >= 2 && c[c.len() - 1] == DOT && c[c.len() - 2] != DOT {
            c = &c[..c.len() - 1];
        }
        o.extend(c);
        if unc {
            unc_parts += 1;
            if unc_parts == 2 {
                // `\\server\share\` is the root of a UNC path.
                o.push(BS);
                root = o.len;
            }
        }
    }
    if ends_with_sep {
        if !o.ends_with_sep() {
            o.push(BS);
        }
    } else if last_was_dot {
        o.len -= usize::from(o.ends_with_sep() && o.len > root.max(3));
        // What is last now ends as a last component does.
        while o.len > root && matches!(o.buf[o.len - 1], DOT | SPACE) {
            o.len -= 1;
        }
    }
    if unc && unc_parts == 2 && !ends_with_sep && o.ends_with_sep() && !last_was_dot {
        // `\\server\share` names the share itself, without the separator
        // the root logic added.
        o.len -= 1;
    }
    if o.len > MAX_PATH_UNITS {
        return Err(PathError::Invalid);
    }
    let file_part = if o.ends_with_sep() {
        None
    } else {
        o.buf[..o.len].iter().rposition(|&x| x == BS).filter(|&i| i >= 2).map(|i| i + 1)
    };
    Ok(Full { len: o.len, file_part, device: false })
}

/// `RtlDosPathNameToNtPathName_U`: the NT path for `name`, into `out`.
/// Returns its length and file part.
pub fn nt_path(name: &[u16], cwd: &[u16], out: &mut [u16]) -> Result<(usize, Option<usize>), PathError> {
    if name.is_empty() {
        return Err(PathError::Invalid);
    }
    if out.len() < scratch_len(name, cwd) {
        return Err(PathError::Scratch);
    }
    let nt_prefix: [u16; 4] = [BS, QM, QM, BS];
    // `\\?\` passes through unchanged.
    if name.len() >= 4 && name[0] == BS && name[1] == BS && name[2] == QM && name[3] == BS {
        out[..4].copy_from_slice(&nt_prefix);
        out[4..name.len()].copy_from_slice(&name[4..]);
        let len = name.len();
        if len > MAX_PATH_UNITS {
            return Err(PathError::TooLong);
        }
        let fp = out[..len].iter().rposition(|&c| c == BS).filter(|&i| i + 1 < len && i >= 3).map(|i| i + 1);
        return Ok((len, fp));
    }
    // Normalize behind room for the prefix, then move the result down.
    let full = full_path(name, cwd, &mut out[NT_SLACK..])?;
    let src = NT_SLACK;
    let b = &out[src..src + full.len];
    let (skip, prefix): (usize, &[u16]) =
        if b.len() >= 4 && b[0] == BS && b[1] == BS && (b[2] == DOT || b[2] == QM) && b[3] == BS {
            (4, &nt_prefix)
        } else if b.len() >= 2 && b[0] == BS && b[1] == BS {
            (2, &[BS, QM, QM, BS, b'U' as u16, b'N' as u16, b'C' as u16, BS])
        } else {
            (0, &nt_prefix)
        };
    let body = full.len - skip;
    out.copy_within(src + skip..src + full.len, prefix.len());
    out[..prefix.len()].copy_from_slice(prefix);
    let len = prefix.len() + body;
    if len > MAX_PATH_UNITS {
        return Err(PathError::TooLong);
    }
    let fp = full.file_part.map(|f| f - skip + prefix.len());
    Ok((len, fp))
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;
    use std::string::String;
    use std::vec::Vec;

    fn w(s: &str) -> Vec<u16> {
        s.encode_utf16().collect()
    }

    const CWD: &str = r"C:\work\";

    fn full(s: &str) -> (String, Option<String>) {
        let (name, cwd) = (w(s), w(CWD));
        let mut out = std::vec![0u16; scratch_len(&name, &cwd)];
        let f = full_path(&name, &cwd, &mut out).unwrap();
        let p = String::from_utf16(&out[..f.len]).unwrap();
        let fp = f.file_part.map(|i| String::from_utf16(&out[i..f.len]).unwrap());
        (p, fp)
    }

    fn nt(s: &str) -> String {
        let (name, cwd) = (w(s), w(CWD));
        let mut out = std::vec![0u16; scratch_len(&name, &cwd)];
        let (len, _) = nt_path(&name, &cwd, &mut out).unwrap();
        String::from_utf16(&out[..len]).unwrap()
    }

    #[test]
    fn path_types() {
        use PathType::*;
        for (p, t) in [
            ("foo", Relative),
            (r"\foo", Rooted),
            ("/", Rooted),
            (r"C:\x", DriveAbsolute),
            ("c:/x", DriveAbsolute),
            ("C:x", DriveRelative),
            ("1:", DriveRelative),
            (r"\\server\share", UncAbsolute),
            (r"\\", UncAbsolute),
            (r"\\.\C:", LocalDevice),
            (r"\\?\C:\", LocalDevice),
            (r"\\.", RootLocalDevice),
            (r"\\?", RootLocalDevice),
            ("", Relative),
        ] {
            assert_eq!(path_type(&w(p)), t, "{p}");
        }
    }

    /// As native run A26 has it (`docs/m11-evidence/typed`): `true` where Windows
    /// reads the unit after `p`.
    #[test]
    fn a_type_takes_no_more_units_than_it_needs() {
        for (p, more) in [
            ("a", true),
            (r"\\", true),
            (r"\\?", true),
            (r"\\.\", false),
            (r"\\a", false),
            ("C:", true),
            ("C:a", false),
            (r"C:\", false),
            ("ab", false),
        ] {
            let after = core::cell::Cell::new(false);
            let units = w(p).into_iter().chain(core::iter::from_fn(|| {
                after.set(true);
                None
            }));
            type_of(units);
            assert_eq!(after.get(), more, "{p}");
        }
    }

    #[test]
    fn a_long_list_keeps_whole_entries() {
        let list = w(r"C:\a;C:\bb;C:\c");
        assert_eq!(list_within(&list, 100), list);
        assert_eq!(list_within(&list, list.len()), list);
        assert_eq!(list_within(&list, list.len() - 1), w(r"C:\a;C:\bb"));
        assert_eq!(list_within(&list, 10), w(r"C:\a;C:\bb"));
        assert_eq!(list_within(&list, 9), w(r"C:\a"));
        assert_eq!(list_within(&list, 3), w(""));
        assert_eq!(list_within(&list, 0), w(""));
        assert_eq!(list_within(&[], 0), w(""));
    }

    #[test]
    fn dos_devices_are_bare_names_and_nul_in_a_directory() {
        // D658 item 2, r2 `dosnames-rtl-dosdevice` (offsets and lengths in
        // bytes there, units here).
        for (p, d) in [
            ("NUL", Some((0, 3))),
            ("nul", Some((0, 3))),
            ("NUL ", Some((0, 3))),
            ("NUL:", Some((0, 3))),
            (r"C:\Windows\NUL", Some((11, 3))),
            (r"sub\nul", Some((4, 3))),
            ("c:nul", Some((2, 3))),
            (r"\nul", Some((1, 3))),
            ("NUL.txt", None),
            ("NUL.a.b", None),
            (r"sub\nul.txt", None),
            ("AUX", Some((0, 3))),
            ("AUX:", Some((0, 3))),
            ("aux :", Some((0, 3))),
            ("PRN ", Some((0, 3))),
            ("COM1", Some((0, 4))),
            ("COM9:", Some((0, 4))),
            ("LPT1 ", Some((0, 4))),
            ("lpt9", Some((0, 4))),
            (r"C:\Windows\AUX", None),
            (r"C:\Windows\PRN", None),
            (r"C:\Windows\COM1", None),
            (r"C:\Windows\LPT9", None),
            ("c:aux", None),
            ("AUX.txt", None),
            ("PRN.txt", None),
            ("COM1.txt", None),
            ("lpt9.log", None),
            ("COM0", None),
            ("COM0:", None),
            ("COM0 ", None),
            (r"C:\Windows\COM0", None),
            ("COM10", None),
            ("LPT0", None),
            (" nul", None),
            ("c o n", None),
            ("NUL::", None),
            (r"nul\x", None),
            (r"\\.\nul", None),
            (r"\\server\nul", None),
        ] {
            assert_eq!(dos_device(&w(p)), d, "{p}");
        }
    }

    #[test]
    fn the_console_names_are_devices_only_bare() {
        // D651 item 2, r1 `handles-rtl-dosdevice` (lengths in bytes there).
        for (p, d) in [
            ("CON", Some((0, 3))),
            ("con", Some((0, 3))),
            ("CONIN$", Some((0, 6))),
            ("conin$", Some((0, 6))),
            ("CONOUT$", Some((0, 7))),
            ("CON:", Some((0, 3))),
            ("CONIN$ ", Some((0, 6))),
            ("CONOUT$  ", Some((0, 7))),
            ("con :", Some((0, 3))),
            ("CON.txt", None),
            ("con .txt", None),
            ("conin$.txt", None),
            (r"C:\Windows\CON", None),
            (r"sub\conout$", None),
            (r"\CON", None),
            ("C:CON", None),
            ("CON::", None),
            (r"\\.\CONIN$", None),
            (r"\\?\CON", None),
            ("CONX", None),
        ] {
            assert_eq!(dos_device(&w(p)), d, "{p}");
        }
    }

    #[test]
    fn full_paths_as_the_oracle_gives_them() {
        let f = |p: &str| full(p).0;
        let cases = [
            ("foo", r"C:\work\foo"),
            (r"foo\..\bar", r"C:\work\bar"),
            ("C:foo", r"C:\work\foo"),
            ("c:x", r"C:\work\x"),
            (r"\foo", r"C:\foo"),
            ("/a/b/", r"C:\a\b\"),
            (r"C:\a\.\b\..\c", r"C:\a\c"),
            ("a.  ", r"C:\work\a"),
            (r"C:\work\x. . ", r"C:\work\x"),
            (r"a. \b. ", r"C:\work\a. \b"),
            (r"c:\x", r"c:\x"),
            (r"\\server\share\x\..\y", r"\\server\share\y"),
            (r"\\server\share\..\..\x", r"\\server\share\x"),
            (r"C:\a\..\..\..\x", r"C:\x"),
            (r"\\?\C:\a\..\b", r"\\?\C:\b"),
            (r"\\.\C:\a\..\b", r"\\.\C:\b"),
            (r"\\.\C:\..", r"\\.\"),
            (r"\\.\x\..\..\y", r"\\.\y"),
            (r"\\?\C:\a\.", r"\\?\C:\a"),
            (r"\\?\c:\", r"\\?\c:\"),
            (r"\\?\UNC\s\x", r"\\?\UNC\s\x"),
            ("D:", r"D:\"),
            ("D:x", r"D:\x"),
            ("a:", r"a:\"),
            ("1:", r"1:\"),
            // Native run 52296322397, and the two with a space below.
            ("C:", r"C:\work"),
            ("C: ", r"C:\work\"),
            (r" \.", r"C:\work\"),
            (r"C:\work \.", r"C:\work"),
            ("C:.", r"C:\work"),
            ("C:..", r"C:\"),
            (".", r"C:\work"),
            ("..", r"C:\"),
            (r"..\", r"C:\"),
            (r"..\..\x", r"C:\x"),
            (r"a\b\..\..\..\c", r"C:\c"),
            (r"x\.\", r"C:\work\x\"),
            (r"a/b\\c/", r"C:\work\a\b\c\"),
            ("C:/x/./y/", r"C:\x\y\"),
            (r"C:\\a", r"C:\a"),
            (r"C:\work\", r"C:\work\"),
            (r"C:\work\.", r"C:\work"),
            (r"C:\work\..", r"C:\"),
            (r"C:\work\...", r"C:\work\"),
            (r"C:\work\x..y", r"C:\work\x..y"),
            (r"C:\work\a b\..\c d", r"C:\work\c d"),
            (r"C:\a\b.\c ", r"C:\a\b\c"),
            (r"b.\", r"C:\work\b\"),
            (r"a...\b", r"C:\work\a...\b"),
            (r"\\server\share\x..", r"\\server\share\x"),
            (r"\\server", r"\\server"),
            (r"\\server\", r"\\server\"),
            (r"\\server\share", r"\\server\share"),
            (r"\\", r"\\"),
            (r"\\.", r"\\.\"),
            (r"\\?", r"\\.\"),
            (r"\\.\", r"\\.\"),
            (r"\\.\COM1", r"\\.\COM1"),
            (r"\\.\nul", r"\\.\nul"),
            ("nul", r"\\.\nul"),
            (r"C:\work\NUL.txt", r"C:\work\NUL.txt"),
            (r"C:\work\NUL", r"\\.\NUL"),
            ("lpt9.log", r"C:\work\lpt9.log"),
            ("lpt9", r"\\.\lpt9"),
            (r"C:\Windows\AUX", r"C:\Windows\AUX"),
            ("CONIN$ ", r"\\.\CONIN$"),
            ("CON:", r"\\.\CON"),
            // D651 item 2: in a path, the console's names are files.
            (r"C:\a\conout$", r"C:\a\conout$"),
            ("CON.txt", r"C:\work\CON.txt"),
            (r"C:\Windows\CON", r"C:\Windows\CON"),
            (r"nul\x", r"C:\work\nul\x"),
            (" nul", r"C:\work\ nul"),
            // Windows: the current drive's root. Wine answers Z:\ (its
            // Unix root), which goldens must not show.
            ("/", r"C:\"),
        ];
        for (p, want) in cases {
            assert_eq!(f(p), want, "{p}");
        }
        // Wine turns `a..\b` into `C:\work\a.\b`; Windows removes only a
        // single trailing dot from intermediate components.
        assert_eq!(f(r"a..\b"), r"C:\work\a..\b");
    }

    #[test]
    fn file_parts() {
        for (p, fp) in [
            ("foo", Some("foo")),
            (".", Some("work")),
            ("..", None),
            (r"x\.\", None),
            (r"\\server", None),
            (r"\\server\share", Some("share")),
            ("nul", None),
            (r"\\.\COM1", Some("COM1")),
            (r"\\?\C:\a\.", Some("a")),
            (" nul", Some(" nul")),
        ] {
            assert_eq!(full(p).1.as_deref(), fp, "{p}");
        }
    }

    #[test]
    fn nt_paths() {
        for (p, want) in [
            ("foo", r"\??\C:\work\foo"),
            (r"c:\x", r"\??\c:\x"),
            (r"\\?\C:\a\..\b", r"\??\C:\a\..\b"),
            (r"\\?\C:\a\.", r"\??\C:\a\."),
            (r"\\.\C:\a\..\b", r"\??\C:\b"),
            (r"\\.\C:\..", r"\??\"),
            (r"\\.", r"\??\"),
            (r"\\server\share\x", r"\??\UNC\server\share\x"),
            (r"\\", r"\??\UNC\"),
            ("nul ", r"\??\nul"),
            // D651 item 2 (r1 `handles-rtl-nt`): the console's names.
            ("CON", r"\??\CON"),
            ("CON:", r"\??\CON"),
            ("conin$", r"\??\conin$"),
            ("CONIN$ ", r"\??\CONIN$"),
            (r"\\.\CONOUT$", r"\??\CONOUT$"),
            (r"\\.\CON", r"\??\CON"),
            (r"\\?\CON", r"\??\CON"),
            ("CON.txt", r"\??\C:\work\CON.txt"),
            (r"C:\Windows\CON", r"\??\C:\Windows\CON"),
            ("con:x", r"\??\C:\work\con:x"),
            (r"C:\nul", r"\??\nul"),
            (r"C:\work\a b\..\c d", r"\??\C:\work\c d"),
            (r"\\?\UNC\s\x", r"\??\UNC\s\x"),
            (r"\\.\COM1", r"\??\COM1"),
            (r"x\.\", r"\??\C:\work\x\"),
            // A device name with an extension is a file on 26100 (D658).
            (r"sub\nul.txt", r"\??\C:\work\sub\nul.txt"),
            // D658 item 2 (r2 `dosnames-rtl-nt`).
            (r"C:\Windows\NUL", r"\??\NUL"),
            ("NUL:", r"\??\NUL"),
            ("COM1 ", r"\??\COM1"),
            (r"C:\Windows\COM1", r"\??\C:\Windows\COM1"),
            ("COM0", r"\??\C:\work\COM0"),
            ("NUL.a.b", r"\??\C:\work\NUL.a.b"),
        ] {
            assert_eq!(nt(p), want, "{p}");
        }
        let (name, cwd) = (w(r"C:\work\file.txt"), w(CWD));
        let mut out = std::vec![0u16; scratch_len(&name, &cwd)];
        let (len, fp) = nt_path(&name, &cwd, &mut out).unwrap();
        assert_eq!(String::from_utf16(&out[fp.unwrap()..len]).unwrap(), "file.txt");
    }

    #[test]
    fn errors() {
        let cwd = w(CWD);
        let mut out = [0u16; 64];
        assert_eq!(full_path(&[], &cwd, &mut out), Err(PathError::Invalid));
        assert_eq!(full_path(&w("  "), &cwd, &mut out), Err(PathError::Invalid));
        assert_eq!(nt_path(&[], &cwd, &mut out), Err(PathError::Invalid));
        let long = w(&"x".repeat(100));
        assert_eq!(full_path(&long, &cwd, &mut out), Err(PathError::Scratch));
        let huge = w(&"a\\".repeat(20_000));
        let mut big = std::vec![0u16; scratch_len(&huge, &cwd)];
        assert_eq!(full_path(&huge, &cwd, &mut big), Err(PathError::TooLong));
        let name = &huge[..MAX_PATH_UNITS - 1];
        assert_eq!(full_path(name, &cwd, &mut big), Err(PathError::Invalid));
        assert_eq!(nt_path(name, &cwd, &mut big), Err(PathError::Invalid));
        assert_eq!(nt_path(&huge[..MAX_PATH_UNITS - 9], &cwd, &mut big), Err(PathError::TooLong));
    }

    /// D902: only a name with no separator and no drive is searched for.
    #[test]
    fn bare_names() {
        for n in ["msvcp140_2.dll", "x.dll", "noext", "a b.dll", ".dll"] {
            assert!(is_bare_name(w(n)), "{n}");
        }
        for n in [r"sub\x.dll", "sub/x.dll", r".\x.dll", r"C:\x.dll", "C:x.dll", r"\x.dll", r"\\s\h\x.dll"] {
            assert!(!is_bare_name(w(n)), "{n}");
        }
    }

    /// D902: the standard order puts the application directory first and
    /// System32 before the current directory; `SearchPathW`'s keeps the
    /// current directory second.
    #[test]
    fn search_orders() {
        use SearchDir::*;
        let at = |o: &[SearchDir], d| o.iter().position(|&x| x == d).unwrap();
        assert_eq!(STANDARD_SEARCH_ORDER, [Application, System, Windows, Current, Path]);
        assert!(at(&STANDARD_SEARCH_ORDER, Application) < at(&STANDARD_SEARCH_ORDER, Current));
        assert!(at(&STANDARD_SEARCH_ORDER, System) < at(&STANDARD_SEARCH_ORDER, Current));
        assert_eq!(SEARCH_PATH_ORDER, [Application, Current, System, Windows, Path]);
    }
}
