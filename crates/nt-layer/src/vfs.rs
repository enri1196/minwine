//! C: maps to the persistent prefix drive_c; Z: maps to the host root.
//! Descriptor-relative operations follow ordinary host symlinks (D97).

use std::collections::HashMap;
use std::fmt;
use std::fs::File;
use std::io;
use std::os::fd::{AsFd, OwnedFd};
use std::os::unix::fs::MetadataExt;
use std::path::Path;
use std::sync::Mutex;

use nt_types::NtStatus;
use sys::fs::flags::{O_CREAT, O_DIRECTORY, O_EXCL, O_NONBLOCK, O_RDONLY, O_RDWR, O_WRONLY};

use crate::handles::{DirEntry, HostName};

/// Most entries a directory listing returns (plan §8, invariant 5).
pub const MAX_LISTING: usize = 1 << 16;

/// Longest path component, in UTF-16 units (as NTFS).
pub const MAX_COMPONENT: usize = 255;

/// A top-level directory of the namespace.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Root {
    C,
    Z,
}

impl Root {
    pub fn device_prefix(self) -> &'static str {
        match self {
            Root::C => r"\Device\HarddiskVolume1",
            Root::Z => r"\Device\HarddiskVolume2",
        }
    }

    /// The drive's letter.
    pub fn letter(self) -> u8 {
        match self {
            Root::C => b'C',
            Root::Z => b'Z',
        }
    }

    /// The volume the DOS device name `device`, `Volume{GUID}`, is (D882,
    /// D1304).
    pub fn of_volume_name(device: &str) -> Option<Root> {
        let path: Vec<u16> = r"\\?\".encode_utf16().chain(device.encode_utf16()).chain([b'\\'.into()]).collect();
        let letter = rtl::volume::drive_of_guid_path(path.iter().copied())?;
        [Root::C, Root::Z].into_iter().find(|r| r.letter() == letter)
    }

    /// The DOS path `dos` in the device form `NtQueryVirtualMemory` and
    /// `NtQueryInformationProcess` name files by (D1118); `None` for a path
    /// that is not on `C:` or `Z:`.
    pub fn device_path(dos: &str) -> Option<String> {
        let (root, rest) = [Root::C, Root::Z].into_iter().find_map(|r| {
            let (drive, rest) = dos.split_at_checked(2)?;
            r.prefix().ends_with(&drive.to_ascii_uppercase()).then_some((r, rest))
        })?;
        rest.starts_with('\\').then(|| format!("{}{rest}", root.device_prefix()))
    }

    fn prefix(self) -> &'static str {
        match self {
            Root::C => r"\??\C:",
            Root::Z => r"\??\Z:",
        }
    }
}

/// A normalized NT path: used for NT file semantics (plan §4.4).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum NtPath {
    /// A file or directory under one of the roots. `components` are
    /// validated single names, as the guest spelled them.
    File { root: Root, components: Vec<String>, trailing_separator: bool },
    /// `\??\NUL` or `\Device\Null`.
    NullDevice,
    /// `\Device\NamedPipe\`, the pipe file system's root (D282); also the
    /// path of an anonymous pipe end, which has no name.
    NamedPipeRoot,
    /// `\Device\CNG`, with any sub-path, which the device ignores (D575).
    CngDevice,
    /// A console name (D651 item 2): `\??\CON`, `\??\CONIN$`,
    /// `\??\CONOUT$`, `\Device\ConDrv\CurrentIn`, `CurrentOut`, `Console`.
    Console(crate::console::Name),
    /// A HID collection by its interface name (`\??\hid#...#{...}`, D942),
    /// lower case.
    HidDevice(String),
    /// `\Device\TPM`, the host's TPM (D955).
    TpmDevice,
}

impl fmt::Display for NtPath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            NtPath::File { root, components, .. } => {
                f.write_str(root.prefix())?;
                if components.is_empty() {
                    f.write_str("\\")?;
                }
                for c in components {
                    write!(f, "\\{c}")?;
                }
                Ok(())
            }
            NtPath::NullDevice => f.write_str(r"\Device\Null"),
            NtPath::NamedPipeRoot => f.write_str(r"\Device\NamedPipe\"),
            NtPath::CngDevice => f.write_str(r"\Device\CNG"),
            NtPath::Console(_) => f.write_str(r"\Device\ConDrv"),
            NtPath::HidDevice(name) => write!(f, r"\??\{name}"),
            NtPath::TpmDevice => f.write_str(r"\Device\TPM"),
        }
    }
}

impl NtPath {
    /// The drive of a file's or directory's path.
    pub fn root(&self) -> Option<Root> {
        if let NtPath::File { root, .. } = self { Some(*root) } else { None }
    }

    /// This path with `rel` (a validated relative name) appended.
    fn join(&self, rel: &[String], trailing_separator: bool) -> Result<NtPath, NtStatus> {
        match self {
            NtPath::File { root, components, .. } => {
                let mut c = components.clone();
                c.extend(rel.iter().cloned());
                Ok(NtPath::File { root: *root, components: c, trailing_separator })
            }
            NtPath::NullDevice
            | NtPath::NamedPipeRoot
            | NtPath::CngDevice
            | NtPath::Console(_)
            | NtPath::HidDevice(_)
            | NtPath::TpmDevice => Err(NtStatus::OBJECT_TYPE_MISMATCH),
        }
    }
}

/// Is `c` a character NTFS refuses in a name? Control characters,
/// `<>:"/\|?*`. A colon would name an alternate data stream, which is
/// refused too (plan §4.4).
fn bad_char(c: char) -> bool {
    (c as u32) < 0x20 || matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*')
}

/// Validate one path component.
fn component(c: &str) -> Result<String, NtStatus> {
    if c.is_empty() || c == "." || c == ".." || c.encode_utf16().count() > MAX_COMPONENT || c.chars().any(bad_char) {
        return Err(NtStatus::OBJECT_NAME_INVALID);
    }
    Ok(c.to_string())
}

/// Split a relative name into validated components. A single trailing
/// separator is allowed (it requires a directory); any other empty
/// component is invalid.
fn components(rel: &str) -> Result<(Vec<String>, bool), NtStatus> {
    if rel.is_empty() {
        return Ok((Vec::new(), false));
    }
    let (rel, trailing) = match rel.strip_suffix('\\') {
        Some(r) => (r, true),
        None => (rel, false),
    };
    let parts = rel.split('\\').map(component).collect::<Result<Vec<_>, _>>()?;
    Ok((parts, trailing))
}

fn eq_fold(a: &str, b: &str) -> bool {
    a.chars().map(fold).eq(b.chars().map(fold))
}

/// Case folding for name comparison: the simple uppercase mapping, or the
/// character itself when the mapping is not a single character.
pub fn fold(c: char) -> char {
    let mut up = c.to_uppercase();
    match (up.next(), up.next()) {
        (Some(u), None) => u,
        _ => c,
    }
}

/// `\??\GLOBALROOT\rest`: the `\rest`.
pub(crate) fn after_global_root(name: &str) -> Option<&str> {
    [r"\??\GLOBALROOT", r"\DosDevices\GLOBALROOT", r"\GLOBAL??\GLOBALROOT"].iter().find_map(|p| {
        let rest = name.get(p.len()..).filter(|r| r.starts_with('\\'))?;
        name[..p.len()].eq_ignore_ascii_case(p).then_some(rest)
    })
}

/// Normalize an absolute guest name (`\??\C:\work\a.txt`).
pub fn normalize_absolute(name: &str) -> Result<NtPath, NtStatus> {
    // A name from the root of the object namespace
    // (`\\?\GLOBALROOT\Device\...`; D1304).
    let mut name = name;
    while let Some(rest) = after_global_root(name) {
        name = rest;
    }
    if !name.starts_with('\\') {
        return Err(NtStatus::OBJECT_PATH_SYNTAX_BAD);
    }
    let lower = name.to_ascii_lowercase();
    for root in [Root::C, Root::Z] {
        let device = root.device_prefix();
        if lower.starts_with(&device.to_ascii_lowercase()) {
            let suffix = &name[device.len()..];
            if suffix.is_empty() || suffix.starts_with('\\') {
                return normalize_absolute(&format!("{}{suffix}", root.prefix()));
            }
        }
    }
    // `\SystemRoot`, the object directory's link to the Windows directory
    // (D953): `\SystemRoot\system32\...` names `C:\Windows\system32\...`.
    if lower == r"\systemroot" || lower.starts_with(r"\systemroot\") {
        return normalize_absolute(&format!(r"\??\C:\Windows{}", &name[r"\SystemRoot".len()..]));
    }
    if lower == r"\device\null" {
        return Ok(NtPath::NullDevice);
    }
    // `\Device\CNG` in any case, with a trailing separator or any sub-path,
    // which the device ignores (D575, `cng-open-*`).
    if lower == r"\device\cng" || lower.starts_with(r"\device\cng\") {
        return Ok(NtPath::CngDevice);
    }
    // The host's TPM (D955), minwine's own device name.
    if crate::tpm::is_device_name(&lower) {
        return Ok(NtPath::TpmDevice);
    }
    // The console driver's names (D651 item 2).
    if let Some(n) = crate::console::condrv_name(&lower) {
        return Ok(NtPath::Console(n));
    }
    // The pipe file system's root (D282). A name below it (a named pipe)
    // is step 2 of Task 15 and keeps the result it had.
    if lower == r"\device\namedpipe" || lower == r"\device\namedpipe\" {
        return Ok(NtPath::NamedPipeRoot);
    }
    let dos = [r"\??\", r"\dosdevices\", r"\global??\"]
        .iter()
        .find(|p| lower.starts_with(*p))
        .map(|p| &name[p.len()..])
        .ok_or(NtStatus::OBJECT_PATH_NOT_FOUND)?;
    let (device, rest) = match dos.split_once('\\') {
        Some((d, r)) => (d, Some(r)),
        None => (dos, None),
    };
    // A volume by its GUID (D1304).
    if let Some(root) = Root::of_volume_name(device) {
        let (components, trailing_separator) = components(rest.unwrap_or(""))?;
        return Ok(NtPath::File { root, components, trailing_separator });
    }
    // A HID collection's interface name (D942).
    if rest.is_none() && crate::hid::is_interface_name(device) {
        return Ok(NtPath::HidDevice(device.to_ascii_lowercase()));
    }
    let upper = device.to_ascii_uppercase();
    // COM10 and later are names of the object directory like COM1: the last
    // component of the name is what is missing (D1305).
    let numbered = |p: &str| {
        let n = upper.strip_prefix(p).unwrap_or("");
        n.starts_with(|c| matches!(c, '1'..='9')) && n.bytes().all(|c| c.is_ascii_digit())
    };
    match upper.as_str() {
        "NUL" if rest.is_none() => return Ok(NtPath::NullDevice),
        // The console's names (D651 item 2); without a console, the open
        // answers STATUS_INVALID_HANDLE (D57).
        "CON" if rest.is_none() => return Ok(NtPath::Console(crate::console::Name::Con)),
        "CONIN$" if rest.is_none() => return Ok(NtPath::Console(crate::console::Name::Input)),
        "CONOUT$" if rest.is_none() => return Ok(NtPath::Console(crate::console::Name::Output)),
        "PRN" | "AUX" if rest.is_none() => return Err(NtStatus::OBJECT_NAME_NOT_FOUND),
        _ if rest.is_none() && (numbered("COM") || numbered("LPT")) => return Err(NtStatus::OBJECT_NAME_NOT_FOUND),
        "C:" | "Z:" => {}
        _ => return Err(NtStatus::OBJECT_PATH_NOT_FOUND),
    }
    let (parts, trailing) = components(rest.unwrap_or(""))?;
    let root = if upper == "C:" { Root::C } else { Root::Z };
    Ok(NtPath::File { root, components: parts, trailing_separator: trailing })
}

/// What follows a volume's root (`\??\C:\`, `\Device\HarddiskVolume1\`) in
/// `name`: a file id (D1120), so any units.
pub fn after_volume(name: &[u16]) -> Option<&[u16]> {
    [Root::C, Root::Z].iter().flat_map(|r| [r.prefix(), r.device_prefix()]).find_map(|p| {
        let (head, rest) = name.split_at_checked(p.len() + 1)?;
        let head = String::from_utf16(head).ok()?;
        (head.strip_suffix('\\')?.eq_ignore_ascii_case(p)).then_some(rest)
    })
}

/// Normalize a name relative to the directory at `base`.
pub fn normalize_relative(base: &NtPath, name: &str) -> Result<NtPath, NtStatus> {
    if name.starts_with('\\') {
        return Err(NtStatus::OBJECT_NAME_INVALID);
    }
    let (parts, trailing) = components(name)?;
    base.join(&parts, trailing)
}

/// Decode a UTF-16 guest name. Unpaired surrogates cannot name a host file.
pub fn utf16_name(name: &[u16]) -> Result<String, NtStatus> {
    String::from_utf16(name).map_err(|_| NtStatus::OBJECT_NAME_INVALID)
}

/// How to open: derived from the disposition and options by the NT layer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OpenMode {
    pub disposition: u32,
    /// `FILE_DIRECTORY_FILE`, or a trailing separator.
    pub directory: bool,
    /// `FILE_NON_DIRECTORY_FILE`.
    pub non_directory: bool,
    /// The host descriptor must be readable / writable.
    pub read: bool,
    pub write: bool,
    /// Keep the parent directory and host name (for delete and rename).
    pub keep_name: bool,
}

/// What [`Vfs::open`] opened.
#[derive(Debug)]
pub struct Opened {
    pub file: File,
    /// The metadata of `file`, from the stat the open already made (D390).
    pub meta: std::fs::Metadata,
    pub is_dir: bool,
    /// `IO_STATUS_BLOCK.Information`: `FILE_OPENED`, `FILE_CREATED`, ...
    pub information: u64,
    /// With [`OpenMode::keep_name`], unless it is a root.
    pub host: Option<HostName>,
    /// A file of the `--system32` overlay itself, opened to read: minwine's
    /// own, which no open through this layer changes (D928).
    pub overlay: bool,
}

/// A directory [`Vfs::walk_dir`] reached: one of the Vfs's own bases,
/// borrowed, or one opened on the way.
enum Dir<'a> {
    Base(&'a File),
    Owned(File),
}

impl Dir<'_> {
    fn file(&self) -> &File {
        match self {
            Dir::Base(f) => f,
            Dir::Owned(f) => f,
        }
    }
}

/// What [`Vfs::open_or_device`] does with a character device (D1305, D1412).
pub(crate) struct Devices<'a> {
    /// May the one with this `st_rdev` be opened? Asked before it is.
    pub may_open: &'a mut dyn FnMut(u64) -> bool,
    /// The one that was to be opened, for the caller to look at.
    pub found: Option<File>,
}

/// An opened descriptor's metadata; a failure is `STATUS_ACCESS_DENIED`,
/// as the NT layer reported it before (D390).
fn metadata(file: &File) -> Result<std::fs::Metadata, NtStatus> {
    file.metadata().map_err(|_| NtStatus::ACCESS_DENIED)
}

/// NTFS's order: by the upcased UTF-16 units.
pub fn ntfs_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    a.encode_utf16().map(rtl::case::upcase).cmp(b.encode_utf16().map(rtl::case::upcase))
}

/// Can a host name be a Windows name? Valid UTF-8, a valid component.
pub(crate) fn windows_name(raw: &[u8]) -> Option<String> {
    let s = std::str::from_utf8(raw).ok()?;
    component(s).ok()
}

/// The host side of the namespace: one directory descriptor per root.
#[derive(Debug)]
pub struct Vfs {
    drive_c: File,
    host: File,
    system32: Option<File>,
    /// The 32-bit DLLs beside `system32`: `C:\Windows\SysWOW64` (D1140).
    syswow64: Option<File>,
    /// The .NET runtime beside `system32`: `C:\Windows\mono` (D1622).
    mono: Option<File>,
    work: Option<File>,
    names: Mutex<HashMap<(u64, u64), NameCache>>,
    /// `<prefix>/named-pipes/`, made on first use (D284).
    pipes: std::sync::OnceLock<Option<std::os::fd::OwnedFd>>,
    /// `<prefix>/run/sections/`, made on first use (D532).
    sections: std::sync::OnceLock<Option<std::os::fd::OwnedFd>>,
    /// `<prefix>/run/`, made on first use (D537).
    run: std::sync::OnceLock<Option<std::os::fd::OwnedFd>>,
    /// The `C:\Windows\System32` and `C:\Windows\SysWOW64` files this
    /// process does not see (D848, D1172):
    /// a vendor's driver DLLs on a host without that vendor's card.
    hidden: Hidden,
    /// The overlay files that only stand for a DLL (D735, D1215).
    absent: Absent,
}

/// Where a name is ([`Vfs::place`]): the directory it is in when that is not
/// the one walked to, and its host name there.
type Place = (Option<File>, Vec<u8>);

/// The files of a DLL set that stand for DLLs it does not have (D735): by
/// name, and by content, so that a real DLL under such a name is not one.
#[derive(Debug)]
struct Absent {
    names: Vec<String>,
    /// The file that stands for the DLL of the name.
    image: fn(&str) -> Vec<u8>,
}

impl Absent {
    /// Is the file `name` of the set's directory `dir` one of them?
    fn has(&self, dir: &File, name: &[u8]) -> bool {
        use std::io::Read;
        let Some(n) = std::str::from_utf8(name).ok().and_then(|n| self.names.iter().find(|a| eq_fold(a, n))) else {
            return false;
        };
        let Ok(fd) = sys::fs::open_at(dir.as_fd(), name, O_RDONLY | O_NONBLOCK, 0) else { return false };
        let want = (self.image)(n);
        // One byte more, so a longer file is not one.
        let mut have = Vec::with_capacity(want.len() + 1);
        File::from(fd).take(want.len() as u64 + 1).read_to_end(&mut have).is_ok() && have == want
    }
}

/// Which of some `System32` and `SysWOW64` names are hidden (D848, D1172),
/// decided once, when one of them is looked up or either is listed (D1062).
#[derive(Default)]
struct Hidden {
    /// The names it can decide about: any other is never hidden.
    candidates: Vec<String>,
    decide: Option<Box<dyn Fn() -> Vec<String> + Send + Sync>>,
    names: std::sync::OnceLock<Vec<String>>,
}

impl std::fmt::Debug for Hidden {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Hidden").field("candidates", &self.candidates).field("names", &self.names).finish()
    }
}

impl Hidden {
    fn names(&self) -> &[String] {
        self.names.get_or_init(|| self.decide.as_ref().map(|d| d()).unwrap_or_default())
    }

    fn contains(&self, name: &str) -> bool {
        let has = |names: &[String]| names.iter().any(|h| eq_fold(h, name));
        has(&self.candidates) && has(self.names())
    }
}

#[derive(Debug)]
struct NameCache {
    stamp: (i64, i64, i64, i64),
    names: Vec<Vec<u8>>,
}

/// Prefix drive and explicit development overlays. No implicit app mount.
#[derive(Clone, Debug)]
pub struct Roots<'a> {
    pub drive_c: &'a Path,
    /// `C:\Windows\System32`; a `syswow64` beside it is
    /// `C:\Windows\SysWOW64` (D1140), and a `mono` beside it, the .NET
    /// runtime, is `C:\Windows\mono` (D1622).
    pub system32: Option<&'a Path>,
    pub work: Option<&'a Path>,
}

fn host_status(e: &io::Error, missing: NtStatus) -> NtStatus {
    match e.raw_os_error() {
        Some(sys::fs::ENOENT) | Some(sys::fs::ENOTDIR) => missing,
        // Host permissions and symlink loops.
        Some(sys::fs::ELOOP) | Some(sys::fs::EXDEV) | Some(sys::fs::EACCES) => NtStatus::ACCESS_DENIED,
        Some(sys::fs::EEXIST) => NtStatus::OBJECT_NAME_COLLISION,
        Some(sys::fs::ENOTEMPTY) => NtStatus::DIRECTORY_NOT_EMPTY,
        Some(sys::fs::EISDIR) => NtStatus::FILE_IS_A_DIRECTORY,
        Some(sys::fs::ENOSPC) => NtStatus::DISK_FULL,
        // FIFOs, sockets and devices (ENXIO and friends) are not files.
        _ => NtStatus::ACCESS_DENIED,
    }
}

/// Are the names `w`, `s` below `C:` one of the two folders of system DLLs?
fn is_system_folder(w: &str, s: &str) -> bool {
    eq_fold(w, "Windows") && (eq_fold(s, "System32") || eq_fold(s, "SysWOW64"))
}

/// The .NET runtime's folder in `C:\Windows` (D1622): not in the listing of
/// `C:\Windows`, so only what knows the name finds it.
const MONO: &str = "mono";

const DISPOSITIONS: std::ops::RangeInclusive<u32> = 0..=5;

impl Vfs {
    pub fn new(roots: &Roots<'_>) -> io::Result<Vfs> {
        let dir = |p: &Path| -> io::Result<File> {
            let f = File::open(p).map_err(|e| io::Error::new(e.kind(), format!("{}: {e}", p.display())))?;
            if !f.metadata()?.is_dir() {
                return Err(io::Error::other(format!("{} is not a directory", p.display())));
            }
            Ok(f)
        };
        let beside = |name: &str| {
            roots.system32.map(|s| s.with_file_name(name)).filter(|s| s.is_dir()).map(|s| dir(&s)).transpose()
        };
        Ok(Vfs {
            drive_c: dir(roots.drive_c)?,
            host: dir(Path::new("/"))?,
            system32: roots.system32.map(dir).transpose()?,
            syswow64: beside("syswow64")?,
            mono: beside("mono")?,
            work: roots.work.map(dir).transpose()?,
            names: Mutex::new(HashMap::new()),
            pipes: std::sync::OnceLock::new(),
            sections: std::sync::OnceLock::new(),
            run: std::sync::OnceLock::new(),
            hidden: Hidden::default(),
            absent: Absent { names: Vec::new(), image: |_| Vec::new() },
        })
    }

    /// The files of the DLL sets over `C:\Windows\System32` and
    /// `C:\Windows\SysWOW64` that stand for DLLs minwine does not have
    /// (D735): those named in `names` whose content is `image` of the name. Each
    /// is a last resort (D1215): the prefix's own file of the name goes
    /// before it, and a name that has only such a file can be created.
    pub fn set_absent_images(&mut self, names: Vec<String>, image: fn(&str) -> Vec<u8>) {
        self.absent = Absent { names, image };
    }

    /// Is the overlay's file `name`, which `components` name, only the image
    /// of an absent DLL (D1215)?
    fn stands_in(&self, root: Root, components: &[String], name: &[u8]) -> bool {
        components.len() == 3 && self.overlay(root, components).is_some_and(|(dir, _)| self.absent.has(dir, name))
    }

    /// Where the last of `components`, walked to `parent`, is found, and its
    /// host name: in `parent` (`None`), or in the prefix's own folder when an
    /// overlay lacks the name (D859) or only stands in for it (D1215).
    fn place(&self, root: Root, components: &[String], parent: &File) -> Result<Option<Place>, NtStatus> {
        let Some(last) = components.last() else { return Ok(None) };
        let here = self.find(parent, last)?;
        if here.as_deref().is_none_or(|n| self.stands_in(root, components, n))
            && let Some(own) = self.prefix_folder(root, components)
            && let Some(name) = self.find(&own, last)?
        {
            return Ok(Some((Some(own), name)));
        }
        Ok(here.map(|name| (None, name)))
    }

    /// Hide the `C:\Windows\System32` file names that `decide` returns, all
    /// among `candidates` (D848), and the same names in `C:\Windows\SysWOW64`
    /// (D1172): an open or a query of one finds nothing, a create is denied,
    /// and a listing of the folder leaves it out. `decide` runs at most once,
    /// the first time a candidate is looked up or either folder is listed
    /// (D1062), on whichever thread asks and without the NT layer's lock: it
    /// must not call the NT layer.
    pub fn hide_system32(&mut self, candidates: Vec<String>, decide: impl Fn() -> Vec<String> + Send + Sync + 'static) {
        self.hidden = Hidden { candidates, decide: Some(Box::new(decide)), names: Default::default() };
    }

    /// Is `components` (below `root`) a hidden `System32` or `SysWOW64` file?
    fn hidden(&self, root: Root, components: &[String]) -> bool {
        matches!((root, components), (Root::C, [w, s, n]) if is_system_folder(w, s) && self.hidden.contains(n))
    }

    /// The hidden names of the directory `dir`: [`Vfs::hide_system32`]'s
    /// for `C:\Windows\System32` and `C:\Windows\SysWOW64`, none for any other.
    pub fn hidden_in(&self, dir: &NtPath) -> &[String] {
        match dir {
            NtPath::File { root: Root::C, components, .. } if matches!(&components[..], [w, s] if is_system_folder(w, s)) => {
                self.hidden.names()
            }
            _ => &[],
        }
    }

    /// The overlay `components` (below `root`) are in, and the name of its
    /// folder in `C:\Windows`: `System32`, `SysWOW64` (D1140) or `mono`
    /// (D1622).
    fn overlay(&self, root: Root, components: &[String]) -> Option<(&File, &'static str)> {
        let (Root::C, [w, s, ..]) = (root, components) else { return None };
        if !eq_fold(w, "Windows") {
            return None;
        }
        let overlays = [(&self.system32, "System32"), (&self.syswow64, "SysWOW64"), (&self.mono, MONO)];
        overlays.into_iter().find_map(|(d, n)| {
            let dir = d.as_ref()?;
            eq_fold(s, n).then_some((dir, n))
        })
    }

    /// Is `components` in the .NET runtime's folder, which programs only read
    /// (D1622)?
    fn read_only(&self, root: Root, components: &[String]) -> bool {
        self.overlay(root, components).is_some_and(|(_, folder)| folder == MONO)
    }

    /// Under a `--system32` overlay, the prefix's own folder of an overlay
    /// (`drive_c/Windows/System32`), opened: where a name the overlay lacks
    /// is found (D859), so the DLLs a Steam redistributable put in the
    /// prefix load while minwine's own set wins for its names. None without
    /// an overlay, without that folder, or when `components` is not a name
    /// directly in an overlaid folder.
    fn prefix_folder(&self, root: Root, components: &[String]) -> Option<File> {
        let (_, folder) = self.overlay(root, components).filter(|_| components.len() == 3)?;
        self.prefix_folder_named(folder)
    }

    fn prefix_folder_named(&self, folder: &str) -> Option<File> {
        let mut dir = self.drive_c.try_clone().ok()?;
        for part in ["Windows", folder] {
            let name = self.find(&dir, part).ok()??;
            let fd = sys::fs::open_at(dir.as_fd(), &name, O_RDONLY | O_DIRECTORY, 0).ok()?;
            dir = File::from(fd);
        }
        Some(dir)
    }

    /// Add to `entries`, a listing of the directory `dir`, the prefix's own
    /// files the overlay lacks when `dir` is an overlaid
    /// `C:\Windows\System32` or `SysWOW64` (D859, D1140), keeping NTFS
    /// order; one the overlay only stands in for takes that entry's place
    /// (D1215). Any other directory is left as it is.
    pub fn add_prefix_entries(&self, dir: &NtPath, entries: &mut Vec<DirEntry>) -> Result<(), NtStatus> {
        let NtPath::File { root, components, .. } = dir else { return Ok(()) };
        let Some((set, folder)) = self.overlay(*root, components).filter(|_| components.len() == 2) else {
            return Ok(());
        };
        let Some(own) = self.prefix_folder_named(folder) else { return Ok(()) };
        let mut more = Vfs::list(&own)?;
        entries
            .retain(|x| !(more.iter().any(|e| eq_fold(&e.name, &x.name)) && self.absent.has(set, x.name.as_bytes())));
        more.retain(|e| !entries.iter().any(|x| eq_fold(&x.name, &e.name)));
        if !more.is_empty() {
            entries.extend(more);
            entries.sort_by(|a, b| ntfs_cmp(&a.name, &b.name));
        }
        Ok(())
    }

    /// Use `dir` as the named pipes' directory instead of
    /// `<prefix>/named-pipes/` (tests, which keep their pipes in their own
    /// temporary directory). `false` once the directory is chosen.
    pub fn set_pipe_root(&self, dir: &Path) -> bool {
        use sys::fs::flags::{O_DIRECTORY, O_PATH};
        let Ok(fd) =
            sys::fs::open_at(self.drive_c.as_fd(), dir.as_os_str().as_encoded_bytes(), O_PATH | O_DIRECTORY, 0)
        else {
            return false;
        };
        self.pipes.set(Some(fd)).is_ok()
    }

    /// Use `dir` as the named sections' directory instead of
    /// `<prefix>/run/sections/` (tests, which keep their files in their own
    /// temporary directory). `false` once the directory is chosen.
    pub fn set_sections_dir(&self, dir: &Path) -> bool {
        use sys::fs::flags::{O_DIRECTORY, O_PATH};
        let Ok(fd) =
            sys::fs::open_at(self.drive_c.as_fd(), dir.as_os_str().as_encoded_bytes(), O_PATH | O_DIRECTORY, 0)
        else {
            return false;
        };
        self.sections.set(Some(fd)).is_ok()
    }

    /// The prefix's byte-range lock hint file, `<prefix>/byte-range-locks`
    /// (D289), opened read-write and made if missing; `None` if it cannot
    /// be. Every process of the prefix maps the same file.
    pub fn lock_hints(&self) -> Option<std::fs::File> {
        use sys::fs::flags::{O_CLOEXEC, O_CREAT, O_DIRECTORY, O_PATH, O_RDWR};
        let parent = sys::fs::open_at(self.drive_c.as_fd(), b"..", O_PATH | O_DIRECTORY, 0).ok()?;
        let fd = sys::fs::open_at(parent.as_fd(), b"byte-range-locks", O_RDWR | O_CREAT | O_CLOEXEC, 0o600).ok()?;
        Some(std::fs::File::from(fd))
    }

    /// The prefix directory, the one that holds `drive_c` (D97): where the
    /// registry store lives (D304).
    pub fn prefix_dir(&self) -> io::Result<std::path::PathBuf> {
        use std::os::fd::AsRawFd;
        let c = std::fs::read_link(format!("/proc/self/fd/{}", self.drive_c.as_raw_fd()))?;
        c.parent().map(|p| p.to_path_buf()).ok_or_else(|| io::Error::other("drive_c has no parent"))
    }

    /// The prefix's share catalog, `<prefix>/share-catalog` (D293, D295),
    /// opened read-write and made if missing.
    pub fn share_catalog(&self) -> io::Result<std::fs::File> {
        use sys::fs::flags::{O_CLOEXEC, O_CREAT, O_DIRECTORY, O_PATH, O_RDWR};
        let parent = sys::fs::open_at(self.drive_c.as_fd(), b"..", O_PATH | O_DIRECTORY, 0)?;
        let fd = sys::fs::open_at(parent.as_fd(), b"share-catalog", O_RDWR | O_CREAT | O_CLOEXEC, 0o600)?;
        Ok(std::fs::File::from(fd))
    }

    /// The named pipes' directory, `<prefix>/named-pipes/`: the prefix is
    /// the directory that holds `drive_c` (D97, D284). `None` if it cannot
    /// be made.
    pub fn pipe_root(&self) -> Option<std::os::fd::BorrowedFd<'_>> {
        use sys::fs::flags::{O_DIRECTORY, O_PATH};
        self.pipes
            .get_or_init(|| {
                let parent = sys::fs::open_at(self.drive_c.as_fd(), b"..", O_PATH | O_DIRECTORY, 0).ok()?;
                match sys::fs::mkdir_in(parent.as_fd(), b"named-pipes", 0o700) {
                    Ok(()) => {}
                    Err(e) if e.raw_os_error() == Some(sys::fs::EEXIST) => {}
                    Err(_) => return None,
                }
                sys::fs::open_at(parent.as_fd(), b"named-pipes", O_PATH | O_DIRECTORY, 0).ok()
            })
            .as_ref()
            .map(|f| f.as_fd())
    }

    /// The named sections' directory, `<prefix>/run/sections/` (D532), made
    /// on first use; `None` if it cannot be.
    pub fn sections_dir(&self) -> Option<std::os::fd::BorrowedFd<'_>> {
        use sys::fs::flags::{O_DIRECTORY, O_PATH};
        let made = |dir: std::os::fd::BorrowedFd<'_>, name: &[u8]| match sys::fs::mkdir_in(dir, name, 0o700) {
            Ok(()) => Some(()),
            Err(e) if e.raw_os_error() == Some(sys::fs::EEXIST) => Some(()),
            Err(_) => None,
        };
        self.sections
            .get_or_init(|| {
                let run = self.run_dir()?;
                made(run, b"sections")?;
                sys::fs::open_at(run, b"sections", O_PATH | O_DIRECTORY, 0).ok()
            })
            .as_ref()
            .map(|f| f.as_fd())
    }

    /// The prefix's runtime directory, `<prefix>/run/` (D537): the object
    /// region and `sections/` live there. Made on first use; `None` if it
    /// cannot be.
    pub fn run_dir(&self) -> Option<std::os::fd::BorrowedFd<'_>> {
        use sys::fs::flags::{O_DIRECTORY, O_PATH};
        self.run
            .get_or_init(|| {
                let parent = sys::fs::open_at(self.drive_c.as_fd(), b"..", O_PATH | O_DIRECTORY, 0).ok()?;
                match sys::fs::mkdir_in(parent.as_fd(), b"run", 0o700) {
                    Ok(()) => {}
                    Err(e) if e.raw_os_error() == Some(sys::fs::EEXIST) => {}
                    Err(_) => return None,
                }
                sys::fs::open_at(parent.as_fd(), b"run", O_PATH | O_DIRECTORY, 0).ok()
            })
            .as_ref()
            .map(|f| f.as_fd())
    }

    /// Use `dir` as the runtime directory instead of `<prefix>/run/`
    /// (tests). `false` once the directory is chosen.
    pub fn set_run_dir(&self, dir: &Path) -> bool {
        use sys::fs::flags::{O_DIRECTORY, O_PATH};
        let Ok(fd) =
            sys::fs::open_at(self.drive_c.as_fd(), dir.as_os_str().as_encoded_bytes(), O_PATH | O_DIRECTORY, 0)
        else {
            return false;
        };
        self.run.set(Some(fd)).is_ok()
    }

    /// The host name of `want` in `dir`: the exact name if it exists,
    /// otherwise the smallest case-insensitive match, otherwise `None`.
    fn find(&self, dir: &File, want: &str) -> Result<Option<Vec<u8>>, NtStatus> {
        match sys::fs::open_at(dir.as_fd(), want.as_bytes(), sys::fs::flags::O_PATH, 0) {
            Ok(_) => return Ok(Some(want.as_bytes().to_vec())),
            Err(e) if e.raw_os_error() == Some(sys::fs::ENOENT) => {}
            // Let the actual open report host permissions or symlink loops.
            Err(_) => return Ok(Some(want.as_bytes().to_vec())),
        }
        let meta = dir.metadata().map_err(|_| NtStatus::ACCESS_DENIED)?;
        let key = (meta.dev(), meta.ino());
        let stamp = (meta.mtime(), meta.mtime_nsec(), meta.ctime(), meta.ctime_nsec());
        let mut cache = self.names.lock().unwrap_or_else(|p| p.into_inner());
        if cache.get(&key).is_none_or(|c| c.stamp != stamp) {
            let names = sys::fs::list_dir(dir.as_fd()).map_err(|e| host_status(&e, NtStatus::OBJECT_PATH_NOT_FOUND))?;
            if names.len() > MAX_LISTING {
                return Err(NtStatus::INSUFFICIENT_RESOURCES);
            }
            if cache.len() >= 1024 {
                cache.clear();
            }
            cache.insert(key, NameCache { stamp, names });
        }
        Ok(cache[&key].names.iter().filter(|n| std::str::from_utf8(n).is_ok_and(|n| eq_fold(n, want))).min().cloned())
    }

    pub(crate) fn base(&self, root: Root, components: &[String]) -> (&File, usize) {
        if let Some((dir, _)) = self.overlay(root, components) {
            return (dir, 2);
        }
        match (root, components) {
            (Root::C, [w, ..]) if eq_fold(w, "work") && self.work.is_some() => (self.work.as_ref().unwrap(), 1),
            (Root::C, _) => (&self.drive_c, 0),
            (Root::Z, _) => (&self.host, 0),
        }
    }

    fn overlay_root(&self, root: Root, components: &[String]) -> bool {
        let (_, skip) = self.base(root, components);
        skip > 0 && skip == components.len()
    }

    /// The directory at `components` below `base` when every name is there as
    /// spelled, in one open (D1070): what [`Vfs::walk`] finds then, since the
    /// exact name goes before any other. `None` says nothing about why.
    fn exact_dir(base: &File, components: &[String]) -> Option<File> {
        // Each component is one validated name: no separator, no `..`.
        let fd = sys::fs::open_at(base.as_fd(), components.join("/").as_bytes(), O_RDONLY | O_DIRECTORY, 0).ok()?;
        Some(File::from(fd))
    }

    /// Open the directory at `components` under `root`.
    fn walk(&self, root: Root, components: &[String]) -> Result<File, NtStatus> {
        let (base, skip) = self.base(root, components);
        if components.len() > skip
            && let Some(dir) = Self::exact_dir(base, &components[skip..])
        {
            return Ok(dir);
        }
        let mut dir = base.try_clone().map_err(|_| NtStatus::INSUFFICIENT_RESOURCES)?;
        for (i, c) in components[skip..].iter().enumerate() {
            let name = match self.find(&dir, c)? {
                Some(name) => name,
                // A folder the System32 overlay lacks, from the prefix's own
                // System32 (D928).
                None if i == 0 => {
                    let own =
                        self.prefix_folder(root, &components[..skip + 1]).ok_or(NtStatus::OBJECT_PATH_NOT_FOUND)?;
                    let name = self.find(&own, c)?.ok_or(NtStatus::OBJECT_PATH_NOT_FOUND)?;
                    dir = own;
                    name
                }
                None => return Err(NtStatus::OBJECT_PATH_NOT_FOUND),
            };
            let fd = sys::fs::open_at(dir.as_fd(), &name, O_RDONLY | O_DIRECTORY, 0)
                .map_err(|e| host_status(&e, NtStatus::OBJECT_PATH_NOT_FOUND))?;
            dir = File::from(fd);
        }
        Ok(dir)
    }

    /// [`Vfs::walk`] without duplicating the base directory's descriptor
    /// when there is no component to walk (D390).
    fn walk_dir(&self, root: Root, components: &[String]) -> Result<Dir<'_>, NtStatus> {
        let (base, skip) = self.base(root, components);
        if components.len() == skip {
            return Ok(Dir::Base(base));
        }
        self.walk(root, components).map(Dir::Owned)
    }

    /// Open `name` in `dir` only to learn what it is, without waiting. What is
    /// neither a file nor a directory is refused before it is opened, unless it
    /// is a device that may be (D1412, D1415).
    fn probe_at(&self, dir: &Dir<'_>, name: &[u8], devices: &mut Devices<'_>) -> io::Result<OwnedFd> {
        let dir = dir.file();
        let m = sys::fs::stat_in(dir.as_fd(), name)?;
        if !(m.is_file() || m.is_dir() || m.is_char_device() && (devices.may_open)(m.rdev())) {
            return Err(io::Error::from_raw_os_error(sys::fs::EACCES));
        }
        sys::fs::open_at(dir.as_fd(), name, O_RDONLY | O_NONBLOCK, 0)
    }

    /// Open or create `path` (a [`NtPath::File`]).
    pub fn open(&self, path: &NtPath, mode: &OpenMode) -> Result<Opened, NtStatus> {
        self.open_or_device(path, mode, &mut Devices { may_open: &mut |_| false, found: None })
    }

    /// [`Vfs::open`], which refuses what is neither a file nor a directory:
    /// `devices` then has the character device that was to be opened, if it is
    /// one that may be, for the caller to look at (D1305).
    pub(crate) fn open_or_device(
        &self,
        path: &NtPath,
        mode: &OpenMode,
        devices: &mut Devices<'_>,
    ) -> Result<Opened, NtStatus> {
        let NtPath::File { root, components, trailing_separator } = path else {
            return Err(NtStatus::OBJECT_TYPE_MISMATCH);
        };
        if !DISPOSITIONS.contains(&mode.disposition) {
            return Err(NtStatus::INVALID_PARAMETER);
        }
        let directory = mode.directory || *trailing_separator;
        use nt_types::file::created::*;
        use nt_types::file::disposition::*;
        let truncates = matches!(mode.disposition, FILE_SUPERSEDE | FILE_OVERWRITE | FILE_OVERWRITE_IF);
        if directory && truncates {
            return Err(NtStatus::INVALID_PARAMETER);
        }
        let creates = matches!(mode.disposition, FILE_SUPERSEDE | FILE_CREATE | FILE_OPEN_IF | FILE_OVERWRITE_IF);
        if self.hidden(*root, components) {
            return Err(if creates { NtStatus::ACCESS_DENIED } else { NtStatus::OBJECT_NAME_NOT_FOUND });
        }
        if (creates || truncates || mode.write || mode.keep_name) && self.read_only(*root, components) {
            return Err(NtStatus::ACCESS_DENIED);
        }
        if creates {
            self.names.lock().unwrap_or_else(|p| p.into_inner()).clear();
        }

        let overlay_root = self.overlay_root(*root, components);
        let Some((last, parents)) = components.split_last().filter(|_| !overlay_root) else {
            // The root directory itself.
            if mode.non_directory {
                return Err(NtStatus::FILE_IS_A_DIRECTORY);
            }
            match mode.disposition {
                FILE_OPEN | FILE_OPEN_IF => {}
                FILE_CREATE => return Err(NtStatus::OBJECT_NAME_COLLISION),
                _ => return Err(NtStatus::FILE_IS_A_DIRECTORY),
            }
            let file = self.walk(*root, components)?;
            let meta = metadata(&file)?;
            return Ok(Opened { file, meta, is_dir: true, information: FILE_OPENED, host: None, overlay: false });
        };
        let mut parent_dir = self.walk_dir(*root, parents)?;
        // The probe below, tried first with the exact name: when it opens,
        // the name exists and `find` has nothing to add. Any failure goes
        // to `find`, which checks the exact name and then the
        // case-insensitive one, as before (D390).
        // `FILE_CREATE` never opens an existing name, so it only looks.
        let mut probe = None;
        let tried = (mode.disposition != FILE_CREATE)
            .then(|| self.probe_at(&parent_dir, last.as_bytes(), devices).ok())
            .flatten();
        let mut existing = match tried {
            Some(fd) => {
                probe = Some(fd);
                Some(last.as_bytes().to_vec())
            }
            None => self.find(parent_dir.file(), last)?,
        };
        // Under the System32 overlay, a name the overlay lacks is the prefix's
        // own (D859), and a change to a name directly in System32 is made in
        // the prefix's own System32, never in the overlay (D928): a new name
        // is created there, and the overlay's file is first copied there.
        // The image of an absent DLL is a last resort (D1215): the prefix's
        // file goes before it, and it is in no create's way.
        let changes = mode.write || truncates || mode.keep_name;
        let stands_in = existing.as_deref().is_some_and(|n| self.stands_in(*root, components, n));
        if (existing.is_none() || changes || stands_in)
            && let Some(own) = self.prefix_folder(*root, components)
        {
            match (existing.take(), self.find(&own, last)?) {
                (_, Some(name)) => {
                    probe = None;
                    parent_dir = Dir::Owned(own);
                    existing = Some(name);
                }
                (None, None) => parent_dir = Dir::Owned(own),
                (Some(_), None) if stands_in && mode.disposition == FILE_CREATE => parent_dir = Dir::Owned(own),
                (Some(name), None) if !changes || mode.disposition == FILE_CREATE => existing = Some(name),
                (Some(name), None) => {
                    probe = None;
                    Self::copy_up(parent_dir.file(), &name, &own, last.as_bytes(), !truncates)?;
                    self.names.lock().unwrap_or_else(|p| p.into_inner()).clear();
                    parent_dir = Dir::Owned(own);
                    existing = Some(last.as_bytes().to_vec());
                }
            }
        }
        let parent = parent_dir.file();
        let keep = |parent: &File, name: &[u8]| -> Option<HostName> {
            mode.keep_name
                .then(|| parent.try_clone().ok().map(|p| HostName { parent: p, name: name.to_vec() }))
                .flatten()
        };
        let Some(host_name) = existing else {
            if !creates {
                return Err(NtStatus::OBJECT_NAME_NOT_FOUND);
            }
            let name = last.as_bytes();
            if directory {
                sys::fs::mkdir_in(parent.as_fd(), name, 0o777)
                    .map_err(|e| host_status(&e, NtStatus::OBJECT_PATH_NOT_FOUND))?;
                let fd = sys::fs::open_at(parent.as_fd(), name, O_RDONLY | O_DIRECTORY, 0)
                    .map_err(|e| host_status(&e, NtStatus::OBJECT_NAME_NOT_FOUND))?;
                let host = keep(parent, name);
                let file = File::from(fd);
                let meta = metadata(&file)?;
                return Ok(Opened { file, meta, is_dir: true, information: FILE_CREATED, host, overlay: false });
            }
            let flags = O_CREAT | O_EXCL | O_NONBLOCK | if mode.read { O_RDWR } else { O_WRONLY };
            let fd = sys::fs::open_at(parent.as_fd(), name, flags, 0o666)
                .map_err(|e| host_status(&e, NtStatus::OBJECT_NAME_NOT_FOUND))?;
            let host = keep(parent, name);
            let file = File::from(fd);
            let meta = metadata(&file)?;
            return Ok(Opened { file, meta, is_dir: false, information: FILE_CREATED, host, overlay: false });
        };

        if mode.disposition == FILE_CREATE {
            return Err(NtStatus::OBJECT_NAME_COLLISION);
        }
        // Open read-only first to learn what it is, without blocking on a
        // FIFO and without truncating a directory.
        let probe = match probe.map_or_else(|| self.probe_at(&parent_dir, &host_name, devices), Ok) {
            Ok(fd) => fd,
            // Follow a dangling host symlink for OPEN_IF/OVERWRITE_IF,
            // just as ordinary openat(O_CREAT) does. FILE_CREATE already
            // returned a collision for the existing symlink above.
            Err(e) if e.raw_os_error() == Some(sys::fs::ENOENT) && creates && !directory => {
                let flags = O_CREAT | O_NONBLOCK | if mode.read { O_RDWR } else { O_WRONLY };
                let fd = sys::fs::open_at(parent.as_fd(), &host_name, flags, 0o666)
                    .map_err(|e| host_status(&e, NtStatus::OBJECT_NAME_NOT_FOUND))?;
                let file = File::from(fd);
                let meta = metadata(&file)?;
                if !meta.is_file() {
                    return Err(NtStatus::ACCESS_DENIED);
                }
                let host = keep(parent, &host_name);
                return Ok(Opened { file, meta, is_dir: false, information: FILE_CREATED, host, overlay: false });
            }
            // A directory link whose target is a file (D833; run
            // 48995863837 `symlink-file-with-directory-flag
            // open-through=no error=267`).
            Err(e)
                if e.raw_os_error() == Some(sys::fs::ENOTDIR)
                    && Self::link_at(parent, &host_name).is_some_and(|l| l.directory) =>
            {
                return Err(NtStatus::NOT_A_DIRECTORY);
            }
            Err(e) => return Err(host_status(&e, NtStatus::OBJECT_NAME_NOT_FOUND)),
        };
        let probe = File::from(probe);
        let probe_meta = metadata(&probe)?;
        let kind = probe_meta.file_type();
        if kind.is_dir() {
            if mode.non_directory {
                return Err(NtStatus::FILE_IS_A_DIRECTORY);
            }
            if truncates {
                return Err(NtStatus::FILE_IS_A_DIRECTORY);
            }
            let fd = sys::fs::open_at(parent.as_fd(), &host_name, O_RDONLY | O_DIRECTORY, 0)
                .map_err(|e| host_status(&e, NtStatus::OBJECT_NAME_NOT_FOUND))?;
            let host = keep(parent, &host_name);
            let file = File::from(fd);
            let meta = metadata(&file)?;
            return Ok(Opened { file, meta, is_dir: true, information: FILE_OPENED, host, overlay: false });
        }
        if !kind.is_file() {
            use std::os::unix::fs::FileTypeExt;
            if kind.is_char_device() && !directory && !truncates {
                devices.found = Some(probe);
            }
            return Err(NtStatus::ACCESS_DENIED);
        }
        if directory {
            return Err(if *trailing_separator { NtStatus::OBJECT_NAME_INVALID } else { NtStatus::NOT_A_DIRECTORY });
        }
        let access = match (mode.read, mode.write || truncates) {
            (_, false) => O_RDONLY,
            (false, true) => O_WRONLY,
            (true, true) => O_RDWR,
        };
        // A read-only open of a regular file is the probe itself: the same
        // flags, the same name, and the file it found (D390). It truncates
        // nothing (`truncates` makes `access` writable).
        if access == O_RDONLY {
            let host = keep(parent, &host_name);
            let overlay = matches!((&parent_dir, self.overlay(*root, components)), (Dir::Base(d), Some((o, _))) if std::ptr::eq(*d, o));
            let information = FILE_OPENED;
            return Ok(Opened { file: probe, meta: probe_meta, is_dir: false, information, host, overlay });
        }
        drop(probe);
        // The NT layer checks sharing before applying the truncation.
        let flags = access | O_NONBLOCK;
        let fd: OwnedFd = sys::fs::open_at(parent.as_fd(), &host_name, flags, 0)
            .map_err(|e| host_status(&e, NtStatus::OBJECT_NAME_NOT_FOUND))?;
        let file = File::from(fd);
        // The name may have been replaced by something else in between.
        let meta = metadata(&file)?;
        if !meta.is_file() {
            return Err(NtStatus::ACCESS_DENIED);
        }
        let information = match mode.disposition {
            FILE_SUPERSEDE => FILE_SUPERSEDED,
            FILE_OVERWRITE | FILE_OVERWRITE_IF => FILE_OVERWRITTEN,
            _ => FILE_OPENED,
        };
        let host = keep(parent, &host_name);
        Ok(Opened { file, meta, is_dir: false, information, host, overlay: false })
    }

    /// Copy the overlay's regular file `from_name` (in `from`) into the
    /// prefix's System32 `to` as `name`, before an open changes it (D928):
    /// its bytes, or none when the open replaces them (`content` false). The
    /// copy is written under a private name and linked in, so another
    /// opener sees all of it or none; one already there is kept.
    fn copy_up(from: &File, from_name: &[u8], to: &File, name: &[u8], content: bool) -> Result<(), NtStatus> {
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let src = sys::fs::open_at(from.as_fd(), from_name, O_RDONLY | O_NONBLOCK, 0)
            .map_err(|e| host_status(&e, NtStatus::OBJECT_NAME_NOT_FOUND))?;
        let mut src = File::from(src);
        if !metadata(&src)?.is_file() {
            return Err(NtStatus::ACCESS_DENIED);
        }
        let temp = format!(".minwine-copy-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed));
        let fd = sys::fs::open_at(to.as_fd(), temp.as_bytes(), O_CREAT | O_EXCL | O_WRONLY, 0o666)
            .map_err(|e| host_status(&e, NtStatus::OBJECT_PATH_NOT_FOUND))?;
        let mut dst = File::from(fd);
        let copied = if content { io::copy(&mut src, &mut dst).map(|_| ()) } else { Ok(()) };
        let linked = copied.and_then(|()| match sys::fs::link_in(to.as_fd(), temp.as_bytes(), to.as_fd(), name) {
            Err(e) if e.raw_os_error() == Some(sys::fs::EEXIST) => Ok(()),
            r => r,
        });
        let _ = sys::fs::unlink_in(to.as_fd(), temp.as_bytes(), false);
        linked.map_err(|e| host_status(&e, NtStatus::DISK_FULL))
    }

    /// The directory a rename or link to `components` makes its name in:
    /// the prefix's own System32 for a name directly in an overlaid
    /// System32 (D928), else the walked parent. Without `replace`, a name
    /// the overlay has is a collision there too, unless it only stands in
    /// for an absent DLL (D1215).
    fn target_parent(&self, root: Root, components: &[String], replace: bool) -> Result<File, NtStatus> {
        let Some((last, parents)) = components.split_last() else { return Err(NtStatus::ACCESS_DENIED) };
        if self.read_only(root, components) {
            return Err(NtStatus::ACCESS_DENIED);
        }
        let walked = self.walk(root, parents)?;
        let Some(own) = self.prefix_folder(root, components) else { return Ok(walked) };
        if !replace && self.find(&walked, last)?.is_some_and(|n| !self.stands_in(root, components, &n)) {
            return Err(NtStatus::OBJECT_NAME_COLLISION);
        }
        Ok(own)
    }

    /// The metadata of `path` (a [`NtPath::File`]) without opening it for
    /// I/O.
    pub fn stat(&self, path: &NtPath) -> Result<sys::fs::Stat, NtStatus> {
        self.stat_sparse(path).map(|(m, _)| m)
    }

    /// [`Vfs::stat`] and the file's sparse flag (D302).
    pub fn stat_sparse(&self, path: &NtPath) -> Result<(sys::fs::Stat, bool), NtStatus> {
        let NtPath::File { root, components, trailing_separator } = path else {
            return Err(NtStatus::OBJECT_TYPE_MISMATCH);
        };
        if self.hidden(*root, components) {
            return Err(NtStatus::OBJECT_NAME_NOT_FOUND);
        }
        let Some((_, parents)) = components.split_last().filter(|_| !self.overlay_root(*root, components)) else {
            let m = self.walk(*root, components)?.metadata().map_err(|_| NtStatus::ACCESS_DENIED)?;
            return Ok((sys::fs::Stat::from(&m), false));
        };
        let walked = self.walk(*root, parents)?;
        let (own, name) = self.place(*root, components, &walked)?.ok_or(NtStatus::OBJECT_NAME_NOT_FOUND)?;
        let parent = own.unwrap_or(walked);
        // The name itself first: a symlink reparse point is reported, not
        // followed (D833); any other symlink is followed (D97).
        let own =
            sys::fs::lstat_in(parent.as_fd(), &name).map_err(|e| host_status(&e, NtStatus::OBJECT_NAME_NOT_FOUND))?;
        let m = if own.is_symlink() {
            if let Some(link) = Self::link_at(&parent, &name) {
                if *trailing_separator && !link.directory {
                    return Err(NtStatus::OBJECT_NAME_INVALID);
                }
                return Ok((own.as_link(link.directory, link.kind.tag()), false));
            }
            sys::fs::stat_in(parent.as_fd(), &name).map_err(|e| host_status(&e, NtStatus::OBJECT_NAME_NOT_FOUND))?
        } else {
            own
        };
        if !(m.is_file() || m.is_dir()) {
            return Err(NtStatus::ACCESS_DENIED);
        }
        if *trailing_separator && !m.is_dir() {
            return Err(NtStatus::OBJECT_NAME_INVALID);
        }
        let sparse = m.is_file() && sys::fs::is_sparse_in(parent.as_fd(), &name);
        Ok((m, sparse))
    }

    /// The entries of an open directory that can be Windows names, regular
    /// files and directories only, in NTFS order. Symlink targets are included when they are files or directories.
    pub fn list(dir: &File) -> Result<Vec<DirEntry>, NtStatus> {
        let names = sys::fs::list_dir(dir.as_fd()).map_err(|e| host_status(&e, NtStatus::OBJECT_PATH_NOT_FOUND))?;
        if names.len() > MAX_LISTING {
            return Err(NtStatus::INSUFFICIENT_RESOURCES);
        }
        let mut out = Vec::new();
        for raw in names {
            let Some(name) = windows_name(&raw) else { continue };
            // A symlink reparse point is listed as itself (D833).
            let Ok(own) = sys::fs::lstat_in(dir.as_fd(), &raw) else { continue };
            let meta = match own.is_symlink().then(|| Self::link_at(dir, &raw)) {
                None => own,
                Some(Some(link)) => own.as_link(link.directory, link.kind.tag()),
                Some(None) => {
                    let Ok(m) = sys::fs::stat_in(dir.as_fd(), &raw) else { continue };
                    m
                }
            };
            if meta.is_file() || meta.is_dir() {
                // One xattr read per file (D302).
                let sparse = meta.is_file() && !meta.is_reparse() && sys::fs::is_sparse_in(dir.as_fd(), &raw);
                out.push(DirEntry { name, meta, sparse });
            }
        }
        out.sort_by(|a, b| ntfs_cmp(&a.name, &b.name));
        Ok(out)
    }

    /// Rename the host file `from` to `to` (a [`NtPath::File`] under a
    /// drive). Returns the new host name.
    pub fn rename(&self, from: &HostName, to: &NtPath, replace: bool) -> Result<HostName, NtStatus> {
        let NtPath::File { root, components, .. } = to else { return Err(NtStatus::OBJECT_TYPE_MISMATCH) };
        if self.overlay_root(*root, components) {
            return Err(NtStatus::ACCESS_DENIED);
        }
        let Some(last) = components.last() else { return Err(NtStatus::ACCESS_DENIED) };
        let parent = self.target_parent(*root, components, replace)?;
        // An existing target keeps the spelling it has on the host.
        let name = self.find(&parent, last)?.unwrap_or_else(|| last.as_bytes().to_vec());
        self.names.lock().unwrap_or_else(|p| p.into_inner()).clear();
        sys::fs::rename_in(from.parent.as_fd(), &from.name, parent.as_fd(), &name, replace).map_err(|e| {
            match e.raw_os_error() {
                Some(sys::fs::EEXIST) => NtStatus::OBJECT_NAME_COLLISION,
                Some(sys::fs::EISDIR) | Some(sys::fs::ENOTDIR) => NtStatus::ACCESS_DENIED,
                Some(sys::fs::ENOTEMPTY) => NtStatus::ACCESS_DENIED,
                Some(sys::fs::EXDEV) => NtStatus::NOT_SAME_DEVICE,
                _ => host_status(&e, NtStatus::OBJECT_PATH_NOT_FOUND),
            }
        })?;
        Ok(HostName { parent, name })
    }

    /// Give the host file `from` the further name `to` (a [`NtPath::File`]
    /// under a drive): a hard link (D839). With `replace` an existing `to`
    /// is replaced in one step (the link is made under a private name and
    /// renamed over it); without, it is `STATUS_OBJECT_NAME_COLLISION`.
    pub fn link(&self, from: &HostName, to: &NtPath, replace: bool) -> Result<(), NtStatus> {
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let NtPath::File { root, components, .. } = to else { return Err(NtStatus::OBJECT_TYPE_MISMATCH) };
        if self.overlay_root(*root, components) {
            return Err(NtStatus::ACCESS_DENIED);
        }
        let Some(last) = components.last() else { return Err(NtStatus::ACCESS_DENIED) };
        let parent = self.target_parent(*root, components, replace)?;
        let existing = self.find(&parent, last)?;
        let link_status = |e: std::io::Error| match e.raw_os_error() {
            Some(sys::fs::EEXIST) => NtStatus::OBJECT_NAME_COLLISION,
            Some(sys::fs::EPERM) | Some(sys::fs::EISDIR) => NtStatus::ACCESS_DENIED,
            Some(sys::fs::EXDEV) => NtStatus::NOT_SAME_DEVICE,
            _ => host_status(&e, NtStatus::OBJECT_PATH_NOT_FOUND),
        };
        self.names.lock().unwrap_or_else(|p| p.into_inner()).clear();
        let Some(name) = existing else {
            return sys::fs::link_in(from.parent.as_fd(), &from.name, parent.as_fd(), last.as_bytes())
                .map_err(link_status);
        };
        if !replace {
            return Err(NtStatus::OBJECT_NAME_COLLISION);
        }
        let temp = format!(".minwine-link-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed));
        sys::fs::link_in(from.parent.as_fd(), &from.name, parent.as_fd(), temp.as_bytes()).map_err(link_status)?;
        sys::fs::rename_in(parent.as_fd(), temp.as_bytes(), parent.as_fd(), &name, true).map_err(|e| {
            let _ = sys::fs::unlink_in(parent.as_fd(), temp.as_bytes(), false);
            match e.raw_os_error() {
                Some(sys::fs::EISDIR) | Some(sys::fs::ENOTDIR) | Some(sys::fs::ENOTEMPTY) => NtStatus::ACCESS_DENIED,
                _ => host_status(&e, NtStatus::ACCESS_DENIED),
            }
        })
    }

    /// The host name the file `id` (device, inode) has at `path` now, for a
    /// file opened without keeping its name ([`OpenMode::keep_name`]).
    /// `STATUS_ACCESS_DENIED` when that name is a root or now names
    /// another file.
    pub fn host_name(&self, path: &NtPath, id: (u64, u64)) -> Result<HostName, NtStatus> {
        let NtPath::File { root, components, .. } = path else { return Err(NtStatus::OBJECT_TYPE_MISMATCH) };
        let Some((last, parents)) = components.split_last().filter(|_| !self.overlay_root(*root, components)) else {
            return Err(NtStatus::ACCESS_DENIED);
        };
        // The overlay's name, then the prefix's own System32 (D859, D928).
        let own = self.prefix_folder(*root, components);
        for parent in std::iter::once(self.walk(*root, parents)?).chain(own) {
            let Some(name) = self.find(&parent, last)? else { continue };
            let m = sys::fs::lstat_in(parent.as_fd(), &name).map_err(|_| NtStatus::ACCESS_DENIED)?;
            if (m.dev(), m.ino()) == id {
                return Ok(HostName { parent, name });
            }
        }
        Err(NtStatus::ACCESS_DENIED)
    }

    /// Is the last part of `path`, looked up in the open directory `dir`,
    /// the file `id` (device, inode) itself, not a symlink to it (D1284)? In
    /// System32 the prefix's own folder counts as `dir` too (D859). What the
    /// directory's path names by now does not matter.
    pub fn names_the_file(&self, dir: &File, path: &NtPath, id: (u64, u64)) -> Result<bool, NtStatus> {
        let NtPath::File { root, components, .. } = path else { return Err(NtStatus::OBJECT_TYPE_MISMATCH) };
        let Some(last) = components.last() else { return Ok(false) };
        let own = self.prefix_folder(*root, components);
        for parent in std::iter::once(dir).chain(own.as_ref()) {
            let Some(name) = self.find(parent, last)? else { continue };
            match sys::fs::lstat_in(parent.as_fd(), &name) {
                Ok(m) if (m.dev(), m.ino()) == id => return Ok(true),
                Ok(_) => {}
                // Gone since it was found.
                Err(e) if e.raw_os_error() == Some(sys::fs::ENOENT) => {}
                Err(e) => return Err(host_status(&e, NtStatus::NOT_A_DIRECTORY)),
            }
        }
        Ok(false)
    }

    /// Is the directory open as `dir` empty?
    pub fn is_empty_dir(dir: &File) -> Result<bool, NtStatus> {
        Ok(sys::fs::list_dir(dir.as_fd()).map_err(|e| host_status(&e, NtStatus::OBJECT_PATH_NOT_FOUND))?.is_empty())
    }

    /// The symlink reparse point `name` in `parent` is, if it is one (D833).
    pub(crate) fn link_at(parent: &File, name: &[u8]) -> Option<crate::reparse::Link> {
        crate::reparse::decode(&sys::fs::readlink_in(parent.as_fd(), name).ok()?)
    }

    /// `FILE_OPEN_REPARSE_POINT` (D833): the symlink reparse point `path`
    /// names, opened itself (an `O_PATH | O_NOFOLLOW` descriptor), a
    /// directory if it was created as one. `None` when `path` is not one, or
    /// for a disposition that replaces it (the ordinary open goes on).
    pub fn open_link(&self, path: &NtPath, mode: &OpenMode) -> Result<Option<Opened>, NtStatus> {
        use nt_types::file::disposition::{FILE_CREATE, FILE_OPEN, FILE_OPEN_IF};
        use sys::fs::flags::{O_NOFOLLOW, O_PATH};
        let NtPath::File { root, components, trailing_separator } = path else { return Ok(None) };
        let Some((_, parents)) = components.split_last().filter(|_| !self.overlay_root(*root, components)) else {
            return Ok(None);
        };
        let Ok(parent_dir) = self.walk_dir(*root, parents) else { return Ok(None) };
        let Some((own, name)) = self.place(*root, components, parent_dir.file())? else { return Ok(None) };
        let parent = own.as_ref().unwrap_or(parent_dir.file());
        let Some(link) = Self::link_at(parent, &name) else { return Ok(None) };
        match mode.disposition {
            FILE_OPEN | FILE_OPEN_IF => {}
            FILE_CREATE => return Err(NtStatus::OBJECT_NAME_COLLISION),
            _ => return Ok(None),
        }
        if link.directory && mode.non_directory {
            return Err(NtStatus::FILE_IS_A_DIRECTORY);
        }
        if !link.directory && (mode.directory || *trailing_separator) {
            return Err(NtStatus::NOT_A_DIRECTORY);
        }
        let fd = sys::fs::open_at(parent.as_fd(), &name, O_PATH | O_NOFOLLOW, 0)
            .map_err(|e| host_status(&e, NtStatus::OBJECT_NAME_NOT_FOUND))?;
        let file = File::from(fd);
        let meta = metadata(&file)?;
        if !meta.file_type().is_symlink() {
            // Replaced since: the ordinary open sees what is there now.
            return Ok(None);
        }
        let host = mode
            .keep_name
            .then(|| parent.try_clone().ok().map(|p| HostName { parent: p, name: name.clone() }))
            .flatten();
        let information = nt_types::file::created::FILE_OPENED;
        Ok(Some(Opened { file, meta, is_dir: link.directory, information, host, overlay: false }))
    }

    /// Does `path` lead through a symlink reparse point, or, unless
    /// `last_opened` (it is opened itself), to one? `OBJ_DONT_REPARSE`'s
    /// question (D1120). A host symlink that is not a reparse point is what
    /// it leads to (D833).
    pub fn meets_reparse(&self, path: &NtPath, last_opened: bool) -> Result<bool, NtStatus> {
        let NtPath::File { root, components, .. } = path else { return Ok(false) };
        let (_, skip) = self.base(*root, components);
        for i in skip..components.len() {
            // A component that is not there: the open says so.
            let Ok(dir) = self.walk_dir(*root, &components[..i]) else { return Ok(false) };
            let Some((own, name)) = self.place(*root, &components[..=i], dir.file())? else { return Ok(false) };
            if Self::link_at(own.as_ref().unwrap_or(dir.file()), &name).is_some()
                && !(last_opened && i + 1 == components.len())
            {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// The directory and host name of `path` (a [`NtPath::File`] below a
    /// root), which must exist.
    pub fn locate(&self, path: &NtPath) -> Result<(File, Vec<u8>), NtStatus> {
        let NtPath::File { root, components, .. } = path else { return Err(NtStatus::OBJECT_TYPE_MISMATCH) };
        let Some((_, parents)) = components.split_last().filter(|_| !self.overlay_root(*root, components)) else {
            return Err(NtStatus::ACCESS_DENIED);
        };
        let parent = self.walk(*root, parents)?;
        let (own, name) = self.place(*root, components, &parent)?.ok_or(NtStatus::OBJECT_NAME_NOT_FOUND)?;
        Ok((own.unwrap_or(parent), name))
    }

    /// The host path of a descriptor.
    pub(crate) fn fd_path(f: &File) -> Option<Vec<u8>> {
        use std::os::fd::AsRawFd;
        use std::os::unix::ffi::OsStringExt;
        let p = std::fs::read_link(format!("/proc/self/fd/{}", f.as_raw_fd())).ok()?;
        Some(p.into_os_string().into_vec())
    }

    /// The host path `path` (a [`NtPath::File`]) names (D833): each
    /// existing component as the host spells it, the rest as given.
    pub fn host_path(&self, path: &NtPath) -> Result<Vec<u8>, NtStatus> {
        let NtPath::File { root, components, .. } = path else { return Err(NtStatus::OBJECT_TYPE_MISMATCH) };
        let (base, skip) = self.base(*root, components);
        let mut out = Self::fd_path(base).ok_or(NtStatus::ACCESS_DENIED)?;
        let mut dir = base.try_clone().ok();
        for (i, c) in components.iter().enumerate().skip(skip) {
            let found = match &dir {
                Some(d) => self.place(*root, &components[..=i], d)?,
                None => None,
            };
            let (own, name) = found.unwrap_or_else(|| (None, c.as_bytes().to_vec()));
            if let Some(own) = own {
                out = Self::fd_path(&own).ok_or(NtStatus::ACCESS_DENIED)?;
                dir = Some(own);
            }
            dir = dir.and_then(|d| sys::fs::open_at(d.as_fd(), &name, O_RDONLY | O_DIRECTORY, 0).ok().map(File::from));
            if out.last() != Some(&b'/') {
                out.push(b'/');
            }
            out.extend_from_slice(&name);
        }
        Ok(out)
    }

    /// The DOS path of the host path `host` (D833): below `C:` when it is
    /// in the prefix's drive or an overlay, otherwise below `Z:`.
    pub fn dos_path(&self, host: &[u8]) -> String {
        let under = |base: &File, dos: &str| -> Option<String> {
            let b = Self::fd_path(base)?;
            let rest = host.strip_prefix(b.as_slice())?;
            if !(rest.is_empty() || rest.starts_with(b"/")) {
                return None;
            }
            Some(format!("{dos}{}", String::from_utf8_lossy(rest).replace('/', "\\")))
        };
        let found = self
            .system32
            .as_ref()
            .and_then(|s| under(s, r"C:\Windows\System32"))
            .or_else(|| self.syswow64.as_ref().and_then(|s| under(s, r"C:\Windows\SysWOW64")))
            .or_else(|| self.mono.as_ref().and_then(|m| under(m, r"C:\Windows\mono")))
            .or_else(|| self.work.as_ref().and_then(|w| under(w, r"C:\work")))
            .or_else(|| under(&self.drive_c, "C:"));
        let s = found.unwrap_or_else(|| format!("Z:{}", String::from_utf8_lossy(host).replace('/', "\\")));
        if s.ends_with(':') { s + "\\" } else { s }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn abs(s: &str) -> Result<NtPath, NtStatus> {
        normalize_absolute(s)
    }

    fn file(root: Root, c: &[&str]) -> NtPath {
        NtPath::File { root, components: c.iter().map(|s| s.to_string()).collect(), trailing_separator: false }
    }

    fn ino(p: &Path) -> u64 {
        std::fs::metadata(p).unwrap().ino()
    }

    /// D953: `\SystemRoot` is the Windows directory, in any case.
    #[test]
    fn system_root_names_the_windows_directory() {
        let cat = r"\SYSTEMROOT\system32\CatRoot\{F750E6C3-38EE-11D1-85E5-00C04FC295EE}";
        assert_eq!(
            abs(cat),
            Ok(file(Root::C, &["Windows", "system32", "CatRoot", "{F750E6C3-38EE-11D1-85E5-00C04FC295EE}"]))
        );
        assert_eq!(abs(r"\SystemRoot"), Ok(file(Root::C, &["Windows"])));
        assert_eq!(abs(r"\systemroot\"), abs(r"\??\C:\Windows\"));
        assert_eq!(abs(r"\SystemRootX\a"), Err(NtStatus::OBJECT_PATH_NOT_FOUND));
        assert_eq!(abs(r"\SystemRoot\..\a"), Err(NtStatus::OBJECT_NAME_INVALID));
    }

    /// D390: every way `open` succeeds returns the metadata of the
    /// descriptor it returns, a read-only open of a regular file is the
    /// probe, and names still resolve as before.
    #[test]
    fn opened_carries_its_descriptors_metadata() {
        use nt_types::file::created::*;
        use nt_types::file::disposition::*;
        use std::os::unix::fs::MetadataExt;
        let d = std::env::temp_dir().join(format!("minwine-vfs-opened-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("work/Sub")).unwrap();
        std::fs::write(d.join("work/Data.txt"), b"abc").unwrap();
        std::fs::write(d.join("work/Sub/deep.txt"), b"x").unwrap();
        let vfs = Vfs::new(&Roots { drive_c: &d, system32: None, work: Some(&d.join("work")) }).unwrap();
        let mode = |disposition, read, write, directory| OpenMode {
            disposition,
            directory,
            non_directory: false,
            read,
            write,
            keep_name: true,
        };
        let same = |o: &Opened| {
            let m = o.file.metadata().unwrap();
            assert_eq!((o.meta.dev(), o.meta.ino(), o.meta.len()), (m.dev(), m.ino(), m.len()));
        };
        // Read-only, exact name, under the borrowed base: the probe.
        let o = vfs.open(&file(Root::C, &["work", "Data.txt"]), &mode(FILE_OPEN, true, false, false)).unwrap();
        same(&o);
        assert_eq!((o.is_dir, o.information, o.meta.len()), (false, FILE_OPENED, 3));
        assert!(o.host.is_some());
        // Another case: found by `find`, then the probe.
        let o = vfs.open(&file(Root::C, &["WORK", "data.TXT"]), &mode(FILE_OPEN, true, false, false)).unwrap();
        same(&o);
        assert_eq!(o.host.as_ref().unwrap().name, b"Data.txt");
        // A walked parent, and attribute-only (neither read nor write).
        let o = vfs.open(&file(Root::C, &["work", "sub", "DEEP.txt"]), &mode(FILE_OPEN, false, false, false)).unwrap();
        same(&o);
        // Writable: a second open with the wanted access.
        let o = vfs.open(&file(Root::C, &["work", "Data.txt"]), &mode(FILE_OPEN, true, true, false)).unwrap();
        same(&o);
        assert!(std::io::Write::write_all(&mut &o.file, b"z").is_ok());
        // Truncating dispositions do not take the read-only shortcut.
        let o = vfs.open(&file(Root::C, &["work", "Data.txt"]), &mode(FILE_OVERWRITE, true, false, false)).unwrap();
        same(&o);
        assert_eq!(o.information, FILE_OVERWRITTEN);
        // Created, a directory, the root itself, and FILE_CREATE on a name.
        let o = vfs.open(&file(Root::C, &["work", "new.txt"]), &mode(FILE_CREATE, true, true, false)).unwrap();
        same(&o);
        assert_eq!(o.information, FILE_CREATED);
        let o = vfs.open(&file(Root::C, &["work", "SUB"]), &mode(FILE_OPEN, true, false, true)).unwrap();
        same(&o);
        assert!(o.is_dir && o.meta.is_dir());
        let o = vfs.open(&file(Root::C, &["work"]), &mode(FILE_OPEN, true, false, true)).unwrap();
        same(&o);
        assert_eq!(
            vfs.open(&file(Root::C, &["work", "DATA.TXT"]), &mode(FILE_CREATE, true, true, false)).unwrap_err(),
            NtStatus::OBJECT_NAME_COLLISION
        );
        assert_eq!(
            vfs.open(&file(Root::C, &["work", "missing"]), &mode(FILE_OPEN, true, false, false)).unwrap_err(),
            NtStatus::OBJECT_NAME_NOT_FOUND
        );
        std::fs::remove_dir_all(d).unwrap();
    }

    /// D1070: the walk that takes the whole path at once reaches the same
    /// directory as the one that looks at each name: the exact name goes
    /// before another case, at every level, and a link is followed.
    #[test]
    fn a_walk_reaches_the_same_directory_in_one_open_or_in_many() {
        let d = std::env::temp_dir().join(format!("minwine-vfs-walk-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        for p in ["one/Two/three", "one/TWO/three", "ONE/two"] {
            std::fs::create_dir_all(d.join(p)).unwrap();
        }
        std::os::unix::fs::symlink("one/Two", d.join("link")).unwrap();
        std::fs::write(d.join("one/file"), b"x").unwrap();
        let vfs = Vfs::new(&Roots { drive_c: &d, system32: None, work: None }).unwrap();
        let walk = |c: &[&str]| {
            let c: Vec<String> = c.iter().map(|s| s.to_string()).collect();
            vfs.walk(Root::C, &c).map(|f| f.metadata().unwrap().ino())
        };
        let ino = |p: &str| Ok(std::fs::metadata(d.join(p)).unwrap().ino());
        assert_eq!(walk(&[]), ino("."));
        assert_eq!(walk(&["one", "Two", "three"]), ino("one/Two/three"));
        assert_eq!(walk(&["one", "TWO", "three"]), ino("one/TWO/three"));
        assert_eq!(walk(&["one", "two", "THREE"]), ino("one/TWO/three"), "the smallest other case");
        assert_eq!(walk(&["ONE", "two"]), ino("ONE/two"));
        assert_eq!(walk(&["ONE", "two", "three"]), Err(NtStatus::OBJECT_PATH_NOT_FOUND), "no way back from ONE");
        assert_eq!(walk(&["link", "three"]), ino("one/Two/three"));
        assert_eq!(walk(&["one", "file"]), Err(NtStatus::OBJECT_PATH_NOT_FOUND));
        assert_eq!(walk(&["one", "file", "x"]), Err(NtStatus::OBJECT_PATH_NOT_FOUND));
        assert_eq!(walk(&["one", "none"]), Err(NtStatus::OBJECT_PATH_NOT_FOUND));
        std::fs::remove_dir_all(d).unwrap();
    }

    /// The `syswow64` beside the overlay is `C:\Windows\SysWOW64` in the same
    /// way, each folder with its own files (D1140).
    #[test]
    fn the_overlay_s_sibling_is_syswow64() {
        use nt_types::file::disposition::*;
        let d = std::env::temp_dir().join(format!("minwine-vfs-syswow64-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        for dir in ["c/Windows/System32", "c/Windows/SysWOW64", "guest/system32", "guest/syswow64"] {
            std::fs::create_dir_all(d.join(dir)).unwrap();
        }
        std::fs::write(d.join("guest/system32/a.dll"), b"64").unwrap();
        std::fs::write(d.join("guest/syswow64/a.dll"), b"32-bit").unwrap();
        std::fs::write(d.join("c/Windows/SysWOW64/own.dll"), b"own").unwrap();
        let mode = |disposition, write| OpenMode {
            disposition,
            directory: false,
            non_directory: false,
            read: true,
            write,
            keep_name: false,
        };
        let at = |dir: &str, n: &str| file(Root::C, &["Windows", dir, n]);
        let roots = Roots { drive_c: &d.join("c"), system32: Some(&d.join("guest/system32")), work: None };
        let vfs = Vfs::new(&roots).unwrap();
        assert_eq!(vfs.stat(&at("System32", "a.dll")).unwrap().len(), 2);
        assert_eq!(vfs.stat(&at("SYSWOW64", "A.DLL")).unwrap().len(), 6);
        assert!(vfs.open(&at("SysWOW64", "a.dll"), &mode(FILE_OPEN, false)).unwrap().overlay);
        // The prefix's own names, each only in its folder.
        assert!(!vfs.open(&at("SysWOW64", "own.dll"), &mode(FILE_OPEN, false)).unwrap().overlay);
        assert_eq!(vfs.stat(&at("System32", "own.dll")).unwrap_err(), NtStatus::OBJECT_NAME_NOT_FOUND);
        let mut listed = Vfs::list(&File::open(d.join("guest/syswow64")).unwrap()).unwrap();
        vfs.add_prefix_entries(&file(Root::C, &["Windows", "SysWOW64"]), &mut listed).unwrap();
        assert_eq!(listed.iter().map(|e| e.name.as_str()).collect::<Vec<_>>(), ["a.dll", "own.dll"]);
        // A change is made in the prefix, on a copy, never in the build.
        vfs.open(&at("SysWOW64", "a.dll"), &mode(FILE_OPEN, true)).unwrap();
        vfs.open(&at("SysWOW64", "new.txt"), &mode(FILE_CREATE, true)).unwrap();
        let own = d.join("c/Windows/SysWOW64");
        assert_eq!(std::fs::read(own.join("a.dll")).unwrap(), b"32-bit");
        assert!(own.join("new.txt").is_file() && !d.join("guest/syswow64/new.txt").exists());
        let host = d.join("guest/syswow64/a.dll").canonicalize().unwrap();
        assert_eq!(vfs.dos_path(host.as_os_str().as_encoded_bytes()), r"C:\Windows\SysWOW64\a.dll");
        std::fs::remove_dir_all(d).unwrap();
    }

    /// D1622: the .NET runtime beside the DLL set is `C:\Windows\mono`, read
    /// only and not listed; without it the name is an ordinary one.
    #[test]
    fn the_runtime_beside_the_dll_set_is_read_only() {
        use nt_types::file::disposition::*;
        let d = std::env::temp_dir().join(format!("minwine-vfs-mono-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        for dir in ["c/Windows", "guest/system32", "guest/mono/bin"] {
            std::fs::create_dir_all(d.join(dir)).unwrap();
        }
        std::fs::write(d.join("guest/mono/bin/a.dll"), b"mono").unwrap();
        let mode = |disposition, write, keep_name| OpenMode {
            disposition,
            directory: false,
            non_directory: false,
            read: true,
            write,
            keep_name,
        };
        let a = file(Root::C, &["Windows", "Mono", "BIN", "A.dll"]);
        let new = file(Root::C, &["Windows", "mono", "bin", "new.dll"]);
        let roots = Roots { drive_c: &d.join("c"), system32: Some(&d.join("guest/system32")), work: None };
        let vfs = Vfs::new(&roots).unwrap();
        assert_eq!(vfs.stat(&a).unwrap().len(), 4);
        vfs.open(&a, &mode(FILE_OPEN, false, false)).unwrap();
        for (path, m) in [
            (&a, mode(FILE_OPEN, true, false)),
            (&a, mode(FILE_OPEN, false, true)),
            (&a, mode(FILE_OVERWRITE, false, false)),
            (&new, mode(FILE_CREATE, true, false)),
        ] {
            assert_eq!(vfs.open(path, &m).unwrap_err(), NtStatus::ACCESS_DENIED, "{m:?}");
        }
        assert!(Vfs::list(&File::open(d.join("c/Windows")).unwrap()).unwrap().is_empty());
        let own = file(Root::C, &["Windows", "own.dll"]);
        let host = vfs.open(&own, &mode(FILE_CREATE, true, true)).unwrap().host.unwrap();
        assert_eq!(vfs.rename(&host, &new, false).unwrap_err(), NtStatus::ACCESS_DENIED);
        assert_eq!(vfs.link(&host, &new, false).unwrap_err(), NtStatus::ACCESS_DENIED);
        let host = d.join("guest/mono/bin/a.dll").canonicalize().unwrap();
        assert_eq!(vfs.dos_path(host.as_os_str().as_encoded_bytes()), r"C:\Windows\mono\bin\a.dll");

        std::fs::remove_dir_all(d.join("guest/mono")).unwrap();
        let vfs = Vfs::new(&roots).unwrap();
        assert_eq!(vfs.stat(&a).unwrap_err(), NtStatus::OBJECT_PATH_NOT_FOUND);
        std::fs::remove_dir_all(d).unwrap();
    }

    /// Under an overlay, the prefix's own System32 answers for names the
    /// overlay lacks (D859); the overlay wins for its own names.
    #[test]
    fn the_prefix_system32_answers_for_names_the_overlay_lacks() {
        use nt_types::file::disposition::*;
        use std::io::Read;
        let d = std::env::temp_dir().join(format!("minwine-vfs-prefix-sys32-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("c/windows/system32")).unwrap();
        std::fs::create_dir_all(d.join("sys32")).unwrap();
        std::fs::write(d.join("sys32/kernel32.dll"), b"overlay").unwrap();
        std::fs::write(d.join("c/windows/system32/kernel32.dll"), b"prefix").unwrap();
        std::fs::write(d.join("c/windows/system32/mfc140u.dll"), b"mfc").unwrap();
        std::fs::write(d.join("c/windows/system32/nvapi64.dll"), b"MZ").unwrap();
        let mode = |disposition| OpenMode {
            disposition,
            directory: false,
            non_directory: false,
            read: true,
            write: false,
            keep_name: false,
        };
        let content = |o: Opened| {
            let mut s = String::new();
            (&o.file).read_to_string(&mut s).unwrap();
            s
        };
        let sys = |n: &str| file(Root::C, &["Windows", "System32", n]);
        let mut vfs = Vfs::new(&Roots { drive_c: &d.join("c"), system32: Some(&d.join("sys32")), work: None }).unwrap();
        // The overlay wins for its names; the prefix answers for the rest.
        assert_eq!(content(vfs.open(&sys("kernel32.dll"), &mode(FILE_OPEN)).unwrap()), "overlay");
        assert_eq!(content(vfs.open(&sys("MFC140U.DLL"), &mode(FILE_OPEN)).unwrap()), "mfc");
        // Only the overlay's own files are marked as minwine's (D1064).
        assert!(vfs.open(&sys("KERNEL32.dll"), &mode(FILE_OPEN)).unwrap().overlay);
        assert!(!vfs.open(&sys("mfc140u.dll"), &mode(FILE_OPEN)).unwrap().overlay);
        assert_eq!(content(vfs.open(&sys("mfc140u.dll"), &mode(FILE_OPEN_IF)).unwrap()), "mfc");
        assert_eq!(vfs.open(&sys("mfc140u.dll"), &mode(FILE_CREATE)).unwrap_err(), NtStatus::OBJECT_NAME_COLLISION);
        assert_eq!(vfs.stat(&sys("mfc140u.dll")).unwrap().len(), 3);
        assert_eq!(vfs.stat(&sys("absent.dll")).unwrap_err(), NtStatus::OBJECT_NAME_NOT_FOUND);
        assert_eq!(vfs.open(&sys("absent.dll"), &mode(FILE_OPEN)).unwrap_err(), NtStatus::OBJECT_NAME_NOT_FOUND);
        // A new file goes to the prefix (D928); so does a folder, and a
        // path below it is found there.
        vfs.open(&sys("new.txt"), &mode(FILE_CREATE)).unwrap();
        assert!(!d.join("sys32/new.txt").exists() && d.join("c/windows/system32/new.txt").is_file());
        std::fs::create_dir_all(d.join("c/windows/system32/sub")).unwrap();
        std::fs::write(d.join("c/windows/system32/sub/x.dll"), b"x").unwrap();
        let deep = file(Root::C, &["Windows", "System32", "sub", "x.dll"]);
        assert_eq!(content(vfs.open(&deep, &mode(FILE_OPEN)).unwrap()), "x");
        // The listing: the overlay's names, then the prefix's others, in
        // NTFS order; a hidden name stays hidden (the open is checked first).
        vfs.hide_system32(vec!["nvapi64.dll".into()], || vec!["nvapi64.dll".into()]);
        assert_eq!(vfs.stat(&sys("nvapi64.dll")).unwrap_err(), NtStatus::OBJECT_NAME_NOT_FOUND);
        let dir = file(Root::C, &["Windows", "System32"]);
        let mut listed = Vfs::list(&File::open(d.join("sys32")).unwrap()).unwrap();
        vfs.add_prefix_entries(&dir, &mut listed).unwrap();
        let names: Vec<&str> = listed.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, ["kernel32.dll", "mfc140u.dll", "new.txt", "nvapi64.dll", "sub"]);
        assert!(!listed.iter().any(|e| e.name.starts_with(".minwine")));
        let mut other = Vec::new();
        vfs.add_prefix_entries(&file(Root::C, &["Windows"]), &mut other).unwrap();
        assert!(other.is_empty());
        // Without an overlay, C:\Windows\System32 is the prefix's own.
        let plain = Vfs::new(&Roots { drive_c: &d.join("c"), system32: None, work: None }).unwrap();
        assert_eq!(content(plain.open(&sys("kernel32.dll"), &mode(FILE_OPEN)).unwrap()), "prefix");
        assert!(!plain.open(&sys("kernel32.dll"), &mode(FILE_OPEN)).unwrap().overlay);
        let mut none = Vec::new();
        plain.add_prefix_entries(&dir, &mut none).unwrap();
        assert!(none.is_empty());
        std::fs::remove_dir_all(d).unwrap();
    }

    /// Under an overlay, every change to a name directly in System32 is made
    /// in the prefix's own System32 and none in the overlay (D928); reads
    /// still find the overlay's file first (D859).
    #[test]
    fn changes_to_an_overlaid_system32_go_to_the_prefix() {
        use nt_types::file::created::*;
        use nt_types::file::disposition::*;
        use std::io::{Read, Write};
        let d = std::env::temp_dir().join(format!("minwine-vfs-sys32-writes-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("c/windows/system32")).unwrap();
        std::fs::create_dir_all(d.join("sys32")).unwrap();
        std::fs::create_dir_all(d.join("c/temp")).unwrap();
        for n in ["msvcp140_2.dll", "keep.dll", "gone.dll", "edit.dll", "taken.dll"] {
            std::fs::write(d.join("sys32").join(n), b"minwine").unwrap();
        }
        let overlay_before: Vec<_> =
            std::fs::read_dir(d.join("sys32")).unwrap().map(|e| e.unwrap().file_name()).collect();
        let mode = |disposition, read, write, keep_name| OpenMode {
            disposition,
            directory: false,
            non_directory: false,
            read,
            write,
            keep_name,
        };
        let content = |o: &Opened| {
            let mut s = String::new();
            (&o.file).read_to_string(&mut s).unwrap();
            s
        };
        let sys = |n: &str| file(Root::C, &["Windows", "System32", n]);
        let prefix = |n: &str| d.join("c/windows/system32").join(n);
        let vfs = Vfs::new(&Roots { drive_c: &d.join("c"), system32: Some(&d.join("sys32")), work: None }).unwrap();

        // CREATE_ALWAYS over an overlay name: an empty copy in the prefix,
        // overwritten (the name existed); the overlay's file is untouched.
        let o = vfs.open(&sys("MSVCP140_2.dll"), &mode(FILE_OVERWRITE_IF, false, true, false)).unwrap();
        assert_eq!(o.information, FILE_OVERWRITTEN);
        (&o.file).write_all(b"microsoft").unwrap();
        assert_eq!(std::fs::read(prefix("MSVCP140_2.dll")).unwrap(), b"microsoft");
        assert_eq!(std::fs::read(d.join("sys32/msvcp140_2.dll")).unwrap(), b"minwine");
        // A read still finds the overlay's file.
        let o = vfs.open(&sys("msvcp140_2.dll"), &mode(FILE_OPEN, true, false, false)).unwrap();
        assert_eq!(content(&o), "minwine");
        // A second change opens the prefix's copy (either spelling).
        let o = vfs.open(&sys("msvcp140_2.dll"), &mode(FILE_OPEN, true, true, false)).unwrap();
        assert_eq!(content(&o), "microsoft");
        assert!(!o.overlay, "the prefix's copy");

        // A write open in place copies the overlay's bytes first.
        let o = vfs.open(&sys("edit.dll"), &mode(FILE_OPEN, true, true, false)).unwrap();
        assert_eq!((o.information, content(&o)), (FILE_OPENED, "minwine".to_string()));
        assert!(prefix("edit.dll").is_file());

        // A DELETE-access open names the prefix's copy, so the unlink the NT
        // layer makes through it leaves the overlay alone.
        let o = vfs.open(&sys("gone.dll"), &mode(FILE_OPEN, false, false, true)).unwrap();
        let host = o.host.unwrap();
        assert_eq!(host.name, b"gone.dll");
        sys::fs::unlink_in(host.parent.as_fd(), &host.name, false).unwrap();
        assert!(d.join("sys32/gone.dll").is_file() && !prefix("gone.dll").exists());

        // A read-only open with an opening-or-creating disposition changes
        // nothing; FILE_CREATE of an overlay name collides.
        vfs.open(&sys("keep.dll"), &mode(FILE_OPEN_IF, true, false, false)).unwrap();
        assert!(!prefix("keep.dll").exists());
        assert_eq!(
            vfs.open(&sys("keep.dll"), &mode(FILE_CREATE, true, true, false)).unwrap_err(),
            NtStatus::OBJECT_NAME_COLLISION
        );

        // A rename into System32: to the prefix; onto an overlay name only
        // with replace.
        std::fs::write(d.join("c/temp/a.tmp"), b"a").unwrap();
        let from = |n: &str| HostName { parent: File::open(d.join("c/temp")).unwrap(), name: n.as_bytes().to_vec() };
        let moved = vfs.rename(&from("a.tmp"), &sys("concrt140.dll"), false).unwrap();
        assert_eq!(moved.name, b"concrt140.dll");
        assert_eq!(std::fs::read(prefix("concrt140.dll")).unwrap(), b"a");
        std::fs::write(d.join("c/temp/b.tmp"), b"b").unwrap();
        assert_eq!(vfs.rename(&from("b.tmp"), &sys("taken.dll"), false).unwrap_err(), NtStatus::OBJECT_NAME_COLLISION);
        vfs.rename(&from("b.tmp"), &sys("taken.dll"), true).unwrap();
        assert_eq!(std::fs::read(prefix("taken.dll")).unwrap(), b"b");
        // A hard link too.
        std::fs::write(d.join("c/temp/l.tmp"), b"l").unwrap();
        vfs.link(&from("l.tmp"), &sys("linked.dll"), false).unwrap();
        assert!(prefix("linked.dll").is_file() && !d.join("sys32/linked.dll").exists());
        // The name of a prefix copy opened without keeping it is found.
        let id = |p: &std::path::Path| {
            let m = std::fs::metadata(p).unwrap();
            (m.dev(), m.ino())
        };
        assert_eq!(vfs.host_name(&sys("edit.dll"), id(&prefix("edit.dll"))).unwrap().name, b"edit.dll");
        assert_eq!(vfs.host_name(&sys("keep.dll"), id(&d.join("sys32/keep.dll"))).unwrap().name, b"keep.dll");
        assert_eq!(vfs.host_name(&sys("keep.dll"), (0, 0)).unwrap_err(), NtStatus::ACCESS_DENIED);

        // The overlay holds exactly what it held, and no private name is left.
        let mut after: Vec<_> = std::fs::read_dir(d.join("sys32")).unwrap().map(|e| e.unwrap().file_name()).collect();
        let mut before = overlay_before;
        after.sort();
        before.sort();
        assert_eq!(after, before);
        for e in std::fs::read_dir(d.join("sys32")).unwrap() {
            assert_eq!(std::fs::read(e.unwrap().path()).unwrap(), b"minwine");
        }
        assert!(
            !std::fs::read_dir(prefix("")).unwrap().any(|e| e.unwrap().file_name().to_string_lossy().starts_with('.'))
        );
        std::fs::remove_dir_all(d).unwrap();
    }

    /// The overlay's image of an absent DLL is a last resort (D1215): the
    /// prefix's own file of the name goes before it everywhere, a create or a
    /// rename makes the name in the prefix, and a real DLL of the set under a
    /// listed name wins as before.
    #[test]
    fn the_image_of_an_absent_dll_is_a_last_resort() {
        use nt_types::file::created::*;
        use nt_types::file::disposition::*;
        use std::ffi::OsStr;
        use std::io::{Read, Write};
        use std::os::unix::ffi::OsStrExt;
        let d = std::env::temp_dir().join(format!("minwine-vfs-absent-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        for dir in ["c/windows/system32", "c/windows/syswow64", "c/temp", "guest/system32", "guest/syswow64"] {
            std::fs::create_dir_all(d.join(dir)).unwrap();
        }
        let image = |n: &str| format!("image of {n}").into_bytes();
        for set in ["guest/system32", "guest/syswow64"] {
            for n in ["none.dll", "gone.dll"] {
                std::fs::write(d.join(set).join(n), image(n)).unwrap();
            }
        }
        // Listed, but a real DLL; as long as the image; the image and more.
        std::fs::write(d.join("guest/system32/real.dll"), b"image of REAL.dll").unwrap();
        std::fs::write(d.join("guest/system32/long.dll"), b"image of long.dll.").unwrap();
        std::fs::write(d.join("guest/system32/kernel32.dll"), image("kernel32.dll")).unwrap();
        let own = |n: &str| d.join("c/windows/system32").join(n);
        for n in ["real.dll", "long.dll", "kernel32.dll"] {
            std::fs::write(own(n), b"prefix").unwrap();
        }
        let roots = Roots { drive_c: &d.join("c"), system32: Some(&d.join("guest/system32")), work: None };
        let mut vfs = Vfs::new(&roots).unwrap();
        let listed = ["gone.dll", "long.dll", "none.dll", "real.dll"].map(String::from).to_vec();
        vfs.set_absent_images(listed, |n| format!("image of {n}").into_bytes());
        let mode = |disposition, write, keep_name| OpenMode {
            disposition,
            directory: false,
            non_directory: false,
            read: true,
            write,
            keep_name,
        };
        let sys = |n: &str| file(Root::C, &["Windows", "System32", n]);
        let read = |p: &NtPath| {
            let o = vfs.open(p, &mode(FILE_OPEN, false, false)).unwrap();
            let mut s = String::new();
            (&o.file).read_to_string(&mut s).unwrap();
            assert_eq!(vfs.stat(p).unwrap().len(), s.len() as u64);
            (s, o.overlay)
        };
        let listing = || {
            let mut l = Vfs::list(&File::open(d.join("guest/system32")).unwrap()).unwrap();
            vfs.add_prefix_entries(&file(Root::C, &["Windows", "System32"]), &mut l).unwrap();
            l.into_iter().map(|e| (e.name, e.meta.len())).collect::<Vec<_>>()
        };
        let none = ("image of none.dll".to_string(), true);

        // Alone, it is the file of the name; a read leaves the prefix alone.
        assert_eq!(read(&sys("None.dll")), none);
        assert!(!own("none.dll").exists());
        // By content too: the set's real DLLs go before the prefix's.
        for n in ["real.dll", "long.dll", "kernel32.dll"] {
            assert!(read(&sys(n)).1, "{n}");
        }
        // It is in no create's way; the file made is then the only one.
        let o = vfs.open(&sys("NONE.dll"), &mode(FILE_CREATE, true, false)).unwrap();
        assert_eq!(o.information, FILE_CREATED);
        (&o.file).write_all(b"installed").unwrap();
        assert_eq!(read(&sys("none.dll")), ("installed".into(), false));
        assert_eq!(
            vfs.open(&sys("none.dll"), &mode(FILE_CREATE, true, false)).unwrap_err(),
            NtStatus::OBJECT_NAME_COLLISION
        );
        assert_eq!(
            listing(),
            [("gone.dll", 17), ("kernel32.dll", 21), ("long.dll", 18), ("NONE.dll", 9), ("real.dll", 17)]
                .map(|(n, l)| (n.to_string(), l))
        );
        // The paths that find a name without opening it.
        let (dir, name) = vfs.locate(&sys("none.dll")).unwrap();
        assert_eq!((name.as_slice(), dir.metadata().unwrap().ino()), (&b"NONE.dll"[..], ino(&own(""))));
        assert_eq!(vfs.host_path(&sys("none.dll")).unwrap(), own("NONE.dll").as_os_str().as_encoded_bytes());
        assert!(vfs.host_path(&sys("gone.dll")).unwrap().ends_with(b"/guest/system32/gone.dll"));
        // Overwritten in place, and moved aside: the image again, until it
        // is moved back over nothing.
        let o = vfs.open(&sys("none.dll"), &mode(FILE_OVERWRITE_IF, true, false)).unwrap();
        assert_eq!(o.information, FILE_OVERWRITTEN);
        let host = vfs.open(&sys("none.dll"), &mode(FILE_OPEN, false, true)).unwrap().host.unwrap();
        let aside = vfs.rename(&host, &file(Root::C, &["temp", "none.old"]), false).unwrap();
        assert_eq!(read(&sys("none.dll")), none);
        let back = vfs.rename(&aside, &sys("none.dll"), false).unwrap();
        assert!(!read(&sys("none.dll")).1);
        // A second file cannot be moved or linked there without replacing.
        std::fs::write(d.join("c/temp/b"), b"b").unwrap();
        let b = HostName { parent: File::open(d.join("c/temp")).unwrap(), name: b"b".to_vec() };
        assert_eq!(vfs.rename(&b, &sys("none.dll"), false).unwrap_err(), NtStatus::OBJECT_NAME_COLLISION);
        assert_eq!(vfs.link(&b, &sys("none.dll"), false).unwrap_err(), NtStatus::OBJECT_NAME_COLLISION);
        assert_eq!(vfs.rename(&b, &sys("real.dll"), false).unwrap_err(), NtStatus::OBJECT_NAME_COLLISION);
        vfs.link(&b, &sys("gone.dll"), false).unwrap();
        assert_eq!(read(&sys("gone.dll")), ("b".into(), false));
        // Deleted: the image again. A delete of the image leaves it.
        for _ in 0..2 {
            let host = vfs.open(&sys("none.dll"), &mode(FILE_OPEN, false, true)).unwrap().host.unwrap();
            sys::fs::unlink_in(host.parent.as_fd(), &host.name, false).unwrap();
            assert_eq!(read(&sys("none.dll")), none);
        }
        drop(back);
        // A symlink reparse point in the prefix's folder is found there too.
        let link =
            crate::reparse::Link { kind: crate::reparse::Kind::Absolute, directory: false, body: b"tmp".to_vec() };
        std::os::unix::fs::symlink(OsStr::from_bytes(&crate::reparse::encode(&link)), own("link.dll")).unwrap();
        assert!(vfs.open_link(&sys("link.dll"), &mode(FILE_OPEN, false, false)).unwrap().is_some());
        assert!(vfs.meets_reparse(&sys("link.dll"), false).unwrap() && !vfs.meets_reparse(&sys("b"), false).unwrap());
        // SysWOW64's set by the same rule.
        std::fs::write(d.join("c/windows/syswow64/none.dll"), b"32").unwrap();
        assert_eq!(read(&file(Root::C, &["Windows", "SysWOW64", "none.dll"])), ("32".into(), false));
        assert_eq!(std::fs::read(d.join("guest/system32/none.dll")).unwrap(), image("none.dll"));
        std::fs::remove_dir_all(d).unwrap();
    }

    /// A hidden `System32` file (D848) is absent for an open and a query,
    /// a create of it is denied, and only `System32`'s listing leaves it
    /// out; the same name elsewhere is untouched.
    #[test]
    fn hidden_system32_files_are_absent() {
        use nt_types::file::disposition::*;
        let d = std::env::temp_dir().join(format!("minwine-vfs-hidden-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("c/Windows")).unwrap();
        std::fs::create_dir_all(d.join("sys32")).unwrap();
        for f in ["atiadlxx.dll", "nvapi64.dll", "kernel32.dll"] {
            std::fs::write(d.join("sys32").join(f), b"MZ").unwrap();
        }
        // The folder of 32-bit DLLs beside it (D1140, D1172).
        std::fs::create_dir_all(d.join("syswow64")).unwrap();
        std::fs::write(d.join("syswow64/nvapi.dll"), b"MZ").unwrap();
        std::fs::write(d.join("syswow64/kernel32.dll"), b"MZ").unwrap();
        std::fs::write(d.join("c/nvapi64.dll"), b"MZ").unwrap();
        let mut vfs = Vfs::new(&Roots { drive_c: &d.join("c"), system32: Some(&d.join("sys32")), work: None }).unwrap();
        let decided = std::sync::Arc::new(std::sync::atomic::AtomicU32::new(0));
        let count = decided.clone();
        vfs.hide_system32(vec!["atiadlxx.dll".into(), "nvapi64.dll".into()], move || {
            count.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            vec!["nvapi64.dll".into()]
        });
        let decisions = || decided.load(std::sync::atomic::Ordering::Relaxed);
        let mode = |disposition| OpenMode {
            disposition,
            directory: false,
            non_directory: false,
            read: true,
            write: false,
            keep_name: false,
        };
        let sys = |n: &str| file(Root::C, &["Windows", "System32", n]);
        // Nothing is decided for another name, there or elsewhere (D1062).
        assert!(vfs.open(&sys("kernel32.dll"), &mode(FILE_OPEN)).is_ok());
        assert!(vfs.stat(&sys("absent.dll")).is_err());
        assert!(vfs.stat(&file(Root::C, &["nvapi64.dll"])).is_ok());
        assert!(vfs.hidden_in(&file(Root::C, &["Windows"])).is_empty());
        assert_eq!(decisions(), 0);
        // A candidate that is not hidden opens.
        assert!(vfs.open(&sys("atiadlxx.dll"), &mode(FILE_OPEN)).is_ok());
        assert_eq!(decisions(), 1);
        assert_eq!(vfs.open(&sys("NVAPI64.DLL"), &mode(FILE_OPEN)).unwrap_err(), NtStatus::OBJECT_NAME_NOT_FOUND);
        assert_eq!(vfs.open(&sys("nvapi64.dll"), &mode(FILE_OVERWRITE)).unwrap_err(), NtStatus::OBJECT_NAME_NOT_FOUND);
        for create in [FILE_CREATE, FILE_OPEN_IF, FILE_SUPERSEDE, FILE_OVERWRITE_IF] {
            assert_eq!(vfs.open(&sys("nvapi64.dll"), &mode(create)).unwrap_err(), NtStatus::ACCESS_DENIED);
        }
        assert_eq!(vfs.stat(&sys("nvapi64.dll")).unwrap_err(), NtStatus::OBJECT_NAME_NOT_FOUND);
        assert!(vfs.stat(&sys("kernel32.dll")).is_ok());
        // Elsewhere, and a deeper path, are not hidden.
        assert!(vfs.open(&file(Root::C, &["nvapi64.dll"]), &mode(FILE_OPEN)).is_ok());
        assert_eq!(vfs.hidden_in(&file(Root::C, &["windows", "SYSTEM32"])), ["nvapi64.dll".to_string()]);
        assert!(vfs.hidden_in(&file(Root::C, &["Windows"])).is_empty());
        assert!(vfs.hidden_in(&file(Root::Z, &["Windows", "System32"])).is_empty());
        assert_eq!(decisions(), 1, "decided once");
        // A listing decides too.
        vfs.hide_system32(vec!["nvapi64.dll".into()], || vec!["nvapi64.dll".into()]);
        assert_eq!(vfs.hidden_in(&file(Root::C, &["Windows", "System32"])), ["nvapi64.dll".to_string()]);
        // SysWOW64 hides its names too.
        let wow = |n: &str| file(Root::C, &["Windows", "SysWOW64", n]);
        assert!(vfs.open(&wow("nvapi.dll"), &mode(FILE_OPEN)).is_ok());
        vfs.hide_system32(vec!["nvapi.dll".into()], || vec!["nvapi.dll".into()]);
        assert_eq!(vfs.open(&wow("NvApi.dll"), &mode(FILE_OPEN)).unwrap_err(), NtStatus::OBJECT_NAME_NOT_FOUND);
        assert_eq!(vfs.stat(&wow("nvapi.dll")).unwrap_err(), NtStatus::OBJECT_NAME_NOT_FOUND);
        assert!(vfs.open(&wow("kernel32.dll"), &mode(FILE_OPEN)).is_ok());
        assert_eq!(vfs.hidden_in(&file(Root::C, &["windows", "syswow64"])), ["nvapi.dll".to_string()]);
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn namespace_roots() {
        assert_eq!(abs(r"\??\C:\work\a.txt"), Ok(file(Root::C, &["work", "a.txt"])));
        assert_eq!(abs(r"\??\c:\WORK\Sub\a.txt"), Ok(file(Root::C, &["WORK", "Sub", "a.txt"])));
        assert_eq!(abs(r"\DosDevices\C:\app\x.exe"), Ok(file(Root::C, &["app", "x.exe"])));
        assert_eq!(
            abs(r"\GLOBAL??\C:\windows\SYSTEM32\ntdll.dll"),
            Ok(file(Root::C, &["windows", "SYSTEM32", "ntdll.dll"]))
        );
        assert_eq!(abs(r"\??\C:\work"), Ok(file(Root::C, &["work"])));
        assert_eq!(
            abs(r"\??\C:\work\"),
            Ok(NtPath::File { root: Root::C, components: vec!["work".into()], trailing_separator: true })
        );
        assert_eq!(abs(r"\Device\HarddiskVolume1\work"), Ok(file(Root::C, &["work"])));
        assert_eq!(abs(r"\Device\HarddiskVolume2\tmp"), Ok(file(Root::Z, &["tmp"])));
        assert_eq!(abs(r"\??\NUL"), Ok(NtPath::NullDevice));
        assert_eq!(abs(r"\??\nul"), Ok(NtPath::NullDevice));
        assert_eq!(abs(r"\Device\Null"), Ok(NtPath::NullDevice));
        assert_eq!(abs(r"\Device\NamedPipe\"), Ok(NtPath::NamedPipeRoot));
        assert_eq!(abs(r"\device\namedpipe"), Ok(NtPath::NamedPipeRoot));
        // D575: `\Device\CNG` in any case, a trailing separator, a sub-path.
        for n in [r"\Device\CNG", r"\device\cng", r"\DEVICE\CNG", r"\Device\CNG\", r"\Device\CNG\x\y"] {
            assert_eq!(abs(n), Ok(NtPath::CngDevice), "{n}");
        }
        assert_eq!(NtPath::CngDevice.to_string(), r"\Device\CNG");
        assert_ne!(abs(r"\Device\CNG "), Ok(NtPath::CngDevice), "a trailing space is another name");
        assert_ne!(abs(r"\Device\CNGX"), Ok(NtPath::CngDevice));
        assert_ne!(abs(r"\??\CNG"), Ok(NtPath::CngDevice), "no DOS name");
        assert_eq!(abs(r"\Device\NamedPipe\x"), Err(NtStatus::OBJECT_PATH_NOT_FOUND), "named pipes: step 2");
        assert_eq!(abs(r"\??\pipe\x"), Err(NtStatus::OBJECT_PATH_NOT_FOUND), "named pipes: step 2");
        // D651 item 2: the console's names; the open decides what they are.
        use crate::console::Name;
        for (n, want) in [
            (r"\??\CON", Name::Con),
            (r"\??\con", Name::Con),
            (r"\DosDevices\CON", Name::Con),
            (r"\??\CONIN$", Name::Input),
            (r"\??\conin$", Name::Input),
            (r"\??\conout$", Name::Output),
            (r"\Device\ConDrv\CurrentIn", Name::Input),
            (r"\device\condrv\currentout", Name::Output),
            (r"\Device\ConDrv\Console", Name::Con),
        ] {
            assert_eq!(abs(n), Ok(NtPath::Console(want)), "{n}");
        }
        assert_eq!(NtPath::Console(Name::Input).to_string(), r"\Device\ConDrv");
        assert_eq!(abs(r"\??\CON\x"), Err(NtStatus::OBJECT_PATH_NOT_FOUND), "not a directory");
        assert_eq!(abs(r"\??\CONIN$ "), Err(NtStatus::OBJECT_PATH_NOT_FOUND), "RTL drops the space, not NT");
        assert_eq!(abs(r"\Device\ConDrv\Other"), Err(NtStatus::OBJECT_PATH_NOT_FOUND));
        assert_eq!(abs(r"\Device\ConDrv"), Err(NtStatus::OBJECT_PATH_NOT_FOUND));
        assert_eq!(abs(r"\??\PRN"), Err(NtStatus::OBJECT_NAME_NOT_FOUND));
        assert_eq!(abs(r"\??\com1"), Err(NtStatus::OBJECT_NAME_NOT_FOUND));
        assert_eq!(abs(r"\??\COM10"), Err(NtStatus::OBJECT_NAME_NOT_FOUND));
        assert_eq!(abs(r"\??\LPT256"), Err(NtStatus::OBJECT_NAME_NOT_FOUND));
        for n in [r"\??\COM", r"\??\COM0", r"\??\COM1x", r"\??\COM10\x"] {
            assert_eq!(abs(n), Err(NtStatus::OBJECT_PATH_NOT_FOUND), "{n}");
        }
    }

    #[test]
    fn unmapped_drives_and_devices_are_not_found() {
        for p in [
            r"\??\D:\work\a",
            r"\??\UNC\server\share",
            r"\??\NUL\x",
            r"\Device\HarddiskVolume3\work",
            r"\",
            r"\etc\passwd",
            r"\??\",
        ] {
            assert_eq!(abs(p), Err(NtStatus::OBJECT_PATH_NOT_FOUND), "{p}");
        }
        assert_eq!(abs(r"\??\C:\"), Ok(file(Root::C, &[])));
        assert_eq!(abs(r"\??\Z:\"), Ok(file(Root::Z, &[])));
        assert_eq!(abs(r"\??\C:\Users\x"), Ok(file(Root::C, &["Users", "x"])));
    }

    #[test]
    fn traversal_and_bad_names_are_invalid() {
        for p in [
            r"\??\C:\work\..\..\etc\passwd",
            r"\??\C:\work\.\a",
            r"\??\C:\work\a\..",
            r"\??\C:\work\a\\b",
            r"\??\C:\work\a:stream",
            r"\??\C:\work\a/b",
            r"\??\C:\work\a*",
            r"\??\C:\work\a?",
            "\\??\\C:\\work\\a\u{1}",
            r"\??\C:\work\a\\",
        ] {
            assert_eq!(abs(p), Err(NtStatus::OBJECT_NAME_INVALID), "{p}");
        }
        let long = format!(r"\??\C:\work\{}", "x".repeat(256));
        assert_eq!(abs(&long), Err(NtStatus::OBJECT_NAME_INVALID));
        let ok = format!(r"\??\C:\work\{}", "x".repeat(255));
        assert!(abs(&ok).is_ok());
        assert_eq!(abs("relative"), Err(NtStatus::OBJECT_PATH_SYNTAX_BAD));
        assert_eq!(utf16_name(&[0xD800]), Err(NtStatus::OBJECT_NAME_INVALID));
    }

    #[test]
    fn relative_names() {
        let work = file(Root::C, &["work", "sub"]);
        assert_eq!(normalize_relative(&work, "a.txt"), Ok(file(Root::C, &["work", "sub", "a.txt"])));
        assert_eq!(normalize_relative(&work, ""), Ok(file(Root::C, &["work", "sub"])));
        assert_eq!(normalize_relative(&work, r"\a"), Err(NtStatus::OBJECT_NAME_INVALID));
        assert_eq!(normalize_relative(&work, r"..\x"), Err(NtStatus::OBJECT_NAME_INVALID));
        assert_eq!(normalize_relative(&NtPath::NullDevice, "x"), Err(NtStatus::OBJECT_TYPE_MISMATCH));
        assert_eq!(normalize_relative(&NtPath::NamedPipeRoot, "x"), Err(NtStatus::OBJECT_TYPE_MISMATCH));
        assert_eq!(normalize_relative(&NtPath::CngDevice, "x"), Err(NtStatus::OBJECT_TYPE_MISMATCH));
        assert_eq!(file(Root::C, &["work", "sub", "a"]).to_string(), r"\??\C:\work\sub\a");
    }

    #[test]
    fn folding() {
        assert!(eq_fold("ntdll.DLL", "NTDLL.dll"));
        assert!(eq_fold("straße", "STRAßE"), "multi-character mappings keep the character");
        assert!(eq_fold("ÉCOLE", "école"));
        assert!(!eq_fold("a", "b"));
    }
}
