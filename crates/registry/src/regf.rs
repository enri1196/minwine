//! Windows' registry hive file format, regf (D308): a reader and a writer,
//! written from the format's public description and checked against the
//! hive files Windows Server 2025 wrote in native run r4 of M9 Task 19
//! (`docs/m9-evidence/task19-hive-a-r1-windows/`). Not Wine's code.
//!
//! A file is a 4 KiB base block, then hive bins (`hbin`, 4 KiB multiples) of
//! 8-aligned cells: a signed size (negative: allocated), then the cell:
//! `nk` keys, `vk` values, `sk` security descriptors, subkey indexes (`lf`,
//! `lh`, `li`, `ri`), value lists, class names, data, and big data (`db`,
//! version 1.4 and up). Offsets are relative to the first bin; 0xFFFFFFFF
//! is "none".

use std::collections::HashMap;

use crate::tree::{BootId, KeyParts, Marks, Tree, Value, flags};
use crate::{Error, KeyId, ROOT, limits};

const BASE: usize = 4096;
const BIN: usize = 4096;
const NONE: u32 = u32::MAX;
/// The most a data cell holds before version 1.4 splits it (`db`).
const BIG: usize = 16344;
/// Bounds that keep a malformed file from running away.
const MAX_KEYS: usize = 1 << 20;
const MAX_DEPTH: usize = 512;

// nk flags.
const KEY_VOLATILE: u16 = 0x0001;
const KEY_HIVE_ENTRY: u16 = 0x0004;
const KEY_NO_DELETE: u16 = 0x0008;
const KEY_SYM_LINK: u16 = 0x0010;
const KEY_COMP_NAME: u16 = 0x0020;
// vk flags.
const VALUE_COMP_NAME: u16 = 0x0001;

fn bad(m: &str) -> Error {
    Error::Corrupt(format!("hive file: {m}"))
}

/// A hive file, read.
#[derive(Debug)]
pub struct Hive {
    /// The minor version (3 for `REG_STANDARD_FORMAT`, 5 for the latest).
    pub minor: u32,
    /// The root key's own name (the saved key's, or an application hive's GUID).
    pub root_name: Vec<u16>,
    /// The base block's file name (its last 31 characters).
    pub file_name: Vec<u16>,
    pub tree: Tree,
}

/// Is `bytes` a hive file at all (its signature)? Anything else is
/// `STATUS_REGISTRY_IO_FAILED` to the caller, not corruption (D308).
pub fn is_hive(bytes: &[u8]) -> bool {
    bytes.len() >= BASE && &bytes[..4] == b"regf"
}

fn checksum(base: &[u8]) -> u32 {
    let mut x = 0u32;
    for i in 0..127 {
        x ^= u32::from_le_bytes(base[i * 4..i * 4 + 4].try_into().expect("4"));
    }
    match x {
        0 => 1,
        u32::MAX => u32::MAX - 1,
        x => x,
    }
}

struct Reader<'a> {
    bins: &'a [u8],
    minor: u32,
    seen: std::collections::HashSet<u32>,
}

impl<'a> Reader<'a> {
    /// The cell at `off`: its bytes after the size field.
    fn cell(&self, off: u32) -> Result<&'a [u8], Error> {
        let o = off as usize;
        if off == NONE || o + 4 > self.bins.len() || !o.is_multiple_of(8) {
            return Err(bad("a cell offset out of the bins"));
        }
        let size = i32::from_le_bytes(self.bins[o..o + 4].try_into().expect("4"));
        let n = size.unsigned_abs() as usize;
        if size >= 0 || n < 8 || o + n > self.bins.len() {
            return Err(bad("a cell that is free or runs past the bins"));
        }
        Ok(&self.bins[o + 4..o + n])
    }

    fn u16(c: &[u8], at: usize) -> Result<u16, Error> {
        c.get(at..at + 2).map(|b| u16::from_le_bytes(b.try_into().expect("2"))).ok_or_else(|| bad("a short cell"))
    }

    fn u32(c: &[u8], at: usize) -> Result<u32, Error> {
        c.get(at..at + 4).map(|b| u32::from_le_bytes(b.try_into().expect("4"))).ok_or_else(|| bad("a short cell"))
    }

    fn name(raw: &[u8], compressed: bool) -> Result<Vec<u16>, Error> {
        if compressed {
            Ok(raw.iter().map(|&b| u16::from(b)).collect())
        } else if raw.len().is_multiple_of(2) {
            Ok(raw.as_chunks::<2>().0.iter().map(|&c| u16::from_le_bytes(c)).collect())
        } else {
            Err(bad("an odd UTF-16 name"))
        }
    }

    /// The subkey offsets of an index cell (`lf`, `lh`, `li`, `ri`).
    fn subkeys(&self, off: u32, depth: usize, out: &mut Vec<u32>) -> Result<(), Error> {
        if depth > 2 {
            return Err(bad("an index nested too deep"));
        }
        let c = self.cell(off)?;
        let n = Self::u16(c, 2)? as usize;
        match c.get(..2) {
            Some(b"lf") | Some(b"lh") => {
                for i in 0..n {
                    out.push(Self::u32(c, 4 + 8 * i)?);
                }
            }
            Some(b"li") => {
                for i in 0..n {
                    out.push(Self::u32(c, 4 + 4 * i)?);
                }
            }
            Some(b"ri") => {
                for i in 0..n {
                    self.subkeys(Self::u32(c, 4 + 4 * i)?, depth + 1, out)?;
                }
            }
            _ => return Err(bad("an unknown subkey index")),
        }
        if out.len() > MAX_KEYS {
            return Err(bad("too many keys"));
        }
        Ok(())
    }

    fn value(&self, off: u32) -> Result<Value, Error> {
        let c = self.cell(off)?;
        if c.get(..2) != Some(b"vk") {
            return Err(bad("a value that is not vk"));
        }
        let nl = Self::u16(c, 2)? as usize;
        let size = Self::u32(c, 4)?;
        let data_off = Self::u32(c, 8)?;
        let ty = Self::u32(c, 12)?;
        let fl = Self::u16(c, 16)?;
        let name = Self::name(
            c.get(20..20 + nl).ok_or_else(|| bad("a value name past its cell"))?,
            fl & VALUE_COMP_NAME != 0,
        )?;
        let n = (size & 0x7FFF_FFFF) as usize;
        if n > limits::VALUE_DATA {
            return Err(bad("value data too large"));
        }
        let data = if size & 0x8000_0000 != 0 {
            if n > 4 {
                return Err(bad("inline data over 4 bytes"));
            }
            data_off.to_le_bytes()[..n].to_vec()
        } else if n == 0 {
            Vec::new()
        } else {
            let d = self.cell(data_off)?;
            if self.minor >= 4 && n > BIG && d.get(..2) == Some(b"db") {
                let count = Self::u16(d, 2)? as usize;
                let list = self.cell(Self::u32(d, 4)?)?;
                let mut out = Vec::with_capacity(n);
                for i in 0..count {
                    let seg = self.cell(Self::u32(list, 4 * i)?)?;
                    let take = (n - out.len()).min(BIG).min(seg.len());
                    out.extend_from_slice(&seg[..take]);
                }
                if out.len() != n {
                    return Err(bad("big data shorter than its size"));
                }
                out
            } else {
                d.get(..n).ok_or_else(|| bad("data past its cell"))?.to_vec()
            }
        };
        Ok(Value { name, ty, data })
    }

    /// Read the key at `off` and its subtree into `out` (preorder).
    fn key(&mut self, off: u32, parent: KeyId, depth: usize, out: &mut Vec<KeyParts>) -> Result<(), Error> {
        if depth > MAX_DEPTH || !self.seen.insert(off) || out.len() >= MAX_KEYS {
            return Err(bad("a key cycle or too deep"));
        }
        let c = self.cell(off)?;
        if c.get(..2) != Some(b"nk") {
            return Err(bad("a key that is not nk"));
        }
        let fl = Self::u16(c, 2)?;
        let last_write = u64::from_le_bytes(c.get(4..12).ok_or_else(|| bad("a short nk"))?.try_into().expect("8"));
        let nsub = Self::u32(c, 20)?;
        let sublist = Self::u32(c, 28)?;
        let nval = Self::u32(c, 36)? as usize;
        let vallist = Self::u32(c, 40)?;
        let sec = Self::u32(c, 44)?;
        let class_off = Self::u32(c, 48)?;
        let marks = Marks {
            subkey_name: (Self::u32(c, 52)? & 0xFFFF) / 2,
            subkey_class: Self::u32(c, 56)? / 2,
            value_name: Self::u32(c, 60)? / 2,
            value_data: Self::u32(c, 64)?,
        };
        let nl = Self::u16(c, 72)? as usize;
        let cl = Self::u16(c, 74)? as usize;
        let name =
            Self::name(c.get(76..76 + nl).ok_or_else(|| bad("a key name past its cell"))?, fl & KEY_COMP_NAME != 0)?;
        let class = if class_off != NONE && cl > 0 {
            let raw = self.cell(class_off)?.get(..cl).ok_or_else(|| bad("a class past its cell"))?;
            Some(Self::name(raw, false)?)
        } else {
            None
        };
        let security = if sec != NONE {
            let s = self.cell(sec)?;
            if s.get(..2) != Some(b"sk") {
                return Err(bad("a security cell that is not sk"));
            }
            let n = Self::u32(s, 16)? as usize;
            Some(s.get(20..20 + n).ok_or_else(|| bad("a descriptor past its cell"))?.to_vec())
        } else {
            None
        };
        let mut values = Vec::with_capacity(nval.min(4096));
        if nval > 0 {
            let list = self.cell(vallist)?;
            for i in 0..nval {
                values.push(self.value(Self::u32(list, 4 * i)?)?);
            }
        }
        let id = out.len() as KeyId + ROOT;
        let mut f = 0;
        if fl & KEY_SYM_LINK != 0 {
            f |= flags::LINK;
        }
        out.push(KeyParts {
            id,
            parent,
            name: if parent == 0 { Vec::new() } else { name },
            class,
            flags: f,
            boot: [0; 16],
            last_write,
            user_flags: 0,
            control_flags: 0,
            security,
            marks: Some(marks),
            values,
        });
        if nsub > 0 && sublist != NONE {
            let mut subs = Vec::new();
            self.subkeys(sublist, 0, &mut subs)?;
            for s in subs {
                // Volatile keys are never in a file; skip any that are.
                let sc = self.cell(s)?;
                if Self::u16(sc, 2)? & KEY_VOLATILE != 0 {
                    continue;
                }
                self.key(s, id, depth + 1, out)?;
            }
        }
        Ok(())
    }
}

/// Read a hive file.
pub fn read(bytes: &[u8]) -> Result<Hive, Error> {
    if !is_hive(bytes) {
        return Err(bad("no regf signature"));
    }
    let base = &bytes[..BASE];
    let u = |at: usize| u32::from_le_bytes(base[at..at + 4].try_into().expect("4"));
    if u(0x1FC) != checksum(base) {
        return Err(bad("base block checksum"));
    }
    let (major, minor, root, size) = (u(0x14), u(0x18), u(0x24), u(0x28) as usize);
    if major != 1 || !(3..=6).contains(&minor) || u(0x1C) != 0 || u(0x20) != 1 {
        return Err(bad("version, type or format"));
    }
    let bins = bytes.get(BASE..BASE + size).ok_or_else(|| bad("bins past the file"))?;
    // Every bin's header.
    let mut at = 0;
    while at < bins.len() {
        let h = bins.get(at..at + 32).ok_or_else(|| bad("a short bin"))?;
        let bsize = u32::from_le_bytes(h[8..12].try_into().expect("4")) as usize;
        if &h[..4] != b"hbin"
            || u32::from_le_bytes(h[4..8].try_into().expect("4")) as usize != at
            || bsize < BIN
            || !bsize.is_multiple_of(BIN)
        {
            return Err(bad("a bin header"));
        }
        at += bsize;
    }
    let mut r = Reader { bins, minor, seen: Default::default() };
    let root_cell = r.cell(root)?;
    let nl = Reader::u16(root_cell, 72)? as usize;
    let fl = Reader::u16(root_cell, 2)?;
    let root_name =
        Reader::name(root_cell.get(76..76 + nl).ok_or_else(|| bad("a short root"))?, fl & KEY_COMP_NAME != 0)?;
    let mut keys = Vec::new();
    r.key(root, 0, 0, &mut keys)?;
    let next = keys.len() as KeyId + ROOT;
    let tree = Tree::from_keys(keys, next, 0)?;
    let file_name: Vec<u16> =
        base[0x30..0x70].as_chunks::<2>().0.iter().map(|&c| u16::from_le_bytes(c)).take_while(|&c| c != 0).collect();
    Ok(Hive { minor, root_name, file_name, tree })
}

/// What a writer needs to know beyond the tree.
#[derive(Debug)]
pub struct Write<'a> {
    /// 3 (`REG_STANDARD_FORMAT`) or 5 (`REG_LATEST_FORMAT`).
    pub minor: u32,
    /// The root key's name in the file.
    pub root_name: &'a [u16],
    /// The base block's file name (its last 31 characters are kept).
    pub file_name: &'a [u16],
    /// The FILETIME of the base block.
    pub time: u64,
}

/// The cells of a file being written.
struct Bins {
    data: Vec<u8>,
    /// The current bin's start and its end.
    bin: usize,
    end: usize,
}

impl Bins {
    fn new() -> Bins {
        let mut b = Bins { data: Vec::new(), bin: 0, end: 0 };
        b.open(BIN);
        b
    }

    fn open(&mut self, size: usize) {
        self.close();
        let at = self.data.len();
        self.data.resize(at + size, 0);
        self.data[at..at + 4].copy_from_slice(b"hbin");
        self.data[at + 4..at + 8].copy_from_slice(&(at as u32).to_le_bytes());
        self.data[at + 8..at + 12].copy_from_slice(&(size as u32).to_le_bytes());
        self.bin = at;
        self.end = at + 32;
    }

    /// End the current bin: its free space is one free cell.
    fn close(&mut self) {
        if self.data.is_empty() {
            return;
        }
        let bin_end =
            self.bin + u32::from_le_bytes(self.data[self.bin + 8..self.bin + 12].try_into().expect("4")) as usize;
        if self.end < bin_end {
            let free = (bin_end - self.end) as i32;
            self.data[self.end..self.end + 4].copy_from_slice(&free.to_le_bytes());
            self.end = bin_end;
        }
    }

    /// Place a cell of `body` bytes; its offset.
    fn put(&mut self, body: &[u8]) -> u32 {
        let size = (body.len() + 4).div_ceil(8) * 8;
        let bin_end =
            self.bin + u32::from_le_bytes(self.data[self.bin + 8..self.bin + 12].try_into().expect("4")) as usize;
        if self.end + size > bin_end {
            self.open((size + 32).div_ceil(BIN) * BIN);
        }
        let at = self.end;
        self.data[at..at + 4].copy_from_slice(&(-(size as i32)).to_le_bytes());
        self.data[at + 4..at + 4 + body.len()].copy_from_slice(body);
        self.end += size;
        at as u32
    }

    fn patch(&mut self, cell: u32, at: usize, v: u32) {
        let o = cell as usize + 4 + at;
        self.data[o..o + 4].copy_from_slice(&v.to_le_bytes());
    }
}

/// Latin-1 if every unit fits, else UTF-16: (bytes, compressed).
fn name_bytes(name: &[u16]) -> (Vec<u8>, bool) {
    if name.iter().all(|&c| c <= 0xFF) {
        (name.iter().map(|&c| c as u8).collect(), true)
    } else {
        (name.iter().flat_map(|c| c.to_le_bytes()).collect(), false)
    }
}

/// `lh`'s hash: ×37 over the upcased units (D309's table).
fn lh_hash(name: &[u16]) -> u32 {
    name.iter().fold(0u32, |h, &c| h.wrapping_mul(37).wrapping_add(u32::from(rtl::case::upcase(c))))
}

/// `lf`'s hash: the first four units as stored, zero-padded.
fn lf_hash(name: &[u16]) -> [u8; 4] {
    let mut h = [0u8; 4];
    for (i, &c) in name.iter().take(4).enumerate() {
        h[i] = c as u8;
    }
    h
}

/// Write the key `top` of `tree` and its persistent subtree as a hive
/// file. `security(id)` gives a key's descriptor (its own or inherited).
pub fn write(tree: &Tree, top: KeyId, w: &Write<'_>, security: &dyn Fn(KeyId) -> Vec<u8>) -> Result<Vec<u8>, Error> {
    if tree.key(top).is_none() {
        return Err(Error::KeyDeleted);
    }
    let mut bins = Bins::new();
    let mut sks: HashMap<Vec<u8>, (u32, u32)> = HashMap::new();
    let root = write_key(tree, top, NONE, true, w, security, &mut bins, &mut sks)?;
    // Link the security cells in a ring, with their reference counts.
    let mut order: Vec<(u32, u32)> = sks.values().copied().collect();
    order.sort();
    for (i, &(cell, refs)) in order.iter().enumerate() {
        let next = order[(i + 1) % order.len()].0;
        let prev = order[(i + order.len() - 1) % order.len()].0;
        bins.patch(cell, 4, next);
        bins.patch(cell, 8, prev);
        bins.patch(cell, 12, refs);
    }
    bins.close();
    let mut out = vec![0u8; BASE];
    out[..4].copy_from_slice(b"regf");
    let put = |out: &mut Vec<u8>, at: usize, v: u32| out[at..at + 4].copy_from_slice(&v.to_le_bytes());
    put(&mut out, 0x04, 1);
    put(&mut out, 0x08, 1);
    out[0x0C..0x14].copy_from_slice(&w.time.to_le_bytes());
    put(&mut out, 0x14, 1);
    put(&mut out, 0x18, w.minor);
    put(&mut out, 0x1C, 0);
    put(&mut out, 0x20, 1);
    put(&mut out, 0x24, root);
    put(&mut out, 0x28, bins.data.len() as u32);
    put(&mut out, 0x2C, 1);
    let tail = &w.file_name[w.file_name.len().saturating_sub(31)..];
    for (i, c) in tail.iter().enumerate() {
        out[0x30 + 2 * i..0x32 + 2 * i].copy_from_slice(&c.to_le_bytes());
    }
    out[0xA8..0xAC].copy_from_slice(b"rmtm");
    let sum = checksum(&out);
    put(&mut out, 0x1FC, sum);
    out.extend(bins.data);
    Ok(out)
}

#[allow(clippy::too_many_arguments)]
fn write_key(
    tree: &Tree,
    id: KeyId,
    parent: u32,
    is_root: bool,
    w: &Write<'_>,
    security: &dyn Fn(KeyId) -> Vec<u8>,
    bins: &mut Bins,
    sks: &mut HashMap<Vec<u8>, (u32, u32)>,
) -> Result<u32, Error> {
    let k = tree.key(id).ok_or(Error::KeyDeleted)?;
    let name: &[u16] = if is_root { w.root_name } else { k.name() };
    let (nb, compressed) = name_bytes(name);
    let mut fl = if compressed { KEY_COMP_NAME } else { 0 };
    if is_root {
        fl |= KEY_HIVE_ENTRY | KEY_NO_DELETE;
    }
    if k.is_link() {
        fl |= KEY_SYM_LINK;
    }
    let m = k.marks();
    let mut nk = Vec::with_capacity(76 + nb.len());
    nk.extend(b"nk");
    nk.extend(fl.to_le_bytes());
    nk.extend(k.last_write().to_le_bytes());
    nk.extend(0u32.to_le_bytes()); // access bits
    nk.extend(parent.to_le_bytes());
    nk.extend([0u8; 4]); // subkeys (patched)
    nk.extend(0u32.to_le_bytes()); // volatile subkeys
    nk.extend(NONE.to_le_bytes()); // subkey list (patched)
    nk.extend(NONE.to_le_bytes()); // volatile subkey list
    nk.extend((k.values().len() as u32).to_le_bytes());
    nk.extend(NONE.to_le_bytes()); // value list (patched)
    nk.extend(NONE.to_le_bytes()); // security (patched)
    nk.extend(NONE.to_le_bytes()); // class (patched)
    nk.extend((m.subkey_name * 2).to_le_bytes());
    nk.extend((m.subkey_class * 2).to_le_bytes());
    nk.extend((m.value_name * 2).to_le_bytes());
    nk.extend(m.value_data.to_le_bytes());
    nk.extend(0u32.to_le_bytes()); // work var
    nk.extend((nb.len() as u16).to_le_bytes());
    let class = k.class().unwrap_or(&[]);
    nk.extend(((class.len() * 2) as u16).to_le_bytes());
    nk.extend(&nb);
    let me = bins.put(&nk);
    // Security: one cell per distinct descriptor.
    let sd = security(id);
    let sk = match sks.get_mut(&sd) {
        Some(e) => {
            e.1 += 1;
            e.0
        }
        None => {
            let mut c = Vec::with_capacity(20 + sd.len());
            c.extend(b"sk");
            c.extend([0u8; 2]);
            c.extend([0u8; 12]); // flink, blink, refs (patched)
            c.extend((sd.len() as u32).to_le_bytes());
            c.extend(&sd);
            let at = bins.put(&c);
            sks.insert(sd, (at, 1));
            at
        }
    };
    bins.patch(me, 44, sk);
    if !class.is_empty() {
        let cb: Vec<u8> = class.iter().flat_map(|c| c.to_le_bytes()).collect();
        let at = bins.put(&cb);
        bins.patch(me, 48, at);
    }
    // Values.
    if !k.values().is_empty() {
        let mut offs = Vec::with_capacity(k.values().len());
        for v in k.values() {
            offs.push(write_value(v, w.minor, bins));
        }
        let list: Vec<u8> = offs.iter().flat_map(|o| o.to_le_bytes()).collect();
        let at = bins.put(&list);
        bins.patch(me, 40, at);
    }
    // Persistent subkeys, in enumeration order (by upcased name).
    let subs: Vec<KeyId> = k.subkeys().filter(|&s| tree.key(s).is_some_and(|c| !c.is_volatile())).collect();
    if !subs.is_empty() {
        let mut entries = Vec::with_capacity(subs.len());
        for s in &subs {
            let off = write_key(tree, *s, me, false, w, security, bins, sks)?;
            entries.push((off, tree.key(*s).expect("listed").name().to_vec()));
        }
        let index = |chunk: &[(u32, Vec<u16>)]| -> Vec<u8> {
            let mut c = Vec::with_capacity(4 + 8 * chunk.len());
            c.extend(if w.minor >= 5 { b"lh" } else { b"lf" });
            c.extend((chunk.len() as u16).to_le_bytes());
            for (off, name) in chunk {
                c.extend(off.to_le_bytes());
                if w.minor >= 5 {
                    c.extend(lh_hash(name).to_le_bytes());
                } else {
                    c.extend(lf_hash(name));
                }
            }
            c
        };
        const CHUNK: usize = 1000;
        let at = if entries.len() <= CHUNK {
            let c = index(&entries);
            bins.put(&c)
        } else {
            let lists: Vec<u32> = entries
                .chunks(CHUNK)
                .map(|ch| {
                    let c = index(ch);
                    bins.put(&c)
                })
                .collect();
            let mut ri = Vec::new();
            ri.extend(b"ri");
            ri.extend((lists.len() as u16).to_le_bytes());
            for l in lists {
                ri.extend(l.to_le_bytes());
            }
            bins.put(&ri)
        };
        bins.patch(me, 20, subs.len() as u32);
        bins.patch(me, 28, at);
    }
    Ok(me)
}

fn write_value(v: &Value, minor: u32, bins: &mut Bins) -> u32 {
    let (nb, compressed) = name_bytes(&v.name);
    let n = v.data.len() as u32;
    let (size, off) = if v.data.len() <= 4 {
        let mut inline = [0u8; 4];
        inline[..v.data.len()].copy_from_slice(&v.data);
        (n | 0x8000_0000, u32::from_le_bytes(inline))
    } else if minor >= 4 && v.data.len() > BIG {
        let segs: Vec<u32> = v.data.chunks(BIG).map(|c| bins.put(c)).collect();
        let list: Vec<u8> = segs.iter().flat_map(|o| o.to_le_bytes()).collect();
        let list_at = bins.put(&list);
        let mut db = Vec::new();
        db.extend(b"db");
        db.extend((segs.len() as u16).to_le_bytes());
        db.extend(list_at.to_le_bytes());
        (n, bins.put(&db))
    } else {
        (n, bins.put(&v.data))
    };
    let mut vk = Vec::with_capacity(20 + nb.len());
    vk.extend(b"vk");
    vk.extend((nb.len() as u16).to_le_bytes());
    vk.extend(size.to_le_bytes());
    vk.extend(off.to_le_bytes());
    vk.extend(v.ty.to_le_bytes());
    vk.extend((if compressed && !v.name.is_empty() { VALUE_COMP_NAME } else { 0 }).to_le_bytes());
    vk.extend([0u8; 2]);
    vk.extend(&nb);
    bins.put(&vk)
}

/// A new, empty hive file: what `RegLoadAppKey` creates for a missing file
/// (D308: version 1.3, the root named `root_name`).
pub fn empty(root_name: &[u16], file_name: &[u16], time: u64, sd: &[u8]) -> Vec<u8> {
    let tree = Tree::new(time);
    let w = Write { minor: 3, root_name, file_name, time };
    write(&tree, ROOT, &w, &|_| sd.to_vec()).expect("the root exists")
}

/// A tree read from a file as the hive a loaded key mounts (its volatile
/// keys none, its boot zero).
pub fn boot() -> BootId {
    [0; 16]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The files Windows saved in native run r4 (`hive-hex-<label>` lines,
    /// all-zero 64-byte lines left out).
    fn native(label: &str) -> Vec<u8> {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../docs/m9-evidence/task19-hive-a-r1-windows/m9_registry_hive_probe-stdout.txt"
        );
        let text = std::fs::read_to_string(path).unwrap();
        let mut size = 0;
        let mut chunks = Vec::new();
        for line in text.lines() {
            if let Some(rest) = line.strip_prefix(&format!("observe hive-dump-size-{label} ")) {
                size = rest.trim().parse().unwrap();
            }
            if let Some(rest) = line.strip_prefix(&format!("observe hive-hex-{label} 0x")) {
                let (off, hex) = rest.split_once(' ').unwrap();
                let off = usize::from_str_radix(off, 16).unwrap();
                let bytes: Vec<u8> =
                    (0..hex.len()).step_by(2).map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap()).collect();
                chunks.push((off, bytes));
            }
        }
        let mut out = vec![0u8; size];
        for (off, b) in chunks {
            out[off..off + b.len()].copy_from_slice(&b);
        }
        out
    }

    fn u(s: &str) -> Vec<u16> {
        s.encode_utf16().collect()
    }

    /// What the probe's `fill_save_tree` made (less its volatile key).
    fn check_probe_tree(h: &Hive) {
        let t = &h.tree;
        let root = t.root();
        assert_eq!(h.root_name, u("hive"));
        let names: Vec<String> = root.values().iter().map(|v| String::from_utf16_lossy(&v.name)).collect();
        assert_eq!(names, ["", "dw", "tiny", "zero", "qw", "Été", "medium", "bigdata"]);
        let v = |n: &str| root.value(&u(n)).unwrap();
        assert_eq!(v("dw").data, 0x0102_0304u32.to_le_bytes());
        assert_eq!(v("tiny").data, b"ab");
        assert!(v("zero").data.is_empty());
        assert_eq!(v("qw").data, b"12345678");
        assert_eq!(v("medium").data, (0..3000u32).map(|i| (i * 7) as u8).collect::<Vec<_>>());
        assert_eq!(v("bigdata").data, (0..20000u32).map(|i| (i * 13 + 1) as u8).collect::<Vec<_>>());
        assert_eq!(v("").data, "root default\0".encode_utf16().flat_map(u16::to_le_bytes).collect::<Vec<_>>());
        let subs: Vec<String> = root.subkeys().map(|id| String::from_utf16_lossy(t.key(id).unwrap().name())).collect();
        assert_eq!(subs.len(), 32, "Alpha, k00..k29, LinkKey: the volatile key is not saved");
        assert_eq!(subs[0], "Alpha");
        assert_eq!(subs[31], "LinkKey");
        let alpha = t.key(root.child(&u("Alpha")).unwrap()).unwrap();
        assert_eq!(alpha.class(), Some(&u("AlphaClass")[..]));
        let beta = t.key(alpha.child(&u("beta")).unwrap()).unwrap();
        assert_eq!(
            beta.value(&u("s")).unwrap().data,
            "deep\0".encode_utf16().flat_map(u16::to_le_bytes).collect::<Vec<_>>()
        );
        let link = t.key(root.child(&u("LinkKey")).unwrap()).unwrap();
        assert!(link.is_link());
        assert_eq!(root.marks(), Marks { subkey_name: 11, subkey_class: 10, value_name: 7, value_data: 20000 });
        assert_eq!(root.security().map(<[u8]>::len), Some(172));
    }

    #[test]
    fn reads_the_files_windows_saved() {
        for (label, minor) in [("std", 3), ("latest", 5)] {
            let h = read(&native(label)).unwrap();
            assert_eq!(h.minor, minor, "{label}");
            check_probe_tree(&h);
        }
        let app = read(&native("new-app")).unwrap();
        assert_eq!(app.minor, 3);
        assert_eq!(app.tree.key_count(), 1);
        assert_eq!(String::from_utf16_lossy(&app.root_name).len(), 38, "a {{GUID}}");
        assert!(String::from_utf16_lossy(&app.file_name).ends_with("-new-app.hiv"));
    }

    #[test]
    fn what_it_writes_reads_back_in_both_versions() {
        for label in ["std", "latest"] {
            let h = read(&native(label)).unwrap();
            for minor in [3, 5] {
                let sd = h.tree.root().security().unwrap().to_vec();
                let w = Write { minor, root_name: &h.root_name, file_name: &u("x.hiv"), time: 7 };
                let bytes = write(&h.tree, ROOT, &w, &|_| sd.clone()).unwrap();
                assert_eq!(bytes.len() % 4096, 0);
                let back = read(&bytes).unwrap();
                assert_eq!(back.minor, minor);
                check_probe_tree(&back);
                assert_eq!(&back.file_name, &u("x.hiv"));
            }
        }
    }

    #[test]
    fn the_native_base_block_and_headers_match_ours() {
        let n = native("latest");
        let h = read(&n).unwrap();
        let sd = h.tree.root().security().unwrap().to_vec();
        let w = Write {
            minor: 5,
            root_name: &h.root_name,
            file_name: &[],
            time: u64::from_le_bytes(n[12..20].try_into().unwrap()),
        };
        let ours = write(&h.tree, ROOT, &w, &|_| sd.clone()).unwrap();
        // The fields that do not depend on layout: signature, sequences,
        // time, versions, type, format, root offset, clustering.
        for (at, len) in [(0, 0x24), (0x2C, 4)] {
            assert_eq!(&ours[at..at + len], &n[at..at + len], "base block at {at:#x}");
        }
        assert_eq!(&ours[4096..4100], b"hbin");
        assert_eq!(u32::from_le_bytes(ours[0x24..0x28].try_into().unwrap()), 0x20, "the root is the first cell");
    }

    #[test]
    fn malformed_files_are_refused() {
        let good = native("std");
        assert!(read(&good[..100]).is_err());
        let mut b = good.clone();
        b[0x100] ^= 1;
        assert!(matches!(read(&b), Err(Error::Corrupt(_))), "checksum");
        let mut b = good.clone();
        b[4096] = b'x';
        assert!(read(&b).is_err(), "a bin header");
        // A key whose subkey list points back at itself.
        let mut b = good.clone();
        let root = 4096 + 0x20 + 4;
        let sublist = u32::from_le_bytes(b[root + 28..root + 32].try_into().unwrap()) as usize;
        b[4096 + sublist + 4 + 4..4096 + sublist + 4 + 8].copy_from_slice(&0x20u32.to_le_bytes());
        assert!(read(&b).is_err(), "a cycle");
        assert!(!is_hive(b"[boot loader]\r\n"));
        // Every single-byte change of the bins either reads or is refused:
        // never a panic.
        for i in (4096..good.len()).step_by(97) {
            let mut b = good.clone();
            b[i] = b[i].wrapping_add(0x5A);
            let _ = read(&b);
        }
    }

    #[test]
    fn an_empty_hive_reads_back() {
        let sd = vec![1, 0, 4, 0x80, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
        let name = u("{11111111-2222-3333-4444-555555555555}");
        let b = empty(&name, &u(r"C:\x\app.hiv"), 9, &sd);
        assert_eq!(b.len(), 8192, "one base block and one bin, as r4's new application hive");
        let h = read(&b).unwrap();
        assert_eq!((h.minor, h.tree.key_count()), (3, 1));
        assert_eq!(h.root_name, name);
    }
}
