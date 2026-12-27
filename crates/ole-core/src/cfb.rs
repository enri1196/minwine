//! A compound file ([MS-CFB], version 3 and 4), read and changed in place.
//!
//! The allocation tables and the directory are in memory while the file is
//! open; a save writes what changed of them. The tables are checked when they
//! are read: every link must be inside the table it indexes, a chain may not
//! be longer than its table, the chains together not longer than the file,
//! and the directory's trees may reach each entry once, so a malformed file
//! is `STG_E_DOCFILECORRUPT` and never a loop.
//!
//! # Saving
//!
//! A sector that the state on the byte array uses is held: nothing new is
//! put in it before a later state is there. A save therefore
//!
//! 1. gives every changed table sector a place that is not held,
//! 2. makes the array long enough, writes the sectors and flushes them,
//! 3. writes the header's 512 bytes and flushes them: the one step that
//!    makes the new state the array's,
//! 4. lets go of the old state's sectors, and cuts off what is behind the
//!    last one in use.
//!
//! Before step 3 the array is the old state, after it the new one. In a
//! transaction ([`File::transact`]) stream data follows the same rule: it is
//! only written between [`File::begin`] and [`File::save`], and
//! [`File::cancel`] goes back to the state before. In direct mode it goes
//! over the old data at once, and only the tables are safe.
//!
//! An array that others save to as well is worked on in a copy in memory
//! ([`File::open_copy`]); a save writes the sectors that changed, or all of
//! them, to other places, when the array is no longer the state the copy was
//! made from.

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
/// The bytes from here on have a sector that stays unused (LockFile's range, [MS-CFB] 2.9).
pub const RANGE_LOCK: u64 = 0x7FFF_FF00;

/// [`Table::hold`]: the state on the byte array uses the sector.
const OURS: u8 = 1;
/// The same, but that state is not the one this file was read from: what we
/// have in the sector is to go elsewhere, changed or not.
const THEIRS: u8 = 2;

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
    /// What the sectors are to the state on the byte array; empty for the
    /// table of the mini stream.
    hold: Vec<u8, A>,
}

impl<A: Alloc> Table<A> {
    fn new(a: &A) -> Self {
        Table {
            links: Vec::new_in(a.clone()),
            sectors: Vec::new_in(a.clone()),
            dirty: Vec::new_in(a.clone()),
            hint: 0,
            hold: Vec::new_in(a.clone()),
        }
    }

    fn held(&self, i: usize) -> u8 {
        self.hold.get(i).copied().unwrap_or(0)
    }

    fn copy(&self, a: &A) -> Result<Self> {
        Ok(Table {
            links: copied(a, &self.links)?,
            sectors: copied(a, &self.sectors)?,
            dirty: copied(a, &self.dirty)?,
            hint: self.hint,
            hold: copied(a, &self.hold)?,
        })
    }

    /// The free links from the hint on whose sector is not held.
    fn free(&self) -> impl Iterator<Item = usize> {
        (self.hint..self.links.len()).filter(|&i| self.links[i] == FREE && self.held(i) == 0)
    }

    /// The first of them.
    fn find_free(&mut self) -> Option<u32> {
        let at = self.free().next();
        self.hint = at.unwrap_or(self.links.len());
        Some(at? as u32)
    }

    fn set(&mut self, i: u32, v: u32, per_sector: usize) {
        let i = i as usize;
        self.links[i] = v;
        if v == FREE && self.held(i) == 0 {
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

/// The part of an array that others save to too, in memory: the sectors in
/// use.
#[derive(Debug)]
struct Image<A: Alloc> {
    bytes: Vec<u8, A>,
    /// Where it differs from the array, from and to.
    runs: Vec<(u64, u64), A>,
}

impl<A: Alloc> Image<A> {
    fn new(a: &A) -> Self {
        Image { bytes: Vec::new_in(a.clone()), runs: Vec::new_in(a.clone()) }
    }

    fn reach(&mut self, len: u64) -> Result<()> {
        let len = usize::try_from(len).map_err(|_| hr::STG_E_INSUFFICIENTMEMORY)?;
        let more = len.saturating_sub(self.bytes.len());
        extend(&mut self.bytes, more, 0)
    }

    /// The bytes from `from` to `to` are to go to the array.
    fn note(&mut self, from: u64, to: u64) -> Result<()> {
        self.reach(to)?;
        match self.runs.last_mut() {
            Some(last) if last.1 == from => last.1 = to,
            _ => push(&mut self.runs, (from, to))?,
        }
        Ok(())
    }

    fn read(&self, at: u64, buf: &mut [u8]) -> usize {
        let from = usize::try_from(at).unwrap_or(usize::MAX).min(self.bytes.len());
        let n = buf.len().min(self.bytes.len() - from);
        buf[..n].copy_from_slice(&self.bytes[from..from + n]);
        n
    }

    fn write(&mut self, at: u64, data: &[u8]) -> Result<()> {
        self.note(at, at + data.len() as u64)?;
        self.bytes[at as usize..][..data.len()].copy_from_slice(data);
        Ok(())
    }
}

/// The first bytes of an array and its size: what tells one saved state from
/// another. A save counts up in the header, so no two have the same.
#[derive(Clone, Copy, Debug)]
struct First {
    bytes: [u8; HEADER],
    /// How many of them there are.
    n: usize,
    size: u64,
}

impl First {
    const NOTHING: First = First { bytes: [0; HEADER], n: 0, size: 0 };

    fn of(b: &mut dyn Bytes) -> Result<First> {
        let mut f = First { size: b.size()?, ..First::NOTHING };
        f.n = b.read_at(0, &mut f.bytes)?;
        f.bytes[f.n..].fill(0);
        Ok(f)
    }

    fn header(&self) -> Option<Header> {
        Header::read_from(&self.bytes).filter(|_| self.n == HEADER && is_compound(&self.bytes))
    }

    fn same(&self, o: &First) -> bool {
        // What is no compound file has no count of saves to tell by.
        self.n == o.n && self.bytes == o.bytes && (self.size == o.size || self.header().is_some())
    }
}

/// What [`File::cancel`] goes back to.
#[derive(Debug)]
struct State<A: Alloc> {
    fat: Table<A>,
    difat: Vec<u32, A>,
    difat_dirty: bool,
    mini: Table<A>,
    dir: Vec<Entry<A>, A>,
    dir_sectors: Vec<u32, A>,
    dir_dirty: Vec<bool, A>,
    extent: u64,
    dirty: bool,
    runs: Vec<(u64, u64), A>,
}

/// How [`File::make`] makes a new file.
#[derive(Clone, Copy, Debug)]
pub struct Make {
    /// 4096-byte sectors (version 4).
    pub big: bool,
    /// Work in memory: the array stays as it is until a save.
    pub copy: bool,
    /// Put what the array holds in the stream "CONTENTS".
    pub convert: bool,
    /// Save the new file at once.
    pub save: bool,
    pub now: u64,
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
    difat_dirty: bool,
    mini: Table<A>,
    dir: Vec<Entry<A>, A>,
    dir_sectors: Vec<u32, A>,
    dir_dirty: Vec<bool, A>,
    /// The bytes `b`, or `copy`, holds.
    extent: u64,
    /// How many sectors and mini sectors the chains that were followed have.
    followed: [usize; 2],
    /// Counts the saves, in the header.
    saves: u32,
    dirty: bool,
    copy: Option<Image<A>>,
    /// Data too is only written where nothing is held.
    transacted: bool,
    /// The array's beginning when this file last was what is on it, or when
    /// it was made to replace that.
    seen: First,
    /// The array's beginning before the save in progress.
    before: First,
    /// A header whose write failed: the array may have it, or parts of it.
    failed: Option<[u8; HEADER]>,
    /// Every sector is to be written, the array having another state.
    rewrite: bool,
    /// Made over an array that had something else, and not saved since.
    replaces: bool,
    undo: Option<State<A>>,
}

/// The 32-bit links of a sector.
fn links(sector: &[u8]) -> impl Iterator<Item = u32> {
    sector.as_chunks().0.iter().map(|c| u32::from_le_bytes(*c))
}

/// Whether the first bytes of an array are a compound file's.
pub fn is_compound(first: &[u8]) -> bool {
    first.starts_with(&SIGNATURE)
}

impl<B: Bytes, A: Alloc> File<B, A> {
    /// A new file in `b`, whose old contents go; `big` for 4096-byte
    /// sectors (version 4).
    pub fn create(mut b: B, a: A, big: bool, now: u64) -> Result<Self> {
        b.set_size(0)?;
        Self::make(b, a, Make { big, copy: false, convert: false, save: true, now })
    }

    /// A new file that takes the place of what is in `b` when it is saved.
    /// Until then `b` keeps that, also when this fails.
    pub fn make(b: B, a: A, how: Make) -> Result<Self> {
        let mut f = Self::empty(b, a, if how.big { 4 } else { 3 });
        f.seen = First::of(&mut f.b)?;
        f.before = f.seen;
        f.copy = how.copy.then(|| Image::new(&f.a));
        f.extent = if how.copy { 0 } else { f.seen.size };
        f.replaces = f.seen.size != 0;
        f.hold_theirs()?;
        let r = f.fill(how);
        if r.is_err() && !how.copy {
            f.shorten();
        }
        r.map(|()| f)
    }

    fn fill(&mut self, how: Make) -> Result<()> {
        self.new_entry(Meta { ctime: 0, ..Meta::new(Name::ascii("Root Entry"), Kind::Storage, how.now) })?;
        if how.convert && self.seen.size != 0 {
            let id = self.add(0, Meta::new(Name::ascii("CONTENTS"), Kind::Stream, 0))?;
            let mut buf = zeroed(&self.a, 1 << 16)?;
            let mut at = 0;
            while at < self.seen.size {
                let k = (self.seen.size - at).min(buf.len() as u64) as usize;
                let n = self.b.read_at(at, &mut buf[..k])?;
                if n == 0 {
                    break;
                }
                self.write(id, at, &buf[..n])?;
                at += n as u64;
            }
        }
        if how.save { self.flush(false) } else { Ok(()) }
    }

    fn empty(b: B, a: A, major: u16) -> Self {
        File {
            major,
            shift: if major == 4 { 12 } else { 9 },
            fat: Table::new(&a),
            difat: Vec::new_in(a.clone()),
            difat_dirty: false,
            mini: Table::new(&a),
            dir: Vec::new_in(a.clone()),
            dir_sectors: Vec::new_in(a.clone()),
            dir_dirty: Vec::new_in(a.clone()),
            extent: 0,
            followed: [0; 2],
            saves: 0,
            dirty: true,
            copy: None,
            transacted: false,
            seen: First::NOTHING,
            before: First::NOTHING,
            failed: None,
            rewrite: false,
            replaces: false,
            undo: None,
            a,
            b,
        }
    }

    /// The file in `b`, in a copy in memory: `b` may change while it is
    /// open.
    pub fn open_copy(mut b: B, a: A) -> Result<Self> {
        b.lock(false)?;
        let mut f = Self::open(b, a)?;
        f.copy = Some(f.image()?);
        f.extent = f.copy.as_ref().map_or(0, |c| c.bytes.len() as u64);
        f.b.unlock();
        Ok(f)
    }

    /// The sectors in use. The memory grows with what is read: the size the
    /// array says it has is not believed.
    fn image(&mut self) -> Result<Image<A>> {
        const PART: u64 = 1 << 20;
        let mut image = Image::new(&self.a);
        let mut from = 0;
        while let Some((s, n)) = self.used_run(from) {
            let (mut at, end) = (self.sector_at(s), self.sector_at(s + n));
            while at < end {
                let k = (end - at).min(PART);
                image.reach(at + k)?;
                let got = self.b.read_at(at, &mut image.bytes[at as usize..][..k as usize])?;
                if (got as u64) < k {
                    // The rest of the array is not there.
                    image.bytes.truncate(at as usize + got);
                    return Ok(image);
                }
                at += k;
            }
            from = s + n;
        }
        Ok(image)
    }

    /// The first sectors in use from `from` on that are in a row: the first,
    /// and how many.
    fn used_run(&self, from: u32) -> Option<(u32, u32)> {
        let l = self.fat.links.get(from as usize..)?;
        let s = l.iter().position(|&l| l != FREE)?;
        let n = l[s..].iter().position(|&l| l == FREE).unwrap_or(l.len() - s);
        Some((from + s as u32, n as u32))
    }

    /// From now on nothing a saved state uses is overwritten, data included:
    /// changes are made between [`File::begin`] and [`File::save`].
    pub fn transact(&mut self) {
        self.transacted = true;
    }

    /// The file in `b`. What is not a compound file at all is
    /// `STG_E_FILEALREADYEXISTS`, as Windows' open functions answer.
    pub fn open(mut b: B, a: A) -> Result<Self> {
        let seen = First::of(&mut b)?;
        if seen.n >= 8 && seen.bytes.starts_with(&OLD_SIGNATURE) {
            return Err(hr::STG_E_OLDFORMAT);
        }
        let h = seen.header().ok_or(hr::STG_E_FILEALREADYEXISTS)?;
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
        (f.seen, f.before, f.extent) = (seen, seen, seen.size);
        f.saves = h.saves;
        f.load_fat(&h)?;
        f.load_directory(h.dir_start)?;
        f.mini.sectors = f.fat.chain(&f.a, if h.mini_count == 0 { END } else { h.mini_start })?;
        f.mini.links = f.read_links(&f.mini.sectors.clone())?;
        extend(&mut f.mini.dirty, f.mini.sectors.len(), false)?;
        f.link_directory()?;
        f.dirty = false;
        f.hold_ours()?;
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
        // An array that says it is longer than it is ends here too.
        if self.b.read_at(at, buf)? == 0 { Err(hr::STG_E_DOCFILECORRUPT) } else { Ok(()) }
    }

    /// The links in `sectors`.
    fn read_links(&mut self, sectors: &[u32]) -> Result<Vec<u32, A>> {
        let mut buf = zeroed(&self.a, self.sector_size())?;
        let mut v = Vec::new_in(self.a.clone());
        for &s in sectors {
            self.read_sector(s, &mut buf)?;
            v.try_reserve(self.links_per_sector()).map_err(|_| hr::STG_E_INSUFFICIENTMEMORY)?;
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
        extend(&mut self.fat.dirty, sectors.len(), false)?;
        // Each of these sectors is itself one the table describes, once.
        let mut seen = Vec::new_in(self.a.clone());
        extend(&mut seen, self.fat.links.len(), false)?;
        for (list, mark) in [(&self.fat.sectors, FAT), (&self.difat, DIFAT)] {
            for &s in list {
                match seen.get_mut(s as usize) {
                    Some(seen) if !*seen => *seen = true,
                    _ => return Err(hr::STG_E_DOCFILECORRUPT),
                }
                // A writer that did not mark it: nothing else may be put
                // there all the same.
                self.fat.links[s as usize] = mark;
            }
        }
        Ok(())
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

    /// One more sector of the allocation table, or as many as it takes to
    /// have a free one that is not held. The sectors that hold and list them
    /// are the first free ones.
    fn grow_fat(&mut self) -> Result<()> {
        let (links, sectors, lists) = (self.fat.links.len(), self.fat.sectors.len(), self.difat.len());
        let r = self.describe_more(sectors);
        let Ok((pages, more)) = r else {
            self.fat.links.truncate(links);
            self.fat.sectors.truncate(sectors);
            self.fat.dirty.truncate(sectors);
            self.fat.hint = 0;
            return r.map(|_| ());
        };
        for k in sectors..sectors + pages {
            let s = self.fat.find_free().ok_or(hr::STG_E_MEDIUMFULL)?;
            self.fat.sectors[k] = s;
            self.set_link(s, FAT);
        }
        for _ in lists..lists + more {
            let s = self.fat.find_free().ok_or(hr::STG_E_MEDIUMFULL)?;
            self.difat.push(s);
            self.set_link(s, DIFAT);
        }
        self.difat_dirty |= self.fat.sectors.len() > HEADER_DIFAT;
        Ok(())
    }

    /// Make the table describe more sectors, `sectors` of its own having a
    /// place: how many it has more, and how many more must list them.
    fn describe_more(&mut self, sectors: usize) -> Result<(usize, usize)> {
        let per = self.links_per_sector();
        loop {
            let first = self.fat.links.len();
            let end = ((first + per) as u64 + 1) << self.shift;
            // A version 3 file ends before 2 GB ([MS-CFB] 2.6.1).
            if (self.major == 3 && end > 0x8000_0000) || (first + per) as u64 > u64::from(MAX_SECTOR) {
                return Err(hr::STG_E_MEDIUMFULL);
            }
            extend(&mut self.fat.links, per, FREE)?;
            push(&mut self.fat.dirty, true)?;
            push(&mut self.fat.sectors, NONE)?;
            let lock = (RANGE_LOCK >> self.shift) as usize - 1;
            if self.major == 4
                && lock >= first
                && let Some(l) = self.fat.links.get_mut(lock)
            {
                *l = END;
            }
            let pages = self.fat.sectors.len() - sectors;
            let lists = self.fat.sectors.len().saturating_sub(HEADER_DIFAT).div_ceil(per - 1);
            let more = lists.saturating_sub(self.difat.len());
            self.difat.try_reserve(more).map_err(|_| hr::STG_E_INSUFFICIENTMEMORY)?;
            // Those, and one for the caller.
            let need = pages + more + 1;
            if self.fat.free().take(need).count() == need {
                return Ok((pages, more));
            }
        }
    }

    // -------------------------------------------------------- moving

    /// Give place `i` of `chain` a sector that no saved state uses; `keep`
    /// what is in the old one.
    fn replace(&mut self, chain: &mut [u32], i: usize, keep: bool) -> Result<()> {
        let old = chain[i];
        let new = self.append(None)?;
        if keep {
            self.copy_sector(old, new).inspect_err(|_| self.set_link(new, FREE))?;
        }
        self.set_link(new, chain.get(i + 1).copied().unwrap_or(END));
        if i > 0 {
            self.set_link(chain[i - 1], new);
        }
        self.set_link(old, FREE);
        chain[i] = new;
        Ok(())
    }

    fn copy_sector(&mut self, old: u32, new: u32) -> Result<()> {
        let mut buf = [0u8; 4096];
        let buf = &mut buf[..self.sector_size()];
        // What is not there reads as zeros.
        self.get(self.sector_at(old), buf)?;
        self.put(self.sector_at(new), buf)
    }

    /// Before `len` bytes at `at` of stream `id` are written in a
    /// transaction: move the sectors they are in away from what is held.
    fn unshare(&mut self, id: u32, at: u64, len: u64) -> Result<()> {
        if !self.transacted || len == 0 {
            return Ok(());
        }
        let end = at + len;
        if !self.is_mini(id) {
            return self.change_chain(id, |f, chain| {
                let size = f.sector_size() as u64;
                let last = ((end - 1) / size) as usize;
                let mut moved = false;
                for i in (at / size) as usize..=last.min(chain.len().saturating_sub(1)) {
                    if f.fat.held(chain[i] as usize) != 0 {
                        let from = i as u64 * size;
                        f.replace(chain, i, from < at || from + size > end)?;
                        moved = true;
                    }
                }
                Ok(moved)
            });
        }
        let chain = self.take_chain(id)?;
        let r = self.change_chain(0, |f, root| {
            let mut moved = false;
            for &m in chain.iter().take((end.div_ceil(1 << MINI_SHIFT)) as usize).skip((at >> MINI_SHIFT) as usize) {
                let i = ((u64::from(m) << MINI_SHIFT) >> f.shift) as usize;
                if root.get(i).is_some_and(|&s| f.fat.held(s as usize) != 0) {
                    f.replace(root, i, true)?;
                    moved = true;
                }
            }
            Ok(moved)
        });
        self.dir[id as usize].chain = Some(chain);
        r
    }

    /// Run `f` on the chain of `id`; it answers whether it changed it.
    fn change_chain(&mut self, id: u32, f: impl FnOnce(&mut Self, &mut [u32]) -> Result<bool>) -> Result<()> {
        let mut chain = self.take_chain(id)?;
        let r = f(self, &mut chain);
        if let Ok(false) = r {
            self.dir[id as usize].chain = Some(chain);
        } else {
            self.put_chain(id, chain);
        }
        r.map(|_| ())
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
        // Streams share no sector, so that all of them together have no more
        // than there are: a small file with the same sectors in many
        // streams takes no more memory than its size.
        let followed = self.followed[usize::from(mini)] + chain.len();
        if (chain.len() as u64) < size.div_ceil(1 << shift) || followed > table.links.len() {
            return Err(hr::STG_E_DOCFILECORRUPT);
        }
        self.followed[usize::from(mini)] = followed;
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

    fn get(&mut self, at: u64, buf: &mut [u8]) -> Result<usize> {
        match &self.copy {
            Some(c) => Ok(c.read(at, buf)),
            None => self.b.read_at(at, buf),
        }
    }

    fn put(&mut self, at: u64, data: &[u8]) -> Result<()> {
        match &mut self.copy {
            Some(c) => c.write(at, data)?,
            None => self.b.write_at(at, data)?,
        }
        self.extent = self.extent.max(at + data.len() as u64);
        Ok(())
    }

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
                let got = f.get(p, part)?;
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
        let old = self.dir[id as usize].size;
        self.dirty = true;
        let r = self.write_grown(id, at, end, data);
        if r.is_err() && self.dir[id as usize].size > old {
            // What did not get its data does not stay.
            let _ = self.resize(id, old);
        }
        r
    }

    fn write_grown(&mut self, id: u32, at: u64, end: u64, data: &[u8]) -> Result<()> {
        if at > self.dir[id as usize].size {
            self.set_size(id, at)?;
        }
        if end > self.dir[id as usize].size {
            self.resize(id, end)?;
        }
        self.unshare(id, at, data.len() as u64)?;
        self.with_chain(id, |f, chain, root| {
            let mut done = 0;
            while done < data.len() {
                let (p, n) = f.place(chain, root, at + done as u64, (data.len() - done) as u64)?;
                f.put(p, &data[done..done + n as usize])?;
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
        let r = self.clear(id, old, size);
        if r.is_err() {
            let _ = self.resize(id, old);
        }
        r
    }

    /// Zeros in stream `id` from `from` to `to`.
    fn clear(&mut self, id: u32, from: u64, to: u64) -> Result<()> {
        self.unshare(id, from, to - from)?;
        self.with_chain(id, |f, chain, root| {
            let zeros = [0u8; 512];
            // Past the byte array's end there is nothing old. What it has
            // where a copy has nothing is not known.
            let old = if f.copy.is_some() { u64::MAX } else { f.extent };
            let mut at = from;
            while at < to {
                let (p, n) = f.place(chain, root, at, to - at)?;
                let mut q = p;
                while q < (p + n).min(old) {
                    let k = (p + n).min(old).min(q + 512) - q;
                    f.put(q, &zeros[..k as usize])?;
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

    /// What this file uses is what the array has: held, everything else is
    /// not.
    fn hold_ours(&mut self) -> Result<()> {
        self.fat.hold.clear();
        self.fat.hint = 0;
        self.hold_used()
    }

    /// Hold what this file uses, beside what is held.
    fn hold_used(&mut self) -> Result<()> {
        self.hold_room()?;
        for (h, &l) in self.fat.hold.iter_mut().zip(&self.fat.links) {
            if l != FREE {
                *h = (*h).max(OURS);
            }
        }
        Ok(())
    }

    fn hold_room(&mut self) -> Result<()> {
        let more = self.fat.links.len().saturating_sub(self.fat.hold.len());
        extend(&mut self.fat.hold, more, 0)
    }

    /// Hold what the array has in use, which is not this file: another one's
    /// sectors, or all of what is no compound file.
    fn hold_theirs(&mut self) -> Result<()> {
        self.fat.hold.clear();
        self.fat.hint = 0;
        let (size, shift) = (self.before.size, self.shift);
        let b: &mut dyn Bytes = &mut self.b;
        let theirs = File::open(b, self.a.clone());
        let mut hold = |from: u64, to: u64| -> Result<()> {
            // Sector `s` is `s + 1` sector sizes from the start.
            let to = usize::try_from(to.div_ceil(1 << shift)).map_err(|_| hr::STG_E_INSUFFICIENTMEMORY)?;
            let (from, to) = (((from >> shift) as usize).saturating_sub(1), to.saturating_sub(1));
            let more = to.saturating_sub(self.fat.hold.len());
            extend(&mut self.fat.hold, more, 0)?;
            self.fat.hold.get_mut(from..to).unwrap_or(&mut []).fill(THEIRS);
            Ok(())
        };
        let Ok(f) = theirs else { return hold(0, size) };
        hold(0, f.sector_at(0))?;
        let mut from = 0;
        while let Some((s, n)) = f.used_run(from) {
            // A damaged table may name what is not there.
            let end = f.sector_at(s + n).min(size);
            if f.sector_at(s) < end {
                hold(f.sector_at(s), end)?;
            }
            from = s + n;
        }
        Ok(())
    }

    /// Begin a save of a transaction's changes, which follow. Nobody else
    /// saves until [`File::save`] or [`File::cancel`]. `STG_E_NOTCURRENT`
    /// when `only_if_current` and somebody did since this file was opened or
    /// last saved.
    pub fn begin(&mut self, only_if_current: bool) -> Result<()> {
        self.b.lock(true)?;
        let r = self.begin_locked(only_if_current);
        if r.is_err() {
            self.b.unlock();
        }
        r
    }

    fn begin_locked(&mut self, only_if_current: bool) -> Result<()> {
        self.put_back()?;
        let before = First::of(&mut self.b)?;
        let current = before.same(&self.seen);
        // Without a copy the data this file did not change was in the array,
        // and is gone when another state is there.
        if !current && (only_if_current || self.copy.is_none()) {
            return Err(hr::STG_E_NOTCURRENT);
        }
        let state = self.state()?;
        self.before = before;
        self.undo = Some(state);
        let r = if current { Ok(()) } else { self.hold_theirs() };
        if let Err(e) = r.and_then(|()| self.hold_used()) {
            self.go_back();
            return Err(e);
        }
        if !current {
            self.rewrite = true;
            if let Some(c) = &mut self.copy {
                c.runs.clear();
            }
        }
        Ok(())
    }

    fn state(&self) -> Result<State<A>> {
        let a = &self.a;
        let mut dir = Vec::new_in(a.clone());
        dir.try_reserve_exact(self.dir.len()).map_err(|_| hr::STG_E_INSUFFICIENTMEMORY)?;
        for e in &self.dir {
            dir.push(Entry { children: copied(a, &e.children)?, chain: None, ..*e });
        }
        Ok(State {
            fat: self.fat.copy(a)?,
            difat: copied(a, &self.difat)?,
            difat_dirty: self.difat_dirty,
            mini: self.mini.copy(a)?,
            dir,
            dir_sectors: copied(a, &self.dir_sectors)?,
            dir_dirty: copied(a, &self.dir_dirty)?,
            extent: self.extent,
            dirty: self.dirty,
            runs: copied(a, self.copy.as_ref().map_or(&[], |c| &c.runs))?,
        })
    }

    fn go_back(&mut self) {
        let Some(u) = self.undo.take() else { return };
        (self.fat, self.difat, self.difat_dirty, self.mini) = (u.fat, u.difat, u.difat_dirty, u.mini);
        (self.dir, self.dir_sectors, self.dir_dirty) = (u.dir, u.dir_sectors, u.dir_dirty);
        (self.extent, self.dirty, self.rewrite, self.followed) = (u.extent, u.dirty, false, [0; 2]);
        if let Some(c) = &mut self.copy {
            c.runs = u.runs;
            c.bytes.truncate(u.extent as usize);
        }
    }

    /// Forget what was done since [`File::begin`]: the file is what it was,
    /// here and on the array.
    pub fn cancel(&mut self) {
        self.go_back();
        self.shorten();
        self.b.unlock();
    }

    /// Give back the room a save that did not happen took.
    fn shorten(&mut self) {
        // With parts of the new header there both states' sectors may be
        // needed.
        if self.failed.is_none() && self.b.size().is_ok_and(|n| n > self.before.size) {
            let _ = self.b.set_size(self.before.size);
        }
        if self.copy.is_none() {
            // What is still there is not zero.
            self.extent = self.b.size().unwrap_or(u64::MAX).max(self.extent);
        }
    }

    /// Save what was done since [`File::begin`]. After a failure
    /// [`File::cancel`] is due. `to_cache`: without waiting for the disk.
    /// `consolidate`: make the array smaller where that is possible.
    pub fn save(&mut self, to_cache: bool, consolidate: bool) -> Result<()> {
        if !self.dirty {
            // Nothing changed: what others saved meanwhile stays too.
            self.cancel();
            return Ok(());
        }
        let anew = self.replaces || self.rewrite;
        self.publish(to_cache)?;
        self.undo = None;
        if consolidate || anew {
            self.consolidate(to_cache);
        }
        self.b.unlock();
        Ok(())
    }

    /// Move what is at the file's end to where it has free sectors, and save
    /// that too. A failure leaves the file as large as it was.
    fn consolidate(&mut self, to_cache: bool) {
        self.replaces = false;
        let used = self.fat.links.iter().filter(|&&l| l != FREE).count();
        // The tables move as well, before they are cut from the end.
        let end = (used + self.fat.sectors.len() + self.difat.len()) as u32;
        if self.fat.links.iter().rposition(|&l| l != FREE).is_some_and(|last| last as u32 > end) {
            let _ = self.gather(end).and_then(|()| self.publish(to_cache));
        }
    }

    /// Move every sector past `end` to a free one before it.
    fn gather(&mut self, end: u32) -> Result<()> {
        for id in 0..self.dir.len() as u32 {
            let e = &self.dir[id as usize];
            if !e.used || (id != 0 && e.meta.kind == Kind::Storage) || e.size == 0 || self.is_mini(id) {
                continue;
            }
            self.change_chain(id, |f, chain| {
                let mut moved = false;
                for i in 0..chain.len() {
                    if chain[i] > end && f.fat.free().next().is_some_and(|s| s < end as usize) {
                        f.replace(chain, i, true)?;
                        moved = true;
                    }
                }
                Ok(moved)
            })?;
        }
        // Tables are written elsewhere when they are changed.
        for (list, dirty) in [
            (&self.dir_sectors, &mut self.dir_dirty),
            (&self.mini.sectors, &mut self.mini.dirty),
            (&self.fat.sectors, &mut self.fat.dirty),
        ] {
            for (s, d) in list.iter().zip(dirty) {
                *d |= *s > end;
            }
        }
        self.difat_dirty |= self.difat.iter().any(|&s| s > end);
        self.dirty = true;
        Ok(())
    }

    /// Save a file that is changed in direct mode.
    pub fn flush(&mut self, to_cache: bool) -> Result<()> {
        if self.dirty {
            self.publish(to_cache)?;
            if self.replaces {
                self.consolidate(to_cache);
            }
            return Ok(());
        }
        if to_cache { Ok(()) } else { self.b.flush() }
    }

    /// The steps of a save (see the module).
    fn publish(&mut self, to_cache: bool) -> Result<()> {
        self.put_back()?;
        self.make_trees()?;
        if self.rewrite {
            self.move_data()?;
        }
        self.move_tables()?;
        // So that what follows the switch needs no memory.
        self.hold_room()?;
        let last = self.fat.links.iter().rposition(|&l| l != FREE).map_or(0, |i| i as u64 + 1);
        let end = (last + 1) << self.shift;
        if self.b.size()? < end {
            self.b.set_size(end)?;
            if self.copy.is_none() {
                self.extent = end;
            }
        }
        self.write_tables()?;
        if let Some(c) = &mut self.copy {
            c.runs.sort_unstable();
            for &(from, to) in &c.runs {
                self.b.write_at(from, &c.bytes[from as usize..to as usize])?;
            }
        }
        if !to_cache {
            self.b.flush()?;
        }
        let mut h = [0; HEADER];
        self.header().write_to(&mut h);
        self.switch(&h, to_cache)?;
        // The new state is there. What follows only tidies up.
        self.saved(h, end);
        Ok(())
    }

    /// Write the header `h`, which makes the new state the array's.
    fn switch(&mut self, h: &[u8; HEADER], to_cache: bool) -> Result<()> {
        let mut r = self.b.write_at(0, h);
        if r.is_ok() && !to_cache {
            r = self.b.flush();
        }
        if r.is_err() {
            // It may be there or not. Both states are, so that the old
            // header makes the old one whole again.
            self.failed = Some(*h);
            let _ = self.put_back();
        }
        r
    }

    /// After a header whose write failed: put the one before it back. Until
    /// that worked no sector of either state is written to.
    fn put_back(&mut self) -> Result<()> {
        let Some(failed) = self.failed else { return Ok(()) };
        let now = First::of(&mut self.b)?;
        let old = &self.before;
        // Bytes of neither are a state somebody else saved since.
        let parts = now.bytes.iter().zip(&failed).zip(&old.bytes).all(|((n, f), o)| n == f || n == o);
        if parts && (now.bytes != old.bytes || now.n != old.n) {
            self.b.write_at(0, &old.bytes[..old.n])?;
            if old.n < HEADER {
                self.b.set_size(old.size)?;
            }
        }
        self.b.flush()?;
        self.failed = None;
        Ok(())
    }

    fn saved(&mut self, h: [u8; HEADER], end: u64) {
        if self.major == 4 && self.before.header().is_none_or(|h| h.major != 4) {
            // The rest of the header's sector is zero ([MS-CFB] 2.2); what
            // was there before had bytes of its own in it until now.
            let _ = self.b.write_at(HEADER as u64, &[0; 4096 - HEADER]);
        }
        if self.b.size().is_ok_and(|n| n > end) {
            let _ = self.b.set_size(end);
        }
        self.seen = First { bytes: h, n: HEADER, size: end };
        self.saves = self.seen.header().map_or(0, |h| h.saves);
        self.before = self.seen;
        (self.dirty, self.difat_dirty, self.rewrite) = (false, false, false);
        self.dir_dirty.fill(false);
        self.fat.dirty.fill(false);
        self.mini.dirty.fill(false);
        self.extent = match &mut self.copy {
            Some(c) => {
                c.runs.clear();
                c.bytes.truncate(end as usize);
                c.bytes.len() as u64
            }
            None => self.b.size().unwrap_or(u64::MAX).max(end),
        };
        // `hold_room` was here before.
        let _ = self.hold_ours();
    }

    fn make_trees(&mut self) -> Result<()> {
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
        Ok(())
    }

    /// Every sector of the streams is to be written, and none where the
    /// array's own state has one.
    fn move_data(&mut self) -> Result<()> {
        for id in 0..self.dir.len() as u32 {
            let e = &self.dir[id as usize];
            if !e.used || (id != 0 && e.meta.kind == Kind::Storage) || e.size == 0 || self.is_mini(id) {
                continue;
            }
            self.change_chain(id, |f, chain| {
                let mut moved = false;
                for i in 0..chain.len() {
                    if f.fat.held(chain[i] as usize) == THEIRS {
                        f.replace(chain, i, true)?;
                        moved = true;
                    } else {
                        let (from, to) = (f.sector_at(chain[i]), f.sector_at(chain[i] + 1));
                        if let Some(c) = &mut f.copy {
                            c.note(from, to)?;
                        }
                    }
                }
                Ok(moved)
            })?;
        }
        self.dir_dirty.fill(true);
        self.mini.dirty.fill(true);
        self.fat.dirty.fill(true);
        self.difat_dirty = true;
        Ok(())
    }

    /// Whether the table sector `s`, `changed` or not, must go elsewhere.
    fn must_move(&self, s: u32, changed: bool) -> bool {
        match self.fat.held(s as usize) {
            0 => false,
            OURS => changed,
            _ => true,
        }
    }

    /// Move the changed sectors of the directory and the tables away from
    /// what is held.
    fn move_tables(&mut self) -> Result<()> {
        let none = || Vec::new_in(self.a.clone());
        let mut list = core::mem::replace(&mut self.dir_sectors, none());
        let r = self.move_chain(&mut list, |f, k| f.dir_dirty[k]);
        self.dir_sectors = list;
        r?;
        let mut list = core::mem::replace(&mut self.mini.sectors, Vec::new_in(self.a.clone()));
        let r = self.move_chain(&mut list, |f, k| f.mini.dirty[k]);
        self.mini.sectors = list;
        r?;
        // Moving one of these changes what they say, and may take another.
        // Each is moved once at most.
        loop {
            let mut moved = false;
            for k in 0..self.fat.sectors.len() {
                if self.must_move(self.fat.sectors[k], self.fat.dirty[k]) {
                    let s = self.append(None)?;
                    self.set_link(s, FAT);
                    let old = core::mem::replace(&mut self.fat.sectors[k], s);
                    self.set_link(old, FREE);
                    self.fat.dirty[k] = true;
                    self.difat_dirty |= k >= HEADER_DIFAT;
                    moved = true;
                }
            }
            for k in 0..self.difat.len() {
                if self.must_move(self.difat[k], self.difat_dirty) {
                    let s = self.append(None)?;
                    self.set_link(s, DIFAT);
                    let old = core::mem::replace(&mut self.difat[k], s);
                    self.set_link(old, FREE);
                    (self.difat_dirty, moved) = (true, true);
                }
            }
            if !moved {
                return Ok(());
            }
        }
    }

    fn move_chain(&mut self, list: &mut [u32], dirty: impl Fn(&Self, usize) -> bool) -> Result<()> {
        for k in 0..list.len() {
            if self.must_move(list[k], dirty(self, k)) {
                self.replace(list, k, false)?;
            }
        }
        Ok(())
    }

    /// Write what changed of the directory and the tables.
    fn write_tables(&mut self) -> Result<()> {
        let size = self.sector_size();
        let mut buf = zeroed(&self.a, size)?;
        for k in 0..self.dir_sectors.len() {
            if self.dir_dirty[k] {
                for (j, d) in buf.as_chunks_mut::<ENTRY>().0.iter_mut().enumerate() {
                    self.raw_entry(k * (size / ENTRY) + j).write_to(d);
                }
                self.put(self.sector_at(self.dir_sectors[k]), &buf)?;
            }
        }
        self.write_table(true, &mut buf)?;
        self.write_table(false, &mut buf)?;
        let per = size / 4 - 1;
        for k in 0..if self.difat_dirty { self.difat.len() } else { 0 } {
            let from = HEADER_DIFAT + k * per;
            for (j, d) in buf.as_chunks_mut().0.iter_mut().enumerate() {
                let v = if j == per {
                    self.difat.get(k + 1).copied().unwrap_or(END)
                } else {
                    self.fat.sectors.get(from + j).copied().unwrap_or(FREE)
                };
                *d = v.to_le_bytes();
            }
            self.put(self.sector_at(self.difat[k]), &buf)?;
        }
        Ok(())
    }

    fn write_table(&mut self, mini: bool, buf: &mut [u8]) -> Result<()> {
        let per = self.links_per_sector();
        let count = if mini { self.mini.sectors.len() } else { self.fat.sectors.len() };
        for k in 0..count {
            let t = if mini { &self.mini } else { &self.fat };
            if !t.dirty[k] {
                continue;
            }
            for (d, l) in buf.as_chunks_mut().0.iter_mut().zip(&t.links[k * per..]) {
                *d = l.to_le_bytes();
            }
            let at = self.sector_at(t.sectors[k]);
            self.put(at, buf)?;
        }
        Ok(())
    }

    /// Go on in `new`, an empty array, with what is saved here. A failure
    /// leaves this file where it was.
    pub fn switch_to(&mut self, mut new: B) -> Result<()> {
        if self.dirty {
            // Never saved: its first save goes to the new array.
            let first = First::of(&mut new)?;
            let old = (self.seen, self.before, self.failed.take());
            let hold = core::mem::replace(&mut self.fat.hold, Vec::new_in(self.a.clone()));
            let b = core::mem::replace(&mut self.b, new);
            (self.seen, self.fat.hint) = (first, 0);
            let r = self.begin(false).and_then(|()| self.save(false, false).inspect_err(|_| self.cancel()));
            if r.is_err() {
                self.b = b;
                (self.seen, self.before, self.failed) = old;
                (self.fat.hold, self.fat.hint) = (hold, 0);
            }
            return r;
        }
        let end = self.seen.size;
        new.set_size(end)?;
        let mut buf = zeroed(&self.a, 1 << 16)?;
        let mut from = 0;
        while let Some((s, n)) = self.used_run(from) {
            let (mut at, to) = (self.sector_at(s), self.sector_at(s + n));
            while at < to {
                let k = (to - at).min(buf.len() as u64) as usize;
                let got = self.get(at, &mut buf[..k])?;
                buf[got..k].fill(0);
                new.write_at(at, &buf[..k])?;
                at += k as u64;
            }
            from = s + n;
        }
        if self.major == 4 {
            new.write_at(HEADER as u64, &[0; 4096 - HEADER])?;
        }
        new.flush()?;
        new.write_at(0, &self.seen.bytes)?;
        new.flush()?;
        self.b = new;
        self.before = self.seen;
        self.failed = None;
        if self.copy.is_none() {
            self.extent = end;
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
            // One more than the state it replaces: each saved state is
            // another, whoever saves.
            saves: self.before.header().map_or(self.saves, |h| h.saves).wrapping_add(1),
            cutoff: CUTOFF as u32,
            mini_start: first(&self.mini.sectors),
            mini_count: self.mini.sectors.len() as u32,
            difat_start: first(&self.difat),
            difat_count: self.difat.len() as u32,
            difat: core::array::from_fn(|i| self.fat.sectors.get(i).copied().unwrap_or(FREE)),
        }
    }

    /// Whether every sector and mini sector is in one chain or free.
    #[cfg(test)]
    pub fn audit(&mut self) {
        extern crate std;
        let mut used = std::vec![false; self.fat.links.len()];
        let mut mini = std::vec![false; self.mini.links.len()];
        let mark = |used: &mut [bool], list: &[u32], what: &str| {
            for &s in list {
                assert!(!core::mem::replace(&mut used[s as usize], true), "sector {s} again, in {what}");
            }
        };
        mark(&mut used, &self.fat.sectors, "the table");
        mark(&mut used, &self.difat, "the list of the table");
        mark(&mut used, &self.dir_sectors, "the directory");
        mark(&mut used, &self.mini.sectors, "the mini table");
        for id in 0..self.dir.len() as u32 {
            let e = &self.dir[id as usize];
            if e.used && (id == 0 || e.meta.kind == Kind::Stream) {
                let is_mini = self.is_mini(id);
                let chain = self.take_chain(id).unwrap();
                mark(if is_mini { &mut mini } else { &mut used }, &chain, "a stream");
                self.dir[id as usize].chain = Some(chain);
            }
        }
        for (s, &l) in self.fat.links.iter().enumerate() {
            let lock = self.major == 4 && (s as u64 + 1) << self.shift == RANGE_LOCK >> 12 << 12;
            assert!(lock || used[s] == (l != FREE), "sector {s} is {l:#x}");
        }
        for (s, &l) in self.mini.links.iter().enumerate() {
            assert_eq!(mini[s], l != FREE, "mini sector {s}");
        }
    }
}
