//! What the services, LSA, credential and event log functions share (M11,
//! D1308): a program's strings copied in, registry values of the prefix
//! read and written, and answers with strings packed into one buffer.

use alloc::vec::Vec;

use nt_types::abi::FileTime;

use crate::engine::{self, Secret};
use crate::error::Win32;
use crate::handle::{HKey, RegKey};
use crate::imports::{self as k, HeapBlock, LocalBlock, ProcessHeap, SecretHeap};
use crate::ptr::{self, GuestPtr, GuestSlice, PTR_BYTES, Pod};

pub type Units = Vec<u16, ProcessHeap>;
pub type Bytes = Vec<u8, ProcessHeap>;

/// The longest value read: what no value written here comes near.
const MAX_VALUE: usize = 1 << 20;
/// The longest list of strings taken, in units.
const MAX_LIST: usize = 1 << 15;

pub const REG_SZ: u32 = 1;
pub const REG_EXPAND_SZ: u32 = 2;
pub const REG_BINARY: u32 = 3;
pub const REG_DWORD: u32 = 4;
pub const REG_MULTI_SZ: u32 = 7;

pub fn new_units() -> Units {
    Vec::new_in(ProcessHeap::new())
}

pub fn new_bytes() -> Bytes {
    Vec::new_in(ProcessHeap::new())
}

pub fn copy_units(s: &[u16]) -> Result<Units, Win32> {
    let mut v = new_units();
    v.try_reserve_exact(s.len()).map_err(|_| Win32::NOT_ENOUGH_MEMORY)?;
    v.extend_from_slice(s);
    Ok(v)
}

/// A NUL-terminated UTF-16 string on the process heap, or NULL.
pub struct Wide(Option<HeapBlock>);

impl Wide {
    /// From an ANSI (code page 1252, D48) string; NULL stays NULL.
    pub fn from_ansi(s: GuestPtr<u8>) -> Result<Wide, Win32> {
        if s.is_null() {
            return Ok(Wide(None));
        }
        let units = GuestSlice::new(s, ptr::strlen(s.addr())).iter().map(rtl::cp1252::to_unicode);
        HeapBlock::from_units(units).map(|b| Wide(Some(b))).ok_or(Win32::NOT_ENOUGH_MEMORY)
    }

    /// The string's address, NULL for NULL.
    pub fn ptr(&self) -> GuestPtr<u16> {
        self.0.as_ref().map_or(GuestPtr::null(), ptr::block_at)
    }
}

/// The program's string at `p` with its NUL, each unit read once: what is
/// measured is what is used.
pub fn with_nul<T: Pod + Default + PartialEq>(p: GuestPtr<T>) -> Result<Vec<T, ProcessHeap>, Win32> {
    let _ = (0..).find(|&i| p.add(i).read_once() == T::default());
    let mut v = Vec::new_in(ProcessHeap::new());
    loop {
        let u = p.add(v.len()).read();
        v.try_reserve(1).map_err(|_| Win32::NOT_ENOUGH_MEMORY)?;
        v.push(u);
        if u == T::default() {
            return Ok(v);
        }
    }
}

/// Characters of the program: what an `LPCSTR` (code page 1252, D48) or an
/// `LPCWSTR` points to. Each is read once (D1421).
#[derive(Clone, Copy)]
pub enum Text {
    Ansi(GuestPtr<u8>),
    Wide(GuestPtr<u16>),
}

impl From<GuestPtr<u8>> for Text {
    fn from(p: GuestPtr<u8>) -> Text {
        Text::Ansi(p)
    }
}

impl From<GuestPtr<u16>> for Text {
    fn from(p: GuestPtr<u16>) -> Text {
        Text::Wide(p)
    }
}

impl Text {
    /// The text at `p`, a pointer in a structure whose functions come in both
    /// widths.
    pub fn of<T>(p: GuestPtr<T>, ansi: bool) -> Text {
        if ansi { Text::Ansi(p.cast()) } else { Text::Wide(p.cast()) }
    }

    pub fn is_null(self) -> bool {
        match self {
            Text::Ansi(p) => p.is_null(),
            Text::Wide(p) => p.is_null(),
        }
    }

    /// Reads it up to its NUL, but no more than `max` characters and one, and keeps
    /// nothing: a fault comes before anything is allocated that the program,
    /// when it catches the fault, would be left with (D1421). A call that copies
    /// several texts touches them all first.
    pub fn touch(self, max: usize) {
        if !self.is_null() {
            let _ = (0..=max).find(|&i| self.look(i) == 0);
        }
    }

    /// The character as it is there, read even when nobody uses it.
    fn look(self, i: usize) -> u16 {
        match self {
            Text::Ansi(p) => p.add(i).read_once().into(),
            Text::Wide(p) => p.add(i).read_once(),
        }
    }

    /// The character at index `i`.
    fn unit(self, i: usize) -> u16 {
        match self {
            Text::Ansi(p) => rtl::cp1252::to_unicode(p.add(i).read()),
            Text::Wide(p) => p.add(i).read(),
        }
    }

    /// Write `u` as the character at index `i` of a buffer of the program's.
    pub fn put(self, i: usize, u: u16) {
        match self {
            Text::Ansi(p) => p.add(i).write(rtl::cp1252::from_unicode(u).unwrap_or(rtl::cp1252::DEFAULT_CHAR)),
            Text::Wide(p) => p.add(i).write(u),
        }
    }

    /// The first `n` characters.
    pub fn chars(self, n: usize) -> Result<Units, Win32> {
        let _ = (0..n).fold(0, |_, i| self.look(i));
        let mut v = new_units();
        v.try_reserve_exact(n).map_err(|_| Win32::NOT_ENOUGH_MEMORY)?;
        v.extend((0..n).map(|i| self.unit(i)));
        Ok(v)
    }

    /// The first `n` characters, but only those before a NUL.
    pub fn up_to(self, n: usize) -> Result<Units, Win32> {
        let _ = (0..n).find(|&i| self.look(i) == 0);
        let mut v = new_units();
        for u in (0..n).map(|i| self.unit(i)).take_while(|&u| u != 0) {
            v.try_reserve(1).map_err(|_| Win32::NOT_ENOUGH_MEMORY)?;
            v.push(u);
        }
        Ok(v)
    }

    /// The same for a text that is a secret, as UTF-16 bytes.
    pub fn secret(self, n: usize) -> Result<Secret, Win32> {
        let _ = (0..n).fold(0, |_, i| self.look(i));
        let mut v = engine::secret(2 * n).ok_or(Win32::NOT_ENOUGH_MEMORY)?;
        v.as_chunks_mut::<2>().0.iter_mut().enumerate().for_each(|(i, b)| *b = self.unit(i).to_le_bytes());
        Ok(v)
    }

    /// The string without its NUL, `None` for NULL; one longer than `max`
    /// units is the error `long`.
    pub fn copy(self, max: usize, long: Win32) -> Result<Option<Units>, Win32> {
        if self.is_null() {
            return Ok(None);
        }
        self.touch(max);
        let mut v = new_units();
        for i in 0.. {
            match self.unit(i) {
                0 => break,
                _ if i == max => return Err(long),
                u => {
                    v.try_reserve(1).map_err(|_| Win32::NOT_ENOUGH_MEMORY)?;
                    v.push(u);
                }
            }
        }
        Ok(Some(v))
    }

    /// The double-NUL-terminated list, each string with its NUL; `None` for
    /// NULL.
    pub fn list(self, long: Win32) -> Result<Option<Units>, Win32> {
        if self.is_null() {
            return Ok(None);
        }
        let _ = (0..MAX_LIST).find(|&i| self.look(i) == 0 && (i == 0 || self.look(i - 1) == 0));
        let mut v = new_units();
        for i in 0..MAX_LIST {
            let u = self.unit(i);
            if u == 0 && v.last().is_none_or(|&l| l == 0) {
                return Ok(Some(v));
            }
            v.try_reserve(1).map_err(|_| Win32::NOT_ENOUGH_MEMORY)?;
            v.push(u);
        }
        Err(long)
    }
}

/// Is `machine` NULL, empty, or this computer's name with or without `\\`?
pub fn this_computer(machine: Text) -> Result<bool, Win32> {
    /// More units than a computer's name and the `\\` have.
    const MAX: usize = 66;
    // The error for a longer one; the copy has no other but for memory.
    let name = match machine.copy(MAX, Win32::INVALID_NAME) {
        Ok(name) => name.filter(|n| !n.is_empty()),
        Err(Win32::INVALID_NAME) => return Ok(false),
        Err(e) => return Err(e),
    };
    let Some(name) = name else { return Ok(true) };
    let name = name.strip_prefix(&[u16::from(b'\\'); 2]).unwrap_or(&name);
    let mut own = [0u16; 64];
    let mut n = own.len() as u32;
    if k::GetComputerNameW(ptr::start_of_mut(&mut own), GuestPtr::of(&mut n)) == 0 {
        return Ok(false);
    }
    let own = own.get(..n as usize).unwrap_or_default();
    Ok(name.len() == own.len() && name.iter().zip(own).all(|(&a, &b)| rtl::case::upcase(a) == rtl::case::upcase(b)))
}

/// Touches every page of `b`, which a call will copy: see [`Text::touch`].
pub fn touch(b: GuestSlice<u8>) {
    const PAGE: usize = 4096;
    if let Some(last) = b.len().checked_sub(1).filter(|_| !b.is_null()) {
        let _ = (0..last).step_by(PAGE).chain([last]).fold(0, |_, i| b.ptr().add(i).read_once());
    }
}

/// A copy of the program's `b`.
pub fn bytes(b: GuestSlice<u8>) -> Result<Bytes, Win32> {
    touch(b);
    let mut v = new_bytes();
    v.try_reserve_exact(b.len()).map_err(|_| Win32::NOT_ENOUGH_MEMORY)?;
    v.resize(b.len(), 0);
    if !b.is_empty() {
        b.read_into(&mut v);
    }
    Ok(v)
}

/// What `make` writes through `put(offset, bytes)`. It runs once, so nothing is
/// measured in one pass and written in another (D1421).
pub fn collect<T>(make: impl FnOnce(&mut dyn FnMut(usize, &[u8])) -> Result<T, Win32>) -> Result<Bytes, Win32> {
    let (mut v, mut full) = (new_bytes(), false);
    let made = make(&mut |at, b| {
        let end = at + b.len();
        if v.len() < end {
            full |= v.try_reserve(end - v.len()).is_err();
            if full {
                return;
            }
            v.resize(end, 0);
        }
        v[at..end].copy_from_slice(b);
    });
    if full { Err(Win32::NOT_ENOUGH_MEMORY) } else { made.map(|_| v) }
}

/// The same for a text, unit by unit, with a NUL after it, and what `make`
/// answers.
pub fn collect_text<T>(make: impl FnOnce(&mut dyn FnMut(u16)) -> Result<T, Win32>) -> Result<(Units, T), Win32> {
    let (mut v, mut full) = (new_units(), false);
    let mut put = |u| {
        full |= v.try_reserve(1).is_err();
        if !full {
            v.push(u);
        }
    };
    let made = make(&mut put);
    put(0);
    if full { Err(Win32::NOT_ENOUGH_MEMORY) } else { made.map(|t| (v, t)) }
}

/// A text for the program, with its NUL, in the characters of the function that
/// gives it. The ANSI ones are the process's code page's.
pub enum Chars {
    Ansi(Bytes),
    Wide(Units),
}

impl Chars {
    /// Of `units`, whose last one is the NUL.
    pub fn new(units: Units, ansi: bool) -> Result<Chars, Win32> {
        if !ansi {
            return Ok(Chars::Wide(units));
        }
        /// `CP_ACP`.
        const ACP: u32 = 0;
        let (from, len) = (ptr::start_of(&units), units.len() as i32);
        let to = |at, room| k::WideCharToMultiByte(ACP, 0, from, len, at, room, GuestPtr::null(), GuestPtr::null());
        let mut v = new_bytes();
        let size = to(GuestPtr::null(), 0);
        v.try_reserve_exact(size as usize).map_err(|_| Win32::NOT_ENOUGH_MEMORY)?;
        v.resize(size as usize, 0);
        to(ptr::start_of_mut(&mut v), size);
        Ok(Chars::Ansi(v))
    }

    /// The characters, the NUL among them.
    pub fn len(&self) -> usize {
        match self {
            Chars::Ansi(v) => v.len(),
            Chars::Wide(v) => v.len(),
        }
    }

    /// Write them at `at`, a buffer of the same width.
    pub fn write<T>(&self, at: GuestPtr<T>) {
        match self {
            Chars::Ansi(v) => GuestSlice::new(at.cast(), v.len()).copy_from(v),
            Chars::Wide(v) => GuestSlice::new(at.cast(), v.len()).copy_from(v),
        }
    }

    /// In a `LocalAlloc` block.
    pub fn local(&self) -> Result<LocalBlock, Win32> {
        match self {
            Chars::Ansi(v) => local(v),
            Chars::Wide(v) => local(v),
        }
    }
}

/// `v` in a `LocalAlloc` block, which the program frees with `LocalFree`.
pub fn local<T: Pod>(v: &[T]) -> Result<LocalBlock, Win32> {
    let b = LocalBlock::new(size_of_val(v) as u64).ok_or(Win32::NOT_ENOUGH_MEMORY)?;
    GuestSlice::new(ptr::block_at(&b), v.len()).copy_from(v);
    Ok(b)
}

/// Give the program a block: its address is stored at `out`.
pub fn hand<T>(out: GuestPtr<GuestPtr<T>>, block: LocalBlock) {
    out.write(ptr::block_given(block));
}

/// A piece of a registry path.
#[derive(Clone, Copy)]
pub enum Part<'a> {
    Text(&'a str),
    Units(&'a [u16]),
}

/// The units of `parts` and a NUL.
fn path(parts: &[Part]) -> Result<Units, Win32> {
    let len = |p: &Part| match p {
        Part::Text(s) => s.len(),
        Part::Units(u) => u.len(),
    };
    let mut v = new_units();
    v.try_reserve_exact(parts.iter().map(len).sum::<usize>() + 1).map_err(|_| Win32::NOT_ENOUGH_MEMORY)?;
    for p in parts {
        match p {
            Part::Text(s) => v.extend(s.bytes().map(u16::from)),
            Part::Units(u) => v.extend_from_slice(u),
        }
    }
    v.push(0);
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

/// A value's name, or another short one of this DLL's own, with its NUL.
pub struct Name([u16; 48]);

impl Name {
    pub fn new(s: &str) -> Name {
        let mut w = [0; 48];
        w[..47].iter_mut().zip(s.bytes()).for_each(|(w, b)| *w = b.into());
        Name(w)
    }

    pub fn ptr(&self) -> GuestPtr<u16> {
        ptr::start_of(&self.0)
    }
}

/// An open registry key of the prefix.
pub struct Key(RegKey);

const KEY_WOW64_64KEY: u32 = 0x100;
/// Programs of either width share what is stored here: both have the 64-bit
/// view.
const KEY_READ: u32 = 0x2_0019 | KEY_WOW64_64KEY;
const KEY_WRITE: u32 = 0x2_0006 | KEY_WOW64_64KEY;

impl Key {
    pub fn open(root: HKey, parts: &[Part], write: bool) -> Result<Key, Win32> {
        let access = KEY_READ | if write { KEY_WRITE } else { 0 };
        RegKey::open(root, ptr::start_of(&path(parts)?), access).map(Key)
    }

    /// The key, made when it is not there, and whether it was made.
    pub fn create(root: HKey, parts: &[Part]) -> Result<(Key, bool), Win32> {
        Self::make(root, parts, 0)
    }

    /// The same for a key that is gone when the computer starts again; the
    /// key above it must be there.
    pub fn create_volatile(root: HKey, parts: &[Part]) -> Result<Key, Win32> {
        /// `REG_OPTION_VOLATILE`.
        const VOLATILE: u32 = 1;
        Self::make(root, parts, VOLATILE).map(|k| k.0)
    }

    fn make(root: HKey, parts: &[Part], options: u32) -> Result<(Key, bool), Win32> {
        let (key, made) = RegKey::create(root, ptr::start_of(&path(parts)?), options, KEY_READ | KEY_WRITE)?;
        Ok((Key(key), made))
    }

    /// Value `name`'s type and data: `ERROR_FILE_NOT_FOUND` when it is not
    /// there, `ERROR_MORE_DATA` when it is longer than any this DLL writes. One
    /// that another thread or process replaces meanwhile is the old one or the
    /// new one.
    pub fn read(&self, name: &str) -> Result<(u32, Bytes), Win32> {
        let name = Name::new(name);
        let mut size = 0u32;
        // Four times longer between two calls: nobody writes that.
        for _ in 0..4 {
            let mut v = new_bytes();
            v.try_reserve_exact(size as usize).map_err(|_| Win32::NOT_ENOUGH_MEMORY)?;
            v.resize(size as usize, 0);
            let at = if v.is_empty() { GuestPtr::null() } else { ptr::start_of_mut(&mut v) };
            let mut ty = 0u32;
            let (key, ty_at, size_at) = (self.0.handle(), GuestPtr::of(&mut ty), GuestPtr::of(&mut size));
            match k::RegQueryValueExW(key, name.ptr(), 0, ty_at, at, size_at) {
                Win32::SUCCESS if size as usize <= v.len() => {
                    v.truncate(size as usize);
                    return Ok((ty, v));
                }
                // The size alone, or a value that has grown.
                Win32::SUCCESS | Win32::MORE_DATA if size as usize <= MAX_VALUE => {}
                Win32::SUCCESS => break,
                e => return Err(e),
            }
        }
        Err(Win32::MORE_DATA)
    }

    /// The same, `None` for one that is not there or that nobody could have
    /// written here. No memory for it is an error, so that nothing is taken for
    /// absent and written anew.
    pub fn value(&self, name: &str) -> Result<Option<(u32, Bytes)>, Win32> {
        match self.read(name) {
            Ok(v) => Ok(Some(v)),
            Err(Win32::NOT_ENOUGH_MEMORY) => Err(Win32::NOT_ENOUGH_MEMORY),
            Err(_) => Ok(None),
        }
    }

    /// The data of a value of one of `types`.
    fn typed(&self, name: &str, types: &[u32]) -> Result<Option<Bytes>, Win32> {
        Ok(self.value(name)?.filter(|v| types.contains(&v.0)).map(|v| v.1))
    }

    pub fn dword(&self, name: &str) -> Result<Option<u32>, Win32> {
        let v = self.typed(name, &[REG_DWORD])?;
        Ok(v.and_then(|v| v.as_slice().try_into().ok().map(u32::from_le_bytes)))
    }

    fn utf16(&self, name: &str, types: &[u32]) -> Result<Option<Units>, Win32> {
        let Some(b) = self.typed(name, types)? else { return Ok(None) };
        let mut v = new_units();
        v.try_reserve_exact(b.len() / 2).map_err(|_| Win32::NOT_ENOUGH_MEMORY)?;
        v.extend(b.as_chunks::<2>().0.iter().map(|&c| u16::from_le_bytes(c)));
        Ok(Some(v))
    }

    /// A string value without its NUL.
    pub fn string(&self, name: &str) -> Result<Option<Units>, Win32> {
        self.text(name, &[REG_SZ, REG_EXPAND_SZ])
    }

    /// The same for a value of one of `types`.
    pub fn text(&self, name: &str, types: &[u32]) -> Result<Option<Units>, Win32> {
        let mut v = self.utf16(name, types)?;
        if let Some(v) = &mut v {
            v.truncate(v.iter().position(|&u| u == 0).unwrap_or(v.len()));
        }
        Ok(v)
    }

    /// A list of strings, each with its NUL.
    pub fn strings(&self, name: &str) -> Result<Option<Units>, Win32> {
        let Some(raw) = self.utf16(name, &[REG_MULTI_SZ])? else { return Ok(None) };
        let mut v = new_units();
        v.try_reserve_exact(raw.len() + 1).map_err(|_| Win32::NOT_ENOUGH_MEMORY)?;
        for s in rtl::scm::strings(&raw) {
            v.extend_from_slice(s);
            v.push(0);
        }
        Ok(Some(v))
    }

    pub fn binary(&self, name: &str) -> Result<Option<Bytes>, Win32> {
        self.typed(name, &[REG_BINARY])
    }

    pub fn set(&self, name: &str, ty: u32, data: &[u8]) -> Result<(), Win32> {
        let size = u32::try_from(data.len()).map_err(|_| Win32::INVALID_PARAMETER)?;
        k::RegSetValueExW(self.0.handle(), Name::new(name).ptr(), 0, ty, ptr::start_of(data), size).ok()
    }

    pub fn set_dword(&self, name: &str, v: u32) -> Result<(), Win32> {
        self.set(name, REG_DWORD, &v.to_le_bytes())
    }

    /// A string (`ty` `REG_SZ` or `REG_EXPAND_SZ`) or a list, whose strings
    /// end with their NULs already.
    pub fn set_text(&self, name: &str, ty: u32, s: &[u16]) -> Result<(), Win32> {
        let mut b = new_bytes();
        b.try_reserve_exact(2 * s.len() + 2).map_err(|_| Win32::NOT_ENOUGH_MEMORY)?;
        b.extend(s.iter().flat_map(|u| u.to_le_bytes()));
        b.extend([0, 0]);
        self.set(name, ty, &b)
    }

    /// Delete a value, `ERROR_FILE_NOT_FOUND` for one that is not there.
    pub fn delete(&self, name: &str) -> Result<(), Win32> {
        k::RegDeleteValueW(self.0.handle(), Name::new(name).ptr()).ok()
    }

    /// Delete a value; one that is not there is no error.
    pub fn remove(&self, name: &str) -> Result<(), Win32> {
        match self.delete(name) {
            Err(Win32::FILE_NOT_FOUND) => Ok(()),
            r => r,
        }
    }

    /// The name of subkey `i`, `ERROR_NO_MORE_ITEMS` past the last.
    pub fn child(&self, i: u32) -> Result<Units, Win32> {
        subkey(self.0.handle(), i)
    }
}

/// The name of subkey `i` of `key`, `ERROR_NO_MORE_ITEMS` past the last.
#[inline(never)]
pub fn subkey(key: HKey, i: u32) -> Result<Units, Win32> {
    let mut buf = [0u16; 256];
    let mut n = buf.len() as u32;
    let (name, cch) = (ptr::start_of_mut(&mut buf), GuestPtr::of(&mut n));
    let (class, time) = (GuestPtr::null(), GuestPtr::<FileTime>::null());
    k::RegEnumKeyExW(key, i, name, cch, 0, class, GuestPtr::null(), time).ok()?;
    copy_units(buf.get(..n as usize).ok_or(Win32::INVALID_DATA)?)
}

/// Delete a key that has no subkeys.
pub fn delete_key(root: HKey, parts: &[Part]) -> Result<(), Win32> {
    k::RegDeleteKeyExW(root, ptr::start_of(&path(parts)?), KEY_WOW64_64KEY, 0).ok()
}

/// Delete a key and all below it.
pub fn delete_tree(root: HKey, parts: &[Part]) -> Result<(), Win32> {
    // `RegDeleteTreeW` with a path has no way to name the 64-bit view.
    let key = Key::open(root, parts, true)?;
    k::RegDeleteTreeW(key.0.handle(), GuestPtr::null()).ok()?;
    drop(key);
    delete_key(root, parts)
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

    /// A pointer to `s`, whose NUL is in it.
    pub fn text(&mut self, s: &Chars) -> &mut Pack {
        match s {
            Chars::Ansi(v) => return self.data(v, 1),
            Chars::Wide(v) => {
                self.link(2);
                v.iter().for_each(|u| self.tail(&u.to_le_bytes()));
            }
        }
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
    pub fn size(&self) -> Result<usize, Win32> {
        if self.failed { Err(Win32::NOT_ENOUGH_MEMORY) } else { Ok(self.strings() + self.tail.len()) }
    }

    /// Write the answer at `at`, which has room for [`Pack::size`] bytes.
    pub fn write(&self, at: GuestPtr<u8>) {
        let strings = at.add(self.strings());
        GuestSlice::new(at, self.head.len()).copy_from(&self.head);
        GuestSlice::new(strings, self.tail.len()).copy_from(&self.tail);
        for &(from, to) in &self.links {
            let to = match to {
                Target::Head(o) => at.add(o),
                Target::Tail(o) => strings.add(o),
            };
            at.add(from).cast::<GuestPtr<u8>>().write(to);
        }
    }

    /// The answer in a `LocalAlloc` block of its own.
    pub fn give(&self) -> Result<LocalBlock, Win32> {
        let b = LocalBlock::new(self.size()?.max(1) as u64).ok_or(Win32::NOT_ENOUGH_MEMORY)?;
        self.write(ptr::block_at(&b));
        Ok(b)
    }

    /// Give the answer to a program with a buffer of `size` bytes at `buf`:
    /// too small a buffer is `ERROR_INSUFFICIENT_BUFFER` with the size at
    /// `needed`.
    pub fn answer(&self, buf: GuestPtr<u8>, size: u32, needed: GuestPtr<u32>) -> Result<(), Win32> {
        let n = self.size()?;
        needed.write(n as u32);
        if buf.is_null() || (size as usize) < n {
            return Err(Win32::INSUFFICIENT_BUFFER);
        }
        self.write(buf);
        Ok(())
    }
}
