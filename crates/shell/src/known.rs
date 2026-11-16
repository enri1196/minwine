//! The known-folder table and how a folder's path is made (D326).
//!
//! The table ([`known_table`](self)) is native run r2's FolderDescriptions
//! entries that have an SDK FOLDERID: category, parent, relative path, the
//! User Shell Folders value that redirects it, and whether a new profile
//! has it. A path is made the way native runs showed:
//!
//! - a virtual folder has none (`E_FAIL`);
//! - a fixed folder is the system's (Windows directory, Program Files, the
//!   profile, `ProfileList`'s ProgramData and Public), through [`Sys`];
//! - a per-user or common folder is its User Shell Folders value (HKCU or
//!   HKLM) when there is one, unless `KF_FLAG_DEFAULT_PATH`; else its
//!   parent's path (the profile for a per-user folder without one) and its
//!   relative path.
//!
//! The User Shell Folders value is expanded with the process environment,
//! as on Windows; Windows' per-process cache of the answers (invalidated
//! asynchronously when the key changes, run r2) is not kept: every call
//! reads the registry again.

use crate::hr;
use crate::text::{BACKSLASH, Text};

#[path = "known_table.rs"]
mod table;

/// A GUID by its fields.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Guid {
    pub d1: u32,
    pub d2: u16,
    pub d3: u16,
    pub d4: [u8; 8],
}

pub const fn guid(d1: u32, d2: u16, d3: u16, d4: [u8; 8]) -> Guid {
    Guid { d1, d2, d3, d4 }
}

impl Guid {
    /// From the 16 bytes of a `GUID` in memory.
    pub fn from_bytes(b: &[u8; 16]) -> Guid {
        let mut d4 = [0u8; 8];
        d4.copy_from_slice(&b[8..]);
        Guid {
            d1: u32::from_le_bytes([b[0], b[1], b[2], b[3]]),
            d2: u16::from_le_bytes([b[4], b[5]]),
            d3: u16::from_le_bytes([b[6], b[7]]),
            d4,
        }
    }

    /// `{XXXXXXXX-XXXX-XXXX-XXXX-XXXXXXXXXXXX}`, uppercase, one unit at a
    /// time.
    pub fn text(&self, mut f: impl FnMut(u16)) {
        const H: &[u8; 16] = b"0123456789ABCDEF";
        let hex = |v: u64, n: u32, f: &mut dyn FnMut(u16)| {
            for k in (0..n).rev() {
                f(H[((v >> (4 * k)) & 15) as usize] as u16);
            }
        };
        f(b'{' as u16);
        hex(self.d1 as u64, 8, &mut f);
        f(b'-' as u16);
        hex(self.d2 as u64, 4, &mut f);
        f(b'-' as u16);
        hex(self.d3 as u64, 4, &mut f);
        f(b'-' as u16);
        hex(((self.d4[0] as u64) << 8) | self.d4[1] as u64, 4, &mut f);
        f(b'-' as u16);
        for b in &self.d4[2..] {
            hex(*b as u64, 2, &mut f);
        }
        f(b'}' as u16);
    }
}

/// A FolderDescriptions `Category`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Category {
    Virtual,
    Fixed,
    Common,
    PerUser,
}

/// How a fixed folder is found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fixed {
    None,
    Windows,
    System,
    SystemX86,
    Fonts,
    Resources,
    LocalizedResources,
    ProgramFiles,
    ProgramFilesX86,
    CommonFiles,
    CommonFilesX86,
    ProgramData,
    Profile,
    Public,
    UserProfiles,
}

/// A known folder.
#[derive(Clone, Copy, Debug)]
pub struct Folder {
    /// The SDK name without `FOLDERID_`.
    pub symbol: &'static str,
    pub id: Guid,
    /// FolderDescriptions' `Name`.
    pub name: &'static str,
    pub category: Category,
    /// The parent's index, or [`NONE`].
    pub parent: u16,
    pub relative: &'static str,
    /// The User Shell Folders value naming its redirection: the legacy name
    /// of a folder with a CSIDL, else the GUID; empty when it has none.
    pub usf: &'static str,
    pub fixed: Fixed,
    /// A library file (`.library-ms`), not a directory.
    pub stream: bool,
    /// A new profile (prefix) has it (the native run's profile had it).
    pub new_profile: bool,
}

pub const NONE: u16 = u16::MAX;
/// A CSIDL of a virtual folder that has no FOLDERID (`CSIDL_COMPUTERSNEARME`).
pub const VIRTUAL_NONE: u16 = u16::MAX - 1;

pub fn folders() -> &'static [Folder] {
    table::FOLDERS
}

pub fn folder(i: usize) -> &'static Folder {
    &table::FOLDERS[i]
}

/// The folder of a FOLDERID.
pub fn by_id(id: &Guid) -> Option<usize> {
    table::FOLDERS.iter().position(|f| f.id == *id)
}

/// The folder by its SDK name (tests, the prefix).
pub fn by_symbol(s: &str) -> Option<usize> {
    table::FOLDERS.iter().position(|f| f.symbol == s)
}

/// What a CSIDL names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Csidl {
    Folder(usize),
    /// A virtual folder: no path (`E_FAIL`).
    Virtual,
    /// No folder (`E_INVALIDARG`).
    Invalid,
}

/// `CSIDL_*` (the low byte).
pub fn by_csidl(c: u32) -> Csidl {
    let c = (c & 0xFF) as usize;
    if c >= 0x40 {
        return Csidl::Invalid;
    }
    match table::CSIDL[c] {
        NONE => Csidl::Invalid,
        VIRTUAL_NONE => Csidl::Virtual,
        i if folder(i as usize).category == Category::Virtual => Csidl::Virtual,
        i => Csidl::Folder(i as usize),
    }
}

/// `KF_FLAG_*`.
pub mod kf {
    pub const SIMPLE_IDLIST: u32 = 0x0000_0100;
    pub const NOT_PARENT_RELATIVE: u32 = 0x0000_0200;
    pub const DEFAULT_PATH: u32 = 0x0000_0400;
    pub const INIT: u32 = 0x0000_0800;
    pub const NO_ALIAS: u32 = 0x0000_1000;
    pub const DONT_UNEXPAND: u32 = 0x0000_2000;
    pub const DONT_VERIFY: u32 = 0x0000_4000;
    pub const CREATE: u32 = 0x0000_8000;
    pub const NO_APPCONTAINER_REDIRECTION: u32 = 0x0001_0000;
    pub const ALIAS_ONLY: u32 = 0x8000_0000;
    /// The bits run r2 refused (`E_INVALIDARG`); the others are accepted.
    pub const REFUSED: u32 = 0xC000_0000;
}

/// `CSIDL_FLAG_*` and their `KF_FLAG_*` meaning.
pub mod csidl {
    pub const CREATE: u32 = 0x8000;
    pub const DONT_VERIFY: u32 = 0x4000;
    pub const DONT_UNEXPAND: u32 = 0x2000;
    pub const NO_ALIAS: u32 = 0x1000;
    pub const PER_USER_INIT: u32 = 0x0800;
    pub const MASK: u32 = 0xFF00;

    /// The KF flags a CSIDL's flags and `SHGFP_TYPE_DEFAULT` mean.
    pub fn kf_flags(c: u32, default: bool) -> u32 {
        let mut f = c & (CREATE | DONT_VERIFY | DONT_UNEXPAND | NO_ALIAS | PER_USER_INIT);
        if default {
            f |= super::kf::DEFAULT_PATH;
        }
        f
    }
}

/// Paths are made in a buffer of this many units; longer ones fail with
/// `FILENAME_EXCED_RANGE` (D326).
pub const PATH_UNITS: usize = 4096;

/// A path being made.
#[derive(Clone, Debug)]
pub struct PathBuf {
    pub u: [u16; PATH_UNITS],
    pub len: usize,
}

impl Default for PathBuf {
    fn default() -> Self {
        Self::new()
    }
}

impl PathBuf {
    pub fn new() -> PathBuf {
        PathBuf { u: [0; PATH_UNITS], len: 0 }
    }

    pub fn clear(&mut self) {
        self.len = 0;
    }

    pub fn push(&mut self, c: u16) -> bool {
        if self.len + 1 >= PATH_UNITS {
            return false;
        }
        self.u[self.len] = c;
        self.len += 1;
        true
    }

    pub fn push_str(&mut self, s: &str) -> bool {
        s.encode_utf16().all(|c| self.push(c))
    }

    /// `\` and `rel`, unless `rel` is empty.
    pub fn join(&mut self, rel: &str) -> bool {
        if rel.is_empty() {
            return true;
        }
        if (self.len == 0 || self.u[self.len - 1] != BACKSLASH) && !self.push(BACKSLASH) {
            return false;
        }
        self.push_str(rel)
    }

    pub fn units(&self) -> &[u16] {
        &self.u[..self.len]
    }
}

impl Text for PathBuf {
    fn at(&self, i: usize) -> u16 {
        if i < self.len { self.u[i] } else { 0 }
    }
}

/// What making a path needs from the system: shell32 answers from the
/// registry, the environment and the user's profile.
pub trait Sys {
    /// A fixed folder's path (the profile, the Windows directory, Program
    /// Files, ...), false when there is none.
    fn fixed(&mut self, f: Fixed, out: &mut PathBuf) -> bool;
    /// The User Shell Folders value `name` (HKLM's when `common`),
    /// expanded with the process environment; false when it is absent or
    /// not a string.
    fn redirect(&mut self, common: bool, name: &str, out: &mut PathBuf) -> bool;
}

/// Are these KF flags accepted? `KF_FLAG_ALIAS_ONLY` and bit 30 are not,
/// nor `KF_FLAG_NOT_PARENT_RELATIVE` without `KF_FLAG_DEFAULT_PATH` (run
/// r2); other bits are ignored.
pub fn flags_ok(flags: u32) -> bool {
    flags & kf::REFUSED == 0 && (flags & kf::NOT_PARENT_RELATIVE == 0 || flags & kf::DEFAULT_PATH != 0)
}

/// The path of folder `i` into `out`, without verifying or creating it.
pub fn path(i: usize, flags: u32, sys: &mut impl Sys, out: &mut PathBuf) -> Result<(), u32> {
    if !flags_ok(flags) {
        return Err(hr::E_INVALIDARG);
    }
    out.clear();
    // The chain from `i` up to the first folder whose path is known: a
    // redirected one, a fixed one, or the profile.
    let mut chain = [0u16; 16];
    let mut depth = 0;
    let mut cur = i;
    let mut first = true;
    loop {
        let f = folder(cur);
        match f.category {
            Category::Virtual => return Err(hr::E_FAIL),
            Category::Fixed => {
                if !fixed(f.fixed, sys, out) {
                    return Err(hr::E_FAIL);
                }
                break;
            }
            Category::PerUser | Category::Common => {
                // The folder's own redirection, unless asked for its
                // default; a parent's, unless NOT_PARENT_RELATIVE.
                let own_default = first && flags & kf::DEFAULT_PATH != 0;
                let parent_default = !first && flags & kf::NOT_PARENT_RELATIVE != 0;
                if !own_default && !parent_default && !f.usf.is_empty() {
                    if sys.redirect(f.category == Category::Common, f.usf, out) {
                        break;
                    }
                    out.clear();
                }
                if depth == chain.len() {
                    return Err(hr::E_FAIL);
                }
                chain[depth] = cur as u16;
                depth += 1;
                if f.parent != NONE {
                    cur = f.parent as usize;
                } else if f.category == Category::PerUser {
                    if !sys.fixed(Fixed::Profile, out) {
                        return Err(hr::E_FAIL);
                    }
                    break;
                } else {
                    return Err(hr::E_FAIL);
                }
            }
        }
        first = false;
    }
    for k in (0..depth).rev() {
        if !out.join(folder(chain[k] as usize).relative) {
            return Err(hr::FILENAME_EXCED_RANGE);
        }
    }
    Ok(())
}

/// A fixed folder: the system's answer, or a path under the Windows
/// directory.
fn fixed(f: Fixed, sys: &mut impl Sys, out: &mut PathBuf) -> bool {
    let under_windows = match f {
        Fixed::System => "system32",
        Fixed::SystemX86 => "SysWOW64",
        Fixed::Fonts => "Fonts",
        Fixed::Resources => "resources",
        Fixed::LocalizedResources => "resources\\0409",
        _ => return sys.fixed(f, out),
    };
    sys.fixed(Fixed::Windows, out) && out.join(under_windows)
}

/// The value SHSetKnownFolderPath stores for `path` in User Shell Folders:
/// the path with its start written as a variable (`%USERPROFILE%` under the
/// profile, else `%SystemDrive%` for the system drive; run r2), as one
/// unit at a time.
pub fn unexpand(path: &[u16], profile: &[u16], system_drive: &[u16], mut f: impl FnMut(u16)) {
    let starts = |p: &[u16]| {
        !p.is_empty()
            && path.len() >= p.len()
            && path[..p.len()].iter().zip(p).all(|(a, b)| crate::text::upper(*a) == crate::text::upper(*b))
            && (path.len() == p.len() || path[p.len()] == BACKSLASH)
    };
    let (var, skip) = if starts(profile) {
        ("%USERPROFILE%", profile.len())
    } else if starts(system_drive) {
        ("%SystemDrive%", system_drive.len())
    } else {
        ("", 0)
    };
    var.encode_utf16().for_each(&mut f);
    path[skip..].iter().copied().for_each(f);
}

/// Can SHSetKnownFolderPath redirect this folder? Per-user and common
/// folders, not fixed or virtual ones (`E_INVALIDARG`, run r2).
pub fn redirectable(i: usize) -> bool {
    matches!(folder(i).category, Category::PerUser | Category::Common)
}

/// The flags SHSetKnownFolderPath takes: `KF_FLAG_DONT_UNEXPAND` only.
pub fn set_flags_ok(flags: u32) -> bool {
    flags & !kf::DONT_UNEXPAND == 0
}

/// The folders a new prefix creates, each by its base and its default path
/// below it: `(base, i)` for every folder with `new_profile`, walking the
/// default chain ([`default_rel`]).
pub fn new_profile_folders() -> impl Iterator<Item = usize> {
    (0..folders().len()).filter(|&i| folder(i).new_profile)
}

/// A folder's default location: its fixed base and the relative path below
/// it, one component string at a time (outermost first).
pub fn default_rel(i: usize, mut f: impl FnMut(&'static str)) -> Fixed {
    let mut chain = [0u16; 16];
    let mut depth = 0;
    let mut cur = i;
    let base = loop {
        let fo = folder(cur);
        if fo.category == Category::Fixed {
            break fo.fixed;
        }
        if depth < chain.len() {
            chain[depth] = cur as u16;
            depth += 1;
        }
        if fo.parent == NONE {
            break if fo.category == Category::PerUser { Fixed::Profile } else { Fixed::None };
        }
        cur = fo.parent as usize;
    };
    for k in (0..depth).rev() {
        let r = folder(chain[k] as usize).relative;
        if !r.is_empty() {
            f(r);
        }
    }
    base
}
