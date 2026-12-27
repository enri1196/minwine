//! What the services, LSA, credential and event log functions share (M11,
//! D1308): a program's strings copied in, registry values of the prefix
//! read and written, and answers with strings packed into one buffer.

use alloc::vec::Vec;

use guest_common::ptr::{self, GuestPtr, GuestSlice, PTR_BYTES, addr_of};

use crate::Sub;
use crate::engine::{self, Secret};
use crate::imports::{self as k, LocalBlock, ProcessHeap, SecretHeap};
use crate::keyset::{self, Part};

pub type Units = Vec<u16, ProcessHeap>;
pub type Bytes = Vec<u8, ProcessHeap>;

pub const HKCU: u64 = 0xFFFF_FFFF_8000_0001;
pub const HKLM: u64 = 0xFFFF_FFFF_8000_0002;
pub const NO_MEMORY: u32 = 8;
const FILE_NOT_FOUND: u32 = 2;
/// The longest value read: what no value written here comes near.
const MAX_VALUE: usize = 1 << 20;
/// The longest list of strings taken, in units.
const MAX_LIST: usize = 1 << 15;

pub const REG_SZ: u32 = 1;
pub const REG_EXPAND_SZ: u32 = 2;
pub const REG_BINARY: u32 = 3;
pub const REG_DWORD: u32 = 4;
pub const REG_MULTI_SZ: u32 = 7;

pub fn fail(e: u32) -> u32 {
    k::SetLastError(e);
    0
}

/// `BOOL` of a result, the error set.
pub fn done(r: Result<(), u32>) -> u32 {
    match r {
        Ok(()) => 1,
        Err(e) => fail(e),
    }
}

pub fn new_units() -> Units {
    Vec::new_in(ProcessHeap::new())
}

pub fn new_bytes() -> Bytes {
    Vec::new_in(ProcessHeap::new())
}

pub fn copy_units(s: &[u16]) -> Result<Units, u32> {
    let mut v = new_units();
    v.try_reserve_exact(s.len()).map_err(|_| NO_MEMORY)?;
    v.extend_from_slice(s);
    Ok(v)
}

/// `n` units of the program at `p`.
pub fn units(p: u64, n: usize) -> Result<Units, u32> {
    chars(p, false, n)
}

/// `n` characters of the program at `p`, ANSI (code page 1252) or UTF-16.
pub fn chars(p: u64, ansi: bool, n: usize) -> Result<Units, u32> {
    let mut v = new_units();
    v.try_reserve_exact(n).map_err(|_| NO_MEMORY)?;
    v.extend((0..n).map(|i| unit(p, i, ansi)));
    Ok(v)
}

/// The same for a text that is a secret, as UTF-16 bytes.
pub fn secret_chars(p: u64, ansi: bool, n: usize) -> Result<Secret, u32> {
    let mut v = engine::secret(2 * n).ok_or(NO_MEMORY)?;
    v.as_chunks_mut::<2>().0.iter_mut().enumerate().for_each(|(i, b)| *b = unit(p, i, ansi).to_le_bytes());
    Ok(v)
}

/// A registry key's name for something whose own may be too long for one or
/// hold a `\\`: the SHA-256, in hexadecimal, of the name in upper case.
/// `None` without memory.
pub fn hashed(name: &[u16]) -> Option<[u16; 64]> {
    let mut b = new_bytes();
    b.try_reserve_exact(2 * name.len()).ok()?;
    b.extend(name.iter().flat_map(|&u| rtl::case::upcase(u).to_le_bytes()));
    let mut hash = [0u8; 32];
    cng::hash::HashAlg::Sha256.digest(&[&b], &mut hash);
    let mut text = [0; 64];
    let digits = hash.iter().flat_map(|&h| [h >> 4, h & 15]);
    text.iter_mut().zip(digits).for_each(|(t, d)| *t = b"0123456789abcdef"[usize::from(d)].into());
    Some(text)
}

/// The unit at index `i` of a string of a program: ANSI (code page 1252,
/// D48) or UTF-16.
fn unit(p: u64, i: usize, ansi: bool) -> u16 {
    if ansi {
        rtl::cp1252::to_unicode(GuestPtr::<u8>::new(p).add(i).read())
    } else {
        GuestPtr::<u16>::new(p).add(i).read()
    }
}

/// The program's string at `p` without its NUL, `None` for NULL; one longer
/// than `max` units is the error `long`.
pub fn text(p: u64, ansi: bool, max: usize, long: u32) -> Result<Option<Units>, u32> {
    if p == 0 {
        return Ok(None);
    }
    let mut v = new_units();
    for i in 0.. {
        match unit(p, i, ansi) {
            0 => break,
            _ if i == max => return Err(long),
            u => {
                v.try_reserve(1).map_err(|_| NO_MEMORY)?;
                v.push(u);
            }
        }
    }
    Ok(Some(v))
}

/// The program's double-NUL-terminated list at `p`, each string with its
/// NUL; `None` for NULL.
pub fn list(p: u64, ansi: bool, long: u32) -> Result<Option<Units>, u32> {
    if p == 0 {
        return Ok(None);
    }
    let mut v = new_units();
    for i in 0..MAX_LIST {
        let u = unit(p, i, ansi);
        if u == 0 && v.last().is_none_or(|&l| l == 0) {
            return Ok(Some(v));
        }
        v.try_reserve(1).map_err(|_| NO_MEMORY)?;
        v.push(u);
    }
    Err(long)
}

/// `n` bytes of the program at `p`.
pub fn bytes(p: u64, n: usize) -> Result<Bytes, u32> {
    let mut v = new_bytes();
    v.try_reserve_exact(n).map_err(|_| NO_MEMORY)?;
    v.resize(n, 0);
    if n != 0 {
        ptr::read_bytes_into(GuestPtr::new(p), &mut v);
    }
    Ok(v)
}

/// A value's name with its NUL.
struct Name([u16; 48]);

impl Name {
    fn new(s: &str) -> Name {
        let mut w = [0; 48];
        w[..47].iter_mut().zip(s.bytes()).for_each(|(w, b)| *w = b.into());
        Name(w)
    }

    fn at(&self) -> u64 {
        self.0.as_ptr() as u64
    }
}

/// An open registry key.
pub struct Key(Sub);

const KEY_WOW64_64KEY: u32 = 0x100;
/// Programs of either width share what is stored here: both have the 64-bit
/// view.
const KEY_READ: u32 = 0x2_0019 | KEY_WOW64_64KEY;
const KEY_WRITE: u32 = 0x2_0006 | KEY_WOW64_64KEY;

impl Key {
    pub fn open(root: u64, path: &[Part], write: bool) -> Result<Key, u32> {
        let p = keyset::units(path).ok_or(NO_MEMORY)?;
        let mut h = 0u64;
        let access = KEY_READ | if write { KEY_WRITE } else { 0 };
        match k::RegOpenKeyExW(root, p.as_ptr() as u64, 0, access, addr_of(&mut h)) {
            0 => Ok(Key(Sub { h, owned: true })),
            e => Err(e),
        }
    }

    /// The key, made when it is not there, and whether it was made.
    pub fn create(root: u64, path: &[Part]) -> Result<(Key, bool), u32> {
        Self::make(root, path, 0)
    }

    /// The same for a key that is gone when the computer starts again; the
    /// key above it must be there.
    pub fn create_volatile(root: u64, path: &[Part]) -> Result<Key, u32> {
        /// `REG_OPTION_VOLATILE`.
        const VOLATILE: u32 = 1;
        Self::make(root, path, VOLATILE).map(|k| k.0)
    }

    fn make(root: u64, path: &[Part], options: u32) -> Result<(Key, bool), u32> {
        let p = keyset::units(path).ok_or(NO_MEMORY)?;
        let (mut h, mut disposition) = (0u64, 0u32);
        let (out, d) = (addr_of(&mut h), addr_of(&mut disposition));
        match k::RegCreateKeyExW(root, p.as_ptr() as u64, 0, 0, options, KEY_READ | KEY_WRITE, 0, out, d) {
            0 => Ok((Key(Sub { h, owned: true }), disposition == 1)),
            e => Err(e),
        }
    }

    /// Value `name`'s type and data; `None` when it is not there, or longer
    /// than any this DLL writes.
    pub fn value(&self, name: &str) -> Option<(u32, Bytes)> {
        let name = Name::new(name);
        let (mut ty, mut size) = (0u32, 0u32);
        for _ in 0..4 {
            let mut v = new_bytes();
            v.try_reserve_exact(size as usize).ok()?;
            v.resize(size as usize, 0);
            let at = if v.is_empty() { 0 } else { v.as_mut_ptr() as u64 };
            match k::RegQueryValueExW(self.0.h, name.at(), 0, addr_of(&mut ty), at, addr_of(&mut size)) {
                0 if size as usize <= v.len() => {
                    v.truncate(size as usize);
                    return Some((ty, v));
                }
                // The size alone, or a value that has grown.
                0 | 234 if size as usize <= MAX_VALUE => {}
                _ => return None,
            }
        }
        None
    }

    pub fn dword(&self, name: &str) -> Option<u32> {
        let (ty, v) = self.value(name)?;
        (ty == REG_DWORD).then(|| v.as_slice().try_into().ok().map(u32::from_le_bytes)).flatten()
    }

    fn wide(&self, name: &str, types: &[u32]) -> Option<Units> {
        let (ty, b) = self.value(name)?;
        if !types.contains(&ty) {
            return None;
        }
        let mut v = new_units();
        v.try_reserve_exact(b.len() / 2).ok()?;
        v.extend(b.as_chunks::<2>().0.iter().map(|&c| u16::from_le_bytes(c)));
        Some(v)
    }

    /// A string value without its NUL.
    pub fn string(&self, name: &str) -> Option<Units> {
        let mut v = self.wide(name, &[REG_SZ, REG_EXPAND_SZ])?;
        let n = v.iter().position(|&u| u == 0).unwrap_or(v.len());
        v.truncate(n);
        Some(v)
    }

    /// A list of strings, each with its NUL.
    pub fn strings(&self, name: &str) -> Option<Units> {
        let raw = self.wide(name, &[REG_MULTI_SZ])?;
        let mut v = new_units();
        v.try_reserve_exact(raw.len() + 1).ok()?;
        for s in rtl::scm::strings(&raw) {
            v.extend_from_slice(s);
            v.push(0);
        }
        Some(v)
    }

    pub fn binary(&self, name: &str) -> Option<Bytes> {
        self.value(name).filter(|v| v.0 == REG_BINARY).map(|v| v.1)
    }

    pub fn set(&self, name: &str, ty: u32, data: &[u8]) -> Result<(), u32> {
        let size = u32::try_from(data.len()).map_err(|_| 87u32)?;
        match k::RegSetValueExW(self.0.h, Name::new(name).at(), 0, ty, data.as_ptr() as u64, size) {
            0 => Ok(()),
            e => Err(e),
        }
    }

    pub fn set_dword(&self, name: &str, v: u32) -> Result<(), u32> {
        self.set(name, REG_DWORD, &v.to_le_bytes())
    }

    /// A string (`ty` `REG_SZ` or `REG_EXPAND_SZ`) or a list, whose strings
    /// end with their NULs already.
    pub fn set_text(&self, name: &str, ty: u32, s: &[u16]) -> Result<(), u32> {
        let mut b = new_bytes();
        b.try_reserve_exact(2 * s.len() + 2).map_err(|_| NO_MEMORY)?;
        b.extend(s.iter().flat_map(|u| u.to_le_bytes()));
        b.extend([0, 0]);
        self.set(name, ty, &b)
    }

    /// Delete a value; one that is not there is no error.
    pub fn remove(&self, name: &str) -> Result<(), u32> {
        match k::RegDeleteValueW(self.0.h, Name::new(name).at()) {
            0 | FILE_NOT_FOUND => Ok(()),
            e => Err(e),
        }
    }

    /// The name of subkey `i`.
    pub fn child(&self, i: u32) -> Option<Units> {
        let mut buf = [0u16; 256];
        let mut n = buf.len() as u32;
        if k::RegEnumKeyExW(self.0.h, i, buf.as_mut_ptr() as u64, addr_of(&mut n), 0, 0, 0, 0) != 0 {
            return None;
        }
        copy_units(buf.get(..n as usize)?).ok()
    }
}

/// Delete a key and all below it.
pub fn delete_tree(root: u64, path: &[Part]) -> Result<(), u32> {
    let ok = |e| if e == 0 { Ok(()) } else { Err(e) };
    // `RegDeleteTreeW` with a path has no way to name the 64-bit view.
    let k = Key::open(root, path, true)?;
    ok(k::RegDeleteTreeW(k.0.h, 0))?;
    drop(k);
    let p = keyset::units(path).ok_or(NO_MEMORY)?;
    ok(k::RegDeleteKeyExW(root, p.as_ptr() as u64, KEY_WOW64_64KEY, 0))
}

/// An answer of structures and the strings and data they point to, made
/// before anything is written: the structures come first, what they point to
/// after them, as Windows packs them. Without memory it is `failed` and has
/// no size. Its buffers are wiped: an answer may hold a credential's or an LSA
/// secret.
pub struct Pack {
    head: Secret,
    tail: Secret,
    /// Where in `head` a pointer is, and what it points to.
    links: Vec<(usize, Target), ProcessHeap>,
    ansi: bool,
    failed: bool,
}

/// An offset in a [`Pack`]'s structures or in its strings.
#[derive(Clone, Copy)]
enum Target {
    Head(usize),
    Tail(usize),
}

/// A pointer in a [`Pack`] to a structure that comes later in it.
pub struct Later(usize);

/// A [`Pack`] as it was, to take back what was added since.
#[derive(Clone, Copy)]
pub struct Mark(usize, usize, usize);

impl Pack {
    /// `ansi`: strings are written in code page 1252.
    pub fn new(ansi: bool) -> Pack {
        let links = Vec::new_in(ProcessHeap::new());
        let bytes = || Vec::new_in(SecretHeap::new());
        Pack { head: bytes(), tail: bytes(), links, ansi, failed: false }
    }

    fn add(v: &mut Secret, failed: &mut bool, b: &[u8]) {
        if v.try_reserve(b.len()).is_err() {
            *failed = true;
        } else {
            v.extend_from_slice(b);
        }
    }

    fn head(&mut self, b: &[u8]) {
        Self::add(&mut self.head, &mut self.failed, b);
    }

    fn tail(&mut self, b: &[u8]) {
        Self::add(&mut self.tail, &mut self.failed, b);
    }

    /// Fill the structure to a multiple of `n` (at most 8).
    pub fn align(&mut self, n: usize) -> &mut Pack {
        let gap = self.head.len().next_multiple_of(n) - self.head.len();
        self.head(&[0; 8][..gap]);
        self
    }

    pub fn u8(&mut self, v: u8) -> &mut Pack {
        self.head(&[v]);
        self
    }

    pub fn u16(&mut self, v: u16) -> &mut Pack {
        self.align(2).head(&v.to_le_bytes());
        self
    }

    /// Bytes in the structure itself.
    pub fn raw(&mut self, b: &[u8]) -> &mut Pack {
        self.head(b);
        self
    }

    pub fn u32(&mut self, v: u32) -> &mut Pack {
        self.align(4).head(&v.to_le_bytes());
        self
    }

    pub fn null(&mut self) -> &mut Pack {
        self.align(PTR_BYTES as usize).head(&[0; 8][..PTR_BYTES as usize]);
        self
    }

    /// A pointer to `b`, placed at a multiple of `align`.
    pub fn data(&mut self, b: &[u8], align: usize) -> &mut Pack {
        self.link(align);
        self.tail(b);
        self
    }

    fn link(&mut self, align: usize) {
        self.align(PTR_BYTES as usize);
        let gap = self.tail.len().next_multiple_of(align) - self.tail.len();
        self.tail(&[0; 8][..gap]);
        self.point(self.head.len(), Target::Tail(self.tail.len()));
        self.null();
    }

    fn point(&mut self, from: usize, to: Target) {
        if self.links.try_reserve(1).is_err() {
            self.failed = true;
        } else {
            self.links.push((from, to));
        }
    }

    /// A pointer that is NULL unless [`Pack::here`] follows.
    pub fn later(&mut self) -> Later {
        self.align(PTR_BYTES as usize);
        let at = Later(self.head.len());
        self.null();
        at
    }

    /// The pointer `at` is to the structure added next.
    pub fn here(&mut self, at: Later) {
        self.align(PTR_BYTES as usize);
        self.point(at.0, Target::Head(self.head.len()));
    }

    /// A `UNICODE_STRING`, whose string has a NUL that `Length` does not
    /// count. One too long for it fails.
    pub fn counted(&mut self, s: &[u16]) -> &mut Pack {
        let n = u16::try_from(2 * s.len()).ok().filter(|&n| n < u16::MAX - 1);
        self.failed |= n.is_none();
        let n = n.unwrap_or(0);
        self.align(PTR_BYTES as usize).u16(n).u16(n + 2).string(s)
    }

    /// The same for ASCII text.
    pub fn counted_text(&mut self, s: &str) -> &mut Pack {
        let mut w = [0u16; 128];
        self.failed |= s.len() > w.len();
        w.iter_mut().zip(s.bytes()).for_each(|(w, b)| *w = b.into());
        self.counted(&w[..s.len().min(128)])
    }

    fn units(&mut self, s: &[u16]) {
        for &u in s {
            if self.ansi {
                self.tail(&[rtl::cp1252::from_unicode(u).unwrap_or(rtl::cp1252::DEFAULT_CHAR)]);
            } else {
                self.tail(&u.to_le_bytes());
            }
        }
    }

    /// A pointer to `s` and a NUL.
    pub fn string(&mut self, s: &[u16]) -> &mut Pack {
        self.link(if self.ansi { 1 } else { 2 });
        self.units(s);
        self.units(&[0]);
        self
    }

    /// The same, or NULL.
    pub fn maybe(&mut self, s: Option<&[u16]>) -> &mut Pack {
        match s {
            Some(s) => self.string(s),
            None => self.null(),
        }
    }

    pub fn mark(&self) -> Mark {
        Mark(self.head.len(), self.tail.len(), self.links.len())
    }

    pub fn back(&mut self, m: Mark) {
        self.head.truncate(m.0);
        self.tail.truncate(m.1);
        self.links.truncate(m.2);
    }

    /// Where the strings start.
    fn strings(&self) -> usize {
        if self.tail.is_empty() { self.head.len() } else { self.head.len().next_multiple_of(PTR_BYTES as usize) }
    }

    /// The bytes of the whole answer.
    pub fn size(&self) -> Result<usize, u32> {
        if self.failed { Err(NO_MEMORY) } else { Ok(self.strings() + self.tail.len()) }
    }

    /// Write the answer at `at`, which has room for [`Pack::size`] bytes.
    pub fn write(&self, at: u64) {
        let strings = at + self.strings() as u64;
        GuestSlice::new(GuestPtr::<u8>::new(at), self.head.len()).copy_from(&self.head);
        GuestSlice::new(GuestPtr::<u8>::new(strings), self.tail.len()).copy_from(&self.tail);
        for &(from, to) in &self.links {
            let to = match to {
                Target::Head(o) => at + o as u64,
                Target::Tail(o) => strings + o as u64,
            };
            ptr::write_ptr(at + from as u64, to);
        }
    }

    /// The answer in a `LocalAlloc` block of its own.
    pub fn give(&self) -> Result<LocalBlock, u32> {
        let b = LocalBlock::new(self.size()?.max(1) as u64).ok_or(NO_MEMORY)?;
        self.write(b.addr());
        Ok(b)
    }
}

/// Give `pack` to a program with a buffer of `size` bytes at `buf`: too
/// small a buffer is `ERROR_INSUFFICIENT_BUFFER` with the size at `needed`.
pub fn answer(pack: &Pack, buf: u64, size: u32, needed: u64) -> Result<(), u32> {
    let n = pack.size()?;
    ptr::write_u32(needed, n as u32);
    if buf == 0 || (size as usize) < n {
        return Err(122);
    }
    pack.write(buf);
    Ok(())
}
