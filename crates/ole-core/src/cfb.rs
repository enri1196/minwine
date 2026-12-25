//! A compound file ([MS-CFB], version 3 and 4), read and changed in place.
//!
//! The allocation tables and the directory are in memory while the file is
//! open; [`File::flush`] writes what changed of them. Stream data goes to
//! the byte array at once. The tables are checked when they are read: every
//! link must be inside the table it indexes, a chain may not be longer than
//! its table, and the directory's trees may reach each entry once, so a
//! malformed file is `STG_E_DOCFILECORRUPT` and never a loop.

use alloc::vec::Vec;

use com::hr;
use nt_types::abi::Plain;

use crate::names::Name;
use crate::{Alloc, Bytes, Result, copied, extend, push, zeroed};

/// `{D0CF11E0-A1B1-1AE1-...}`'s eight bytes at the start of every file.
pub const SIGNATURE: [u8; 8] = [0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];
/// The signature of the format before it (`STG_E_OLDFORMAT`).
const OLD_SIGNATURE: [u8; 8] = [0x0E, 0x11, 0xFC, 0x0D, 0xD0, 0xCF, 0x11, 0xE0];

const FREE: u32 = 0xFFFF_FFFF;
const END: u32 = 0xFFFF_FFFE;
const FAT: u32 = 0xFFFF_FFFD;
const DIFAT: u32 = 0xFFFF_FFFC;
/// The highest regular sector number.
const MAX_SECTOR: u32 = 0xFFFF_FFFA;
/// "No entry" in the directory's links.
const NONE: u32 = 0xFFFF_FFFF;

const HEADER: usize = 512;
/// The table sectors the header itself lists.
const HEADER_DIFAT: usize = 109;
const ENTRY: usize = 128;
const MINI_SHIFT: u32 = 6;
/// The header's mark of little-endian numbers.
const BYTE_ORDER: u16 = 0xFFFE;
/// Streams shorter than this are in the mini stream.
const CUTOFF: u64 = 4096;
/// The byte whose sector stays unused (LockFile's range, [MS-CFB] 2.9).
const RANGE_LOCK: u64 = 0x7FFF_FF00;

nt_types::abi_struct! {
    #[layout(size = 512, no_padding, plain)]
    /// The header ([MS-CFB] 2.2).
    #[repr(C, packed)]
    #[derive(Clone, Copy)]
    struct Header {
        signature: [u8; 8] = 0,
        clsid: [u8; 16] = 8,
        minor: u16 = 24,
        major: u16 = 26,
        byte_order: u16 = 28,
        shift: u16 = 30,
        mini_shift: u16 = 32,
        reserved: [u16; 3] = 34,
        dir_count: u32 = 40,
        fat_count: u32 = 44,
        dir_start: u32 = 48,
        /// The transaction signature number.
        saves: u32 = 52,
        cutoff: u32 = 56,
        mini_start: u32 = 60,
        mini_count: u32 = 64,
        difat_start: u32 = 68,
        difat_count: u32 = 72,
        difat: [u32; 109] = 76,
    }
}

nt_types::abi_struct! {
    #[layout(size = 128, no_padding, plain)]
    /// A directory entry ([MS-CFB] 2.6.1).
    #[repr(C, packed)]
    #[derive(Clone, Copy)]
    struct RawEntry {
        name: [u16; 32] = 0,
        /// The name's bytes, its NUL included.
        name_size: u16 = 64,
        kind: u8 = 66,
        black: u8 = 67,
        left: u32 = 68,
        right: u32 = 72,
        child: u32 = 76,
        clsid: [u8; 16] = 80,
        state: u32 = 96,
        ctime: u64 = 100,
        mtime: u64 = 108,
        start: u32 = 116,
        size: u64 = 120,
    }
}

/// [`RawEntry`]'s kinds.
const RAW_UNUSED: u8 = 0;
const RAW_STORAGE: u8 = 1;
const RAW_STREAM: u8 = 2;
const RAW_ROOT: u8 = 5;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Storage,
    Stream,
}

/// What a storage or stream is, besides its contents.
#[derive(Clone, Copy, Debug)]
pub struct Meta {
    pub name: Name,
    pub kind: Kind,
    pub clsid: [u8; 16],
    pub state: u32,
    /// FILETIMEs; zero for a stream.
    pub ctime: u64,
    pub mtime: u64,
}

impl Meta {
    pub fn new(name: Name, kind: Kind, now: u64) -> Meta {
        let t = if kind == Kind::Storage { now } else { 0 };
        Meta { name, kind, clsid: [0; 16], state: 0, ctime: t, mtime: t }
    }
}

#[derive(Debug)]
struct Entry<A: Alloc> {
    used: bool,
    meta: Meta,
    start: u32,
    size: u64,
    left: u32,
    right: u32,
    child: u32,
    black: bool,
    /// A storage's elements, in the order of their names.
    children: Vec<u32, A>,
    /// Whether `children` changed since the links were made from it.
    tree_changed: bool,
    /// The stream's sectors (or mini sectors), once they were followed.
    chain: Option<Vec<u32, A>>,
}

/// A table of 32-bit links and the sectors it is stored in.
#[derive(Debug)]
struct Table<A: Alloc> {
    links: Vec<u32, A>,
    sectors: Vec<u32, A>,
    dirty: Vec<bool, A>,
    /// No free link is below this one.
    hint: usize,
}

impl<A: Alloc> Table<A> {
    fn new(a: &A) -> Self {
        Table { links: Vec::new_in(a.clone()), sectors: Vec::new_in(a.clone()), dirty: Vec::new_in(a.clone()), hint: 0 }
    }

    /// The first free link, from the hint on.
    fn find_free(&mut self) -> Option<u32> {
        let at = self.links.iter().skip(self.hint).position(|&l| l == FREE)? + self.hint;
        self.hint = at;
        Some(at as u32)
    }

    fn set(&mut self, i: u32, v: u32, per_sector: usize) {
        let i = i as usize;
        self.links[i] = v;
        if v == FREE {
            self.hint = self.hint.min(i);
        }
        if let Some(d) = self.dirty.get_mut(i / per_sector) {
            *d = true;
        }
    }

    /// The links from `start` to the end mark.
    fn chain(&self, a: &A, start: u32) -> Result<Vec<u32, A>> {
        let mut v = Vec::new_in(a.clone());
        let mut at = start;
        while at != END {
            // As many links as the table has: past that, a loop.
            if v.len() >= self.links.len() {
                return Err(hr::STG_E_DOCFILECORRUPT);
            }
            let next = *self.links.get(at as usize).ok_or(hr::STG_E_DOCFILECORRUPT)?;
            if next == FREE || next == FAT || next == DIFAT {
                return Err(hr::STG_E_DOCFILECORRUPT);
            }
            push(&mut v, at)?;
            at = next;
        }
        Ok(v)
    }
}

/// An open compound file over `b`.
#[derive(Debug)]
pub struct File<B, A: Alloc> {
    b: B,
    a: A,
    major: u16,
    /// The sector size is `1 << shift`.
    shift: u32,
    fat: Table<A>,
    /// The sectors of the table of `fat.sectors` past the header's 109.
    difat: Vec<u32, A>,
    mini: Table<A>,
    dir: Vec<Entry<A>, A>,
    dir_sectors: Vec<u32, A>,
    dir_dirty: Vec<bool, A>,
    /// The bytes `b` holds.
    extent: u64,
    /// Counts the saves, in the header (what `STGC_ONLYIFCURRENT` compares).
    saves: u32,
    dirty: bool,
}

/// The 32-bit links of a sector.
fn links(sector: &[u8]) -> impl Iterator<Item = u32> {
    sector.as_chunks().0.iter().map(|c| u32::from_le_bytes(*c))
}

/// Whether the first bytes of an array are a compound file's.
pub fn is_compound(first: &[u8]) -> bool {
    first.starts_with(&SIGNATURE)
}

/// The count of saves in the header `h`, for `STGC_ONLYIFCURRENT`.
pub fn saves_of(h: &[u8]) -> Option<u32> {
    Header::read_from(h).filter(|h| h.signature == SIGNATURE).map(|h| h.saves)
}

impl<B: Bytes, A: Alloc> File<B, A> {
    /// A new file in `b`, whose old contents go; `big` for 4096-byte
    /// sectors (version 4).
    pub fn create(mut b: B, a: A, big: bool, now: u64) -> Result<Self> {
        b.set_size(0)?;
        let mut f = Self::empty(b, a, if big { 4 } else { 3 });
        f.new_entry(Meta { ctime: 0, ..Meta::new(Name::ascii("Root Entry"), Kind::Storage, now) })?;
        f.flush()?;
        Ok(f)
    }

    fn empty(b: B, a: A, major: u16) -> Self {
        File {
            major,
            shift: if major == 4 { 12 } else { 9 },
            fat: Table::new(&a),
            difat: Vec::new_in(a.clone()),
            mini: Table::new(&a),
            dir: Vec::new_in(a.clone()),
            dir_sectors: Vec::new_in(a.clone()),
            dir_dirty: Vec::new_in(a.clone()),
            extent: 0,
            saves: 0,
            dirty: true,
            a,
            b,
        }
    }

    /// The file in `b`. What is not a compound file at all is
    /// `STG_E_FILEALREADYEXISTS`, as Windows' open functions answer.
    pub fn open(mut b: B, a: A) -> Result<Self> {
        let extent = b.size()?;
        let mut h = [0u8; HEADER];
        let n = b.read_at(0, &mut h)?;
        if n >= 8 && h.starts_with(&OLD_SIGNATURE) {
            return Err(hr::STG_E_OLDFORMAT);
        }
        if n < HEADER || !is_compound(&h) {
            return Err(hr::STG_E_FILEALREADYEXISTS);
        }
        let h = Header::read_from(&h).ok_or(hr::STG_E_INVALIDHEADER)?;
        let (major, shift) = (h.major, h.shift);
        if major > 4 {
            return Err(hr::STG_E_OLDDLL);
        }
        let known = matches!((major, shift), (3, 9) | (4, 12));
        let sizes = u32::from(h.mini_shift) == MINI_SHIFT && u64::from(h.cutoff) == CUTOFF;
        if !known || h.byte_order != BYTE_ORDER || !sizes {
            return Err(hr::STG_E_INVALIDHEADER);
        }
        let mut f = Self::empty(b, a, major);
        f.extent = extent;
        f.saves = h.saves;
        f.load_fat(&h)?;
        f.load_directory(h.dir_start)?;
        f.mini.sectors = f.fat.chain(&f.a, if h.mini_count == 0 { END } else { h.mini_start })?;
        f.mini.links = f.read_links(&f.mini.sectors.clone())?;
        extend(&mut f.mini.dirty, f.mini.sectors.len(), false)?;
        f.link_directory()?;
        f.dirty = false;
        Ok(f)
    }

    fn sector_size(&self) -> usize {
        1 << self.shift
    }

    fn links_per_sector(&self) -> usize {
        self.sector_size() / 4
    }

    fn entries_per_sector(&self) -> usize {
        self.sector_size() / ENTRY
    }

    /// Where sector `s` is in the byte array: the header takes one.
    fn sector_at(&self, s: u32) -> u64 {
        (u64::from(s) + 1) << self.shift
    }

    /// How many sectors the byte array has, a partial last one included.
    fn sector_count(&self) -> u64 {
        self.extent.div_ceil(self.sector_size() as u64).saturating_sub(1)
    }

    /// Read a whole sector; the part past the end is zero. A sector that
    /// begins past the end is not there.
    fn read_sector(&mut self, s: u32, buf: &mut [u8]) -> Result<()> {
        let at = self.sector_at(s);
        if at >= self.extent {
            return Err(hr::STG_E_DOCFILECORRUPT);
        }
        buf.fill(0);
        self.b.read_at(at, buf)?;
        Ok(())
    }

    /// The links in `sectors`.
    fn read_links(&mut self, sectors: &[u32]) -> Result<Vec<u32, A>> {
        let mut buf = zeroed(&self.a, self.sector_size())?;
        let mut v = Vec::new_in(self.a.clone());
        v.try_reserve(sectors.len() * self.links_per_sector()).map_err(|_| hr::STG_E_INSUFFICIENTMEMORY)?;
        for &s in sectors {
            self.read_sector(s, &mut buf)?;
            v.extend(links(&buf));
        }
        Ok(v)
    }

    fn load_fat(&mut self, h: &Header) -> Result<()> {
        let count = u64::from(h.fat_count);
        // Every sector of the table is a sector of the file.
        if count > self.sector_count() {
            return Err(hr::STG_E_DOCFILECORRUPT);
        }
        let count = count as usize;
        for s in { h.difat }.into_iter().take(count) {
            push(&mut self.fat.sectors, s)?;
        }
        let mut next = h.difat_start;
        let mut buf = zeroed(&self.a, self.sector_size())?;
        // The last link is the next such sector.
        let per = self.links_per_sector() - 1;
        while self.fat.sectors.len() < count {
            if self.difat.len() as u64 >= self.sector_count() || next > MAX_SECTOR {
                return Err(hr::STG_E_DOCFILECORRUPT);
            }
            push(&mut self.difat, next)?;
            self.read_sector(next, &mut buf)?;
            for (i, l) in links(&buf).enumerate() {
                if i == per {
                    next = l;
                } else if self.fat.sectors.len() < count {
                    push(&mut self.fat.sectors, l)?;
                }
            }
        }
        let sectors = copied(&self.a, &self.fat.sectors)?;
        self.fat.links = self.read_links(&sectors)?;
        extend(&mut self.fat.dirty, sectors.len(), false)
    }

    fn load_directory(&mut self, start: u32) -> Result<()> {
        self.dir_sectors = self.fat.chain(&self.a, start)?;
        extend(&mut self.dir_dirty, self.dir_sectors.len(), false)?;
        let sectors = copied(&self.a, &self.dir_sectors)?;
        let mut buf = zeroed(&self.a, self.sector_size())?;
        for s in sectors {
            self.read_sector(s, &mut buf)?;
            for raw in buf.as_chunks::<ENTRY>().0 {
                let e = self.parse_entry(&RawEntry::read_from(raw).ok_or(hr::STG_E_DOCFILECORRUPT)?)?;
                push(&mut self.dir, e)?;
            }
        }
        match self.dir.first() {
            Some(root) if root.used => Ok(()),
            _ => Err(hr::STG_E_DOCFILECORRUPT),
        }
    }

    fn parse_entry(&self, raw: &RawEntry) -> Result<Entry<A>> {
        let kind = match (raw.kind, self.dir.is_empty()) {
            (RAW_ROOT, true) | (RAW_STORAGE, false) => Some(Kind::Storage),
            (RAW_STREAM, false) => Some(Kind::Stream),
            (RAW_UNUSED, false) => None,
            _ => return Err(hr::STG_E_DOCFILECORRUPT),
        };
        let mut meta = Meta::new(Name::ascii(""), kind.unwrap_or(Kind::Stream), 0);
        if kind.is_some() {
            let bytes = usize::from(raw.name_size);
            if !(2..=64).contains(&bytes) || bytes % 2 != 0 {
                return Err(hr::STG_E_DOCFILECORRUPT);
            }
            let units = raw.name;
            meta.name = Name::raw(&units[..bytes / 2 - 1]).ok_or(hr::STG_E_DOCFILECORRUPT)?;
            meta.clsid = raw.clsid;
            meta.state = raw.state;
            meta.ctime = raw.ctime;
            meta.mtime = raw.mtime;
        }
        let mut size = raw.size;
        if self.major == 3 {
            // Version 3 leaves the high half undefined ([MS-CFB] 2.6.1).
            size &= 0xFFFF_FFFF;
        }
        Ok(Entry {
            used: kind.is_some(),
            meta,
            start: raw.start,
            size,
            left: raw.left,
            right: raw.right,
            child: raw.child,
            black: raw.black == 1,
            children: Vec::new_in(self.a.clone()),
            tree_changed: false,
            chain: None,
        })
    }

    /// Follow every storage's tree from the root: each entry is reached at
    /// most once. What none reaches is unused.
    fn link_directory(&mut self) -> Result<()> {
        let n = self.dir.len();
        let mut seen = Vec::new_in(self.a.clone());
        extend(&mut seen, n, false)?;
        seen[0] = true;
        let mut storages = Vec::new_in(self.a.clone());
        push(&mut storages, 0u32)?;
        let mut walk = Vec::new_in(self.a.clone());
        while let Some(s) = storages.pop() {
            let mut children: Vec<u32, A> = Vec::new_in(self.a.clone());
            push(&mut walk, self.dir[s as usize].child)?;
            while let Some(e) = walk.pop() {
                if e == NONE {
                    continue;
                }
                let i = e as usize;
                if i >= n || seen[i] || !self.dir[i].used {
                    return Err(hr::STG_E_DOCFILECORRUPT);
                }
                seen[i] = true;
                push(&mut children, e)?;
                push(&mut walk, self.dir[i].left)?;
                push(&mut walk, self.dir[i].right)?;
                if self.dir[i].meta.kind == Kind::Storage {
                    push(&mut storages, e)?;
                }
            }
            children.sort_unstable_by(|&a, &b| self.dir[a as usize].meta.name.cmp(&self.dir[b as usize].meta.name));
            self.dir[s as usize].children = children;
        }
        for (e, seen) in self.dir.iter_mut().zip(seen) {
            e.used = seen;
        }
        Ok(())
    }

    // -------------------------------------------------------- the directory

    /// The byte array, for what the storage itself does not cover.
    pub fn bytes(&mut self) -> &mut B {
        &mut self.b
    }

    /// How many saves the header counts.
    pub fn saves(&self) -> u32 {
        self.saves
    }

    pub fn meta(&self, id: u32) -> Meta {
        self.dir[id as usize].meta
    }

    pub fn size(&self, id: u32) -> u64 {
        self.dir[id as usize].size
    }

    /// The elements of storage `id`, in the order of their names.
    pub fn children(&self, id: u32) -> &[u32] {
        &self.dir[id as usize].children
    }

    fn touch(&mut self, id: u32) {
        let s = id as usize / self.entries_per_sector();
        self.dir_dirty[s] = true;
        self.dirty = true;
    }

    /// Change what `id` is; a new name takes its place among its siblings
    /// through [`File::resort`].
    pub fn set_meta(&mut self, id: u32, meta: Meta) {
        self.dir[id as usize].meta = meta;
        self.touch(id);
    }

    /// Put the elements of storage `id` in the order of their names again.
    pub fn resort(&mut self, id: u32) {
        let mut c = core::mem::replace(&mut self.dir[id as usize].children, Vec::new_in(self.a.clone()));
        c.sort_unstable_by(|&a, &b| self.dir[a as usize].meta.name.cmp(&self.dir[b as usize].meta.name));
        self.dir[id as usize].children = c;
        self.dir[id as usize].tree_changed = true;
        self.dirty = true;
    }

    /// A directory entry for `meta`, in no storage yet.
    fn new_entry(&mut self, meta: Meta) -> Result<u32> {
        let id = match self.dir.iter().position(|e| !e.used) {
            Some(i) => i,
            None => {
                let first = self.dir.len();
                let s = self.append(None)?;
                push(&mut self.dir_dirty, true)?;
                push(&mut self.dir_sectors, s)?;
                if let [.., prev, _] = self.dir_sectors[..] {
                    self.set_link(prev, s);
                }
                for _ in 0..self.entries_per_sector() {
                    let e = self.unused_entry();
                    push(&mut self.dir, e)?;
                }
                first
            }
        };
        let e = &mut self.dir[id];
        e.used = true;
        e.meta = meta;
        self.touch(id as u32);
        Ok(id as u32)
    }

    fn unused_entry(&self) -> Entry<A> {
        Entry {
            used: false,
            meta: Meta::new(Name::ascii(""), Kind::Stream, 0),
            start: END,
            size: 0,
            left: NONE,
            right: NONE,
            child: NONE,
            black: false,
            children: Vec::new_in(self.a.clone()),
            tree_changed: false,
            chain: None,
        }
    }

    /// A new, empty element of storage `parent`. The caller has checked
    /// that the name is free.
    pub fn add(&mut self, parent: u32, meta: Meta) -> Result<u32> {
        self.dir[parent as usize].children.try_reserve(1).map_err(|_| hr::STG_E_INSUFFICIENTMEMORY)?;
        let id = self.new_entry(meta)?;
        let names = |i: &u32| self.dir[*i as usize].meta.name.cmp(&meta.name);
        let at = self.dir[parent as usize].children.binary_search_by(names).unwrap_or_else(|at| at);
        let p = &mut self.dir[parent as usize];
        p.children.insert(at, id);
        p.tree_changed = true;
        Ok(id)
    }

    /// Remove element `id` of storage `parent`, and all below it.
    pub fn remove(&mut self, parent: u32, id: u32) -> Result<()> {
        self.dir[parent as usize].children.retain(|&c| c != id);
        self.dir[parent as usize].tree_changed = true;
        self.touch(parent);
        let mut gone = Vec::new_in(self.a.clone());
        push(&mut gone, id)?;
        while let Some(e) = gone.pop() {
            if self.dir[e as usize].meta.kind == Kind::Stream {
                self.set_size(e, 0)?;
            }
            for &c in &self.dir[e as usize].children {
                push(&mut gone, c)?;
            }
            self.dir[e as usize] = self.unused_entry();
            self.touch(e);
        }
        Ok(())
    }

    // -------------------------------------------------------- sectors

    fn set_link(&mut self, s: u32, v: u32) {
        let per = self.links_per_sector();
        self.fat.set(s, v, per);
        self.dirty = true;
    }

    /// A free sector, the last of a chain now; after `prev` if there is one.
    fn append(&mut self, prev: Option<u32>) -> Result<u32> {
        let s = match self.fat.find_free() {
            Some(s) => s,
            None => {
                self.grow_fat()?;
                self.fat.find_free().ok_or(hr::STG_E_MEDIUMFULL)?
            }
        };
        self.set_link(s, END);
        if let Some(p) = prev {
            self.set_link(p, s);
        }
        Ok(s)
    }

    /// One more sector of the allocation table, and the sectors that hold
    /// and list it, which are the first it describes.
    fn grow_fat(&mut self) -> Result<()> {
        let per = self.links_per_sector();
        let first = self.fat.links.len();
        let end = ((first + per) as u64 + 1) << self.shift;
        // A version 3 file ends before 2 GB ([MS-CFB] 2.6.1).
        if (self.major == 3 && end > 0x8000_0000) || (first + per) as u64 > u64::from(MAX_SECTOR) {
            return Err(hr::STG_E_MEDIUMFULL);
        }
        extend(&mut self.fat.links, per, FREE)?;
        push(&mut self.fat.dirty, true)?;
        push(&mut self.fat.sectors, first as u32)?;
        self.set_link(first as u32, FAT);
        let listed = HEADER_DIFAT + self.difat.len() * (per - 1);
        if self.fat.sectors.len() > listed {
            push(&mut self.difat, first as u32 + 1)?;
            self.set_link(first as u32 + 1, DIFAT);
        }
        let lock = (RANGE_LOCK >> self.shift) as usize - 1;
        if self.major == 4 && (first..first + per).contains(&lock) {
            self.set_link(lock as u32, END);
        }
        Ok(())
    }

    /// Give back the sectors of `chain` past the first `keep`.
    fn cut(&mut self, chain: &mut Vec<u32, A>, keep: usize, mini: bool) {
        let per = self.links_per_sector();
        for i in (keep..chain.len()).rev() {
            if mini { self.mini.set(chain[i], FREE, per) } else { self.set_link(chain[i], FREE) }
        }
        chain.truncate(keep);
        if let Some(&last) = chain.last() {
            if mini { self.mini.set(last, END, per) } else { self.set_link(last, END) }
        }
        self.dirty = true;
    }

    /// Make `chain` `want` sectors long; without room it stays as it was.
    fn fit(&mut self, chain: &mut Vec<u32, A>, want: usize, mini: bool) -> Result<()> {
        let had = chain.len();
        if want <= had {
            self.cut(chain, want, mini);
            return Ok(());
        }
        chain.try_reserve(want - had).map_err(|_| hr::STG_E_INSUFFICIENTMEMORY)?;
        while chain.len() < want {
            let prev = chain.last().copied();
            let next = if mini { self.append_mini(prev) } else { self.append(prev) };
            match next {
                Ok(s) => chain.push(s),
                Err(e) => {
                    self.cut(chain, had, mini);
                    return Err(e);
                }
            }
        }
        Ok(())
    }

    /// As [`File::append`], a mini sector: the mini stream (the root's) and
    /// its table grow as needed.
    fn append_mini(&mut self, prev: Option<u32>) -> Result<u32> {
        let per = self.links_per_sector();
        let s = match self.mini.find_free() {
            Some(s) => s,
            None => {
                let first = self.mini.links.len();
                self.mini.sectors.try_reserve(1).map_err(|_| hr::STG_E_INSUFFICIENTMEMORY)?;
                self.mini.dirty.try_reserve(1).map_err(|_| hr::STG_E_INSUFFICIENTMEMORY)?;
                extend(&mut self.mini.links, per, FREE)?;
                match self.append(self.mini.sectors.last().copied()) {
                    Ok(t) => self.mini.sectors.push(t),
                    Err(e) => {
                        self.mini.links.truncate(first);
                        return Err(e);
                    }
                }
                self.mini.dirty.push(true);
                first as u32
            }
        };
        let need = (u64::from(s) + 1) << MINI_SHIFT;
        if self.dir[0].size < need {
            let mut chain = self.take_chain(0)?;
            let r = self.fit(&mut chain, need.div_ceil(self.sector_size() as u64) as usize, false);
            self.put_chain(0, chain);
            r?;
            self.dir[0].size = need;
        }
        self.mini.set(s, END, per);
        if let Some(p) = prev {
            self.mini.set(p, s, per);
        }
        self.dirty = true;
        Ok(s)
    }

    /// Whether the data of `id` is in the mini stream.
    fn is_mini(&self, id: u32) -> bool {
        id != 0 && self.dir[id as usize].size < CUTOFF
    }

    /// The chain of `id`, followed on the first use; the entry has none
    /// until [`File::put_chain`].
    fn take_chain(&mut self, id: u32) -> Result<Vec<u32, A>> {
        if let Some(c) = self.dir[id as usize].chain.take() {
            return Ok(c);
        }
        let (start, size, mini) = (self.dir[id as usize].start, self.dir[id as usize].size, self.is_mini(id));
        if size == 0 {
            return Ok(Vec::new_in(self.a.clone()));
        }
        let (table, shift) = if mini { (&self.mini, MINI_SHIFT) } else { (&self.fat, self.shift) };
        let chain = table.chain(&self.a, start)?;
        if (chain.len() as u64) < size.div_ceil(1 << shift) {
            return Err(hr::STG_E_DOCFILECORRUPT);
        }
        Ok(chain)
    }

    fn put_chain(&mut self, id: u32, chain: Vec<u32, A>) {
        let first = chain.first().copied().unwrap_or(END);
        let e = &mut self.dir[id as usize];
        e.start = first;
        e.chain = Some(chain);
        self.touch(id);
    }

    // -------------------------------------------------------- stream data

    /// The longest run of `chain`'s bytes from `at` that are together: its
    /// place in what the chain divides, and its length, `max` at most.
    fn run(chain: &[u32], shift: u32, at: u64, max: u64) -> Option<(u64, u64)> {
        let i = usize::try_from(at >> shift).ok()?;
        let first = *chain.get(i)?;
        let within = at & ((1 << shift) - 1);
        let mut n = (1u64 << shift) - within;
        let mut k = 1;
        while n < max && chain.get(i + k).is_some_and(|&s| u64::from(s) == u64::from(first) + k as u64) {
            n += 1 << shift;
            k += 1;
        }
        Some(((u64::from(first) << shift) + within, n.min(max)))
    }

    /// Where the bytes of `chain` from `at` are in the byte array.
    fn place(&self, chain: &[u32], mini: Option<&[u32]>, at: u64, max: u64) -> Result<(u64, u64)> {
        let lost = hr::STG_E_DOCFILECORRUPT;
        let sector = 1u64 << self.shift;
        let Some(root) = mini else {
            let (p, n) = Self::run(chain, self.shift, at, max).ok_or(lost)?;
            return Ok((p + sector, n));
        };
        let (p, n) = Self::run(chain, MINI_SHIFT, at, max).ok_or(lost)?;
        let (p, n) = Self::run(root, self.shift, p, n).ok_or(lost)?;
        Ok((p + sector, n))
    }

    /// Run `f` with the chain of `id` and, for a short stream, the mini
    /// stream's.
    fn with_chain<R>(&mut self, id: u32, f: impl FnOnce(&mut Self, &[u32], Option<&[u32]>) -> Result<R>) -> Result<R> {
        let mini = self.is_mini(id);
        // Taken and put back without marking the entry changed.
        let chain = self.take_chain(id)?;
        let root = if mini && !chain.is_empty() {
            match self.take_chain(0) {
                Ok(r) => Some(r),
                Err(e) => {
                    self.dir[id as usize].chain = Some(chain);
                    return Err(e);
                }
            }
        } else {
            None
        };
        let r = f(self, &chain, root.as_deref());
        self.dir[id as usize].chain = Some(chain);
        if let Some(root) = root {
            self.dir[0].chain = Some(root);
        }
        r
    }

    /// Read stream `id` at `at`: how many bytes, up to its end.
    pub fn read(&mut self, id: u32, at: u64, buf: &mut [u8]) -> Result<usize> {
        let size = self.dir[id as usize].size;
        let want = size.saturating_sub(at).min(buf.len() as u64) as usize;
        if want == 0 {
            return Ok(0);
        }
        self.with_chain(id, |f, chain, root| {
            let mut done = 0;
            while done < want {
                let (p, n) = f.place(chain, root, at + done as u64, (want - done) as u64)?;
                let part = &mut buf[done..done + n as usize];
                // A file cut short reads as zeros.
                let got = f.b.read_at(p, part)?;
                part[got..].fill(0);
                done += n as usize;
            }
            Ok(want)
        })
    }

    /// Write `data` in stream `id` at `at`, which grows as needed; bytes it
    /// skips are zero.
    pub fn write(&mut self, id: u32, at: u64, data: &[u8]) -> Result<()> {
        if data.is_empty() {
            return Ok(());
        }
        let end = at.checked_add(data.len() as u64).ok_or(hr::STG_E_MEDIUMFULL)?;
        if at > self.dir[id as usize].size {
            self.set_size(id, at)?;
        }
        if end > self.dir[id as usize].size {
            self.resize(id, end)?;
        }
        self.dirty = true;
        self.with_chain(id, |f, chain, root| {
            let mut done = 0;
            while done < data.len() {
                let (p, n) = f.place(chain, root, at + done as u64, (data.len() - done) as u64)?;
                f.b.write_at(p, &data[done..done + n as usize])?;
                f.extent = f.extent.max(p + n);
                done += n as usize;
            }
            Ok(())
        })
    }

    /// `SetSize` of stream `id`; what it gains is zero.
    pub fn set_size(&mut self, id: u32, size: u64) -> Result<()> {
        let old = self.dir[id as usize].size;
        if size == old {
            return Ok(());
        }
        self.resize(id, size)?;
        if size < old {
            return Ok(());
        }
        self.with_chain(id, |f, chain, root| {
            let zeros = [0u8; 512];
            let mut at = old;
            while at < size {
                let (p, n) = f.place(chain, root, at, size - at)?;
                // Past the byte array's end there is nothing old.
                let mut q = p;
                while q < (p + n).min(f.extent) {
                    let k = (p + n).min(f.extent).min(q + 512) - q;
                    f.b.write_at(q, &zeros[..k as usize])?;
                    q += k;
                }
                at += n;
            }
            Ok(())
        })
    }

    /// Make room for `size` bytes in stream `id`, which moves between the
    /// mini stream and sectors of its own at 4096 bytes.
    fn resize(&mut self, id: u32, size: u64) -> Result<()> {
        if (self.major == 3 && size > 0x7FFF_FFFF) || size >> self.shift > u64::from(MAX_SECTOR) {
            return Err(hr::STG_E_MEDIUMFULL);
        }
        let old = self.dir[id as usize].size;
        let (was, will) = (old < CUTOFF, size < CUTOFF);
        let shift = if will { MINI_SHIFT } else { self.shift };
        let want = size.div_ceil(1 << shift) as usize;
        if old == 0 || was == will {
            let mut chain = self.take_chain(id)?;
            let r = self.fit(&mut chain, want, will);
            self.put_chain(id, chain);
            r?;
            self.dir[id as usize].size = size;
            return Ok(());
        }
        // The data moves: what stays of it is less than 4096 bytes.
        let mut keep = [0u8; CUTOFF as usize];
        let n = self.read(id, 0, &mut keep[..old.min(size).min(CUTOFF) as usize])?;
        let mut chain = Vec::new_in(self.a.clone());
        self.fit(&mut chain, want, will)?;
        let mut before = self.take_chain(id)?;
        self.cut(&mut before, 0, was);
        self.put_chain(id, chain);
        self.dir[id as usize].size = size;
        self.write(id, 0, &keep[..n])
    }

    // -------------------------------------------------------- saving

    /// Links for `ids`, in order, as a tree whose last level alone is red.
    fn make_tree(&mut self, ids: &[u32], level: u32, levels: u32) -> u32 {
        if ids.is_empty() {
            return NONE;
        }
        let mid = ids.len() / 2;
        let (left, right) =
            (self.make_tree(&ids[..mid], level + 1, levels), self.make_tree(&ids[mid + 1..], level + 1, levels));
        let e = &mut self.dir[ids[mid] as usize];
        let black = level + 1 < levels || level == 0;
        if (e.left, e.right, e.black) != (left, right, black) {
            (e.left, e.right, e.black) = (left, right, black);
            self.touch(ids[mid]);
        }
        ids[mid]
    }

    /// Entry `i` as the file has it.
    fn raw_entry(&self, i: usize) -> RawEntry {
        let mut r = RawEntry {
            name: [0; 32],
            name_size: 0,
            kind: RAW_UNUSED,
            black: 0,
            left: NONE,
            right: NONE,
            child: NONE,
            clsid: [0; 16],
            state: 0,
            ctime: 0,
            mtime: 0,
            start: 0,
            size: 0,
        };
        let e = &self.dir[i];
        if !e.used {
            return r;
        }
        let units = e.meta.name.units();
        let mut name = [0; 32];
        name[..units.len()].copy_from_slice(units);
        r.name = name;
        r.name_size = 2 * units.len() as u16 + 2;
        r.kind = match e.meta.kind {
            Kind::Storage if i == 0 => RAW_ROOT,
            Kind::Storage => RAW_STORAGE,
            Kind::Stream => RAW_STREAM,
        };
        r.black = u8::from(e.black || i == 0);
        (r.left, r.right, r.child) = (e.left, e.right, e.child);
        (r.clsid, r.state) = (e.meta.clsid, e.meta.state);
        (r.ctime, r.mtime) = (e.meta.ctime, e.meta.mtime);
        // A storage has no data; the root's is the mini stream.
        r.start = if r.kind == RAW_STORAGE { 0 } else { e.start };
        r.size = e.size;
        r
    }

    /// Write what changed of the directory, the tables and the header, and
    /// make the byte array as long as the last sector in use.
    pub fn flush(&mut self) -> Result<()> {
        if !self.dirty {
            return self.b.flush();
        }
        for s in 0..self.dir.len() {
            if self.dir[s].used && self.dir[s].tree_changed {
                let ids = copied(&self.a, &self.dir[s].children)?;
                let levels = usize::BITS - ids.len().leading_zeros();
                let child = self.make_tree(&ids, 0, levels);
                self.dir[s].child = child;
                self.dir[s].tree_changed = false;
                self.touch(s as u32);
            }
        }
        let size = self.sector_size();
        let mut buf = zeroed(&self.a, size)?;
        for k in 0..self.dir_sectors.len() {
            if self.dir_dirty[k] {
                for (j, d) in buf.as_chunks_mut::<ENTRY>().0.iter_mut().enumerate() {
                    self.raw_entry(k * (size / ENTRY) + j).write_to(d);
                }
                self.write_sector(self.dir_sectors[k], &buf)?;
                self.dir_dirty[k] = false;
            }
        }
        self.flush_table(true, &mut buf)?;
        self.flush_table(false, &mut buf)?;
        let per = size / 4 - 1;
        for k in 0..self.difat.len() {
            let from = HEADER_DIFAT + k * per;
            for (j, d) in buf.as_chunks_mut().0.iter_mut().enumerate() {
                let v = if j == per {
                    self.difat.get(k + 1).copied().unwrap_or(END)
                } else {
                    self.fat.sectors.get(from + j).copied().unwrap_or(FREE)
                };
                *d = v.to_le_bytes();
            }
            self.write_sector(self.difat[k], &buf)?;
        }
        self.saves = self.saves.wrapping_add(1);
        buf.fill(0);
        self.header().write_to(&mut buf);
        self.b.write_at(0, &buf)?;
        let last = self.fat.links.iter().rposition(|&l| l != FREE).map_or(0, |i| i as u64 + 1);
        let end = (last + 1) << self.shift;
        if self.extent != end {
            self.b.set_size(end)?;
            self.extent = end;
        }
        self.dirty = false;
        self.b.flush()
    }

    fn write_sector(&mut self, s: u32, buf: &[u8]) -> Result<()> {
        let at = self.sector_at(s);
        self.b.write_at(at, buf)?;
        self.extent = self.extent.max(at + buf.len() as u64);
        Ok(())
    }

    fn flush_table(&mut self, mini: bool, buf: &mut [u8]) -> Result<()> {
        let per = self.links_per_sector();
        let count = if mini { self.mini.sectors.len() } else { self.fat.sectors.len() };
        for k in 0..count {
            let t = if mini { &mut self.mini } else { &mut self.fat };
            if !core::mem::replace(&mut t.dirty[k], false) {
                continue;
            }
            for (d, l) in buf.as_chunks_mut().0.iter_mut().zip(&t.links[k * per..]) {
                *d = l.to_le_bytes();
            }
            let s = t.sectors[k];
            self.write_sector(s, buf)?;
        }
        Ok(())
    }

    fn header(&self) -> Header {
        let first = |v: &[u32]| v.first().copied().unwrap_or(END);
        Header {
            signature: SIGNATURE,
            clsid: [0; 16],
            minor: 0x3E,
            major: self.major,
            byte_order: BYTE_ORDER,
            shift: self.shift as u16,
            mini_shift: MINI_SHIFT as u16,
            reserved: [0; 3],
            dir_count: if self.major == 4 { self.dir_sectors.len() as u32 } else { 0 },
            fat_count: self.fat.sectors.len() as u32,
            dir_start: first(&self.dir_sectors),
            saves: self.saves,
            cutoff: CUTOFF as u32,
            mini_start: first(&self.mini.sectors),
            mini_count: self.mini.sectors.len() as u32,
            difat_start: first(&self.difat),
            difat_count: self.difat.len() as u32,
            difat: core::array::from_fn(|i| self.fat.sectors.get(i).copied().unwrap_or(FREE)),
        }
    }
}
