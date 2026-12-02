//! The resource-update writer (M9 Task 41 slice 4, D666 item 4, D667 item
//! 5, D668 item 1): the in-memory table of `BeginUpdateResource`'s handle,
//! the resource tree `EndUpdateResource` writes, and the rebuilt image
//! around it, all as native run r2 of `m9_resupdate_probe` shows them.
//! Shared verbatim with kernel32 by `#[path]` (as `resource_file.rs` is
//! with kernelbase): no allocation, std, guest pointers or unsafe; every
//! offset is a checked slice. The caller owns the buffers: it sizes them
//! with [`tree_len`] and [`Plan::out_len`], then fills them.
//!
//! The table is a byte buffer of records, appended to and never moved:
//! `live u8, lang u16, type key, name key, size u32, data`, a key being
//! `0xFFFF, id u16` or `units u16, UTF-16LE units`. Replacing or deleting
//! a resource clears the live byte of the old record.

use core::cmp::Ordering;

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
            Key::Name(s) => 2 + (s.len() & !1),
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

/// The live records' offsets, sorted in table order, into `order`: 4
/// little-endian bytes each, [`live_count`] of them (a byte buffer, so
/// the guest's heap block needs no reinterpretation). A heap sort: no
/// allocation, no recursion.
pub fn sort(t: &[u8], order: &mut [u8]) {
    let n = order.len() / 4;
    let mut i = 0;
    for (at, r) in records(t) {
        if r.live && i < n {
            order[4 * i..4 * i + 4].copy_from_slice(&(at as u32).to_le_bytes());
            i += 1;
        }
    }
    let get = |o: &[u8], k: usize| u32::from_le_bytes([o[4 * k], o[4 * k + 1], o[4 * k + 2], o[4 * k + 3]]);
    let less = |o: &[u8], a: usize, b: usize| -> bool {
        match (record_at(t, get(o, a) as usize), record_at(t, get(o, b) as usize)) {
            (Some((x, _)), Some((y, _))) => x.order(&y) == Ordering::Less,
            _ => false,
        }
    };
    let swap = |o: &mut [u8], a: usize, b: usize| {
        for j in 0..4 {
            o.swap(4 * a + j, 4 * b + j);
        }
    };
    let sift = |o: &mut [u8], mut root: usize, end: usize| loop {
        let mut child = 2 * root + 1;
        if child >= end {
            break;
        }
        if child + 1 < end && less(o, child, child + 1) {
            child += 1;
        }
        if !less(o, root, child) {
            break;
        }
        swap(o, root, child);
        root = child;
    };
    for start in (0..i / 2).rev() {
        sift(order, start, i);
    }
    for end in (1..i).rev() {
        swap(order, 0, end);
        sift(order, 0, end);
    }
}

fn offsets(order: &[u8]) -> impl Iterator<Item = usize> + '_ {
    order.as_chunks::<4>().0.iter().map(|c| u32::from_le_bytes(*c) as usize)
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

fn shape(t: &[u8], order: &[u8]) -> Option<Shape> {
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
        16 * (1 + self.types + self.names) + 8 * (self.types + self.names + self.leaves)
    }
    fn data_start(&self) -> usize {
        align(self.dir_bytes() + 16 * self.leaves + self.strings, 4)
    }
}

/// The length of the tree of the sorted live records `order` (the
/// section's VirtualSize and the resource directory's size: every table,
/// then the data entries, the names and the data, each data item and the
/// end aligned to 4, as r2's offsets show). `None` past 2 GiB.
pub fn tree_len(t: &[u8], order: &[u8]) -> Option<usize> {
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
pub fn write_tree(t: &[u8], order: &[u8], rva: u32, out: &mut [u8]) -> Option<()> {
    let s = shape(t, order)?;
    // A directory counts its entries in 16 bits.
    if s.types > 0xFFFF {
        return None;
    }
    let mut type_dir = 16 + 8 * s.types;
    let mut name_dir = 16 * (1 + s.types) + 8 * (s.types + s.names);
    let mut entry = s.dir_bytes();
    let first_name_string = s.dir_bytes() + 16 * s.leaves;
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
    let mut root_entry = 16;
    let (mut named_types, mut cur_type, mut cur_name) = (0u16, 0usize, 0usize);
    let (mut type_entry, mut name_entry) = (0usize, 0usize);
    let mut prev: Option<Record<'_>> = None;
    let put_string = |out: &mut [u8], at: usize, k: &Key<'_>| {
        if let Key::Name(b) = k {
            let b = &b[..b.len() & !1];
            wr16(out, at, (b.len() / 2) as u16);
            out[at + 2..at + 2 + b.len()].copy_from_slice(b);
        }
    };
    for at in offsets(order) {
        let (r, _) = record_at(t, at)?;
        let new_type = prev.is_none_or(|p| p.ty != r.ty);
        let new_name = new_type || prev.is_some_and(|p| p.name != r.name);
        if new_type {
            cur_type = type_dir;
            type_entry = cur_type + 16;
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
            wr32(out, root_entry, key);
            wr32(out, root_entry + 4, 0x8000_0000 | cur_type as u32);
            root_entry += 8;
            type_dir += 16;
        }
        if new_name {
            cur_name = name_dir;
            name_entry = cur_name + 16;
            let key = match r.name {
                Key::Id(id) => id as u32,
                Key::Name(_) => {
                    let named = rd16(out, cur_type + 12)?.checked_add(1)?;
                    wr16(out, cur_type + 12, named);
                    put_string(out, name_string, &r.name);
                    let k = 0x8000_0000 | name_string as u32;
                    name_string += r.name.string_len();
                    k
                }
            };
            if matches!(r.name, Key::Id(_)) {
                let ids = rd16(out, cur_type + 14)?.checked_add(1)?;
                wr16(out, cur_type + 14, ids);
            }
            wr32(out, type_entry, key);
            wr32(out, type_entry + 4, 0x8000_0000 | cur_name as u32);
            type_entry += 8;
            type_dir += 8;
            name_dir += 16;
        }
        let ids = rd16(out, cur_name + 14)?.checked_add(1)?;
        wr16(out, cur_name + 14, ids);
        wr32(out, name_entry, r.lang as u32);
        wr32(out, name_entry + 4, entry as u32);
        name_entry += 8;
        name_dir += 8;
        wr32(out, entry, rva.checked_add(data as u32)?);
        wr32(out, entry + 4, r.data.len() as u32);
        wr32(out, entry + 8, 1252);
        entry += 16;
        out[data..data + r.data.len()].copy_from_slice(r.data);
        data += align(r.data.len(), 4);
        prev = Some(r);
    }
    wr16(out, 12, named_types);
    wr16(out, 14, (s.types - named_types as usize) as u16);
    Some(())
}

// ------------------------------------------------------------ the image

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
    let bad = ImageError::NotPe;
    if rd16(f, 0) != Some(0x5A4D) {
        return Err(bad);
    }
    let nt = rd32(f, 0x3C).ok_or(bad)? as usize;
    if nt > 0x1000_0000 || rd32(f, nt) != Some(0x4550) {
        return Err(bad);
    }
    let nsec = rd16(f, nt + 6).ok_or(bad)? as usize;
    let opt = nt + 24;
    let optsize = rd16(f, nt + 20).ok_or(bad)? as usize;
    let (dirs, count_at) = match rd16(f, opt).ok_or(bad)? {
        0x10B => (opt + 96, opt + 92),
        0x20B => (opt + 112, opt + 108),
        _ => return Err(bad),
    };
    Ok(Headers {
        opt,
        nsec,
        sections: opt + optsize,
        dirs,
        ndirs: (rd32(f, count_at).ok_or(bad)? as usize).min(16),
        file_align: rd32(f, opt + 36).ok_or(bad)? as usize,
        section_align: rd32(f, opt + 32).ok_or(bad)? as usize,
        size_of_headers: rd32(f, opt + 60).ok_or(bad)? as usize,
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
    let s = h.sections + 40 * i;
    Some(Section {
        vsize: rd32(f, s + 8)?,
        va: rd32(f, s + 12)?,
        raw_size: rd32(f, s + 16)?,
        raw: rd32(f, s + 20)?,
        chars: rd32(f, s + 36)?,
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
    (rd32(f, h.dirs + 8 * i).unwrap_or(0), rd32(f, h.dirs + 8 * i + 4).unwrap_or(0))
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
        let k = rd32(tree, e)?;
        if k & 0x8000_0000 == 0 {
            return Some(Key::Id(k as u16));
        }
        let o = (k & 0x7FFF_FFFF) as usize;
        let n = rd16(tree, o)? as usize;
        Some(Key::Name(tree.get(o + 2..o + 2 + 2 * n)?))
    };
    let entries = |d: usize| -> Option<(usize, usize)> {
        let n = rd16(tree, d + 12)? as usize + rd16(tree, d + 14)? as usize;
        tree.get(d..d + 16 + 8 * n)?;
        Some((d + 16, n))
    };
    let sub = |e: usize| -> Option<usize> {
        let v = rd32(tree, e + 4)?;
        (v & 0x8000_0000 != 0).then_some((v & 0x7FFF_FFFF) as usize)
    };
    let Some((e0, n0)) = entries(0) else { return Ok(()) };
    for i in 0..n0 {
        let e = e0 + 8 * i;
        let (Some(ty), Some(d1)) = (key(e), sub(e)) else { continue };
        let Some((e1, n1)) = entries(d1) else { continue };
        for j in 0..n1 {
            let e = e1 + 8 * j;
            let (Some(name), Some(d2)) = (key(e), sub(e)) else { continue };
            let Some((e2, n2)) = entries(d2) else { continue };
            for k in 0..n2 {
                budget -= 1;
                if budget == 0 {
                    return Ok(());
                }
                let e = e2 + 8 * k;
                let Some(v) = rd32(tree, e + 4) else { continue };
                if v & 0x8000_0000 != 0 {
                    continue;
                }
                let (Some(lang), Some(drva), Some(dsize)) =
                    (rd32(tree, e), rd32(tree, v as usize), rd32(tree, v as usize + 4))
                else {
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
        let named = view.get(h.sections + 40 * i..h.sections + 40 * i + 8) == Some(b".rsrc\0\0\0");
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
        let end = h.sections + 40 * (h.nsec + 1);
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
    let header_end = (h.sections + 40 * (h.nsec + new_slot)).max(h.dirs + 8 * h.ndirs).max(h.opt + 68);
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
        let at = h.sections + 40 * i;
        if i == p.index {
            if s.chars & 0x40 == 0 {
                init_delta = 0;
            }
            wr32(out, at + 8, p.vsize);
            wr32(out, at + 16, p.raw_size);
            continue;
        }
        let (raw, va) = (p.moved_raw(&s), p.moved_va(s.va));
        if s.raw_size != 0 {
            copy(out, raw as usize, s.raw as usize, s.raw_size as usize);
        }
        wr32(out, at + 12, va);
        wr32(out, at + 20, raw);
        image_end = image_end.max(va as u64 + s.span() as u64);
    }
    if p.index == h.nsec {
        let at = h.sections + 40 * h.nsec;
        let slot = out.get_mut(at..at + 40).ok_or(lay)?;
        slot.fill(0);
        slot[..5].copy_from_slice(b".rsrc");
        wr32(out, at + 8, p.vsize);
        wr32(out, at + 12, p.rva);
        wr32(out, at + 16, p.raw_size);
        wr32(out, at + 20, p.raw);
        wr32(out, at + 36, 0x4000_0040);
        let nt = h.opt - 24;
        wr16(out, nt + 6, (h.nsec + 1) as u16);
    }
    image_end = image_end.max(p.rva as u64 + p.vsize as u64);
    // Data directories: the resources at the new tree; any other RVA in a
    // section that moved follows it; the security directory (a file
    // offset) is kept.
    for i in 0..h.ndirs {
        let (rva, size) = dir(view, h, i);
        let at = h.dirs + 8 * i;
        if i == 2 {
            wr32(out, at, p.rva);
            wr32(out, at + 4, p.vsize);
        } else if i != 4 && rva != 0 && size != 0 {
            wr32(out, at, p.moved_va(rva));
        }
    }
    let init = rd32(view, h.opt + 8).ok_or(lay)?;
    wr32(out, h.opt + 8, init.wrapping_add(init_delta));
    let size_of_image = u32::try_from(align(image_end as usize, h.section_align)).map_err(|_| lay)?;
    wr32(out, h.opt + 56, size_of_image);
    Ok(())
}

#[cfg(test)]
mod tests;
