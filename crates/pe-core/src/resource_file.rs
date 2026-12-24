//! Bounded PE32 and PE32+ file resource extraction, shared with kernelbase through
//! this crate (D682 item 5).
//! No allocation, std, guest pointers or unsafe; offsets are checked slices.
//! The public version subset is RT_VERSION/ID 1 without MUI merging (D181);
//! `named_resource` finds the `RT_MUI` configuration (M9 Task 41, D667 item 6).
//! The headers are read through [`crate::image`]'s view, and the resource
//! tree and `VS_FIXEDFILEINFO` at the offsets of its structs; a field past
//! the end of the file is [`PeError::Truncated`], as any other short read.
//! The `VS_VERSIONINFO` block's header has no struct (a variable key), so
//! it is read by its offsets (D688 rule 12).

use core::mem::offset_of;

use crate::image::{
    Format, IMAGE_DIRECTORY_ENTRY_RESOURCE, IMAGE_DOS_SIGNATURE, IMAGE_FILE_MACHINE_AMD64, IMAGE_FILE_MACHINE_I386,
    IMAGE_NT_SIGNATURE, ImageDataDirectory, ImageHeaders, ImageResourceDataEntry, ImageResourceDirStringU,
    ImageResourceDirectory, ImageResourceDirectoryEntry, ImageSectionHeader, OutOfBounds, VS_FFI_SIGNATURE,
    VsFixedFileInfo,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PeError {
    Truncated,
    InvalidHeader,
    MissingResource,
    InvalidResource,
    MissingVersion,
}

/// A header field past the end of the file.
impl From<OutOfBounds> for PeError {
    fn from(_: OutOfBounds) -> PeError {
        PeError::Truncated
    }
}

fn span(b: &[u8], p: usize, n: usize) -> Result<&[u8], PeError> {
    b.get(p..p.checked_add(n).ok_or(PeError::Truncated)?).ok_or(PeError::Truncated)
}
fn u16at(b: &[u8], p: usize) -> Result<u16, PeError> {
    let a = span(b, p, 2)?;
    Ok(u16::from_le_bytes([a[0], a[1]]))
}
fn u32at(b: &[u8], p: usize) -> Result<u32, PeError> {
    let a = span(b, p, 4)?;
    Ok(u32::from_le_bytes([a[0], a[1], a[2], a[3]]))
}

// The resource tree's offsets, from `winnt.h`'s structs in [`crate::image`].
const DIRECTORY: usize = size_of::<ImageResourceDirectory>();
const NAMED_ENTRIES: usize = offset_of!(ImageResourceDirectory, number_of_named_entries);
const ID_ENTRIES: usize = offset_of!(ImageResourceDirectory, number_of_id_entries);
const ENTRY: usize = size_of::<ImageResourceDirectoryEntry>();
const ENTRY_NAME: usize = offset_of!(ImageResourceDirectoryEntry, name);
const ENTRY_OFFSET_TO_DATA: usize = offset_of!(ImageResourceDirectoryEntry, offset_to_data);
const DATA_ENTRY: usize = size_of::<ImageResourceDataEntry>();
const DATA_OFFSET_TO_DATA: usize = offset_of!(ImageResourceDataEntry, offset_to_data);
const DATA_SIZE: usize = offset_of!(ImageResourceDataEntry, size);
const STRING_LENGTH: usize = offset_of!(ImageResourceDirStringU, length);
const STRING_UNITS: usize = offset_of!(ImageResourceDirStringU, name_string);

fn child(b: &[u8], dir: usize, id: Option<u32>, directory: bool) -> Result<usize, PeError> {
    let count = u16at(b, dir + NAMED_ENTRIES)? as usize + u16at(b, dir + ID_ENTRIES)? as usize;
    span(b, dir + DIRECTORY, count * ENTRY)?;
    for i in 0..count {
        let p = dir + DIRECTORY + ENTRY * i;
        if id.is_some_and(|id| u32at(b, p + ENTRY_NAME) != Ok(id)) {
            continue;
        }
        let v = u32at(b, p + ENTRY_OFFSET_TO_DATA)?;
        if (v >> 31 != 0) != directory {
            return Err(PeError::InvalidResource);
        }
        let p = (v & 0x7fff_ffff) as usize;
        span(b, p, if directory { DIRECTORY } else { DATA_ENTRY })?;
        return Ok(p);
    }
    Err(PeError::MissingVersion)
}
/// A raw file's section table, for mapping RVAs to file ranges.
struct Raw<'a> {
    file: &'a [u8],
    headers: ImageHeaders<'a, [u8]>,
    /// The section table's offset.
    sections: u64,
    count: usize,
    /// The resource directory's RVA and size (0 when absent).
    res: (u32, u32),
}

/// The optional header up to the end of `DataDirectory[2]`, the resource
/// directory: the least a file must have.
const fn through_resources(format: Format) -> usize {
    format.data_directory() + (IMAGE_DIRECTORY_ENTRY_RESOURCE as usize + 1) * size_of::<ImageDataDirectory>()
}

impl<'a> Raw<'a> {
    fn new(file: &'a [u8]) -> Result<Self, PeError> {
        if ImageHeaders::dos_magic(file, 0)? != IMAGE_DOS_SIGNATURE {
            return Err(PeError::InvalidHeader);
        }
        let h = ImageHeaders::new(file, u64::from(ImageHeaders::e_lfanew(file, 0)?));
        // A program of either width reads both widths' files (D1151).
        let format = match (h.signature()?, h.machine()?) {
            (IMAGE_NT_SIGNATURE, IMAGE_FILE_MACHINE_AMD64) => Format::Pe32Plus,
            (IMAGE_NT_SIGNATURE, IMAGE_FILE_MACHINE_I386) => Format::Pe32,
            _ => return Err(PeError::InvalidHeader),
        };
        let opts = h.size_of_optional_header()?;
        if usize::from(opts) < through_resources(format)
            || Format::of(h.magic()?) != Some(format)
            || h.number_of_rva_and_sizes(format)? <= IMAGE_DIRECTORY_ENTRY_RESOURCE
        {
            return Err(PeError::InvalidHeader);
        }
        span(file, h.optional_header() as usize, usize::from(opts))?;
        let sections = h.section_table(opts);
        let count = usize::from(h.number_of_sections()?);
        if count == 0 || count > 96 {
            return Err(PeError::InvalidHeader);
        }
        span(file, sections as usize, size_of::<ImageSectionHeader>() * count)?;
        let res = h.data_directory(format, IMAGE_DIRECTORY_ENTRY_RESOURCE)?;
        Ok(Raw { file, headers: h, sections, count, res: (res.virtual_address, res.size) })
    }

    fn raw(&self, rva: u32, n: u32) -> Result<&'a [u8], PeError> {
        for i in 0..self.count {
            let s = self.headers.section(self.sections, i as u64);
            let start = s.virtual_address()?;
            let size = s.size_of_raw_data()?;
            if rva >= start && rva - start <= size && n <= size - (rva - start) {
                let offset = s.pointer_to_raw_data()? as usize + (rva - start) as usize;
                return span(self.file, offset, n as usize);
            }
        }
        Err(PeError::InvalidResource)
    }
}

/// The data of resource type `kind`, ID `id`, its first language, from a
/// raw file; `None` when the file has no such resource. An exe's manifest
/// is `RT_MANIFEST` (24) ID 1 in any language (D314, run r1).
pub fn resource(file: &[u8], kind: u32, id: u32) -> Result<Option<&[u8]>, PeError> {
    lookup(file, kind, Some(id))
}

/// The data of the first resource of type `kind` (the directory's first
/// entry, its first language): an exe's first RT_GROUP_ICON is its icon
/// (M9 Task 26, D375).
pub fn first_resource(file: &[u8], kind: u32) -> Result<Option<&[u8]>, PeError> {
    lookup(file, kind, None)
}

fn lookup(file: &[u8], kind: u32, id: Option<u32>) -> Result<Option<&[u8]>, PeError> {
    let img = Raw::new(file)?;
    let (rva, size) = img.res;
    if rva == 0 || size == 0 {
        return Ok(None);
    }
    let res = img.raw(rva, size)?;
    let found = |r: Result<usize, PeError>| match r {
        Ok(p) => Ok(Some(p)),
        Err(PeError::MissingVersion) => Ok(None),
        Err(e) => Err(e),
    };
    let Some(names) = found(child(res, 0, Some(kind), true))? else { return Ok(None) };
    let Some(langs) = found(child(res, names, id, true))? else { return Ok(None) };
    let Some(entry) = found(child(res, langs, None, false))? else { return Ok(None) };
    Ok(Some(img.raw(u32at(res, entry + DATA_OFFSET_TO_DATA)?, u32at(res, entry + DATA_SIZE)?)?))
}

/// Does the raw file have a resource directory?
pub fn has_resources(file: &[u8]) -> Result<bool, PeError> {
    let img = Raw::new(file)?;
    Ok(img.res.0 != 0 && img.res.1 != 0)
}

/// The parts of a raw image file that its resource lookups read (D834):
/// the bytes from the start of the file to the end of its section table,
/// and the raw data of the section that holds the resource directory.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ResourceRanges {
    /// The end of the section table: the file's first `headers` bytes.
    pub headers: usize,
    /// The section holding the resource directory; `None` when the file
    /// has no resource directory, or no section's raw data holds it.
    pub section: Option<RawRange>,
}

/// A section's raw data in the file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RawRange {
    /// The file offset of the section header's `PointerToRawData`.
    pub pointer_at: usize,
    /// `PointerToRawData` and `SizeOfRawData`.
    pub offset: u32,
    pub size: u32,
}

/// [`ResourceRanges`] of the image whose first bytes are `head` (which must
/// reach the end of its section table, else [`PeError::Truncated`]). A file
/// made of those headers followed by the section's raw data, with that
/// section's `PointerToRawData` set to where the data now starts, answers
/// every lookup of this module as the whole file does, when the data a
/// lookup returns lies in that section, as a linker writes it (D834): a
/// large image needs only these bytes read, as a data-file mapping of it
/// touches only their pages.
pub fn resource_ranges(head: &[u8]) -> Result<ResourceRanges, PeError> {
    let img = Raw::new(head)?;
    let headers = img.sections as usize + size_of::<ImageSectionHeader>() * img.count;
    let (rva, size) = img.res;
    let mut section = None;
    if rva != 0 && size != 0 {
        for i in 0..img.count {
            let s = img.headers.section(img.sections, i as u64);
            let (start, raw) = (s.virtual_address()?, s.size_of_raw_data()?);
            // `Raw::raw`'s test, so the section found is the one it maps.
            if rva >= start && rva - start <= raw && size <= raw - (rva - start) {
                section = Some(RawRange {
                    pointer_at: (s.addr() as usize) + offset_of!(ImageSectionHeader, pointer_to_raw_data),
                    offset: s.pointer_to_raw_data()?,
                    size: raw,
                });
                break;
            }
        }
    }
    Ok(ResourceRanges { headers, section })
}

/// The entry of directory `dir` whose key is the name `name` (ASCII,
/// compared without regard to case, as resource names are).
fn named_child(b: &[u8], dir: usize, name: &str) -> Result<Option<usize>, PeError> {
    let named = u16at(b, dir + NAMED_ENTRIES)? as usize;
    span(b, dir + DIRECTORY, named * ENTRY)?;
    'entries: for i in 0..named {
        let p = dir + DIRECTORY + ENTRY * i;
        let key = u32at(b, p + ENTRY_NAME)?;
        if key >> 31 == 0 {
            continue;
        }
        let at = (key & 0x7fff_ffff) as usize;
        let n = u16at(b, at + STRING_LENGTH)? as usize;
        if n != name.len() {
            continue;
        }
        for (j, c) in name.bytes().enumerate() {
            let u = u16at(b, at + STRING_UNITS + 2 * j)?;
            if u >= 0x80 || !(u as u8).eq_ignore_ascii_case(&c) {
                continue 'entries;
            }
        }
        let v = u32at(b, p + ENTRY_OFFSET_TO_DATA)?;
        if v >> 31 == 0 {
            return Err(PeError::InvalidResource);
        }
        let q = (v & 0x7fff_ffff) as usize;
        span(b, q, DIRECTORY)?;
        return Ok(Some(q));
    }
    Ok(None)
}

/// The data of the resource of the named type `kind`, ID `id`, its first
/// language, from a raw file: `RT_MUI` is type "MUI", ID 1 (M9 Task 41,
/// D667 item 6).
pub fn named_resource<'a>(file: &'a [u8], kind: &str, id: u32) -> Result<Option<&'a [u8]>, PeError> {
    let img = Raw::new(file)?;
    let (rva, size) = img.res;
    if rva == 0 || size == 0 {
        return Ok(None);
    }
    let res = img.raw(rva, size)?;
    let Some(names) = named_child(res, 0, kind)? else { return Ok(None) };
    let langs = match child(res, names, Some(id), true) {
        Ok(p) => p,
        Err(PeError::MissingVersion) => return Ok(None),
        Err(e) => return Err(e),
    };
    let entry = match child(res, langs, None, false) {
        Ok(p) => p,
        Err(PeError::MissingVersion) => return Ok(None),
        Err(e) => return Err(e),
    };
    Ok(Some(img.raw(u32at(res, entry + DATA_OFFSET_TO_DATA)?, u32at(res, entry + DATA_SIZE)?)?))
}

/// `VS_VERSIONINFO`'s `Value`, the [`VsFixedFileInfo`]: after the block's
/// header (`wLength`, `wValueLength`, `wType`: 6 bytes) and its key
/// "VS_VERSION_INFO" with its NUL (32 bytes), aligned to 4.
const FIXED_FILE_INFO: usize = 40;
const FIXED_FILE_INFO_SIZE: usize = size_of::<VsFixedFileInfo>();

/// Return the root VS_VERSION_INFO block directly from a raw file. Headers,
/// section raw ranges, directory offsets, payload and root value are bounded.
pub fn version(file: &[u8]) -> Result<&[u8], PeError> {
    let img = Raw::new(file)?;
    let raw = |rva, n| img.raw(rva, n);
    let (rva, size) = img.res;
    if rva == 0 || size == 0 {
        return Err(PeError::MissingResource);
    }
    let res = raw(rva, size)?;
    let names = child(res, 0, Some(16), true)?;
    let langs = child(res, names, Some(1), true)?;
    let entry = child(res, langs, Some(0), false)
        .or_else(|e| if e == PeError::MissingVersion { child(res, langs, Some(0x409), false) } else { Err(e) })
        .or_else(|e| if e == PeError::MissingVersion { child(res, langs, None, false) } else { Err(e) })?;
    let value = raw(u32at(res, entry + DATA_OFFSET_TO_DATA)?, u32at(res, entry + DATA_SIZE)?)?;
    let len = u16at(value, 0)? as usize;
    let value = span(value, 0, len)?;
    if u16at(value, 2)? != FIXED_FILE_INFO_SIZE as u16 || u16at(value, 4)? != 0 {
        return Err(PeError::InvalidResource);
    }
    for (i, c) in "VS_VERSION_INFO".encode_utf16().chain(core::iter::once(0)).enumerate() {
        if u16at(value, 6 + 2 * i)? != c {
            return Err(PeError::InvalidResource);
        }
    }
    if u32at(value, FIXED_FILE_INFO + offset_of!(VsFixedFileInfo, signature))? != VS_FFI_SIGNATURE {
        return Err(PeError::InvalidResource);
    }
    span(value, FIXED_FILE_INFO, FIXED_FILE_INFO_SIZE)?;
    Ok(value)
}

/// `VerQueryValueW`'s lookup (D740 item 1): the node of the
/// `VS_VERSIONINFO` block `block` that the backslash-separated path `path`
/// names (keys compared without regard to ASCII case, empty parts
/// skipped), as the byte offset of its value in `block` and its
/// `wValueLength`. `None` if no node has that path or a node is malformed.
pub fn query_value(block: &[u8], path: &[u16]) -> Option<(usize, u32)> {
    let mut node = 0usize;
    let mut end = usize::from(u16at(block, 0).ok()?).min(block.len());
    for part in path.split(|&c| c == u16::from(b'\\')).filter(|p| !p.is_empty()) {
        let (_, _, mut at) = version_node(block, node, end)?;
        let mut found = None;
        while at + 6 <= end {
            let len = usize::from(u16at(block, at).ok()?);
            if len < 6 || at + len > end {
                return None;
            }
            let (key_at, key_len) = node_key(block, at, at + len)?;
            let same = key_len == part.len()
                && (0..key_len).all(|i| u16at(block, key_at + 2 * i).ok().map(fold) == Some(fold(part[i])));
            if same {
                found = Some((at, at + len));
                break;
            }
            at = (at + len).next_multiple_of(4);
        }
        (node, end) = found?;
    }
    let (value_at, value_len, _) = version_node(block, node, end)?;
    Some((value_at, value_len))
}

/// Every string of the block's `\\StringFileInfo` (D767): `f` gets each
/// `String` node's value offset in `block` and its `wValueLength` in
/// units, for the ANSI copies `GetFileVersionInfoA` keeps after the block.
/// Strings with no value are skipped; a malformed node ends its level.
pub fn string_values(block: &[u8], mut f: impl FnMut(usize, u32)) {
    let Ok(len) = u16at(block, 0) else { return };
    let end = usize::from(len).min(block.len());
    let key = "StringFileInfo".encode_utf16();
    each_child(block, 0, end, |sfi, sfi_end| {
        let Some((key_at, key_len)) = node_key(block, sfi, sfi_end) else { return };
        let same = key_len == key.clone().count()
            && key.clone().enumerate().all(|(i, c)| u16at(block, key_at + 2 * i).ok().map(fold) == Some(fold(c)));
        if !same {
            return;
        }
        each_child(block, sfi, sfi_end, |table, table_end| {
            each_child(block, table, table_end, |s, s_end| {
                if u16at(block, s + 4) != Ok(1) {
                    return;
                }
                if let Some((value_at, value_len, _)) = version_node(block, s, s_end)
                    && value_len > 0
                {
                    f(value_at, value_len);
                }
            });
        });
    });
}

/// Call `f` with the start and end of each child of the node at `node`
/// (ending at `end`), stopping at the first malformed one.
fn each_child(block: &[u8], node: usize, end: usize, mut f: impl FnMut(usize, usize)) {
    let Some((_, _, mut at)) = version_node(block, node, end) else { return };
    while at + 6 <= end {
        let Ok(len) = u16at(block, at) else { return };
        let len = usize::from(len);
        if len < 6 || at + len > end {
            return;
        }
        f(at, at + len);
        at = (at + len).next_multiple_of(4);
    }
}

fn fold(c: u16) -> u16 {
    if (u16::from(b'a')..=u16::from(b'z')).contains(&c) { c - 32 } else { c }
}

/// The key of the node at `at` (ending at `end`): its offset and length in
/// units, without the NUL.
fn node_key(block: &[u8], at: usize, end: usize) -> Option<(usize, usize)> {
    let key_at = at + 6;
    let mut n = 0;
    loop {
        let c = key_at + 2 * n;
        if c + 2 > end {
            return None;
        }
        if u16at(block, c).ok()? == 0 {
            return Some((key_at, n));
        }
        n += 1;
    }
}

/// The node at `at` ending at `end`: its value's offset, its
/// `wValueLength`, and where its children start.
fn version_node(block: &[u8], at: usize, end: usize) -> Option<(usize, u32, usize)> {
    let value_len = u16at(block, at + 2).ok()?;
    let text = u16at(block, at + 4).ok()? == 1;
    let (key_at, key_len) = node_key(block, at, end)?;
    let value_at = (key_at + 2 * key_len + 2).next_multiple_of(4);
    let bytes = if text { 2 * usize::from(value_len) } else { usize::from(value_len) };
    if value_at + bytes > end {
        return None;
    }
    Some((value_at, u32::from(value_len), (value_at + bytes).next_multiple_of(4)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::image::IMAGE_NT_OPTIONAL_HDR64_MAGIC;
    /// A node: header, key, value (text in units or bytes), children.
    fn node(key: &str, text: bool, value: &[u8], value_len: u16, children: &[u8]) -> std::vec::Vec<u8> {
        let mut v = std::vec![0u8; 6];
        for c in key.encode_utf16().chain(core::iter::once(0)) {
            v.extend_from_slice(&c.to_le_bytes());
        }
        while !v.len().is_multiple_of(4) {
            v.push(0);
        }
        v.extend_from_slice(value);
        while !v.len().is_multiple_of(4) {
            v.push(0);
        }
        v.extend_from_slice(children);
        let len = v.len() as u16;
        v[..2].copy_from_slice(&len.to_le_bytes());
        v[2..4].copy_from_slice(&value_len.to_le_bytes());
        v[4..6].copy_from_slice(&u16::from(text).to_le_bytes());
        v
    }

    #[test]
    fn query_value_walks_the_version_tree() {
        extern crate std;
        let wide = |s: &str| -> std::vec::Vec<u8> {
            s.encode_utf16().chain(core::iter::once(0)).flat_map(u16::to_le_bytes).collect()
        };
        let path = |s: &str| -> std::vec::Vec<u16> { s.encode_utf16().collect() };
        let fixed = [0xAAu8; 52];
        let s1 = node("FileVersion", true, &wide("8.9.9"), 6, &[]);
        let mut s2 = node("ProductName", true, &wide("Notepad++"), 10, &[]);
        while !s2.len().is_multiple_of(4) {
            s2.push(0);
        }
        let mut strings = s1.clone();
        while !strings.len().is_multiple_of(4) {
            strings.push(0);
        }
        strings.extend_from_slice(&s2);
        let table = node("040904b0", false, &[], 0, &strings);
        let sfi = node("StringFileInfo", true, &[], 0, &table);
        let var = node("Translation", false, &[0x09, 0x04, 0xB0, 0x04], 4, &[]);
        let vfi = node("VarFileInfo", true, &[], 0, &var);
        let mut kids = sfi.clone();
        while !kids.len().is_multiple_of(4) {
            kids.push(0);
        }
        kids.extend_from_slice(&vfi);
        let block = node("VS_VERSION_INFO", false, &fixed, 52, &kids);
        let (at, len) = query_value(&block, &path("\\")).unwrap();
        assert_eq!((len, &block[at..at + 52]), (52, &fixed[..]));
        let (at, len) = query_value(&block, &path("\\StringFileInfo\\040904B0\\productname")).unwrap();
        assert_eq!(len, 10);
        assert_eq!(&block[at..at + 20], &wide("Notepad++")[..]);
        let (at, len) = query_value(&block, &path("\\VarFileInfo\\Translation")).unwrap();
        assert_eq!((len, &block[at..at + 4]), (4, &[0x09, 0x04, 0xB0, 0x04][..]));
        assert_eq!(query_value(&block, &path("\\StringFileInfo\\040904b0\\Missing")), None);
        assert_eq!(query_value(&block, &path("\\StringFileInfo\\040904b0\\FileVersion")).map(|v| v.1), Some(6));
        // A child longer than its parent.
        let mut bad = block.clone();
        let sfi_at = 40 + 52;
        bad[sfi_at..sfi_at + 2].copy_from_slice(&0x7FFFu16.to_le_bytes());
        assert_eq!(query_value(&bad, &path("\\StringFileInfo\\040904b0\\FileVersion")), None);
        assert_eq!(query_value(&block[..10], &path("\\x")), None);
    }

    #[test]
    fn string_values_lists_the_strings() {
        extern crate std;
        let wide = |s: &str| -> std::vec::Vec<u8> {
            s.encode_utf16().chain(core::iter::once(0)).flat_map(u16::to_le_bytes).collect()
        };
        let pad = |mut v: std::vec::Vec<u8>| {
            while !v.len().is_multiple_of(4) {
                v.push(0);
            }
            v
        };
        let mut strings = pad(node("FileVersion", true, &wide("8.9.9"), 6, &[]));
        strings.extend_from_slice(&pad(node("Empty", true, &[], 0, &[])));
        strings.extend_from_slice(&node("ProductName", true, &wide("Notepad++"), 10, &[]));
        let table = node("040904b0", false, &[], 0, &strings);
        let sfi = pad(node("stringfileinfo", true, &[], 0, &table));
        let var = node("Translation", false, &[0x09, 0x04, 0xB0, 0x04], 4, &[]);
        let vfi = node("VarFileInfo", true, &[], 0, &var);
        let mut kids = sfi;
        kids.extend_from_slice(&vfi);
        let block = node("VS_VERSION_INFO", false, &[0xAAu8; 52], 52, &kids);
        let mut seen = std::vec::Vec::new();
        string_values(&block, |at, n| seen.push((at, n)));
        let path = |s: &str| -> std::vec::Vec<u16> { s.encode_utf16().collect() };
        let want = [
            query_value(&block, &path("\\StringFileInfo\\040904b0\\FileVersion")).unwrap(),
            query_value(&block, &path("\\StringFileInfo\\040904b0\\ProductName")).unwrap(),
        ];
        assert_eq!(seen, want);
        // A malformed table lists nothing, and a short block nothing.
        let mut bad = block.clone();
        let table_at = 40 + 52 + 36;
        bad[table_at..table_at + 2].copy_from_slice(&0x7FFFu16.to_le_bytes());
        seen.clear();
        string_values(&bad, |at, n| seen.push((at, n)));
        assert!(seen.is_empty());
        string_values(&block[..1], |_, _| panic!("no strings"));
    }

    /// An image whose `.rsrc` (RVA 0x2000) holds an RT_VERSION/1/0x409 tree
    /// and a `VS_VERSION_INFO` block, its raw data at file offset `raw`
    /// (`None`: no resource directory, no `.rsrc`).
    fn image(raw: Option<u32>) -> std::vec::Vec<u8> {
        extern crate std;
        let p16 = |b: &mut [u8], o: usize, v: u16| b[o..o + 2].copy_from_slice(&v.to_le_bytes());
        let p32 = |b: &mut [u8], o: usize, v: u32| b[o..o + 4].copy_from_slice(&v.to_le_bytes());
        let mut fixed = [0u8; 52];
        fixed[..4].copy_from_slice(&VS_FFI_SIGNATURE.to_le_bytes());
        fixed[8..12].copy_from_slice(&0x0001_0002u32.to_le_bytes());
        let block = node("VS_VERSION_INFO", false, &fixed, 52, &[]);
        let mut rsrc = std::vec![0u8; 0x60];
        p16(&mut rsrc, 0x0e, 1);
        p32(&mut rsrc, 0x10, 16);
        p32(&mut rsrc, 0x14, 0x8000_0018);
        p16(&mut rsrc, 0x26, 1);
        p32(&mut rsrc, 0x28, 1);
        p32(&mut rsrc, 0x2c, 0x8000_0030);
        p16(&mut rsrc, 0x3e, 1);
        p32(&mut rsrc, 0x40, 0x409);
        p32(&mut rsrc, 0x44, 0x48);
        p32(&mut rsrc, 0x48, 0x2060);
        p32(&mut rsrc, 0x4c, block.len() as u32);
        rsrc.extend_from_slice(&block);
        rsrc.resize(0x200, 0);
        let mut f = std::vec![0u8; 0x400];
        p16(&mut f, 0, IMAGE_DOS_SIGNATURE);
        p32(&mut f, 0x3c, 0x40);
        p32(&mut f, 0x40, IMAGE_NT_SIGNATURE);
        p16(&mut f, 0x44, IMAGE_FILE_MACHINE_AMD64);
        p16(&mut f, 0x46, if raw.is_some() { 2 } else { 1 });
        p16(&mut f, 0x54, 240);
        p16(&mut f, 0x58, IMAGE_NT_OPTIONAL_HDR64_MAGIC);
        p32(&mut f, 0x58 + 108, 16);
        // `.text`, raw data at 0x400.
        f[0x148..0x14d].copy_from_slice(b".text");
        p32(&mut f, 0x148 + 8, 0x10);
        p32(&mut f, 0x148 + 12, 0x1000);
        p32(&mut f, 0x148 + 16, 0x200);
        p32(&mut f, 0x148 + 20, 0x400);
        f.resize(0x600, 0);
        if let Some(raw) = raw {
            p32(&mut f, 0x58 + 112 + 16, 0x2000);
            p32(&mut f, 0x58 + 112 + 20, 0x60 + block.len() as u32);
            f[0x170..0x175].copy_from_slice(b".rsrc");
            p32(&mut f, 0x170 + 8, 0x1000);
            p32(&mut f, 0x170 + 12, 0x2000);
            p32(&mut f, 0x170 + 16, 0x200);
            p32(&mut f, 0x170 + 20, raw);
            f.resize(raw as usize, 0);
            f.extend_from_slice(&rsrc);
        }
        f
    }

    /// [`image`] as an i386 PE32 file: the optional header is 16 bytes
    /// shorter, so the section table moves down.
    fn image32(raw: Option<u32>) -> std::vec::Vec<u8> {
        let mut f = image(raw);
        f[0x44..0x46].copy_from_slice(&IMAGE_FILE_MACHINE_I386.to_le_bytes());
        f[0x54..0x56].copy_from_slice(&224u16.to_le_bytes());
        f[0x58..0x5A].copy_from_slice(&crate::image::IMAGE_NT_OPTIONAL_HDR32_MAGIC.to_le_bytes());
        // NumberOfRvaAndSizes and the directories, then the sections.
        f.copy_within(0x58 + 108..0x148 + 2 * 40, 0x58 + 92);
        f
    }

    #[test]
    fn a_pe32_file_answers_as_a_pe32_plus_one() {
        extern crate std;
        let (long, short) = (image(Some(0x4_0000)), image32(Some(0x4_0000)));
        assert_eq!(version(&short), version(&long));
        let (a, b) = (resource_ranges(&long).unwrap(), resource_ranges(&short).unwrap());
        assert_eq!(b.headers, a.headers - 16);
        assert_eq!(b.section.unwrap().offset, a.section.unwrap().offset);
        assert_eq!(b.section.unwrap().pointer_at, a.section.unwrap().pointer_at - 16);
        assert_eq!(version(&image32(None)), Err(PeError::MissingResource));
        // A machine of one width with the other's optional header.
        let mut mixed = image32(Some(0x4_0000));
        mixed[0x44..0x46].copy_from_slice(&IMAGE_FILE_MACHINE_AMD64.to_le_bytes());
        assert_eq!(version(&mixed), Err(PeError::InvalidHeader));
    }

    #[test]
    fn the_headers_and_the_resource_section_answer_as_the_whole_file() {
        extern crate std;
        // The resource data far into the file, as past a large section.
        let whole = image(Some(0x4_0000));
        let r = resource_ranges(&whole[..0x400]).unwrap();
        assert_eq!(r.headers, 0x148 + 2 * 40);
        let s = r.section.unwrap();
        assert_eq!((s.pointer_at, s.offset, s.size), (0x170 + 20, 0x4_0000, 0x200));
        let mut compact = whole[..r.headers].to_vec();
        compact.extend_from_slice(&whole[s.offset as usize..][..s.size as usize]);
        compact[s.pointer_at..s.pointer_at + 4].copy_from_slice(&(r.headers as u32).to_le_bytes());
        assert_eq!(version(&compact), version(&whole));
        assert_eq!(u32at(version(&compact).unwrap(), 48), Ok(0x0001_0002));
        // Data cut short is still an error, as in the whole file.
        assert_eq!(version(&compact[..r.headers + 0x80]), Err(PeError::Truncated));
        // No resource directory: only the headers, and no section.
        let bare = image(None);
        let r = resource_ranges(&bare).unwrap();
        assert_eq!((r.headers, r.section), (0x148 + 40, None));
        assert_eq!(version(&bare[..r.headers]), Err(PeError::MissingResource));
        // Headers cut before the end of the section table.
        assert_eq!(resource_ranges(&whole[..0x150]), Err(PeError::Truncated));
        for n in 0..200 {
            assert!(resource_ranges(&whole[..n]).is_err());
        }
    }

    #[test]
    fn truncated_and_hostile_headers_are_errors() {
        for n in 0..200 {
            assert!(version(&[0u8; 200][..n]).is_err());
        }
        let mut b = [0u8; 200];
        b[..2].copy_from_slice(&0x5a4du16.to_le_bytes());
        for off in [0, 1, 0x80, u32::MAX] {
            b[60..64].copy_from_slice(&off.to_le_bytes());
            assert!(version(&b).is_err());
        }
    }
    #[test]
    fn resource_lookups_bound_hostile_headers() {
        for n in 0..200 {
            assert!(resource(&[0u8; 200][..n], 24, 1).is_err());
        }
        let mut b = [0u8; 200];
        b[..2].copy_from_slice(&0x5a4du16.to_le_bytes());
        for off in [0, 1, 0x80, u32::MAX] {
            b[60..64].copy_from_slice(&off.to_le_bytes());
            assert!(resource(&b, 24, 1).is_err());
        }
    }
    #[test]
    fn named_lookups_bound_hostile_input() {
        for n in 0..200 {
            assert!(named_resource(&[0u8; 200][..n], "MUI", 1).is_err());
            assert!(has_resources(&[0u8; 200][..n]).is_err());
        }
        // A directory of one named entry "mui" (case differs) whose child
        // offset points past the data.
        let mut b = [0u8; 64];
        b[12] = 1;
        b[16..20].copy_from_slice(&0x8000_0020u32.to_le_bytes());
        b[20..24].copy_from_slice(&0x8000_0030u32.to_le_bytes());
        b[32..34].copy_from_slice(&3u16.to_le_bytes());
        for (i, c) in "mui".bytes().enumerate() {
            b[34 + 2 * i] = c;
        }
        assert_eq!(named_child(&b, 0, "MUI"), Ok(Some(0x30)));
        assert_eq!(named_child(&b, 0, "MUX"), Ok(None));
        b[20..24].copy_from_slice(&0x8000_0040u32.to_le_bytes());
        assert_eq!(named_child(&b, 0, "MUI"), Err(PeError::Truncated));
        b[20..24].copy_from_slice(&0x30u32.to_le_bytes());
        assert_eq!(named_child(&b, 0, "MUI"), Err(PeError::InvalidResource));
        b[16..20].copy_from_slice(&0x8000_FFF0u32.to_le_bytes());
        assert_eq!(named_child(&b, 0, "MUI"), Err(PeError::Truncated));
    }
    #[test]
    fn directory_count_child_kind_and_offsets_are_checked() {
        let mut b = [0u8; 64];
        b[14] = 1;
        b[20..24].copy_from_slice(&0x80000020u32.to_le_bytes());
        assert_eq!(child(&b, 0, Some(0), true), Ok(32));
        assert_eq!(child(&b, 0, Some(0), false), Err(PeError::InvalidResource));
        b[14] = 255;
        assert_eq!(child(&b, 0, None, true), Err(PeError::Truncated));
        b[14] = 1;
        b[20..24].copy_from_slice(&u32::MAX.to_le_bytes());
        assert_eq!(child(&b, 0, None, true), Err(PeError::Truncated));
    }
}
