//! Symlink reparse points (M11, D833): `FSCTL_SET_REPARSE_POINT` and
//! `FSCTL_GET_REPARSE_POINT` with `IO_REPARSE_TAG_SYMLINK`.
//!
//! A symlink reparse point is a host symlink whose text starts with a
//! marker, so the host follows it as Windows does and the NT layer can tell
//! it from the ordinary host symlinks it keeps transparent (D97):
//!
//! - an absolute link holds `/./././` and the target's host path without
//!   its leading `/` (the target translated through the drives once, at
//!   creation);
//! - a relative link (`SYMLINK_FLAG_RELATIVE`) holds `./././` and the
//!   substitute name with `\` written `/` and `/` written U+2215, which
//!   reads back exactly;
//! - a directory link (created as a directory) ends in `/.`.
//!
//! Both requests are carried out under the NT-layer lock (the target's
//! translation needs the namespace): `SET` replaces the empty file or
//! directory the handle names with the symlink; `GET` builds the buffer,
//! which the blocking executor then copies out.

use std::os::fd::AsFd;

use nt_types::NtStatus;
use nt_types::abi::{Plain, SymlinkReparseHeader};
use nt_types::file::{access as acc, fsctl, reparse as rp};

use crate::NtLayer;
use crate::handles::{Access, FileObject};
use crate::vfs::{self, NtPath, Vfs};

const ABSOLUTE: &[u8] = b"/./././";
const RELATIVE: &[u8] = b"./././";
const DIRECTORY: &[u8] = b"/.";
/// What a `/` of a relative substitute name is written as on the host.
const SLASH: char = '\u{2215}';

/// A symlink reparse point's host text, decoded.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Link {
    pub absolute: bool,
    /// Created as a directory (`SYMBOLIC_LINK_FLAG_DIRECTORY`).
    pub directory: bool,
    /// The text between the marker and the directory suffix.
    pub body: Vec<u8>,
}

/// The link a host symlink's text describes, or `None` for an ordinary
/// host symlink.
pub fn decode(text: &[u8]) -> Option<Link> {
    let (absolute, rest) = match text.strip_prefix(ABSOLUTE) {
        Some(r) => (true, r),
        None => (false, text.strip_prefix(RELATIVE)?),
    };
    let (directory, body) = match rest.strip_suffix(DIRECTORY) {
        Some(b) => (true, b),
        None => (false, rest),
    };
    Some(Link { absolute, directory, body: body.to_vec() })
}

/// The host text of `link`.
pub fn encode(link: &Link) -> Vec<u8> {
    let mut t = if link.absolute { ABSOLUTE } else { RELATIVE }.to_vec();
    t.extend_from_slice(&link.body);
    if link.directory {
        t.extend_from_slice(DIRECTORY);
    }
    t
}

/// The host body of a relative substitute name.
fn relative_body(units: &[u16]) -> Result<Vec<u8>, NtStatus> {
    let s = String::from_utf16(units).map_err(|_| NtStatus::OBJECT_NAME_INVALID)?;
    if s.contains('\0') {
        return Err(NtStatus::OBJECT_NAME_INVALID);
    }
    let mapped: String = s
        .chars()
        .map(|c| match c {
            '\\' => '/',
            '/' => SLASH,
            c => c,
        })
        .collect();
    Ok(mapped.into_bytes())
}

/// The substitute name a relative body holds.
fn relative_units(body: &[u8]) -> Vec<u16> {
    String::from_utf8_lossy(body)
        .chars()
        .map(|c| match c {
            '/' => '\\',
            SLASH => '/',
            c => c,
        })
        .collect::<String>()
        .encode_utf16()
        .collect()
}

/// A symlink's `REPARSE_DATA_BUFFER`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Symlink {
    pub substitute: Vec<u16>,
    pub print: Vec<u16>,
    /// `SYMLINK_FLAG_RELATIVE`.
    pub relative: bool,
}

/// The units of `len` bytes at `off` of `paths`, if they fit and are whole.
fn units(paths: &[u8], off: usize, len: usize) -> Option<Vec<u16>> {
    if !off.is_multiple_of(2) || !len.is_multiple_of(2) || off.checked_add(len)? > paths.len() {
        return None;
    }
    Some(paths[off..off + len].as_chunks::<2>().0.iter().map(|&c| u16::from_le_bytes(c)).collect())
}

/// Check and read a `FSCTL_SET_REPARSE_POINT` input (D833; the statuses
/// are inferred from the documented buffer rules, except the empty name's,
/// observed as 4392 in run 48995863837): a buffer shorter than its header,
/// or whose `ReparseDataLength` is not the bytes after it, or names outside
/// it, or an empty substitute name, is `STATUS_IO_REPARSE_DATA_INVALID`;
/// the reserved tags 0 and 1 are `STATUS_IO_REPARSE_TAG_INVALID`; any tag
/// but the symlink's is `STATUS_NOT_SUPPORTED` (minwine's).
pub fn parse(input: &[u8]) -> Result<Symlink, NtStatus> {
    if input.len() < rp::HEADER || input.len() > rp::MAX_BUFFER {
        return Err(NtStatus::IO_REPARSE_DATA_INVALID);
    }
    // The header, zero past a short buffer's end (only the generic part
    // is read before the length check below).
    let mut head = [0u8; SymlinkReparseHeader::SIZE];
    let n = input.len().min(head.len());
    head[..n].copy_from_slice(&input[..n]);
    let h = SymlinkReparseHeader::read_from(&head).ok_or(NtStatus::IO_REPARSE_DATA_INVALID)?;
    if rp::HEADER + usize::from(h.data_length) != input.len() {
        return Err(NtStatus::IO_REPARSE_DATA_INVALID);
    }
    if h.tag <= 1 {
        return Err(NtStatus::IO_REPARSE_TAG_INVALID);
    }
    if h.tag != rp::TAG_SYMLINK {
        return Err(NtStatus::NOT_SUPPORTED);
    }
    if input.len() < rp::SYMLINK_PATHS {
        return Err(NtStatus::IO_REPARSE_DATA_INVALID);
    }
    let paths = &input[rp::SYMLINK_PATHS..];
    let (so, sl) = (usize::from(h.substitute_name_offset), usize::from(h.substitute_name_length));
    let (po, pl) = (usize::from(h.print_name_offset), usize::from(h.print_name_length));
    let flags = h.flags;
    let (Some(substitute), Some(print)) = (units(paths, so, sl), units(paths, po, pl)) else {
        return Err(NtStatus::IO_REPARSE_DATA_INVALID);
    };
    if substitute.is_empty() {
        return Err(NtStatus::IO_REPARSE_DATA_INVALID);
    }
    Ok(Symlink { substitute, print, relative: flags & rp::SYMLINK_FLAG_RELATIVE != 0 })
}

/// The `REPARSE_DATA_BUFFER` of `s`: the print name first, the substitute
/// name right after it, no NUL between (run 48995863837: `print-first`,
/// `nul-between=no`).
pub fn build(s: &Symlink) -> Vec<u8> {
    let (pl, sl) = (2 * s.print.len(), 2 * s.substitute.len());
    let data = 12 + pl + sl;
    let h = SymlinkReparseHeader {
        tag: rp::TAG_SYMLINK,
        data_length: data as u16,
        substitute_name_offset: pl as u16,
        substitute_name_length: sl as u16,
        print_name_length: pl as u16,
        flags: if s.relative { rp::SYMLINK_FLAG_RELATIVE } else { 0 },
        ..Default::default()
    };
    let mut v = vec![0u8; SymlinkReparseHeader::SIZE];
    h.write_to(&mut v);
    v.reserve(pl + sl);
    for u in s.print.iter().chain(&s.substitute) {
        v.extend_from_slice(&u.to_le_bytes());
    }
    v
}

/// The symlink `f` is open on (`FILE_OPEN_REPARSE_POINT`), if it is one.
pub(crate) fn link_of(f: &FileObject) -> Option<Link> {
    decode(&sys::fs::readlink_fd(f.file.as_fd()).ok()?)
}

/// `FSCTL_SET_REPARSE_POINT` or `FSCTL_GET_REPARSE_POINT` on `f`, under
/// the lock: what the executor gets as the request's input (nothing for
/// `SET`, the whole buffer for `GET`).
pub(crate) fn control(
    b: &NtLayer,
    f: &FileObject,
    access: Access,
    code: u32,
    input: &[u8],
    output_length: u32,
) -> Result<Vec<u8>, NtStatus> {
    if code == fsctl::GET_REPARSE_POINT {
        return get(&b.vfs, f, output_length);
    }
    set(&b.vfs, f, access, input).map(|()| Vec::new())
}

fn get(vfs: &Vfs, f: &FileObject, output_length: u32) -> Result<Vec<u8>, NtStatus> {
    let link = link_of(f).ok_or(NtStatus::NOT_A_REPARSE_POINT)?;
    if (output_length as usize) < rp::HEADER {
        return Err(NtStatus::BUFFER_TOO_SMALL);
    }
    let s = if link.absolute {
        let mut host = b"/".to_vec();
        host.extend_from_slice(&link.body);
        let print: Vec<u16> = vfs.dos_path(&host).encode_utf16().collect();
        let mut substitute: Vec<u16> = r"\??\".encode_utf16().collect();
        substitute.extend_from_slice(&print);
        Symlink { substitute, print, relative: false }
    } else {
        let u = relative_units(&link.body);
        Symlink { substitute: u.clone(), print: u, relative: true }
    };
    Ok(build(&s))
}

/// Make the empty file or directory `f` names a symlink reparse point
/// (or replace the one it is). Needs a write right (inferred); a file with
/// data is `STATUS_NOT_SUPPORTED` (minwine's: the host cannot keep both),
/// a directory with entries `STATUS_DIRECTORY_NOT_EMPTY`; an absolute
/// target outside the drives is `STATUS_NOT_SUPPORTED` (minwine's).
fn set(vfs: &Vfs, f: &FileObject, access: Access, input: &[u8]) -> Result<(), NtStatus> {
    use std::os::unix::fs::MetadataExt;
    if access.0 & (acc::FILE_WRITE_DATA | acc::FILE_WRITE_ATTRIBUTES) == 0 {
        return Err(NtStatus::ACCESS_DENIED);
    }
    let s = parse(input)?;
    let meta = f.file.metadata().map_err(|e| crate::files::io_status(&e))?;
    if !meta.file_type().is_symlink() {
        if f.is_dir {
            if !Vfs::is_empty_dir(&f.file)? {
                return Err(NtStatus::DIRECTORY_NOT_EMPTY);
            }
        } else if meta.len() != 0 {
            return Err(NtStatus::NOT_SUPPORTED);
        }
    }
    let link = if s.relative {
        Link { absolute: false, directory: f.is_dir, body: relative_body(&s.substitute)? }
    } else {
        let name = vfs::utf16_name(&s.substitute)?;
        let path = vfs::normalize_absolute(&name).map_err(|_| NtStatus::NOT_SUPPORTED)?;
        if !matches!(path, NtPath::File { .. }) {
            return Err(NtStatus::NOT_SUPPORTED);
        }
        let host = vfs.host_path(&path)?;
        Link { absolute: true, directory: f.is_dir, body: host.strip_prefix(b"/").unwrap_or(&host).to_vec() }
    };
    let (parent, name) = match f.host.lock().unwrap_or_else(|p| p.into_inner()).as_ref() {
        Some(h) => (h.parent.try_clone().map_err(|_| NtStatus::INSUFFICIENT_RESOURCES)?, h.name.clone()),
        None => vfs.locate(&f.nt_path())?,
    };
    // The name must still be this file.
    let now = sys::fs::lstat_in(parent.as_fd(), &name).map_err(|_| NtStatus::OBJECT_NAME_NOT_FOUND)?;
    if (now.dev(), now.ino()) != (meta.dev(), meta.ino()) {
        return Err(NtStatus::OBJECT_NAME_NOT_FOUND);
    }
    sys::fs::unlink_in(parent.as_fd(), &name, now.is_dir()).map_err(|e| crate::files::io_status(&e))?;
    sys::fs::symlink_in(&encode(&link), parent.as_fd(), &name).map_err(|e| crate::files::io_status(&e))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn w(s: &str) -> Vec<u16> {
        s.encode_utf16().collect()
    }

    fn buffer(substitute: &str, print: &str, flags: u32) -> Vec<u8> {
        let (s, p) = (w(substitute), w(print));
        let mut v = build(&Symlink { substitute: s, print: p, relative: flags & 1 != 0 });
        v[16..20].copy_from_slice(&flags.to_le_bytes());
        v
    }

    #[test]
    fn host_text_round_trips_and_ordinary_symlinks_are_not_links() {
        for (absolute, directory, body) in [
            (true, false, &b"home/u/t.txt"[..]),
            (true, true, b""),
            (false, false, b"./t.txt"),
            (false, true, b"/??/C:"),
        ] {
            let l = Link { absolute, directory, body: body.to_vec() };
            assert_eq!(decode(&encode(&l)), Some(l));
        }
        // The cli's profile links and other host symlinks stay transparent.
        for t in [&b"./AppData/Roaming"[..], b"../x", b"/home/u", b"t.txt", b"./Documents"] {
            assert_eq!(decode(t), None, "{t:?}");
        }
        // The text resolves on the host as the target.
        assert_eq!(encode(&Link { absolute: true, directory: false, body: b"tmp/t".to_vec() }), b"/./././tmp/t");
    }

    #[test]
    fn relative_names_keep_both_separators() {
        for s in [r"t.txt", r".\t.txt", "sub/t.txt", r"\??\C:\Windows", r"a\b/c"] {
            let body = relative_body(&w(s)).unwrap();
            assert!(!body.contains(&b'\\'));
            assert_eq!(relative_units(&body), w(s), "{s}");
        }
        assert_eq!(relative_body(&[0xD800]), Err(NtStatus::OBJECT_NAME_INVALID), "an unpaired surrogate");
        assert_eq!(relative_body(&w("a\0b")), Err(NtStatus::OBJECT_NAME_INVALID));
    }

    #[test]
    fn buffers_build_print_first_and_parse_back() {
        let s = Symlink { substitute: w(r"\??\C:\t.txt"), print: w(r"C:\t.txt"), relative: false };
        let v = build(&s);
        let h = SymlinkReparseHeader::read_from(&v).unwrap();
        assert_eq!(h.tag, rp::TAG_SYMLINK);
        assert_eq!(usize::from(h.data_length), v.len() - 8, "ReparseDataLength");
        let offsets = (h.substitute_name_offset, h.print_name_offset);
        assert_eq!(offsets, (16, 0), "the substitute after the print name, no NUL");
        assert_eq!(parse(&v), Ok(s));
        assert!(parse(&buffer("t.txt", "t.txt", 1)).unwrap().relative);
    }

    #[test]
    fn bad_buffers_are_refused_as_windows_documents() {
        let good = buffer("t.txt", "t.txt", 1);
        assert_eq!(parse(&[]), Err(NtStatus::IO_REPARSE_DATA_INVALID), "no header");
        assert_eq!(parse(&good[..7]), Err(NtStatus::IO_REPARSE_DATA_INVALID));
        assert_eq!(parse(&good[..good.len() - 2]), Err(NtStatus::IO_REPARSE_DATA_INVALID), "length mismatch");
        let mut long = good.clone();
        long.push(0);
        assert_eq!(parse(&long), Err(NtStatus::IO_REPARSE_DATA_INVALID), "trailing bytes");
        let mut v = good.clone();
        v[0..4].copy_from_slice(&0u32.to_le_bytes());
        assert_eq!(parse(&v), Err(NtStatus::IO_REPARSE_TAG_INVALID));
        v[0..4].copy_from_slice(&0xA000_0003u32.to_le_bytes());
        assert_eq!(parse(&v), Err(NtStatus::NOT_SUPPORTED), "a mount point");
        assert_eq!(parse(&buffer("", "", 0)), Err(NtStatus::IO_REPARSE_DATA_INVALID), "an empty target (4392)");
        let mut v = good.clone();
        v[10..12].copy_from_slice(&200u16.to_le_bytes());
        assert_eq!(parse(&v), Err(NtStatus::IO_REPARSE_DATA_INVALID), "a name past the buffer");
        let mut v = good.clone();
        v[8..10].copy_from_slice(&1u16.to_le_bytes());
        assert_eq!(parse(&v), Err(NtStatus::IO_REPARSE_DATA_INVALID), "an odd offset");
        let mut big = vec![0u8; rp::MAX_BUFFER + 1];
        big[0..4].copy_from_slice(&rp::TAG_SYMLINK.to_le_bytes());
        assert_eq!(parse(&big), Err(NtStatus::IO_REPARSE_DATA_INVALID), "beyond the maximum");
    }
}
