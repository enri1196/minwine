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
//! - The DOS device names (`CON`, `PRN`, `AUX`, `NUL`, `COM1`-`COM9`,
//!   `LPT1`-`LPT9`, `CONIN$`, `CONOUT$`) name the device in any directory
//!   and with any extension (`C:\work\nul.txt` is `\\.\nul`), as before
//!   Windows 11.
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
    /// An empty name (`STATUS_OBJECT_NAME_INVALID`).
    Invalid,
    /// The result does not fit `UNICODE_STRING` (`STATUS_NAME_TOO_LONG`).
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

fn at(p: &[u16], i: usize) -> u16 {
    p.get(i).copied().unwrap_or(0)
}

/// `RtlDetermineDosPathNameType_U`.
pub fn path_type(p: &[u16]) -> PathType {
    let (c0, c1, c2, c3) = (at(p, 0), at(p, 1), at(p, 2), at(p, 3));
    if sep(c0) {
        if !sep(c1) {
            return PathType::Rooted;
        }
        if c2 == DOT || c2 == QM {
            if sep(c3) {
                return PathType::LocalDevice;
            }
            if c3 == 0 {
                return PathType::RootLocalDevice;
            }
        }
        return PathType::UncAbsolute;
    }
    if c0 != 0 && c1 == COLON {
        return if sep(c2) { PathType::DriveAbsolute } else { PathType::DriveRelative };
    }
    PathType::Relative
}

fn ascii_upper(c: u16) -> u16 {
    if (b'a' as u16..=b'z' as u16).contains(&c) { c - 32 } else { c }
}

fn eq_ascii(a: &[u16], b: &str) -> bool {
    a.len() == b.len() && a.iter().zip(b.bytes()).all(|(&x, y)| ascii_upper(x) == y as u16)
}

/// `RtlIsDosDeviceName_U`: the device name in `p`, as (offset, length) in
/// units, if the final component names a DOS device.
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
    let comp = &p[start..];
    let end = comp.iter().position(|&c| c == DOT || c == COLON).unwrap_or(comp.len());
    let mut base = &comp[..end];
    while base.last() == Some(&SPACE) {
        base = &base[..base.len() - 1];
    }
    let numbered = |prefix: &str| {
        base.len() == 4 && eq_ascii(&base[..3], prefix) && (b'1' as u16..=b'9' as u16).contains(&base[3])
    };
    let device = ["AUX", "CON", "NUL", "PRN", "CONIN$", "CONOUT$"].iter().any(|d| eq_ascii(base, d))
        || numbered("COM")
        || numbered("LPT");
    device.then_some((start, base.len()))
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
/// `RTL_USER_PROCESS_PARAMETERS.CurrentDirectory` holds it), into `out`.
pub fn full_path(name: &[u16], cwd: &[u16], out: &mut [u16]) -> Result<Full, PathError> {
    if name.is_empty() {
        return Err(PathError::Invalid);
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
                if !o.ends_with_sep() {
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
    } else if last_was_dot && o.ends_with_sep() && o.len > root.max(3) {
        o.len -= 1;
    }
    if unc && unc_parts == 2 && !ends_with_sep && o.ends_with_sep() && !last_was_dot {
        // `\\server\share` names the share itself, without the separator
        // the root logic added.
        o.len -= 1;
    }
    if o.len > MAX_PATH_UNITS {
        return Err(PathError::TooLong);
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

    #[test]
    fn dos_devices_anywhere_with_any_extension() {
        for (p, d) in [
            ("nul", Some((0, 3))),
            ("nul ", Some((0, 3))),
            ("nul.", Some((0, 3))),
            ("con:", Some((0, 3))),
            ("con .txt", Some((0, 3))),
            ("COM1", Some((0, 4))),
            ("lpt9.log", Some((0, 4))),
            ("COM1.txt.x", Some((0, 4))),
            ("conin$.txt", Some((0, 6))),
            ("CONOUT$", Some((0, 7))),
            (r"sub\nul.txt", Some((4, 3))),
            (r"C:\nul", Some((3, 3))),
            ("c:nul", Some((2, 3))),
            (r"\nul", Some((1, 3))),
            (" nul", None),
            ("c o n", None),
            ("COM10", None),
            ("LPT0", None),
            ("COM0", None),
            (r"nul\x", None),
            (r"\\.\nul", None),
            (r"\\server\nul", None),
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
            ("C:", r"C:\work\"),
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
            (r"C:\work\NUL.txt", r"\\.\NUL"),
            ("lpt9.log", r"\\.\lpt9"),
            ("CONIN$ ", r"\\.\CONIN$"),
            (r"C:\a\conout$", r"\\.\conout$"),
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
            ("con:x", r"\??\con"),
            (r"C:\nul", r"\??\nul"),
            (r"C:\work\a b\..\c d", r"\??\C:\work\c d"),
            (r"\\?\UNC\s\x", r"\??\UNC\s\x"),
            (r"\\.\COM1", r"\??\COM1"),
            (r"x\.\", r"\??\C:\work\x\"),
            // Wine fails the conversion of a device in a subdirectory;
            // Windows names the device.
            (r"sub\nul.txt", r"\??\nul"),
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
        assert_eq!(nt_path(&[], &cwd, &mut out), Err(PathError::Invalid));
        let long = w(&"x".repeat(100));
        assert_eq!(full_path(&long, &cwd, &mut out), Err(PathError::Scratch));
        let huge = w(&"a\\".repeat(20_000));
        let mut big = std::vec![0u16; scratch_len(&huge, &cwd)];
        assert_eq!(full_path(&huge, &cwd, &mut big), Err(PathError::TooLong));
    }
}
