//! Shell links: the Shell Link Binary File Format of [MS-SHLLINK] (D748).
//!
//! [`write`] lays out a `.lnk` file for a local file-system target into a
//! caller's buffer: the `ShellLinkHeader`, a `LinkInfo` with the target's
//! volume and local path, a Unicode `WORKING_DIR` string, and the extra
//! data's terminal block. It writes no `LinkTargetIDList`: MS-SHLLINK
//! leaves the item IDs' contents to each shell data source (§2.2.2), and
//! minwine's ID lists are its own (D348). shell32's `SHAddToRecentDocs`
//! uses it; a later `IShellLink` can too.
//!
//! The fixed parts are `nt_types::abi`'s typed structures; this module
//! only decides which are present, their offsets and the strings after
//! them. The caller supplies what needs the system: the path in the
//! process code page (and whether that form is exact), the target's
//! attributes, times and size, and its volume.

use nt_types::abi::{FileTime, Guid, LinkInfoHeader, Plain, ShellLinkHeader, VolumeIdHeader};

use crate::known::{PathBuf, guid};
use crate::text::BACKSLASH;

/// `HeaderSize`: "This value MUST be 0x0000004C" (§2.1).
pub const HEADER_SIZE: u32 = 0x4C;

/// `LinkCLSID`, `CLSID_ShellLink`: 00021401-0000-0000-C000-000000000046 (§2.1).
pub const CLSID: Guid = guid(0x0002_1401, 0, 0, [0xC0, 0, 0, 0, 0, 0, 0, 0x46]);

/// `LinkFlags` bits (§2.1.1) this module writes or a reader checks.
pub mod flags {
    pub const HAS_LINK_TARGET_ID_LIST: u32 = 0x1;
    pub const HAS_LINK_INFO: u32 = 0x2;
    pub const HAS_NAME: u32 = 0x4;
    pub const HAS_RELATIVE_PATH: u32 = 0x8;
    pub const HAS_WORKING_DIR: u32 = 0x10;
    pub const HAS_ARGUMENTS: u32 = 0x20;
    pub const HAS_ICON_LOCATION: u32 = 0x40;
    pub const IS_UNICODE: u32 = 0x80;
}

/// `LinkInfoFlags`' `VolumeIDAndLocalBasePath` (§2.3).
pub const VOLUME_ID_AND_LOCAL_BASE_PATH: u32 = 0x1;

/// `LinkInfoHeaderSize` without and with the Unicode offsets (§2.3).
pub const LINK_INFO_HEADER: u32 = 0x1C;
pub const LINK_INFO_HEADER_UNICODE: u32 = 0x24;

/// `VolumeLabelOffset` for a label in the code page, right after the
/// fixed part, and the value that means "see `VolumeLabelOffsetUnicode`",
/// which is then also where the Unicode label starts (§2.3.1).
pub const VOLUME_LABEL_OFFSET: u32 = 0x10;
pub const VOLUME_LABEL_OFFSET_UNICODE: u32 = 0x14;

/// `ShowCommand`'s `SW_SHOWNORMAL` (§2.1).
pub const SW_SHOWNORMAL: u32 = 1;

/// A StringData structure's longest string: "MUST NOT be greater than
/// 260" (§2.4).
pub const MAX_STRING: usize = 260;

/// The `FileAttributesFlags` bits §2.1.2 defines: `READONLY` to
/// `ENCRYPTED` without the two reserved bits (0x8 and 0x40), which "MUST
/// be zero", as must every bit from 0x8000 up.
pub const ATTRIBUTE_BITS: u32 = 0x7FB7;

/// `FILE_ATTRIBUTE_NORMAL`: "If this bit is 1, all other bits in this
/// structure MUST be clear."
pub const FILE_ATTRIBUTE_NORMAL: u32 = 0x80;

/// A string in both encodings the format uses: UTF-16, and the process
/// code page ("the system default code page"), without terminators.
/// `exact` is true when the code page form represents every character
/// (no default character was used).
#[derive(Clone, Copy, Debug)]
pub struct Str<'a> {
    pub wide: &'a [u16],
    pub ansi: &'a [u8],
    pub exact: bool,
}

/// The volume the target is on (§2.3.1).
#[derive(Clone, Copy, Debug)]
pub struct Volume<'a> {
    /// `DRIVE_FIXED` (3) and the other `GetDriveType` values.
    pub drive_type: u32,
    pub serial: u32,
    pub label: Str<'a>,
}

/// What a link to a local file or folder records.
#[derive(Clone, Copy, Debug)]
pub struct Target<'a> {
    /// The full path, `X:\...`, as [`target_path`] accepts it.
    pub path: Str<'a>,
    /// The target's `FILE_ATTRIBUTE_*` bits (masked by [`attributes`]).
    pub attributes: u32,
    /// FILETIMEs, UTC.
    pub creation: u64,
    pub access: u64,
    pub write: u64,
    pub size: u64,
    pub volume: Volume<'a>,
}

/// The header's `FileAttributes` for a target's attributes: only the bits
/// §2.1.2 defines, and `FILE_ATTRIBUTE_NORMAL` only alone.
pub fn attributes(a: u32) -> u32 {
    let a = a & ATTRIBUTE_BITS;
    if a != FILE_ATTRIBUTE_NORMAL { a & !FILE_ATTRIBUTE_NORMAL } else { a }
}

/// `path` without trailing separators (a root keeps its own), when it is
/// a drive path with at least one component below the root (`X:\name`);
/// `None` for a drive root, a relative, UNC or device path.
pub fn target_path(path: &[u16]) -> Option<&[u16]> {
    let mut n = path.len();
    while n > 3 && path[n - 1] == BACKSLASH {
        n -= 1;
    }
    let p = &path[..n];
    let drive = p.first().is_some_and(|&c| c < 0x80 && (c as u8).is_ascii_alphabetic());
    let rooted = p.get(1) == Some(&u16::from(b':')) && p.get(2) == Some(&BACKSLASH);
    (drive && rooted && n > 3).then_some(p)
}

/// The last component of `path` (after its last `\`).
pub fn file_name(path: &[u16]) -> &[u16] {
    path.rsplit(|&c| c == BACKSLASH).next().unwrap_or(path)
}

/// The working directory written for `path`: its parent folder, a drive
/// root with its `\` (`C:\docs` for `C:\docs\a.pdf`, `C:\` for
/// `C:\a.pdf`); `None` without a separator.
pub fn working_dir(path: &[u16]) -> Option<&[u16]> {
    let i = path.iter().rposition(|&c| c == BACKSLASH)?;
    Some(if i == 2 && path.get(1) == Some(&u16::from(b':')) { &path[..3] } else { &path[..i] })
}

/// The extension of `path`'s last component, its `.` included; empty
/// when it has none.
pub fn extension(path: &[u16]) -> &[u16] {
    let name = file_name(path);
    match name.iter().rposition(|&c| c == u16::from(b'.')) {
        Some(i) => &name[i..],
        None => &[],
    }
}

/// Is `path` an `.exe` file's (ASCII case-insensitive)?
pub fn is_exe(path: &[u16]) -> bool {
    let e = extension(path);
    e.len() == 4 && e.iter().zip(".exe".bytes()).all(|(&c, b)| c < 0x80 && (c as u8).to_ascii_lowercase() == b)
}

/// Does `name` end in `.lnk` (ASCII case-insensitive)?
pub fn has_lnk_suffix(name: &[u16]) -> bool {
    name.len() > 4 && {
        let e = &name[name.len() - 4..];
        e.iter().zip(".lnk".bytes()).all(|(&c, b)| c < 0x80 && (c as u8).to_ascii_lowercase() == b)
    }
}

/// The link's file name for `path` into `out`: its last component and
/// `.lnk` (D748 §3). False if the component is empty or does not fit.
pub fn link_name(path: &[u16], out: &mut PathBuf) -> bool {
    let name = file_name(path);
    out.clear();
    !name.is_empty() && name.iter().all(|&c| out.push(c)) && out.push_str(".lnk")
}

/// Are `head`'s first bytes a `ShellLinkHeader`: `HeaderSize` 0x4C and
/// the `LinkCLSID`?
pub fn is_shell_link(head: &[u8]) -> bool {
    ShellLinkHeader::read_from(head).is_some_and(|h| h.header_size == HEADER_SIZE && h.link_clsid == CLSID)
}

/// The bytes a [`write`] of `t` takes.
pub fn size_of(t: &Target) -> Option<usize> {
    let mut sink = Counter(0);
    lay_out(t, &mut sink)?;
    Some(sink.0)
}

/// Write the link to `t` at the start of `out`; the bytes written, or
/// `None` if they do not fit (or a size field would overflow).
pub fn write(t: &Target, out: &mut [u8]) -> Option<usize> {
    let mut o = Buf { b: out, n: 0 };
    lay_out(t, &mut o)?;
    Some(o.n)
}

// ------------------------------------------------------------ layout

/// Where the bytes go: a buffer, or a count.
trait Sink {
    fn put<T: Plain>(&mut self, v: &T) -> Option<()>;
}

struct Buf<'a> {
    b: &'a mut [u8],
    n: usize,
}

impl Sink for Buf<'_> {
    fn put<T: Plain>(&mut self, v: &T) -> Option<()> {
        let end = self.n.checked_add(T::SIZE)?;
        v.write_to(self.b.get_mut(self.n..end)?);
        self.n = end;
        Some(())
    }
}

struct Counter(usize);

impl Sink for Counter {
    fn put<T: Plain>(&mut self, _v: &T) -> Option<()> {
        self.0 = self.0.checked_add(T::SIZE)?;
        Some(())
    }
}

/// A code page string and its NUL.
fn ansi_z(o: &mut impl Sink, s: &[u8]) -> Option<()> {
    s.iter().try_for_each(|b| o.put(b))?;
    o.put(&0u8)
}

/// A UTF-16 string and its NUL.
fn wide_z(o: &mut impl Sink, s: &[u16]) -> Option<()> {
    s.iter().try_for_each(|c| o.put(c))?;
    o.put(&0u16)
}

fn u32_of(n: usize) -> Option<u32> {
    u32::try_from(n).ok()
}

/// Bytes of a NUL-terminated UTF-16 string of `n` units.
fn wide_bytes(n: usize) -> Option<usize> {
    n.checked_add(1)?.checked_mul(2)
}

fn lay_out(t: &Target, o: &mut impl Sink) -> Option<()> {
    let wd = working_dir(t.path.wide).filter(|w| w.len() <= MAX_STRING);
    let mut link_flags = flags::HAS_LINK_INFO | flags::IS_UNICODE;
    if wd.is_some() {
        link_flags |= flags::HAS_WORKING_DIR;
    }
    o.put(&ShellLinkHeader {
        header_size: HEADER_SIZE,
        link_clsid: CLSID,
        link_flags,
        file_attributes: attributes(t.attributes),
        creation_time: FileTime::from_ticks(t.creation),
        access_time: FileTime::from_ticks(t.access),
        write_time: FileTime::from_ticks(t.write),
        // "the least significant 32 bits of the link target file size".
        file_size: t.size as u32,
        icon_index: 0,
        show_command: SW_SHOWNORMAL,
        hot_key: 0,
        reserved1: 0,
        reserved2: 0,
        reserved3: 0,
    })?;
    link_info(t, o)?;
    if let Some(w) = wd {
        // StringData: CountCharacters, then the units, no NUL (§2.4).
        o.put(&(w.len() as u16))?;
        w.iter().try_for_each(|c| o.put(c))?;
    }
    // ExtraData: the TerminalBlock alone (§2.5).
    o.put(&0u32)
}

/// `LinkInfo` (§2.3) with `VolumeIDAndLocalBasePath`: the header, the
/// `VolumeID`, `LocalBasePath`, an empty `CommonPathSuffix`, and the two
/// Unicode strings when the path's code page form is not exact (note <1>).
fn link_info(t: &Target, o: &mut impl Sink) -> Option<()> {
    let unicode = !t.path.exact;
    let header = if unicode { LINK_INFO_HEADER_UNICODE } else { LINK_INFO_HEADER };
    let label = t.volume.label;
    let volume_size = if label.exact {
        VolumeIdHeader::SIZE.checked_add(label.ansi.len())?.checked_add(1)?
    } else {
        (VOLUME_LABEL_OFFSET_UNICODE as usize).checked_add(wide_bytes(label.wide.len())?)?
    };
    let volume_at = header as usize;
    let base_at = volume_at.checked_add(volume_size)?;
    let suffix_at = base_at.checked_add(t.path.ansi.len())?.checked_add(1)?;
    let after = suffix_at.checked_add(1)?;
    let (base_w_at, suffix_w_at, size) = if unicode {
        let suffix_w_at = after.checked_add(wide_bytes(t.path.wide.len())?)?;
        (after, suffix_w_at, suffix_w_at.checked_add(2)?)
    } else {
        (0, 0, after)
    };
    o.put(&LinkInfoHeader {
        link_info_size: u32_of(size)?,
        link_info_header_size: header,
        link_info_flags: VOLUME_ID_AND_LOCAL_BASE_PATH,
        volume_id_offset: u32_of(volume_at)?,
        local_base_path_offset: u32_of(base_at)?,
        common_network_relative_link_offset: 0,
        common_path_suffix_offset: u32_of(suffix_at)?,
    })?;
    if unicode {
        o.put(&u32_of(base_w_at)?)?;
        o.put(&u32_of(suffix_w_at)?)?;
    }
    o.put(&VolumeIdHeader {
        volume_id_size: u32_of(volume_size)?,
        drive_type: t.volume.drive_type,
        drive_serial_number: t.volume.serial,
        volume_label_offset: if label.exact { VOLUME_LABEL_OFFSET } else { VOLUME_LABEL_OFFSET_UNICODE },
    })?;
    if label.exact {
        ansi_z(o, label.ansi)?;
    } else {
        o.put(&VOLUME_LABEL_OFFSET_UNICODE)?;
        wide_z(o, label.wide)?;
    }
    ansi_z(o, t.path.ansi)?;
    // CommonPathSuffix: the empty string.
    o.put(&0u8)?;
    if unicode {
        wide_z(o, t.path.wide)?;
        o.put(&0u16)?;
    }
    Some(())
}
