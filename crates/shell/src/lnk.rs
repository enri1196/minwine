//! Shell links: the Shell Link Binary File Format of [MS-SHLLINK] (D748).
//!
//! [`write`] lays out a `.lnk` file for a local file-system target into a
//! caller's buffer: the `ShellLinkHeader`, a `LinkInfo` with the target's
//! volume and local path, a Unicode `WORKING_DIR` string, and the extra
//! data's terminal block. It writes no `LinkTargetIDList`: MS-SHLLINK
//! leaves the item IDs' contents to each shell data source (§2.2.2), and
//! minwine's ID lists are its own (D348). shell32's `SHAddToRecentDocs`
//! uses it. [`write_link`] is the same for a [`Link`] with the strings,
//! icon and hot key a program gives its shortcut, which shell32's
//! `IShellLink` saves, and [`read`] is the reader it loads one with
//! (D1121).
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
    pub const HAS_EXP_STRING: u32 = 0x200;
}

/// `EnvironmentVariableDataBlock` (§2.5.4): its size and signature, and
/// the units of its two fixed-size strings.
pub const ENVIRONMENT_BLOCK_SIZE: u32 = 0x314;
pub const ENVIRONMENT_SIGNATURE: u32 = 0xA000_0001;
pub const ENVIRONMENT_UNITS: usize = 260;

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

/// `PropertyStoreDataBlock`'s signature (§2.5.7), and the version of the
/// property storages in it ([MS-PROPSTORE] §2.2, "1SPS").
pub const PROPERTY_STORE_SIGNATURE: u32 = 0xA000_0009;
pub const PROPERTY_STORAGE_VERSION: u32 = 0x5350_5331;

/// A property of the link ([MS-PROPSTORE] §2.3.2: one named by a number)
/// and its value, a `TypedPropertyValue` ([MS-OLEPS] §2.15).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Property<'a> {
    pub format: Guid,
    pub id: u32,
    pub value: Value<'a>,
}

/// The types of value this module writes and reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Value<'a> {
    /// `VT_LPWSTR`, without the NUL.
    Wide(&'a [u16]),
    /// `VT_BOOL`.
    Bool(bool),
    /// `VT_UI4`.
    U32(u32),
    /// `VT_CLSID`.
    Clsid(Guid),
}

/// The VARTYPEs of [`Value`]'s.
pub mod vt {
    pub const BOOL: u16 = 0x0B;
    pub const UI4: u16 = 0x13;
    pub const LPWSTR: u16 = 0x1F;
    pub const CLSID: u16 = 0x48;
}

impl Value<'_> {
    /// The bytes of the value in the file, after its type.
    fn size(&self) -> Option<usize> {
        match self {
            Value::Wide(s) => wide_bytes(s.len())?.checked_next_multiple_of(4)?.checked_add(4),
            Value::Bool(_) | Value::U32(_) => Some(4),
            Value::Clsid(_) => Some(16),
        }
    }

    /// The type, its padding and the value.
    fn put(&self, o: &mut impl Sink) -> Option<()> {
        let mut ty = |t: u16| o.put(&u32::from(t));
        match self {
            Value::Wide(s) => {
                ty(vt::LPWSTR)?;
                o.put(&u32_of(s.len() + 1)?)?;
                wide_z(o, s)?;
                if s.len().is_multiple_of(2) { o.put(&0u16) } else { Some(()) }
            }
            Value::Bool(b) => {
                ty(vt::BOOL)?;
                o.put(&if *b { 0xFFFFu32 } else { 0 })
            }
            Value::U32(v) => {
                ty(vt::UI4)?;
                o.put(v)
            }
            Value::Clsid(g) => {
                ty(vt::CLSID)?;
                o.put(g)
            }
        }
    }
}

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

/// A link with everything a shortcut sets. An empty string is one the
/// file does not have.
#[derive(Clone, Copy, Debug)]
pub struct Link<'a> {
    /// The target, when it is a local file's path.
    pub target: Option<Target<'a>>,
    /// The target's path with environment variables in it, or one that has
    /// no `target`: written as an `EnvironmentVariableDataBlock`.
    pub environment: Option<Str<'a>>,
    pub name: &'a [u16],
    pub relative_path: &'a [u16],
    pub working_dir: &'a [u16],
    pub arguments: &'a [u16],
    pub icon_location: &'a [u16],
    pub icon_index: i32,
    pub show_command: u32,
    pub hot_key: u16,
    pub properties: &'a [Property<'a>],
}

impl<'a> Link<'a> {
    /// A link with nothing set.
    pub const EMPTY: Link<'static> = Link {
        target: None,
        environment: None,
        name: &[],
        relative_path: &[],
        working_dir: &[],
        arguments: &[],
        icon_location: &[],
        icon_index: 0,
        show_command: SW_SHOWNORMAL,
        hot_key: 0,
        properties: &[],
    };

    /// The plain link to `target`: its folder is the working directory.
    pub fn to(target: Target<'a>) -> Link<'a> {
        let dir = working_dir(target.path.wide).filter(|w| w.len() <= MAX_STRING).unwrap_or(&[]);
        Link { target: Some(target), working_dir: dir, ..Link::EMPTY }
    }

    /// The StringData, in the file's order (§2.4), each with its flag.
    fn strings(&self) -> [(u32, &'a [u16]); 5] {
        [
            (flags::HAS_NAME, self.name),
            (flags::HAS_RELATIVE_PATH, self.relative_path),
            (flags::HAS_WORKING_DIR, self.working_dir),
            (flags::HAS_ARGUMENTS, self.arguments),
            (flags::HAS_ICON_LOCATION, self.icon_location),
        ]
    }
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
    size_of_link(&Link::to(*t))
}

/// The bytes a [`write_link`] of `l` takes.
pub fn size_of_link(l: &Link) -> Option<usize> {
    let mut sink = Counter(0);
    lay_out(l, &mut sink)?;
    Some(sink.0)
}

/// Write the link to `t` at the start of `out`; the bytes written, or
/// `None` if they do not fit (or a size field would overflow).
pub fn write(t: &Target, out: &mut [u8]) -> Option<usize> {
    write_link(&Link::to(*t), out)
}

/// [`write`] for a whole [`Link`].
pub fn write_link(l: &Link, out: &mut [u8]) -> Option<usize> {
    let mut o = Buf { b: out, n: 0 };
    lay_out(l, &mut o)?;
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

fn lay_out(l: &Link, o: &mut impl Sink) -> Option<()> {
    let mut link_flags = flags::IS_UNICODE;
    if l.target.is_some() {
        link_flags |= flags::HAS_LINK_INFO;
    }
    if l.environment.is_some() {
        link_flags |= flags::HAS_EXP_STRING;
    }
    link_flags |= l.strings().into_iter().filter(|(_, s)| !s.is_empty()).fold(0, |a, (f, _)| a | f);
    // A target that is not there has no attributes, times or size.
    let (attr, creation, access, write, size) =
        l.target.map_or((0, 0, 0, 0, 0), |t| (t.attributes, t.creation, t.access, t.write, t.size));
    o.put(&ShellLinkHeader {
        header_size: HEADER_SIZE,
        link_clsid: CLSID,
        link_flags,
        file_attributes: attributes(attr),
        creation_time: FileTime::from_ticks(creation),
        access_time: FileTime::from_ticks(access),
        write_time: FileTime::from_ticks(write),
        // "the least significant 32 bits of the link target file size".
        file_size: size as u32,
        icon_index: l.icon_index,
        show_command: l.show_command,
        hot_key: l.hot_key,
        reserved1: 0,
        reserved2: 0,
        reserved3: 0,
    })?;
    if let Some(t) = &l.target {
        link_info(t, o)?;
    }
    for (_, s) in l.strings().into_iter().filter(|(_, s)| !s.is_empty()) {
        // StringData: CountCharacters, then the units, no NUL (§2.4).
        o.put(&u16::try_from(s.len()).ok()?)?;
        s.iter().try_for_each(|c| o.put(c))?;
    }
    if let Some(e) = &l.environment {
        environment(e, o)?;
    }
    if !l.properties.is_empty() {
        property_store(l.properties, o)?;
    }
    // ExtraData ends with the TerminalBlock (§2.5).
    o.put(&0u32)
}

/// The properties of `p` in the format id of its element `i`, when that is
/// the first element with it.
fn format_of<'a>(p: &'a [Property<'a>], i: usize) -> Option<impl Iterator<Item = &'a Property<'a>> + Clone> {
    let f = p[i].format;
    p[..i].iter().all(|q| q.format != f).then(|| p[i..].iter().filter(move |q| q.format == f))
}

/// The sizes of a property: the value's with its size, id and reserved
/// byte.
fn property_size(p: &Property) -> Option<usize> {
    // ValueSize, Id, Reserved and the type.
    p.value.size()?.checked_add(4 + 4 + 1 + 4)
}

/// `PropertyStoreDataBlock` (§2.5.7): one property storage for each format
/// id, then an empty one ([MS-PROPSTORE] §2.1).
fn property_store(p: &[Property], o: &mut impl Sink) -> Option<()> {
    // StorageSize, Version, the format id and the last value's zero size.
    let storage = |i| match format_of(p, i) {
        Some(mut of) => of.try_fold(4 + 4 + 16 + 4usize, |n, q| n.checked_add(property_size(q)?)).map(Some),
        None => Some(None),
    };
    let all = (0..p.len()).try_fold(0usize, |n, i| n.checked_add(storage(i)?.unwrap_or(0)))?;
    o.put(&u32_of(all.checked_add(4 + 4 + 4)?)?)?;
    o.put(&PROPERTY_STORE_SIGNATURE)?;
    for i in 0..p.len() {
        let (Some(size), Some(of)) = (storage(i)?, format_of(p, i)) else { continue };
        o.put(&u32_of(size)?)?;
        o.put(&PROPERTY_STORAGE_VERSION)?;
        o.put(&p[i].format)?;
        for q in of {
            o.put(&u32_of(property_size(q)?)?)?;
            o.put(&q.id)?;
            o.put(&0u8)?;
            q.value.put(o)?;
        }
        o.put(&0u32)?;
    }
    o.put(&0u32)
}

/// `EnvironmentVariableDataBlock` (§2.5.4): both strings NUL-terminated in
/// fixed fields; `None` for one that does not fit.
fn environment(e: &Str, o: &mut impl Sink) -> Option<()> {
    if e.wide.len() >= ENVIRONMENT_UNITS || e.ansi.len() >= ENVIRONMENT_UNITS {
        return None;
    }
    o.put(&ENVIRONMENT_BLOCK_SIZE)?;
    o.put(&ENVIRONMENT_SIGNATURE)?;
    (0..ENVIRONMENT_UNITS).try_for_each(|i| o.put(e.ansi.get(i).unwrap_or(&0)))?;
    (0..ENVIRONMENT_UNITS).try_for_each(|i| o.put(e.wide.get(i).unwrap_or(&0)))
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

// ------------------------------------------------------------ reading

/// A string of a link file as its bytes: UTF-16 at any alignment, or the
/// code page's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Text<'a> {
    Wide(&'a [u8]),
    Ansi(&'a [u8]),
}

impl Text<'_> {
    pub fn is_empty(&self) -> bool {
        matches!(self, Text::Wide([]) | Text::Ansi([]))
    }
}

/// What a link file holds, its strings still in the file's bytes.
#[derive(Clone, Copy, Debug, Default)]
pub struct Read<'a> {
    pub header: ShellLinkHeader,
    /// The `IDList` with its `TerminalID`, empty without one.
    pub id_list: &'a [u8],
    /// The target's path is `base`, then `suffix`; `base` is the local
    /// path, or with `network` a share's name that a `\` follows.
    pub base: Text<'a>,
    pub suffix: Text<'a>,
    pub network: bool,
    pub name: Text<'a>,
    pub relative_path: Text<'a>,
    pub working_dir: Text<'a>,
    pub arguments: Text<'a>,
    pub icon_location: Text<'a>,
    /// The target's path with environment variables in it.
    pub environment: Text<'a>,
    /// The property storages, for [`properties`].
    pub property_store: &'a [u8],
}

impl Default for Text<'_> {
    fn default() -> Self {
        Text::Wide(&[])
    }
}

/// The next `T` of `rest`, which then starts after it.
fn take<T: Plain>(rest: &mut &[u8]) -> Option<T> {
    let v = T::read_from(rest)?;
    *rest = &rest[T::SIZE..];
    Some(v)
}

/// The next `n` bytes of `rest`, which then starts after them.
fn take_bytes<'a>(rest: &mut &'a [u8], n: usize) -> Option<&'a [u8]> {
    let (v, after) = rest.split_at_checked(n)?;
    *rest = after;
    Some(v)
}

/// The next structure of `rest` that begins with its own size in 32 bits,
/// that field not counted in the bytes; `None` for one smaller than the
/// field or larger than what is left.
fn take_sized<'a>(rest: &mut &'a [u8]) -> Option<&'a [u8]> {
    let n = u32::read_from(rest)? as usize;
    take_bytes(rest, n)?.get(u32::SIZE..)
}

/// The bytes of the UTF-16 string `s` up to its NUL.
fn before_nul(s: &[u8]) -> Option<&[u8]> {
    let n = s.as_chunks::<2>().0.iter().position(|c| *c == [0, 0])?;
    Some(&s[..2 * n])
}

/// The NUL-terminated string at `offset` in `b`.
fn ansi_at(b: &[u8], offset: u32) -> Option<Text<'_>> {
    let s = b.get(offset as usize..)?;
    Some(Text::Ansi(&s[..s.iter().position(|&c| c == 0)?]))
}

fn wide_at(b: &[u8], offset: u32) -> Option<Text<'_>> {
    before_nul(b.get(offset as usize..)?).map(Text::Wide)
}

/// Read a link file; `None` when it is not one or a structure does not fit
/// in it.
pub fn read(b: &[u8]) -> Option<Read<'_>> {
    let mut r = Read { header: ShellLinkHeader::read_from(b)?, ..Read::default() };
    if !is_shell_link(b) {
        return None;
    }
    let has = |f: u32| r.header.link_flags & f != 0;
    let mut rest = b.get(ShellLinkHeader::SIZE..)?;
    if has(flags::HAS_LINK_TARGET_ID_LIST) {
        let n = take::<u16>(&mut rest)?;
        r.id_list = take_bytes(&mut rest, n.into())?;
    }
    if has(flags::HAS_LINK_INFO) {
        let n = u32::read_from(rest)? as usize;
        (r.base, r.suffix, r.network) = read_info(take_bytes(&mut rest, n)?)?;
    }
    let mut string = |f: u32| -> Option<Text<'_>> {
        if !has(f) {
            return Some(Text::default());
        }
        let n = usize::from(take::<u16>(&mut rest)?);
        Some(if has(flags::IS_UNICODE) {
            Text::Wide(take_bytes(&mut rest, 2 * n)?)
        } else {
            Text::Ansi(take_bytes(&mut rest, n)?)
        })
    };
    let name = string(flags::HAS_NAME)?;
    let relative_path = string(flags::HAS_RELATIVE_PATH)?;
    let working_dir = string(flags::HAS_WORKING_DIR)?;
    let arguments = string(flags::HAS_ARGUMENTS)?;
    let icon_location = string(flags::HAS_ICON_LOCATION)?;
    // The extra data, up to its terminal block or the file's end.
    while let Some(mut block) = take_sized(&mut rest) {
        match take::<u32>(&mut block) {
            Some(ENVIRONMENT_SIGNATURE) => {
                // The code page's form, then the UTF-16 one.
                take_bytes(&mut block, ENVIRONMENT_UNITS)?;
                let wide = take_bytes(&mut block, 2 * ENVIRONMENT_UNITS)?;
                r.environment = Text::Wide(before_nul(wide).unwrap_or(wide));
            }
            Some(PROPERTY_STORE_SIGNATURE) => r.property_store = block,
            Some(_) => {}
            None => break,
        }
    }
    Some(Read { name, relative_path, working_dir, arguments, icon_location, ..r })
}

/// The path of the `LinkInfo` `b`: its two parts, and whether the first is
/// a share's name.
fn read_info(b: &[u8]) -> Option<(Text<'_>, Text<'_>, bool)> {
    const COMMON_NETWORK_RELATIVE_LINK: u32 = 0x2;
    let mut rest = b;
    let h: LinkInfoHeader = take(&mut rest)?;
    // LocalBasePathOffsetUnicode and CommonPathSuffixOffsetUnicode.
    let unicode: Option<[u32; 2]> =
        if h.link_info_header_size >= LINK_INFO_HEADER_UNICODE { Some(take(&mut rest)?) } else { None };
    let suffix = match unicode {
        Some([_, suffix]) => wide_at(b, suffix)?,
        None => ansi_at(b, h.common_path_suffix_offset)?,
    };
    if h.link_info_flags & VOLUME_ID_AND_LOCAL_BASE_PATH != 0 {
        let base = match unicode {
            Some([base, _]) => wide_at(b, base)?,
            None => ansi_at(b, h.local_base_path_offset)?,
        };
        return Some((base, suffix, false));
    }
    if h.link_info_flags & COMMON_NETWORK_RELATIVE_LINK == 0 {
        return Some((Text::default(), suffix, false));
    }
    // CommonNetworkRelativeLink (§2.3.2), with a sixth field,
    // NetNameOffsetUnicode, when NetNameOffset leaves room for it.
    let net = b.get(h.common_network_relative_link_offset as usize..)?;
    let mut rest = net;
    let [_size, _flags, net_name, _device_name, _provider]: [u32; 5] = take(&mut rest)?;
    let name =
        if net_name as usize > <[u32; 5]>::SIZE { wide_at(net, take(&mut rest)?)? } else { ansi_at(net, net_name)? };
    Some((name, suffix, true))
}

/// A property read: its format id, its id, its type and the bytes of its
/// value (at least those).
pub type ReadProperty<'a> = (Guid, u32, u16, &'a [u8]);

/// The properties named by a number in the storages `b`, up to the first
/// that does not fit. Those of the format id for names are left out.
pub fn properties(b: &[u8]) -> impl Iterator<Item = ReadProperty<'_>> {
    const NAMED: Guid = guid(0xD5CD_D505, 0x2E9C, 0x101B, [0x93, 0x97, 0x08, 0x00, 0x2B, 0x2C, 0xF9, 0xAE]);
    // The storages after the current one, and the rest of that one with its
    // format id.
    let (mut rest, mut at) = (b, None::<(Guid, &[u8])>);
    core::iter::from_fn(move || {
        loop {
            let Some((format, values)) = &mut at else {
                let mut storage = take_sized(&mut rest)?;
                let version: u32 = take(&mut storage)?;
                let format: Guid = take(&mut storage)?;
                at = (version == PROPERTY_STORAGE_VERSION && format != NAMED).then_some((format, storage));
                continue;
            };
            match take_sized(values).and_then(property) {
                Some((id, ty, value)) => return Some((*format, id, ty, value)),
                None => at = None,
            }
        }
    })
}

/// The id, the type and the value's bytes of a property after its size.
fn property(mut v: &[u8]) -> Option<(u32, u16, &[u8])> {
    let id = take(&mut v)?;
    let _reserved: u8 = take(&mut v)?;
    let [ty, _padding]: [u16; 2] = take(&mut v)?;
    Some((id, ty, v))
}

/// The units of a `VT_LPWSTR` value's bytes, up to its NUL.
pub fn wide_value(mut b: &[u8]) -> Option<Text<'_>> {
    let units: u32 = take(&mut b)?;
    let s = take_bytes(&mut b, (units as usize).checked_mul(2)?)?;
    Some(Text::Wide(before_nul(s).unwrap_or(s)))
}
