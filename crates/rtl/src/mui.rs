//! MUI resources (M9 Task 41 slice 3, D667 item 6, D668 item 3): the
//! `RT_MUI` configuration, the order in which a resource's language is
//! chosen, and the rules of `GetFileMUIInfo` and `GetFileMUIPath`, as
//! native run r2 of `m9_mui_probe` shows them on 10.0.26100
//! (`docs/m9-evidence/task41-mui-r2-windows/`). ntdll and kernelbase call
//! these on guest memory; nothing here reads a file.
//!
//! - **The configuration** ([`Config`]) is resource type `"MUI"`, ID 1: the
//!   layout r1 dumped from kernelbase.dll (D667 item 6), which r2 shows
//!   Windows accepting in a file minwine's probe wrote. Its offsets are from
//!   the resource's start: signature 0xFECDFECD at 0, the length at 4, the
//!   version at 8, the file type at 0x10 (0x11 a language-neutral file,
//!   0x12 a satellite), the service checksum at 0x1C and the checksum at
//!   0x2C (16 bytes each), then (offset, size) pairs: the main type names
//!   at 0x54, the main type IDs at 0x5C, the MUI type names at 0x64, the
//!   MUI type IDs at 0x6C, the language name at 0x74 and the ultimate
//!   fallback language name at 0x7C.
//! - **The language order** ([`order`], [`satellite_languages`]) is r2's
//!   `fallback` and `satellite` families (rules in their docs).
//! - **`GetFileMUIInfo`** ([`file_info`]) and **`GetFileMUIPath`**
//!   ([`PathSource`], [`enumerator`]) follow r2's `muiinfo`, `muipath` and
//!   `satellite` lines.

use crate::uilang::{self, Ids};

/// `RT_MUI`'s signature.
pub const SIGNATURE: u32 = 0xFECD_FECD;
/// The fixed part of the configuration: the pairs end at 0x88.
pub const HEADER: usize = 0x88;
/// The configuration's file types (r1 `muiconfig-kernelbase-dw-0x10`,
/// r2 `satellite-realmui-dw-0x10`).
pub const FILE_LN: u32 = 0x11;
pub const FILE_SATELLITE: u32 = 0x12;

const PAIR_MAIN_NAMES: usize = 0x54;
const PAIR_MAIN_IDS: usize = 0x5C;
const PAIR_MUI_NAMES: usize = 0x64;
const PAIR_MUI_IDS: usize = 0x6C;
const PAIR_LANGUAGE: usize = 0x74;
const PAIR_FALLBACK: usize = 0x7C;

fn u32_at(d: &[u8], at: usize) -> Option<u32> {
    let b = d.get(at..at.checked_add(4)?)?;
    Some(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

/// A checked `RT_MUI` configuration.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Config<'a> {
    d: &'a [u8],
}

impl<'a> Config<'a> {
    /// The configuration in `d` (the resource's data): its signature, a
    /// length within `d` that holds the header, and every pair within that
    /// length. Anything else is not a configuration.
    pub fn parse(d: &'a [u8]) -> Option<Self> {
        if u32_at(d, 0)? != SIGNATURE {
            return None;
        }
        let len = u32_at(d, 4)? as usize;
        if len < HEADER || len > d.len() {
            return None;
        }
        let d = &d[..len];
        for at in (0x54..0x84).step_by(8) {
            let (off, size) = (u32_at(d, at)? as usize, u32_at(d, at + 4)? as usize);
            if size != 0 && off.checked_add(size)? > len {
                return None;
            }
        }
        Some(Self { d })
    }

    pub fn file_type(&self) -> u32 {
        u32_at(self.d, 0x10).unwrap_or(0)
    }

    pub fn is_ln(&self) -> bool {
        self.file_type() == FILE_LN
    }

    pub fn checksum(&self) -> &'a [u8] {
        &self.d[0x2C..0x3C]
    }

    pub fn service_checksum(&self) -> &'a [u8] {
        &self.d[0x1C..0x2C]
    }

    fn pair(&self, at: usize) -> &'a [u8] {
        let (off, size) = (u32_at(self.d, at).unwrap_or(0) as usize, u32_at(self.d, at + 4).unwrap_or(0) as usize);
        if size == 0 { &[] } else { &self.d[off..off + size] }
    }

    pub fn main_names(&self) -> &'a [u8] {
        self.pair(PAIR_MAIN_NAMES)
    }
    pub fn main_ids(&self) -> &'a [u8] {
        self.pair(PAIR_MAIN_IDS)
    }
    pub fn mui_names(&self) -> &'a [u8] {
        self.pair(PAIR_MUI_NAMES)
    }
    pub fn mui_ids(&self) -> &'a [u8] {
        self.pair(PAIR_MUI_IDS)
    }

    /// The language name GetFileMUIInfo reports: the file's language (a
    /// satellite's), else its ultimate fallback language (an LN file's: r2
    /// `satellite-int-muiinfo-ln-0x4` reads "en-US", which the probe wrote
    /// only at 0x7C). The bytes include the name's NUL.
    pub fn language(&self) -> &'a [u8] {
        let l = self.pair(PAIR_LANGUAGE);
        if l.is_empty() { self.pair(PAIR_FALLBACK) } else { l }
    }

    /// GetFileMUIInfo's `dwFileType`: `MUI_FILETYPE_LANGUAGE_NEUTRAL_MAIN`
    /// (2) for an LN file, `MUI_FILETYPE_LANGUAGE_NEUTRAL_MUI` (4) for a
    /// satellite (r2 `satellite-*-muiinfo-*-0x1`), else
    /// `MUI_FILETYPE_NOT_LANGUAGE_NEUTRAL` (1).
    pub fn info_type(&self) -> u32 {
        match self.file_type() {
            FILE_LN => 2,
            FILE_SATELLITE => 4,
            _ => 1,
        }
    }

    /// Does the LN file keep resources of type `key` in its satellites?
    pub fn is_mui_type(&self, key: Key<'_>) -> bool {
        list_has(self.mui_names(), self.mui_ids(), key)
    }

    /// Does the LN file keep resources of type `key` itself?
    pub fn is_main_type(&self, key: Key<'_>) -> bool {
        list_has(self.main_names(), self.main_ids(), key)
    }
}

/// A resource type: an ID or a name (its UTF-16 units, no NUL).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key<'a> {
    Id(u32),
    Name(&'a [u16]),
}

/// Is `key` in the type lists `names` (NUL-separated UTF-16 names,
/// compared without regard to case, as resource names are) and `ids`
/// (DWORDs)?
pub fn list_has(names: &[u8], ids: &[u8], key: Key<'_>) -> bool {
    match key {
        Key::Id(id) => ids.as_chunks::<4>().0.iter().any(|c| u32::from_le_bytes(*c) == id),
        Key::Name(want) => {
            let units = names.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c));
            let mut item = [0u16; 128];
            let mut n = 0usize;
            let mut over = false;
            for u in units {
                if u == 0 {
                    if n != 0
                        && !over
                        && n == want.len()
                        && item[..n].iter().zip(want).all(|(&a, &b)| crate::case::upcase(a) == crate::case::upcase(b))
                    {
                        return true;
                    }
                    n = 0;
                    over = false;
                } else if n < item.len() {
                    item[n] = u;
                    n += 1;
                } else {
                    over = true;
                }
            }
            false
        }
    }
}

// ------------------------------------------------------------ the language order

/// LANG_NEUTRAL's primary language: a LANGID whose low ten bits are zero
/// names no language (0x0000, 0x0400 `LANG_USER_DEFAULT`, 0x0800
/// `LANG_SYSTEM_DEFAULT`).
pub fn is_neutral(lang: u16) -> bool {
    lang & 0x3FF == 0
}

/// One step of a language search in a resource directory.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// The entry of this language.
    Lang(u16),
    /// The directory's first entry.
    First,
}

/// The most steps [`order`] gives.
pub const MAX_STEPS: usize = uilang::MAX_LIST + 3;

/// The steps of a search.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Order {
    steps: [Step; MAX_STEPS],
    len: usize,
}

impl Order {
    fn new() -> Self {
        Self { steps: [Step::First; MAX_STEPS], len: 0 }
    }

    fn push(&mut self, s: Step) {
        if self.len < MAX_STEPS && !self.as_slice().contains(&s) {
            self.steps[self.len] = s;
            self.len += 1;
        }
    }

    pub fn as_slice(&self) -> &[Step] {
        &self.steps[..self.len]
    }
}

/// The languages a lookup of language `want` tries in a directory of one
/// resource, `list` being the thread's resolved UI languages (r2
/// `fallback`, every setting):
/// - a language (`want` names one): that language, then the neutral one
///   (0x0000), and nothing else (fails with 1815);
/// - 0x0800 (`SUBLANG_SYS_DEFAULT`): itself, then the resolved list, then
///   the directory's first entry (0x0800 never takes 0x0000 before the
///   list: `findresex-1 0800:0409`; under it-IT first, `0800:0410`);
/// - any other neutral value (0x0000, 0x0400): itself, then 0x0000, then
///   the resolved list, then the first entry (`findresex-1 0400:0400` but
///   `findresex-2 0400:0407`, the first of 0407 and 0809).
///
/// The resolved list is the thread's own list, the process's and the
/// user's, with an installed language's neutral parent: by default en-US
/// then en.
pub fn order(want: u16, list: &[u16]) -> Order {
    let mut o = Order::new();
    o.push(Step::Lang(want));
    if !is_neutral(want) {
        o.push(Step::Lang(0));
        return o;
    }
    if want >> 10 != 2 {
        o.push(Step::Lang(0));
    }
    for &l in list {
        o.push(Step::Lang(l));
    }
    o.push(Step::First);
    o
}

/// The satellites a lookup of language `want` of an LN file's MUI type
/// tries, in order (r2 `satellite`): that language's alone, or for a
/// neutral value the resolved list (thread-it: `0000`, `0400` and `0800`
/// all find it-IT's satellite; the default list's en-US has none).
pub fn satellite_languages(want: u16, list: &[u16]) -> Ids {
    if is_neutral(want) { Ids::from_slice(list) } else { Ids::from_slice(&[want]) }
}

// ------------------------------------------------------------ GetFileMUIInfo

/// `FILEMUIINFO`: its fixed size and where its buffer starts.
pub const INFO_SIZE: u32 = 80;
pub const INFO_BUFFER: u32 = 72;

/// Offsets of `FILEMUIINFO`'s fields.
pub mod info {
    pub const FILE_TYPE: u32 = 8;
    pub const CHECKSUM: u32 = 12;
    pub const SERVICE_CHECKSUM: u32 = 28;
    pub const LANGUAGE_NAME_OFFSET: u32 = 44;
    pub const TYPE_ID_MAIN_SIZE: u32 = 48;
    pub const TYPE_ID_MAIN_OFFSET: u32 = 52;
    pub const TYPE_NAME_MAIN_OFFSET: u32 = 56;
    pub const TYPE_ID_MUI_SIZE: u32 = 60;
    pub const TYPE_ID_MUI_OFFSET: u32 = 64;
    pub const TYPE_NAME_MUI_OFFSET: u32 = 68;
}

/// `MUI_QUERY_*` flags.
pub const QUERY_TYPE: u32 = 1;
pub const QUERY_CHECKSUM: u32 = 2;
pub const QUERY_LANGUAGE_NAME: u32 = 4;
pub const QUERY_RESOURCE_TYPES: u32 = 8;

/// Win32 errors GetFileMUIInfo gives.
pub const ERROR_INSUFFICIENT_BUFFER: u32 = 122;
pub const ERROR_RESOURCE_DATA_NOT_FOUND: u32 = 1812;
pub const ERROR_RESOURCE_TYPE_NOT_FOUND: u32 = 1813;

/// One write GetFileMUIInfo makes to the caller's `FILEMUIINFO`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Write<'a> {
    U32(u32, u32),
    Bytes(u32, &'a [u8]),
}

/// The most writes [`file_info`] makes.
pub const MAX_WRITES: usize = 12;

/// What GetFileMUIInfo does: the writes, in order, then `*pcbFileMUIInfo`
/// and the result (`Err` the Win32 error).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Info<'a> {
    writes: [Option<Write<'a>>; MAX_WRITES],
    n: usize,
    pub size: u32,
    pub result: Result<(), u32>,
}

impl<'a> Info<'a> {
    fn new() -> Self {
        Self { writes: [None; MAX_WRITES], n: 0, size: 0, result: Ok(()) }
    }

    fn put(&mut self, w: Write<'a>) {
        if self.n < MAX_WRITES {
            self.writes[self.n] = Some(w);
            self.n += 1;
        }
    }

    pub fn writes(&self) -> impl Iterator<Item = Write<'a>> + '_ {
        self.writes[..self.n].iter().flatten().copied()
    }
}

/// What the file is to GetFileMUIInfo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InfoFile<'a> {
    /// A PE file with an `RT_MUI` configuration.
    Mui(Config<'a>),
    /// A PE file without one: `resources` whether it has a resource
    /// directory at all.
    Plain { resources: bool },
}

/// GetFileMUIInfo of `file` with `flags`, a buffer (`buffer`) of `cap`
/// bytes or a size query (r2 `muiinfo-*`, `satellite-*-muiinfo-*`):
/// - flags 0 queries the type and the checksums;
/// - a file without a configuration answers a type query (flags 0, or
///   `MUI_QUERY_TYPE` among them) with type 1, a size of 0 when it has a
///   buffer and 80 for a size query; any other query fails with 1812 (no
///   resources) or 1813 (no `RT_MUI`), the size 0;
/// - otherwise the type, the checksums and the language name (at 72, the
///   buffer's start) are written as asked, then for `MUI_QUERY_RESOURCE_TYPES`
///   the type ID list and the type name list of the pairs at 0x5C and 0x54:
///   an LN file's main types, a satellite's MUI types (r2's real satellite
///   keeps its types there). The size is the end of what was written, at
///   least 80. A list that does not fit fails with 122, the size then
///   being where that list would end; what came before it stays written.
///   A size query computes the name but writes no list: any list makes it
///   fail with 122 and the size so far (`ln-0x8 sizeq e=122 cb=80`).
pub fn file_info<'a>(file: InfoFile<'a>, flags: u32, buffer: bool, cap: u32) -> Info<'a> {
    let mut out = Info::new();
    let flags = if flags == 0 { QUERY_TYPE | QUERY_CHECKSUM } else { flags };
    let cfg = match file {
        InfoFile::Plain { resources } => {
            if flags & QUERY_TYPE != 0 {
                if buffer {
                    out.put(Write::U32(info::FILE_TYPE, 1));
                }
                out.size = if buffer { 0 } else { INFO_SIZE };
            } else {
                out.result = Err(if resources { ERROR_RESOURCE_TYPE_NOT_FOUND } else { ERROR_RESOURCE_DATA_NOT_FOUND });
            }
            return out;
        }
        InfoFile::Mui(c) => c,
    };
    if buffer && cap < INFO_SIZE {
        out.size = INFO_SIZE;
        out.result = Err(ERROR_INSUFFICIENT_BUFFER);
        return out;
    }
    if buffer && flags & QUERY_TYPE != 0 {
        out.put(Write::U32(info::FILE_TYPE, cfg.info_type()));
    }
    if buffer && flags & QUERY_CHECKSUM != 0 {
        out.put(Write::Bytes(info::CHECKSUM, cfg.checksum()));
        out.put(Write::Bytes(info::SERVICE_CHECKSUM, cfg.service_checksum()));
    }
    let mut pos = INFO_BUFFER;
    let fail = |out: &mut Info<'a>, end: u32| {
        out.size = end;
        out.result = Err(ERROR_INSUFFICIENT_BUFFER);
    };
    if flags & QUERY_LANGUAGE_NAME != 0 {
        let name = cfg.language();
        if !name.is_empty() {
            let end = pos + name.len() as u32;
            if buffer {
                if end > cap {
                    fail(&mut out, end);
                    return out;
                }
                out.put(Write::Bytes(pos, name));
                out.put(Write::U32(info::LANGUAGE_NAME_OFFSET, pos));
            }
            pos = end;
        }
    }
    if flags & QUERY_RESOURCE_TYPES != 0 {
        let (ids, names) = (cfg.pair(PAIR_MAIN_IDS), cfg.pair(PAIR_MAIN_NAMES));
        let (id_size, id_off, name_off) = if cfg.file_type() == FILE_SATELLITE {
            (info::TYPE_ID_MUI_SIZE, info::TYPE_ID_MUI_OFFSET, info::TYPE_NAME_MUI_OFFSET)
        } else {
            (info::TYPE_ID_MAIN_SIZE, info::TYPE_ID_MAIN_OFFSET, info::TYPE_NAME_MAIN_OFFSET)
        };
        for (list, is_ids) in [(ids, true), (names, false)] {
            if list.is_empty() {
                continue;
            }
            let end = pos + list.len() as u32;
            if !buffer {
                fail(&mut out, pos.max(INFO_SIZE));
                return out;
            }
            if end > cap {
                fail(&mut out, end);
                return out;
            }
            out.put(Write::Bytes(pos, list));
            if is_ids {
                out.put(Write::U32(id_size, list.len() as u32 / 4));
                out.put(Write::U32(id_off, pos));
            } else {
                out.put(Write::U32(name_off, pos));
            }
            pos = end;
        }
    }
    out.size = pos.max(INFO_SIZE);
    out
}

// ------------------------------------------------------------ GetFileMUIPath

/// `MUI_*` flags of GetFileMUIPath.
pub const MUI_LANGUAGE_ID: u32 = uilang::MUI_LANGUAGE_ID;
pub const MUI_LANGUAGE_NAME: u32 = uilang::MUI_LANGUAGE_NAME;
pub const MUI_USE_INSTALLED_LANGUAGES: u32 = 0x20;
pub const MUI_USE_SEARCH_ALL_LANGUAGES: u32 = 0x40;
pub const MUI_NON_LANG_NEUTRAL_FILE: u32 = 0x200;

/// Where GetFileMUIPath's languages come from (r2 `satellite-*-muipath-*`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PathSource {
    /// The thread's resolved list (flags 0, `MUI_LANGUAGE_ID`/`NAME`,
    /// `MUI_USER_PREFERRED_UI_LANGUAGES`, `MUI_LANG_NEUTRAL_PE_FILE`, 1):
    /// thread-it finds it-IT's satellite, the default list none. The
    /// language passed in is not where the search starts (`in-de-DE`
    /// under thread-it finds it-IT, under the default list nothing).
    Preferred,
    /// The installed languages (`MUI_USE_INSTALLED_LANGUAGES`): en-US,
    /// which has no satellite in any setting.
    Installed,
    /// Every language that has a satellite
    /// (`MUI_USE_SEARCH_ALL_LANGUAGES`): de-DE, then it-IT, in every
    /// setting.
    All,
    /// None (`MUI_NON_LANG_NEUTRAL_FILE`: 18 for the LN file in every
    /// setting).
    Nothing,
}

/// The flags GetFileMUIPath refuses with 87: both forms (r2 `-0xc`).
pub fn path_flags_invalid(flags: u32) -> bool {
    flags & (MUI_LANGUAGE_ID | MUI_LANGUAGE_NAME) == MUI_LANGUAGE_ID | MUI_LANGUAGE_NAME
}

pub fn path_source(flags: u32) -> PathSource {
    if flags & MUI_NON_LANG_NEUTRAL_FILE != 0 {
        PathSource::Nothing
    } else if flags & MUI_USE_SEARCH_ALL_LANGUAGES != 0 {
        PathSource::All
    } else if flags & MUI_USE_INSTALLED_LANGUAGES != 0 {
        PathSource::Installed
    } else {
        PathSource::Preferred
    }
}

/// GetFileMUIPath's enumerator (`*pululEnumerator`): minwine's own value,
/// the index of the next language to try with bit 32 set. Every call
/// that is not refused writes one (r2 prints it as `en=large`, at least
/// 0x100000, after a success and after error 18 alike); 0, or a value
/// without the bit, starts from the first language.
pub mod enumerator {
    const MARK: u64 = 1 << 32;

    pub fn start(en: u64) -> usize {
        if en & MARK != 0 { (en & 0xFFFF_FFFF) as usize } else { 0 }
    }

    pub fn next(index: usize) -> u64 {
        MARK | (index as u64 & 0xFFFF_FFFF)
    }
}

/// The satellite of the file `path` (UTF-16 units) for the language named
/// `lang`: `<directory>\<lang>\<file name>.mui`, into `out`; its length, or
/// `None` when it does not fit.
pub fn satellite_path(path: &[u16], lang: &str, out: &mut [u16]) -> Option<usize> {
    let cut = path.iter().rposition(|&u| u == u16::from(b'\\') || u == u16::from(b'/')).map_or(0, |i| i + 1);
    let (dir, file) = path.split_at(cut);
    let mut n = 0usize;
    let mut put = |u: u16, n: &mut usize| -> Option<()> {
        *out.get_mut(*n)? = u;
        *n += 1;
        Some(())
    };
    for &u in dir {
        put(u, &mut n)?;
    }
    for b in lang.bytes() {
        put(u16::from(b), &mut n)?;
    }
    put(u16::from(b'\\'), &mut n)?;
    for &u in file {
        put(u, &mut n)?;
    }
    for b in ".mui".bytes() {
        put(u16::from(b), &mut n)?;
    }
    Some(n)
}

#[cfg(test)]
mod tests {
    use super::*;
    extern crate std;
    use std::vec::Vec;

    /// An RT_MUI configuration as the probe's `mui_cfg` writes it (the
    /// layout of r1's kernelbase.dll dump).
    fn cfg(satellite: bool, lang: &str) -> Vec<u8> {
        let mut d = std::vec![0u8; 0x88];
        d[0..4].copy_from_slice(&SIGNATURE.to_le_bytes());
        d[8..12].copy_from_slice(&0x10000u32.to_le_bytes());
        d[0x10..0x14].copy_from_slice(&(if satellite { FILE_SATELLITE } else { FILE_LN }).to_le_bytes());
        for i in 0..16 {
            d[0x1C + i] = 0x80 + i as u8;
            d[0x2C + i] = 0x40 + i as u8;
        }
        let put_list = |d: &mut Vec<u8>, pair: usize, units: &[u16]| {
            while !d.len().is_multiple_of(8) {
                d.push(0);
            }
            let at = d.len() as u32;
            d[pair..pair + 4].copy_from_slice(&at.to_le_bytes());
            d[pair + 4..pair + 8].copy_from_slice(&(2 * units.len() as u32).to_le_bytes());
            for u in units {
                d.extend_from_slice(&u.to_le_bytes());
            }
        };
        let msz = |items: &[&str]| -> Vec<u16> {
            let mut v = Vec::new();
            for s in items {
                v.extend(s.encode_utf16());
                v.push(0);
            }
            v.extend([0, 0, 0]);
            v
        };
        if !satellite {
            put_list(&mut d, 0x54, &msz(&["M9MAIN", "MUI"]));
        }
        put_list(&mut d, 0x64, &msz(&["M9TAG", "MUI"]));
        while !d.len().is_multiple_of(8) {
            d.push(0);
        }
        let at = d.len() as u32;
        d[0x6C..0x70].copy_from_slice(&at.to_le_bytes());
        d[0x70..0x74].copy_from_slice(&4u32.to_le_bytes());
        d.extend_from_slice(&6u32.to_le_bytes());
        let name: Vec<u16> = lang.encode_utf16().chain([0]).collect();
        put_list(&mut d, if satellite { 0x74 } else { 0x7C }, &name);
        while !d.len().is_multiple_of(8) {
            d.push(0);
        }
        let n = d.len() as u32;
        d[4..8].copy_from_slice(&n.to_le_bytes());
        d
    }

    fn w(s: &str) -> Vec<u16> {
        s.encode_utf16().collect()
    }

    #[test]
    fn the_probes_configurations_parse_at_their_sizes() {
        // The probe's header: an LN file's is 224 bytes, a satellite's 192.
        let ln = cfg(false, "en-US");
        let sat = cfg(true, "it-IT");
        assert_eq!((ln.len(), sat.len()), (224, 192));
        let c = Config::parse(&ln).unwrap();
        assert!(c.is_ln());
        assert_eq!(c.info_type(), 2);
        assert!(c.is_mui_type(Key::Name(&w("m9tag"))));
        assert!(c.is_mui_type(Key::Id(6)));
        assert!(!c.is_mui_type(Key::Name(&w("M9MAIN"))));
        assert!(c.is_main_type(Key::Name(&w("M9MAIN"))));
        assert!(c.is_main_type(Key::Name(&w("MUI"))) && c.is_mui_type(Key::Name(&w("MUI"))));
        assert!(!c.is_main_type(Key::Id(6)));
        assert_eq!(c.language(), &[b'e', 0, b'n', 0, b'-', 0, b'U', 0, b'S', 0, 0, 0]);
        let s = Config::parse(&sat).unwrap();
        assert_eq!(s.info_type(), 4);
        assert_eq!(s.checksum()[0], 0x40);
        assert_eq!(s.service_checksum()[0], 0x80);
    }

    #[test]
    fn malformed_configurations_are_refused() {
        let ln = cfg(false, "en-US");
        assert!(Config::parse(&ln[..0x87]).is_none(), "shorter than its header");
        let mut bad = ln.clone();
        bad[0] = 0;
        assert!(Config::parse(&bad).is_none(), "signature");
        let mut long = ln.clone();
        long[4..8].copy_from_slice(&0x1000u32.to_le_bytes());
        assert!(Config::parse(&long).is_none(), "length past the data");
        let mut pair = ln.clone();
        pair[0x58..0x5C].copy_from_slice(&0x1000u32.to_le_bytes());
        assert!(Config::parse(&pair).is_none(), "a list past the length");
        let mut wrap = ln;
        wrap[0x54..0x58].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(Config::parse(&wrap).is_none(), "an offset that wraps");
        for n in 0..0x90 {
            let _ = Config::parse(&cfg(true, "de-DE")[..n.min(192)]);
        }
    }

    fn langs(o: &Order) -> Vec<Option<u16>> {
        o.as_slice()
            .iter()
            .map(|s| match s {
                Step::Lang(l) => Some(*l),
                Step::First => None,
            })
            .collect()
    }

    /// Pick from `present` (a directory's languages in their order) the way
    /// a lookup does.
    fn pick(want: u16, list: &[u16], present: &[u16]) -> Option<u16> {
        for s in order(want, list).as_slice() {
            match *s {
                Step::Lang(l) if present.contains(&l) => return Some(l),
                Step::First if !present.is_empty() => return Some(present[0]),
                _ => {}
            }
        }
        None
    }

    #[test]
    fn the_order_is_r2s() {
        let default = [0x409, 0x9];
        assert_eq!(langs(&order(0x40C, &default)), [Some(0x40C), Some(0)]);
        assert_eq!(langs(&order(0, &default)), [Some(0), Some(0x409), Some(0x9), None]);
        assert_eq!(langs(&order(0x400, &default)), [Some(0x400), Some(0), Some(0x409), Some(0x9), None]);
        assert_eq!(langs(&order(0x800, &default)), [Some(0x800), Some(0x409), Some(0x9), None]);
        // The generated DLL's LANGTAG ids of r2's fallback family.
        let id1 = [0x0000, 0x0400, 0x0407, 0x0409, 0x0410, 0x0809];
        let id2 = [0x0407, 0x0809];
        let id4 = [0x0400, 0x0809];
        let id5 = [0x0000];
        // default: findresex-1/2/4/5
        assert_eq!(pick(0x800, &default, &id1), Some(0x409));
        assert_eq!(pick(0x40C, &default, &id1), Some(0));
        assert_eq!(pick(0x9, &default, &id1), Some(0));
        assert_eq!(pick(0x400, &default, &id2), Some(0x407));
        assert_eq!(pick(0x409, &default, &id2), None);
        assert_eq!(pick(0, &default, &id4), Some(0x400));
        assert_eq!(pick(0x800, &default, &id5), Some(0));
        // thread-list: it-IT, de-DE, en-GB, then the user's en-US, en.
        let tl = [0x410, 0x407, 0x809, 0x409, 0x9];
        assert_eq!(pick(0, &tl, &id4), Some(0x809));
        assert_eq!(pick(0x400, &tl, &id4), Some(0x400));
        assert_eq!(pick(0x800, &tl, &id1), Some(0x410));
        assert_eq!(pick(0x800, &tl, &id2), Some(0x407));
    }

    #[test]
    fn satellites_are_the_language_or_the_list() {
        let tl = [0x410, 0x409, 0x9];
        assert_eq!(satellite_languages(0x407, &tl).as_slice(), &[0x407]);
        assert_eq!(satellite_languages(0x10, &tl).as_slice(), &[0x10]);
        for n in [0, 0x400, 0x800] {
            assert_eq!(satellite_languages(n, &tl).as_slice(), &tl);
        }
    }

    fn apply(i: &Info<'_>, cap: usize) -> Vec<u8> {
        let mut b = std::vec![0u8; cap.max(80)];
        for wr in i.writes() {
            match wr {
                Write::U32(at, v) => b[at as usize..at as usize + 4].copy_from_slice(&v.to_le_bytes()),
                Write::Bytes(at, d) => b[at as usize..at as usize + d.len()].copy_from_slice(d),
            }
        }
        b
    }

    fn rd(b: &[u8], at: u32) -> u32 {
        u32::from_le_bytes(b[at as usize..at as usize + 4].try_into().unwrap())
    }

    #[test]
    fn file_info_is_r2s() {
        let ln = cfg(false, "en-US");
        let sat = cfg(true, "it-IT");
        let (ln, sat) = (Config::parse(&ln).unwrap(), Config::parse(&sat).unwrap());
        let plain = InfoFile::Plain { resources: true };
        // A file without RT_MUI (r2 muiinfo-gen-*, muiinfo-exe-*).
        let i = file_info(plain, 1, false, 0);
        assert_eq!((i.result, i.size), (Ok(()), 80));
        let i = file_info(plain, 0xF, true, 80);
        assert_eq!((i.result, i.size, rd(&apply(&i, 80), 8)), (Ok(()), 0, 1));
        assert_eq!(file_info(plain, 0x2, true, 80).result, Err(1813));
        assert_eq!(file_info(InfoFile::Plain { resources: false }, 0x10, true, 80).result, Err(1812));
        // satellite-int-muiinfo-ln-*
        let f = InfoFile::Mui(ln);
        let i = file_info(f, 1, true, 80);
        assert_eq!((i.result, i.size, rd(&apply(&i, 80), 8)), (Ok(()), 80, 2));
        let b = apply(&file_info(f, 2, true, 80), 80);
        assert_eq!((b[12], b[28], rd(&b, 8)), (0x40, 0x80, 0));
        let i = file_info(f, 4, false, 0);
        assert_eq!((i.result, i.size), (Ok(()), 84));
        let i = file_info(f, 4, true, 84);
        let b = apply(&i, 84);
        assert_eq!((i.size, rd(&b, 44), b[72]), (84, 72, b'e'));
        let i = file_info(f, 8, false, 0);
        assert_eq!((i.result, i.size), (Err(122), 80));
        let i = file_info(f, 8, true, 80);
        assert_eq!((i.result, i.size), (Err(122), 100));
        let i = file_info(f, 0xF, false, 0);
        assert_eq!((i.result, i.size), (Err(122), 84));
        let i = file_info(f, 0xF, true, 84);
        let b = apply(&i, 84);
        assert_eq!((i.result, i.size, rd(&b, 8), rd(&b, 44)), (Err(122), 112, 2, 72));
        let i = file_info(f, 8, true, 100);
        let b = apply(&i, 100);
        assert_eq!((i.result, i.size, rd(&b, 56), rd(&b, 48)), (Ok(()), 100, 72, 0));
        // satellite-int-muiinfo-it-*: the satellite keeps no list at 0x54/0x5C.
        let s = InfoFile::Mui(sat);
        let i = file_info(s, 8, false, 0);
        assert_eq!((i.result, i.size), (Ok(()), 80));
        let i = file_info(s, 0xF, true, 84);
        assert_eq!((i.result, i.size, rd(&apply(&i, 84), 8)), (Ok(()), 84, 4));
        let i = file_info(s, 0, true, 80);
        let b = apply(&i, 80);
        assert_eq!((rd(&b, 8), b[12], rd(&b, 44)), (4, 0x40, 0));
    }

    #[test]
    fn path_rules() {
        assert!(path_flags_invalid(0xC));
        assert!(!path_flags_invalid(0x48));
        assert_eq!(path_source(0x208), PathSource::Nothing);
        assert_eq!(path_source(0x148), PathSource::All);
        assert_eq!(path_source(0x28), PathSource::Installed);
        for f in [0, 1, 4, 8, 0x18, 0x108] {
            assert_eq!(path_source(f), PathSource::Preferred);
        }
        assert_eq!(enumerator::start(0), 0);
        assert_eq!(enumerator::start(enumerator::next(2)), 2);
        assert!(enumerator::next(0) >= 0x10_0000);
        let mut out = [0u16; 64];
        let n = satellite_path(&w(r"C:\w\m9_mui_probe.sat\m9sat.dll"), "it-IT", &mut out).unwrap();
        assert_eq!(std::string::String::from_utf16(&out[..n]).unwrap(), r"C:\w\m9_mui_probe.sat\it-IT\m9sat.dll.mui");
        let n = satellite_path(&w("kernelbase.dll"), "en-US", &mut out).unwrap();
        assert_eq!(std::string::String::from_utf16(&out[..n]).unwrap(), r"en-US\kernelbase.dll.mui");
        assert_eq!(satellite_path(&w("a.dll"), "en-US", &mut out[..10]), None);
    }
}
