//! The resource-update writer (M9 Task 41 slice 4, D666 item 4, D667 item
//! 5, D668 item 1): the in-memory table of `BeginUpdateResource`'s handle,
//! the resource tree `EndUpdateResource` writes, and the rebuilt image
//! around it, all as native run r2 of `m9_resupdate_probe` shows them.
//! Shared with kernel32 through this crate (D682 item 5): no allocation,
//! std, guest pointers or unsafe; every offset is a checked slice. The caller owns the buffers: it sizes them
//! with [`tree_len`] and [`Plan::out_len`], then fills them.
//!
//! The table is a byte buffer of records, appended to and never moved:
//! `live u8, lang u16, type key, name key, size u32, data`, a key being
//! `0xFFFF, id u16` or `units u16, UTF-16LE units`. Replacing or deleting
//! a resource clears the live byte of the old record. The table is
//! minwine's own format (D688 rule 12); the tree and the image headers are
//! read and written at the offsets of [`crate::image`]'s `winnt.h` structs.

use core::cmp::Ordering;
use core::mem::offset_of;

use crate::image::{
    Format, IMAGE_DOS_SIGNATURE, IMAGE_NT_SIGNATURE, IMAGE_NUMBEROF_DIRECTORY_ENTRIES, ImageDataDirectory,
    ImageFileHeader, ImageHeaders, ImageNtHeaders64, ImageOptionalHeader64, ImageResourceDataEntry,
    ImageResourceDirStringU, ImageResourceDirectory, ImageResourceDirectoryEntry, ImageSectionHeader,
};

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
const DATA_CODE_PAGE: usize = offset_of!(ImageResourceDataEntry, code_page);
const STRING_LENGTH: usize = offset_of!(ImageResourceDirStringU, length);
const STRING_UNITS: usize = offset_of!(ImageResourceDirStringU, name_string);

// The image headers' offsets the rebuild writes: `NumberOfSections` from
// the NT headers; `SizeOfInitializedData`, `SizeOfImage` and the end of
// `CheckSum` from the optional header (the same in PE32, which
// `crate::image` asserts); a section header's fields; a data directory's.
const NUMBER_OF_SECTIONS: usize =
    offset_of!(ImageNtHeaders64, file_header) + offset_of!(ImageFileHeader, number_of_sections);
const SIZE_OF_INITIALIZED_DATA: usize = offset_of!(ImageOptionalHeader64, size_of_initialized_data);
const SIZE_OF_IMAGE: usize = offset_of!(ImageOptionalHeader64, size_of_image);
const THROUGH_CHECK_SUM: usize = offset_of!(ImageOptionalHeader64, check_sum) + size_of::<u32>();
const SECTION: usize = size_of::<ImageSectionHeader>();
const SECTION_NAME: usize = offset_of!(ImageSectionHeader, name);
const SECTION_VIRTUAL_SIZE: usize = offset_of!(ImageSectionHeader, virtual_size);
const SECTION_VIRTUAL_ADDRESS: usize = offset_of!(ImageSectionHeader, virtual_address);
const SECTION_SIZE_OF_RAW_DATA: usize = offset_of!(ImageSectionHeader, size_of_raw_data);
const SECTION_POINTER_TO_RAW_DATA: usize = offset_of!(ImageSectionHeader, pointer_to_raw_data);
const SECTION_CHARACTERISTICS: usize = offset_of!(ImageSectionHeader, characteristics);
const DATA_DIRECTORY: usize = size_of::<ImageDataDirectory>();
const DIRECTORY_VIRTUAL_ADDRESS: usize = offset_of!(ImageDataDirectory, virtual_address);
const DIRECTORY_SIZE: usize = offset_of!(ImageDataDirectory, size);

/// A resource type or name: an ID, or a name as UTF-16LE bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key<'a> {
    Id(u16),
    Name(&'a [u8]),
}

impl Key<'_> {
    /// Named entries sort before IDs; names by UTF-16 unit, IDs by value
    /// (r2's table order).
    pub fn order(&self, other: &Key<'_>) -> Ordering {
        match (self, other) {
            (Key::Name(a), Key::Name(b)) => {
                let units = |s: &[u8]| -> usize { s.len() / 2 };
                let n = units(a).min(units(b));
                for i in 0..n {
                    let x = u16::from_le_bytes([a[2 * i], a[2 * i + 1]]);
                    let y = u16::from_le_bytes([b[2 * i], b[2 * i + 1]]);
                    if x != y {
                        return x.cmp(&y);
                    }
                }
                units(a).cmp(&units(b))
            }
            (Key::Name(_), Key::Id(_)) => Ordering::Less,
            (Key::Id(_), Key::Name(_)) => Ordering::Greater,
            (Key::Id(a), Key::Id(b)) => a.cmp(b),
        }
    }

    fn stored_len(&self) -> usize {
        2 + match self {
            Key::Id(_) => 2,
            Key::Name(s) => s.len() & !1,
        }
    }

    /// The bytes a named entry's string takes in the tree (count and units).
    fn string_len(&self) -> usize {
        match self {
            Key::Id(_) => 0,
            Key::Name(s) => STRING_UNITS + (s.len() & !1),
        }
    }
}

const NAME_LIMIT: usize = 0xFFFE;

fn rd16(b: &[u8], p: usize) -> Option<u16> {
    Some(u16::from_le_bytes([*b.get(p)?, *b.get(p + 1)?]))
}
fn rd32(b: &[u8], p: usize) -> Option<u32> {
    Some(u32::from_le_bytes([*b.get(p)?, *b.get(p + 1)?, *b.get(p + 2)?, *b.get(p + 3)?]))
}
/// Writes are checked: one outside `b` is dropped (the callers size their
/// buffers, so none is; a malformed header cannot make one panic).
fn wr16(b: &mut [u8], p: usize, v: u16) {
    if let Some(d) = b.get_mut(p..p.saturating_add(2)) {
        d.copy_from_slice(&v.to_le_bytes());
    }
}
fn wr32(b: &mut [u8], p: usize, v: u32) {
    if let Some(d) = b.get_mut(p..p.saturating_add(4)) {
        d.copy_from_slice(&v.to_le_bytes());
    }
}
fn align(v: usize, a: usize) -> usize {
    v.div_ceil(a) * a
}

// ------------------------------------------------------------ the table

/// One record of the table.
#[derive(Clone, Copy, Debug)]
pub struct Record<'a> {
    pub live: bool,
    pub ty: Key<'a>,
    pub name: Key<'a>,
    pub lang: u16,
    pub data: &'a [u8],
}

impl Record<'_> {
    /// The table order: type, name, language.
    pub fn order(&self, other: &Record<'_>) -> Ordering {
        self.ty.order(&other.ty).then_with(|| self.name.order(&other.name)).then(self.lang.cmp(&other.lang))
    }

    fn same_resource(&self, ty: &Key<'_>, name: &Key<'_>) -> bool {
        self.ty == *ty && self.name == *name
    }
}

/// The bytes a record of these keys and `size` bytes of data takes;
/// `None` when a name is too long to store.
pub fn record_len(ty: &Key<'_>, name: &Key<'_>, size: usize) -> Option<usize> {
    for k in [ty, name] {
        if let Key::Name(s) = k
            && s.len() / 2 > NAME_LIMIT
        {
            return None;
        }
    }
    (3 + ty.stored_len() + name.stored_len() + 4).checked_add(size)
}

/// Write a live record at the start of `out` (at least [`record_len`]
/// bytes); its length.
pub fn put_record(out: &mut [u8], ty: &Key<'_>, name: &Key<'_>, lang: u16, data: &[u8]) -> usize {
    out[0] = 1;
    wr16(out, 1, lang);
    let mut p = 3;
    for k in [ty, name] {
        match k {
            Key::Id(id) => {
                wr16(out, p, 0xFFFF);
                wr16(out, p + 2, *id);
                p += 4;
            }
            Key::Name(s) => {
                let s = &s[..s.len() & !1];
                wr16(out, p, (s.len() / 2) as u16);
                out[p + 2..p + 2 + s.len()].copy_from_slice(s);
                p += 2 + s.len();
            }
        }
    }
    wr32(out, p, data.len() as u32);
    out[p + 4..p + 4 + data.len()].copy_from_slice(data);
    p + 4 + data.len()
}

fn key_at(t: &[u8], p: usize) -> Option<(Key<'_>, usize)> {
    let n = rd16(t, p)? as usize;
    if n == 0xFFFF {
        return Some((Key::Id(rd16(t, p + 2)?), p + 4));
    }
    Some((Key::Name(t.get(p + 2..p + 2 + 2 * n)?), p + 2 + 2 * n))
}

/// The record at `at` and the offset after it.
pub fn record_at(t: &[u8], at: usize) -> Option<(Record<'_>, usize)> {
    let live = *t.get(at)? != 0;
    let lang = rd16(t, at + 1)?;
    let (ty, p) = key_at(t, at + 3)?;
    let (name, p) = key_at(t, p)?;
    let size = rd32(t, p)? as usize;
    let data = t.get(p + 4..(p + 4).checked_add(size)?)?;
    Some((Record { live, ty, name, lang, data }, p + 4 + size))
}

/// Every record of the table with its offset.
pub fn records(t: &[u8]) -> impl Iterator<Item = (usize, Record<'_>)> {
    let mut at = 0;
    core::iter::from_fn(move || {
        let (r, next) = record_at(t, at)?;
        let here = at;
        at = next;
        Some((here, r))
    })
}

/// Clear the live byte of every live record of this type, name and
/// language; how many there were.
pub fn kill(t: &mut [u8], ty: &Key<'_>, name: &Key<'_>, lang: u16) -> usize {
    let mut n = 0;
    let mut at = 0;
    while let Some((r, next)) = record_at(t, at) {
        if r.live && r.lang == lang && r.same_resource(ty, name) {
            t[at] = 0;
            n += 1;
        }
        at = next;
    }
    n
}

/// How many records are live.
pub fn live_count(t: &[u8]) -> usize {
    records(t).filter(|(_, r)| r.live).count()
}

/// Does a deletion leave a name with no language? r2's `delete` case
/// (which deletes a name's only language and then each name of a type)
/// fails in `EndUpdateResource` with ERROR_INTERNAL_ERROR (1359) and
/// leaves the file as it was; a replaced or deleted language of a name
/// that keeps another does not.
pub fn emptied_name(t: &[u8]) -> bool {
    records(t)
        .filter(|(_, r)| !r.live)
        .any(|(_, d)| !records(t).any(|(_, r)| r.live && r.same_resource(&d.ty, &d.name)))
}

/// The live records' offsets, sorted in table order, into `order`
/// ([`live_count`] of them; extra slots are left as they are). Live
/// records differ in type, name or language, so the order is total and the
/// unstable sort (no allocation) is deterministic.
pub fn sort(t: &[u8], order: &mut [u32]) {
    let mut n = 0;
    for ((at, _), slot) in records(t).filter(|(_, r)| r.live).zip(order.iter_mut()) {
        *slot = at as u32;
        n += 1;
    }
    let record = |at: u32| record_at(t, at as usize).map(|(r, _)| r);
    order[..n].sort_unstable_by(|&a, &b| match (record(a), record(b)) {
        (Some(x), Some(y)) => x.order(&y),
        _ => Ordering::Equal,
    });
}

fn offsets(order: &[u32]) -> impl Iterator<Item = usize> + '_ {
    order.iter().map(|&at| at as usize)
}

// ------------------------------------------------------------ the tree

/// Counts of a sorted table: types, names, leaves and string bytes.
struct Shape {
    types: usize,
    names: usize,
    leaves: usize,
    strings: usize,
    data: usize,
}

fn shape(t: &[u8], order: &[u32]) -> Option<Shape> {
    let mut s = Shape { types: 0, names: 0, leaves: 0, strings: 0, data: 0 };
    let mut prev: Option<Record<'_>> = None;
    for at in offsets(order) {
        let (r, _) = record_at(t, at)?;
        let new_type = prev.is_none_or(|p| p.ty != r.ty);
        let new_name = new_type || prev.is_some_and(|p| p.name != r.name);
        if new_type {
            s.types += 1;
            s.strings += r.ty.string_len();
        }
        if new_name {
            s.names += 1;
            s.strings += r.name.string_len();
        }
        s.leaves += 1;
        s.data = s.data.checked_add(align(r.data.len(), 4))?;
        prev = Some(r);
    }
    Some(s)
}

impl Shape {
    fn dir_bytes(&self) -> usize {
        DIRECTORY * (1 + self.types + self.names) + ENTRY * (self.types + self.names + self.leaves)
    }
    fn data_start(&self) -> usize {
        align(self.dir_bytes() + DATA_ENTRY * self.leaves + self.strings, 4)
    }
}

/// The length of the tree of the sorted live records `order` (the
/// section's VirtualSize and the resource directory's size: every table,
/// then the data entries, the names and the data, each data item and the
/// end aligned to 4, as r2's offsets show). `None` past 2 GiB.
pub fn tree_len(t: &[u8], order: &[u32]) -> Option<usize> {
    let s = shape(t, order)?;
    let n = s.data_start().checked_add(s.data)?;
    (n <= 0x7FFF_FFFF).then_some(n)
}

/// Write the tree of `order` into `out` (at least [`tree_len`] bytes, and
/// zero), its data entries holding RVAs from `rva`. The directory tables
/// come in walk order: the root, the type tables, then the name tables;
/// named entries before IDs, each sorted. The names follow the data
/// entries, the types' first, packed; the data follows them. Every data
/// entry's code page is 1252 (r2 `cp=1252`). `None` when a directory
/// would hold more entries than its 16-bit counts can say.
pub fn write_tree(t: &[u8], order: &[u32], rva: u32, out: &mut [u8]) -> Option<()> {
    let s = shape(t, order)?;
    // A directory counts its entries in 16 bits.
    if s.types > 0xFFFF {
        return None;
    }
    let mut type_dir = DIRECTORY + ENTRY * s.types;
    let mut name_dir = DIRECTORY * (1 + s.types) + ENTRY * (s.types + s.names);
    let mut entry = s.dir_bytes();
    let first_name_string = s.dir_bytes() + DATA_ENTRY * s.leaves;
    // Type names first, then the names, in walk order.
    let mut type_string = first_name_string;
    let mut name_string = first_name_string;
    {
        let mut prev: Option<Record<'_>> = None;
        for at in offsets(order) {
            let (r, _) = record_at(t, at)?;
            if prev.is_none_or(|p| p.ty != r.ty) {
                name_string += r.ty.string_len();
            }
            prev = Some(r);
        }
    }
    let mut data = s.data_start();
    let mut root_entry = DIRECTORY;
    let (mut named_types, mut cur_type, mut cur_name) = (0u16, 0usize, 0usize);
    let (mut type_entry, mut name_entry) = (0usize, 0usize);
    let mut prev: Option<Record<'_>> = None;
    let put_string = |out: &mut [u8], at: usize, k: &Key<'_>| {
        if let Key::Name(b) = k {
            let b = &b[..b.len() & !1];
            wr16(out, at + STRING_LENGTH, (b.len() / 2) as u16);
            out[at + STRING_UNITS..at + STRING_UNITS + b.len()].copy_from_slice(b);
        }
    };
    for at in offsets(order) {
        let (r, _) = record_at(t, at)?;
        let new_type = prev.is_none_or(|p| p.ty != r.ty);
        let new_name = new_type || prev.is_some_and(|p| p.name != r.name);
        if new_type {
            cur_type = type_dir;
            type_entry = cur_type + DIRECTORY;
            let key = match r.ty {
                Key::Id(id) => id as u32,
                Key::Name(_) => {
                    named_types = named_types.checked_add(1)?;
                    put_string(out, type_string, &r.ty);
                    let k = 0x8000_0000 | type_string as u32;
                    type_string += r.ty.string_len();
                    k
                }
            };
            wr32(out, root_entry + ENTRY_NAME, key);
            wr32(out, root_entry + ENTRY_OFFSET_TO_DATA, 0x8000_0000 | cur_type as u32);
            root_entry += ENTRY;
            type_dir += DIRECTORY;
        }
        if new_name {
            cur_name = name_dir;
            name_entry = cur_name + DIRECTORY;
            let key = match r.name {
                Key::Id(id) => id as u32,
                Key::Name(_) => {
                    let named = rd16(out, cur_type + NAMED_ENTRIES)?.checked_add(1)?;
                    wr16(out, cur_type + NAMED_ENTRIES, named);
                    put_string(out, name_string, &r.name);
                    let k = 0x8000_0000 | name_string as u32;
                    name_string += r.name.string_len();
                    k
                }
            };
            if matches!(r.name, Key::Id(_)) {
                let ids = rd16(out, cur_type + ID_ENTRIES)?.checked_add(1)?;
                wr16(out, cur_type + ID_ENTRIES, ids);
            }
            wr32(out, type_entry + ENTRY_NAME, key);
            wr32(out, type_entry + ENTRY_OFFSET_TO_DATA, 0x8000_0000 | cur_name as u32);
            type_entry += ENTRY;
            type_dir += ENTRY;
            name_dir += DIRECTORY;
        }
        let ids = rd16(out, cur_name + ID_ENTRIES)?.checked_add(1)?;
        wr16(out, cur_name + ID_ENTRIES, ids);
        wr32(out, name_entry + ENTRY_NAME, r.lang as u32);
        wr32(out, name_entry + ENTRY_OFFSET_TO_DATA, entry as u32);
        name_entry += ENTRY;
        name_dir += ENTRY;
        wr32(out, entry + DATA_OFFSET_TO_DATA, rva.checked_add(data as u32)?);
        wr32(out, entry + DATA_SIZE, r.data.len() as u32);
        wr32(out, entry + DATA_CODE_PAGE, 1252);
        entry += DATA_ENTRY;
        out[data..data + r.data.len()].copy_from_slice(r.data);
        data += align(r.data.len(), 4);
        prev = Some(r);
    }
    wr16(out, NAMED_ENTRIES, named_types);
    wr16(out, ID_ENTRIES, (s.types - named_types as usize) as u16);
    Some(())
}

// ------------------------------------------------------------ the image

/// The resource section's name (`IMAGE_SIZEOF_SHORT_NAME` bytes, NUL-padded).
const RSRC: &[u8; 8] = b".rsrc\0\0\0";

/// Why an image cannot be updated or rebuilt.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImageError {
    /// Not a PE image: `BeginUpdateResource`'s ERROR_BAD_EXE_FORMAT (193).
    NotPe,
    /// Its headers cannot be rebuilt (no room for a section, a bad
    /// alignment, sizes past 2 GiB).
    Layout,
}

/// The headers of an image file (read from the view `BeginUpdateResource`
/// took, zero past the end of the file as in a mapped view).
#[derive(Clone, Copy, Debug)]
struct Headers {
    nt: usize,
    opt: usize,
    nsec: usize,
    sections: usize,
    dirs: usize,
    ndirs: usize,
    file_align: usize,
    section_align: usize,
    size_of_headers: usize,
}

fn headers(f: &[u8]) -> Result<Headers, ImageError> {
    let bad = |_| ImageError::NotPe;
    if ImageHeaders::dos_magic(f, 0) != Ok(IMAGE_DOS_SIGNATURE) {
        return Err(ImageError::NotPe);
    }
    let nt = ImageHeaders::e_lfanew(f, 0).map_err(bad)? as usize;
    let h = ImageHeaders::new(f, nt as u64);
    if nt > 0x1000_0000 || h.signature() != Ok(IMAGE_NT_SIGNATURE) {
        return Err(ImageError::NotPe);
    }
    let nsec = h.number_of_sections().map_err(bad)? as usize;
    let opt = h.optional_header() as usize;
    let optsize = h.size_of_optional_header().map_err(bad)?;
    let format = Format::of(h.magic().map_err(bad)?).ok_or(ImageError::NotPe)?;
    Ok(Headers {
        nt,
        opt,
        nsec,
        sections: h.section_table(optsize) as usize,
        dirs: h.data_directory_at(format, 0) as usize,
        ndirs: (h.number_of_rva_and_sizes(format).map_err(bad)? as usize).min(IMAGE_NUMBEROF_DIRECTORY_ENTRIES),
        file_align: h.file_alignment().map_err(bad)? as usize,
        section_align: h.section_alignment().map_err(bad)? as usize,
        size_of_headers: h.size_of_headers().map_err(bad)? as usize,
    })
}

/// `BeginUpdateResource`'s check of the file: a DOS header, a PE
/// signature and a PE32 or PE32+ optional header's magic (r2: a text file
/// 193; a file cut to its first 0x100 bytes still opens).
pub fn check_image(view: &[u8]) -> Result<(), ImageError> {
    headers(view).map(|_| ())
}

#[derive(Clone, Copy, Debug, Default)]
struct Section {
    vsize: u32,
    va: u32,
    raw_size: u32,
    raw: u32,
    chars: u32,
}

fn section(f: &[u8], h: &Headers, i: usize) -> Option<Section> {
    let s = ImageHeaders::new(f, h.nt as u64).section(h.sections as u64, i as u64);
    Some(Section {
        vsize: s.virtual_size().ok()?,
        va: s.virtual_address().ok()?,
        raw_size: s.size_of_raw_data().ok()?,
        raw: s.pointer_to_raw_data().ok()?,
        chars: s.characteristics().ok()?,
    })
}

impl Section {
    fn span(&self) -> u32 {
        if self.vsize != 0 { self.vsize } else { self.raw_size }
    }
}

fn dir(f: &[u8], h: &Headers, i: usize) -> (u32, u32) {
    if i >= h.ndirs {
        return (0, 0);
    }
    let d = h.dirs + DATA_DIRECTORY * i;
    (rd32(f, d + DIRECTORY_VIRTUAL_ADDRESS).unwrap_or(0), rd32(f, d + DIRECTORY_SIZE).unwrap_or(0))
}

/// The resources of the file (its first `len` bytes), in tree order:
/// `visit(type, name, language, data)`. A tree or a data item that lies
/// outside the file is not read (r2 `truncated`: a file cut inside its
/// `.rsrc` keeps none of its resources).
pub fn existing<'a>(f: &'a [u8], mut visit: impl FnMut(Key<'a>, Key<'a>, u16, &'a [u8])) -> Result<(), ImageError> {
    let h = headers(f)?;
    let (rva, size) = dir(f, &h, 2);
    if rva == 0 || size == 0 {
        return Ok(());
    }
    let Some(base) = file_range(f, &h, rva, size) else { return Ok(()) };
    let tree = &f[base..base + size as usize];
    let mut budget = 1 << 16;
    let key = |e: usize| -> Option<Key<'a>> {
        let k = rd32(tree, e + ENTRY_NAME)?;
        if k & 0x8000_0000 == 0 {
            return Some(Key::Id(k as u16));
        }
        let o = (k & 0x7FFF_FFFF) as usize;
        let n = rd16(tree, o + STRING_LENGTH)? as usize;
        Some(Key::Name(tree.get(o + STRING_UNITS..o + STRING_UNITS + 2 * n)?))
    };
    let entries = |d: usize| -> Option<(usize, usize)> {
        let n = rd16(tree, d + NAMED_ENTRIES)? as usize + rd16(tree, d + ID_ENTRIES)? as usize;
        tree.get(d..d + DIRECTORY + ENTRY * n)?;
        Some((d + DIRECTORY, n))
    };
    let sub = |e: usize| -> Option<usize> {
        let v = rd32(tree, e + ENTRY_OFFSET_TO_DATA)?;
        (v & 0x8000_0000 != 0).then_some((v & 0x7FFF_FFFF) as usize)
    };
    let Some((e0, n0)) = entries(0) else { return Ok(()) };
    for i in 0..n0 {
        let e = e0 + ENTRY * i;
        let (Some(ty), Some(d1)) = (key(e), sub(e)) else { continue };
        let Some((e1, n1)) = entries(d1) else { continue };
        for j in 0..n1 {
            let e = e1 + ENTRY * j;
            let (Some(name), Some(d2)) = (key(e), sub(e)) else { continue };
            let Some((e2, n2)) = entries(d2) else { continue };
            for k in 0..n2 {
                budget -= 1;
                if budget == 0 {
                    return Ok(());
                }
                let e = e2 + ENTRY * k;
                let Some(v) = rd32(tree, e + ENTRY_OFFSET_TO_DATA) else { continue };
                if v & 0x8000_0000 != 0 {
                    continue;
                }
                let (Some(lang), Some(drva), Some(dsize)) = (
                    rd32(tree, e + ENTRY_NAME),
                    rd32(tree, v as usize + DATA_OFFSET_TO_DATA),
                    rd32(tree, v as usize + DATA_SIZE),
                ) else {
                    continue;
                };
                if let Some(o) = file_range(f, &h, drva, dsize) {
                    visit(ty, name, lang as u16, &f[o..o + dsize as usize]);
                }
            }
        }
    }
    Ok(())
}

/// The file offset of `n` bytes at `rva`, inside one section's raw data
/// and inside the file.
fn file_range(f: &[u8], h: &Headers, rva: u32, n: u32) -> Option<usize> {
    for i in 0..h.nsec {
        let s = section(f, h, i)?;
        let off = rva.checked_sub(s.va)?;
        if rva >= s.va && off < s.span().max(s.raw_size) && off.checked_add(n)? <= s.raw_size {
            let o = s.raw.checked_add(off)? as usize;
            return (o.checked_add(n as usize)? <= f.len()).then_some(o);
        }
    }
    None
}

/// The rebuilt image's layout (r2 `add`, `mid-big`, `norsrc`, `cert`):
/// `.rsrc` stays where it is, its raw size the tree's rounded up to the
/// file alignment; the sections after it move by its change in raw and
/// virtual size; an image without one gets a new section after the last.
/// Anything after the last section (a certificate table) is dropped.
#[derive(Clone, Copy, Debug)]
pub struct Plan {
    h: Headers,
    /// The `.rsrc` section's index; `nsec` when it is new.
    index: usize,
    /// Its new RVA, raw offset, VirtualSize and raw size.
    pub rva: u32,
    pub raw: u32,
    vsize: u32,
    raw_size: u32,
    /// The old section's raw size and virtual span (0 when new).
    old_raw_size: u32,
    old_span: u32,
    old_rva: u32,
    old_raw: u32,
    len: usize,
}

impl Plan {
    /// The rebuilt file's length.
    pub fn out_len(&self) -> usize {
        self.len
    }

    fn moved_raw(&self, s: &Section) -> u32 {
        if self.index < self.h.nsec && s.raw_size != 0 && s.raw > self.old_raw {
            s.raw.wrapping_add(self.raw_size).wrapping_sub(self.old_raw_size)
        } else {
            s.raw
        }
    }

    fn delta_va(&self) -> u32 {
        (align(self.vsize as usize, self.h.section_align) as u32)
            .wrapping_sub(align(self.old_span as usize, self.h.section_align) as u32)
    }

    fn moved_va(&self, va: u32) -> u32 {
        if self.index < self.h.nsec && va > self.old_rva { va.wrapping_add(self.delta_va()) } else { va }
    }
}

fn pow2(v: usize) -> bool {
    v != 0 && v & (v - 1) == 0
}

/// Lay out the image of `view` with a tree of `tree_len` bytes.
pub fn plan(view: &[u8], tree_len: usize) -> Result<Plan, ImageError> {
    let h = headers(view)?;
    let lay = ImageError::Layout;
    if !pow2(h.file_align) || !pow2(h.section_align) || h.nsec > 96 || tree_len > 0x4000_0000 {
        return Err(lay);
    }
    let (res_rva, _) = dir(view, &h, 2);
    let mut index = h.nsec;
    for i in 0..h.nsec {
        let s = section(view, &h, i).ok_or(lay)?;
        let name = h.sections + SECTION * i + SECTION_NAME;
        let named = view.get(name..name + RSRC.len()) == Some(RSRC);
        if (res_rva != 0 && s.va == res_rva) || (res_rva == 0 && named) {
            index = i;
            break;
        }
    }
    let vsize = tree_len as u32;
    let raw_size = align(tree_len, h.file_align) as u32;
    let mut p = Plan {
        h,
        index,
        rva: 0,
        raw: 0,
        vsize,
        raw_size,
        old_raw_size: 0,
        old_span: 0,
        old_rva: 0,
        old_raw: 0,
        len: 0,
    };
    if index < h.nsec {
        let s = section(view, &h, index).ok_or(lay)?;
        if (s.raw as usize) < h.size_of_headers {
            return Err(lay);
        }
        (p.rva, p.raw, p.old_raw_size, p.old_span, p.old_rva, p.old_raw) =
            (s.va, s.raw, s.raw_size, s.span(), s.va, s.raw);
    } else {
        // A new section header after the others, inside the headers.
        let end = h.sections + SECTION * (h.nsec + 1);
        let mut first_raw = h.size_of_headers;
        let (mut va_end, mut raw_end) = (h.size_of_headers as u64, h.size_of_headers as u64);
        for i in 0..h.nsec {
            let s = section(view, &h, i).ok_or(lay)?;
            if s.raw_size != 0 {
                first_raw = first_raw.min(s.raw as usize);
            }
            va_end = va_end.max(s.va as u64 + s.span() as u64);
            raw_end = raw_end.max(s.raw as u64 + s.raw_size as u64);
        }
        if end > first_raw || end > h.size_of_headers {
            return Err(lay);
        }
        p.rva = u32::try_from(align(va_end as usize, h.section_align)).map_err(|_| lay)?;
        p.raw = u32::try_from(align(raw_end as usize, h.file_align)).map_err(|_| lay)?;
    }
    let mut len = (h.size_of_headers as u64).max(p.raw as u64 + raw_size as u64);
    for i in 0..h.nsec {
        if i == index {
            continue;
        }
        let s = section(view, &h, i).ok_or(lay)?;
        if s.raw_size != 0 {
            len = len.max(p.moved_raw(&s) as u64 + s.raw_size as u64);
        }
    }
    // The headers' own structures, even where SizeOfHeaders is smaller.
    let new_slot = (index == h.nsec) as usize;
    let header_end = (h.sections + SECTION * (h.nsec + new_slot))
        .max(h.dirs + DATA_DIRECTORY * h.ndirs)
        .max(h.opt + THROUGH_CHECK_SUM);
    len = len.max(header_end as u64);
    if len > 0x7FFF_FFFF {
        return Err(lay);
    }
    p.len = len as usize;
    Ok(p)
}

/// Write the rebuilt image into `out` (zeroed, [`Plan::out_len`] bytes)
/// but for the tree, which the caller writes at `out[plan.raw..]` with
/// [`write_tree`] and RVA `plan.rva`. `CheckSum` is left as it was, so a
/// valid one no longer is (r2 `checksum`), and the security directory
/// keeps its offset and size while the certificate table is dropped (r2
/// `cert`, D667 item 5): the result is never a signed file.
pub fn write_image(view: &[u8], p: &Plan, out: &mut [u8]) -> Result<(), ImageError> {
    let h = &p.h;
    let lay = ImageError::Layout;
    let copy = |out: &mut [u8], to: usize, from: usize, n: usize| {
        let avail = view.len().saturating_sub(from).min(n);
        if avail > 0 && to + avail <= out.len() {
            out[to..to + avail].copy_from_slice(&view[from..from + avail]);
        }
    };
    copy(out, 0, 0, h.size_of_headers.min(out.len()));
    let mut init_delta = p.raw_size.wrapping_sub(p.old_raw_size);
    let mut image_end = align(h.size_of_headers, h.section_align) as u64;
    for i in 0..h.nsec {
        let s = section(view, h, i).ok_or(lay)?;
        let at = h.sections + SECTION * i;
        if i == p.index {
            if s.chars & 0x40 == 0 {
                init_delta = 0;
            }
            wr32(out, at + SECTION_VIRTUAL_SIZE, p.vsize);
            wr32(out, at + SECTION_SIZE_OF_RAW_DATA, p.raw_size);
            continue;
        }
        let (raw, va) = (p.moved_raw(&s), p.moved_va(s.va));
        if s.raw_size != 0 {
            copy(out, raw as usize, s.raw as usize, s.raw_size as usize);
        }
        wr32(out, at + SECTION_VIRTUAL_ADDRESS, va);
        wr32(out, at + SECTION_POINTER_TO_RAW_DATA, raw);
        image_end = image_end.max(va as u64 + s.span() as u64);
    }
    if p.index == h.nsec {
        let at = h.sections + SECTION * h.nsec;
        let slot = out.get_mut(at..at + SECTION).ok_or(lay)?;
        slot.fill(0);
        slot[..5].copy_from_slice(b".rsrc");
        wr32(out, at + SECTION_VIRTUAL_SIZE, p.vsize);
        wr32(out, at + SECTION_VIRTUAL_ADDRESS, p.rva);
        wr32(out, at + SECTION_SIZE_OF_RAW_DATA, p.raw_size);
        wr32(out, at + SECTION_POINTER_TO_RAW_DATA, p.raw);
        wr32(out, at + SECTION_CHARACTERISTICS, 0x4000_0040);
        wr16(out, h.nt + NUMBER_OF_SECTIONS, (h.nsec + 1) as u16);
    }
    image_end = image_end.max(p.rva as u64 + p.vsize as u64);
    // Data directories: the resources at the new tree; any other RVA in a
    // section that moved follows it; the security directory (a file
    // offset) is kept.
    for i in 0..h.ndirs {
        let (rva, size) = dir(view, h, i);
        let at = h.dirs + DATA_DIRECTORY * i;
        if i == 2 {
            wr32(out, at + DIRECTORY_VIRTUAL_ADDRESS, p.rva);
            wr32(out, at + DIRECTORY_SIZE, p.vsize);
        } else if i != 4 && rva != 0 && size != 0 {
            wr32(out, at + DIRECTORY_VIRTUAL_ADDRESS, p.moved_va(rva));
        }
    }
    let init = ImageHeaders::new(view, h.nt as u64).size_of_initialized_data().map_err(|_| lay)?;
    wr32(out, h.opt + SIZE_OF_INITIALIZED_DATA, init.wrapping_add(init_delta));
    let size_of_image = u32::try_from(align(image_end as usize, h.section_align)).map_err(|_| lay)?;
    wr32(out, h.opt + SIZE_OF_IMAGE, size_of_image);
    Ok(())
}

#[cfg(test)]
mod tests;
