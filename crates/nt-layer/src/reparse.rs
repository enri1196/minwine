//! Reparse points: symlinks (M11, D833), and mounted folders and junctions
//! (D1304). `FSCTL_SET_REPARSE_POINT`, `FSCTL_GET_REPARSE_POINT` and
//! `FSCTL_DELETE_REPARSE_POINT` with `IO_REPARSE_TAG_SYMLINK` and
//! `IO_REPARSE_TAG_MOUNT_POINT`.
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
//! - a directory link (created as a directory) ends in `/.`;
//! - a junction holds `/.//./` where an absolute link has its marker, and a
//!   folder where a volume is mounted `/././/`. Both are directories.
//!
//! The requests are carried out under the NT-layer lock (the target's
//! translation needs the namespace): `SET` replaces the empty file or
//! directory the handle names with the symlink; `DELETE` puts an empty one
//! in the symlink's place; `GET` builds the buffer, which the blocking
//! executor then copies out.

use std::fs::File;
use std::os::fd::AsFd;
use std::os::unix::fs::MetadataExt;

use nt_types::NtStatus;
use nt_types::abi::{Plain, SymlinkReparseHeader};
use nt_types::file::{access as acc, fsctl, reparse as rp};

use crate::NtLayer;
use crate::base::volumes::remember_folder;
use crate::handles::{Access, FileObject};
use crate::vfs::{self, NtPath, Root, Vfs};

const ABSOLUTE: &[u8] = b"/./././";
const RELATIVE: &[u8] = b"./././";
const VOLUME: &[u8] = b"/././/";
const JUNCTION: &[u8] = b"/.//./";
const DIRECTORY: &[u8] = b"/.";
/// What a `/` of a relative substitute name is written as on the host.
const SLASH: char = '\u{2215}';

/// What a reparse point is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A symlink with an absolute, or a relative, target.
    Absolute,
    Relative,
    /// `IO_REPARSE_TAG_MOUNT_POINT` that leads to a directory.
    Junction,
    /// `IO_REPARSE_TAG_MOUNT_POINT` where a volume is mounted.
    Volume,
}

impl Kind {
    /// The marker that begins the host text. No text of one kind begins with
    /// another's marker, also not one with an empty body.
    fn marker(self) -> &'static [u8] {
        match self {
            Kind::Absolute => ABSOLUTE,
            Kind::Relative => RELATIVE,
            Kind::Junction => JUNCTION,
            Kind::Volume => VOLUME,
        }
    }

    /// The reparse tag.
    pub fn tag(self) -> u32 {
        match self {
            Kind::Absolute | Kind::Relative => rp::TAG_SYMLINK,
            Kind::Junction | Kind::Volume => rp::TAG_MOUNT_POINT,
        }
    }
}

/// A reparse point's host text, decoded.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Link {
    pub kind: Kind,
    /// Created as a directory (`SYMBOLIC_LINK_FLAG_DIRECTORY`).
    pub directory: bool,
    /// The text between the marker and the directory suffix.
    pub body: Vec<u8>,
}

/// The link a host symlink's text describes, or `None` for an ordinary
/// host symlink.
pub fn decode(text: &[u8]) -> Option<Link> {
    let (kind, rest) = [Kind::Absolute, Kind::Relative, Kind::Volume, Kind::Junction]
        .into_iter()
        .find_map(|k| Some((k, text.strip_prefix(k.marker())?)))?;
    let (directory, body) = match rest.strip_suffix(DIRECTORY) {
        Some(b) => (true, b),
        None => (false, rest),
    };
    Some(Link { kind, directory, body: body.to_vec() })
}

/// The host text of `link`.
pub fn encode(link: &Link) -> Vec<u8> {
    let mut t = link.kind.marker().to_vec();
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

/// A symlink's or a mount point's `REPARSE_DATA_BUFFER`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Symlink {
    /// `IO_REPARSE_TAG_MOUNT_POINT`, which has no flags.
    pub mount_point: bool,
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
/// but the symlink's and the mount point's is `STATUS_NOT_SUPPORTED`
/// (minwine's).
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
    let (mount_point, paths) = match h.tag {
        rp::TAG_SYMLINK => (false, rp::SYMLINK_PATHS),
        rp::TAG_MOUNT_POINT => (true, rp::MOUNT_POINT_PATHS),
        _ => return Err(NtStatus::NOT_SUPPORTED),
    };
    let paths = input.get(paths..).ok_or(NtStatus::IO_REPARSE_DATA_INVALID)?;
    let (so, sl) = (usize::from(h.substitute_name_offset), usize::from(h.substitute_name_length));
    let (po, pl) = (usize::from(h.print_name_offset), usize::from(h.print_name_length));
    let flags = h.flags;
    let (Some(substitute), Some(print)) = (units(paths, so, sl), units(paths, po, pl)) else {
        return Err(NtStatus::IO_REPARSE_DATA_INVALID);
    };
    if substitute.is_empty() {
        return Err(NtStatus::IO_REPARSE_DATA_INVALID);
    }
    Ok(Symlink { mount_point, substitute, print, relative: !mount_point && flags & rp::SYMLINK_FLAG_RELATIVE != 0 })
}

/// The `REPARSE_DATA_BUFFER` of `s`: the print name first, the substitute
/// name right after it, no NUL between (run 48995863837: `print-first`,
/// `nul-between=no`). A mount point's (inferred): the substitute name first,
/// each name with a NUL.
pub fn build(s: &Symlink) -> Vec<u8> {
    let (pl, sl) = (2 * s.print.len(), 2 * s.substitute.len());
    if s.mount_point {
        let data = 8 + sl + 2 + pl + 2;
        let head = [data, 0, 0, sl, sl + 2, pl].map(|n| n as u16);
        let names = s.substitute.iter().chain(&[0]).chain(&s.print).chain(&[0]);
        let mut v = rp::TAG_MOUNT_POINT.to_le_bytes().to_vec();
        v.extend(head.iter().chain(names).flat_map(|u| u.to_le_bytes()));
        return v;
    }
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

/// A reparse point's request on `f`, under the lock: what the executor gets
/// as the request's input (the whole buffer for `GET`, nothing for the
/// others).
pub(crate) fn control(
    b: &mut NtLayer,
    f: &FileObject,
    access: Access,
    code: u32,
    input: &[u8],
    output_length: u32,
) -> Result<Vec<u8>, NtStatus> {
    match code {
        fsctl::GET_REPARSE_POINT => return get(&b.vfs, f, output_length),
        fsctl::DELETE_REPARSE_POINT => delete(b, f, access, input)?,
        _ => set(b, f, access, input)?,
    }
    Ok(Vec::new())
}

/// The drive whose root the volume link `link` leads to.
fn volume_of(vfs: &Vfs, link: &Link) -> Root {
    let host = [b"/", link.body.as_slice()].concat();
    if vfs.dos_path(&host).starts_with("C:") { Root::C } else { Root::Z }
}

/// The volume mounted in the folder `path`, if one is.
pub(crate) fn mounted_at(vfs: &Vfs, path: &NtPath) -> Option<Root> {
    let (parent, name) = vfs.locate(path).ok()?;
    let link = Vfs::link_at(&parent, &name).filter(|l| l.kind == Kind::Volume)?;
    Some(volume_of(vfs, &link))
}

/// The name of `root`'s volume, `\??\Volume{GUID}\`.
fn volume_name(root: Root) -> Vec<u16> {
    let mut name = rtl::volume::guid_path(root.letter()).to_vec();
    name[1] = b'?'.into();
    name
}

fn get(vfs: &Vfs, f: &FileObject, output_length: u32) -> Result<Vec<u8>, NtStatus> {
    let link = link_of(f).ok_or(NtStatus::NOT_A_REPARSE_POINT)?;
    if (output_length as usize) < rp::HEADER {
        return Err(NtStatus::BUFFER_TOO_SMALL);
    }
    let mount_point = link.kind.tag() == rp::TAG_MOUNT_POINT;
    let s = if link.kind == Kind::Volume {
        let substitute = volume_name(volume_of(vfs, &link));
        Symlink { mount_point, substitute, print: Vec::new(), relative: false }
    } else if link.kind != Kind::Relative {
        let mut host = b"/".to_vec();
        host.extend_from_slice(&link.body);
        let print: Vec<u16> = vfs.dos_path(&host).encode_utf16().collect();
        let mut substitute: Vec<u16> = r"\??\".encode_utf16().collect();
        substitute.extend_from_slice(&print);
        Symlink { mount_point, substitute, print, relative: false }
    } else {
        let u = relative_units(&link.body);
        Symlink { mount_point, substitute: u.clone(), print: u, relative: true }
    };
    Ok(build(&s))
}

/// Make the empty file or directory `f` names a reparse point (or replace
/// the one it is, of the same tag). Needs a write right (inferred); a mount
/// point needs a directory; a file with data is `STATUS_NOT_SUPPORTED`
/// (minwine's: the host cannot keep both), a directory with entries
/// `STATUS_DIRECTORY_NOT_EMPTY`; an absolute target outside the drives is
/// `STATUS_NOT_SUPPORTED` (minwine's), as is a volume mounted among
/// the host's files.
fn set(b: &mut NtLayer, f: &FileObject, access: Access, input: &[u8]) -> Result<(), NtStatus> {
    if access.0 & (acc::FILE_WRITE_DATA | acc::FILE_WRITE_ATTRIBUTES) == 0 {
        return Err(NtStatus::ACCESS_DENIED);
    }
    let s = parse(input)?;
    if s.mount_point && !f.is_dir {
        return Err(NtStatus::NOT_A_DIRECTORY);
    }
    let meta = f.file.metadata().map_err(|e| crate::files::io_status(&e))?;
    if let Some(old) = link_of(f) {
        if (old.kind.tag() == rp::TAG_MOUNT_POINT) != s.mount_point {
            return Err(NtStatus::IO_REPARSE_TAG_MISMATCH);
        }
    } else {
        if f.is_dir {
            if !Vfs::is_empty_dir(&f.file)? {
                return Err(NtStatus::DIRECTORY_NOT_EMPTY);
            }
        } else if meta.len() != 0 {
            return Err(NtStatus::NOT_SUPPORTED);
        }
    }
    let link = if s.relative {
        Link { kind: Kind::Relative, directory: f.is_dir, body: relative_body(&s.substitute)? }
    } else {
        let name = vfs::utf16_name(&s.substitute)?;
        let path = b.normalize_name(&name).map_err(|_| NtStatus::NOT_SUPPORTED)?;
        if !matches!(path, NtPath::File { .. }) {
            return Err(NtStatus::NOT_SUPPORTED);
        }
        let volume = |r: &Root| ::registry::tree::eq_fold(&s.substitute, &volume_name(*r));
        let kind = match [Root::C, Root::Z].iter().any(volume) {
            _ if !s.mount_point => Kind::Absolute,
            true => Kind::Volume,
            false => Kind::Junction,
        };
        let host = b.vfs.host_path(&path)?;
        Link { kind, directory: f.is_dir, body: host.strip_prefix(b"/").unwrap_or(&host).to_vec() }
    };
    let (parent, name, now) = place(&b.vfs, f, &meta)?;
    // Mount points are the prefix's: none is made among the host's files,
    // which a folder of C: can lead to as well (a mounted Z:, a host symlink).
    let own = || Vfs::fd_path(&parent).is_some_and(|p| b.vfs.dos_path(&p).starts_with("C:"));
    if link.kind == Kind::Volume && !(f.nt_path().root() == Some(Root::C) && own()) {
        return Err(NtStatus::NOT_SUPPORTED);
    }
    // Remembered first: a folder in the list that is no mounted folder is
    // left out, but one that is not in it is never found.
    if link.kind == Kind::Volume {
        let root = volume_of(&b.vfs, &link);
        remember_folder(b, &f.nt_path(), Some(root))?;
    }
    sys::fs::unlink_in(parent.as_fd(), &name, now.is_dir()).map_err(|e| crate::files::io_status(&e))?;
    sys::fs::symlink_in(&encode(&link), parent.as_fd(), &name).map_err(|e| crate::files::io_status(&e))
}

/// The directory and the name on the host that `f`, whose metadata is `meta`,
/// is open by, which must still be that file.
fn place(vfs: &Vfs, f: &FileObject, meta: &std::fs::Metadata) -> Result<(File, Vec<u8>, sys::fs::Stat), NtStatus> {
    let (parent, name) = match f.host.lock().unwrap_or_else(|p| p.into_inner()).as_ref() {
        Some(h) => (h.parent.try_clone().map_err(|_| NtStatus::INSUFFICIENT_RESOURCES)?, h.name.clone()),
        None => vfs.locate(&f.nt_path())?,
    };
    let now = sys::fs::lstat_in(parent.as_fd(), &name).map_err(|_| NtStatus::OBJECT_NAME_NOT_FOUND)?;
    if (now.dev(), now.ino()) != (meta.dev(), meta.ino()) {
        return Err(NtStatus::OBJECT_NAME_NOT_FOUND);
    }
    Ok((parent, name, now))
}

/// `FSCTL_DELETE_REPARSE_POINT` (Learn): the input is the header with the
/// reparse point's tag and no data. An empty file or directory stays, as it
/// was before the reparse point was made.
fn delete(b: &mut NtLayer, f: &FileObject, access: Access, input: &[u8]) -> Result<(), NtStatus> {
    if access.0 & (acc::FILE_WRITE_DATA | acc::FILE_WRITE_ATTRIBUTES) == 0 {
        return Err(NtStatus::ACCESS_DENIED);
    }
    let Some((&tag, rest)) = input.split_first_chunk::<4>().filter(|_| input.len() == rp::HEADER) else {
        return Err(NtStatus::IO_REPARSE_DATA_INVALID);
    };
    if rest[..2] != [0, 0] {
        return Err(NtStatus::IO_REPARSE_DATA_INVALID);
    }
    let tag = u32::from_le_bytes(tag);
    if tag <= 1 {
        return Err(NtStatus::IO_REPARSE_TAG_INVALID);
    }
    let link = link_of(f).ok_or(NtStatus::NOT_A_REPARSE_POINT)?;
    if link.kind.tag() != tag {
        return Err(NtStatus::IO_REPARSE_TAG_MISMATCH);
    }
    let io = |e: std::io::Error| crate::files::io_status(&e);
    let (parent, name, _) = place(&b.vfs, f, &f.file.metadata().map_err(io)?)?;
    let parent = parent.as_fd();
    sys::fs::unlink_in(parent, &name, false).map_err(io)?;
    let made = if link.directory {
        sys::fs::mkdir_in(parent, &name, 0o777)
    } else {
        use sys::fs::flags::{O_CREAT, O_EXCL, O_WRONLY};
        sys::fs::open_at(parent, &name, O_CREAT | O_EXCL | O_WRONLY, 0o666).map(|_| ())
    };
    if let Err(e) = made {
        // Put back as it was, as far as the host lets it.
        let _ = sys::fs::symlink_in(&encode(&link), parent, &name);
        return Err(io(e));
    }
    if link.kind == Kind::Volume {
        remember_folder(b, &f.nt_path(), None)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn w(s: &str) -> Vec<u16> {
        s.encode_utf16().collect()
    }

    fn buffer(substitute: &str, print: &str, flags: u32) -> Vec<u8> {
        let (s, p) = (w(substitute), w(print));
        let mut v = build(&Symlink { mount_point: false, substitute: s, print: p, relative: flags & 1 != 0 });
        v[16..20].copy_from_slice(&flags.to_le_bytes());
        v
    }

    #[test]
    fn host_text_round_trips_and_ordinary_symlinks_are_not_links() {
        for (kind, directory, body) in [
            (Kind::Absolute, false, &b"home/u/t.txt"[..]),
            (Kind::Absolute, true, b""),
            (Kind::Relative, false, b"./t.txt"),
            (Kind::Relative, true, b"/??/C:"),
            (Kind::Junction, true, b"home/u"),
            (Kind::Junction, true, b""),
            (Kind::Volume, true, b"home/u/prefix/drive_c"),
            (Kind::Volume, true, b""),
        ] {
            let l = Link { kind, directory, body: body.to_vec() };
            assert_eq!(decode(&encode(&l)), Some(l));
        }
        // The cli's profile links and other host symlinks stay transparent.
        for t in [&b"./AppData/Roaming"[..], b"../x", b"/home/u", b"t.txt", b"./Documents"] {
            assert_eq!(decode(t), None, "{t:?}");
        }
        // The text resolves on the host as the target.
        assert_eq!(encode(&Link { kind: Kind::Absolute, directory: false, body: b"tmp/t".to_vec() }), b"/./././tmp/t");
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
        let s = Symlink { mount_point: false, substitute: w(r"\??\C:\t.txt"), print: w(r"C:\t.txt"), relative: false };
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
    fn a_mount_point_has_no_flags_and_each_name_a_nul() {
        let s = Symlink { mount_point: true, substitute: w(r"\??\C:\d"), print: w(r"C:\d"), relative: false };
        let v = build(&s);
        assert_eq!(v[..4], rp::TAG_MOUNT_POINT.to_le_bytes());
        assert_eq!(v.len(), rp::MOUNT_POINT_PATHS + 2 * (8 + 1 + 4 + 1));
        assert_eq!(parse(&v), Ok(s.clone()));
        assert_eq!(parse(&v[..15]), Err(NtStatus::IO_REPARSE_DATA_INVALID));
        let mut names = v.clone();
        names[10] = 0xF0;
        assert_eq!(parse(&names), Err(NtStatus::IO_REPARSE_DATA_INVALID), "a name past the end");
        assert_eq!(
            String::from_utf16(&volume_name(Root::Z)).unwrap(),
            r"\??\Volume{884abbfd-a64b-4ae3-b52d-fd82bf20c6e5}\"
        );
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
        assert_eq!(parse(&v).map(|s| s.mount_point), Ok(true), "a mount point has its names earlier");
        v[0..4].copy_from_slice(&0x8000_0017u32.to_le_bytes());
        assert_eq!(parse(&v), Err(NtStatus::NOT_SUPPORTED), "another tag");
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
