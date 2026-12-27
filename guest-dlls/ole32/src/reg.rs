//! The registry, as ole32 reads and writes it (D1483).

use com::hr;
use guest_common::com::Guid;

use crate::base::{self, HEAP, Vector, Wide};
use crate::handle::HKey;
use crate::imports as k;
use crate::ptr::{GuestPtr, start_of_mut};

const HKEY_CLASSES_ROOT: HKey = HKey::from_wide(0xFFFF_FFFF_8000_0000);
const HKEY_LOCAL_MACHINE: HKey = HKey::from_wide(0xFFFF_FFFF_8000_0002);
const KEY_READ: u32 = 0x2_0019;
const KEY_WRITE: u32 = 0x2_0006;
const REG_SZ: u32 = 1;
const REG_EXPAND_SZ: u32 = 2;
const ERROR_SUCCESS: u32 = 0;
const ERROR_FILE_NOT_FOUND: u32 = 2;
const ERROR_MORE_DATA: u32 = 234;
/// A key's name has 255 units at most.
const NAME: usize = 256;
/// The longest text read here, in bytes; a longer one is no answer.
const MAX_TEXT: u32 = 1 << 16;

/// An open key, closed when it drops.
#[derive(Debug)]
pub struct Key(HKey);

impl Drop for Key {
    fn drop(&mut self) {
        k::RegCloseKey(self.0);
    }
}

/// A key's path from its parts, with separators between them.
pub fn path(parts: &[&[u16]]) -> Result<Vector<u16>, u32> {
    let mut v = Vector::new_in(HEAP);
    for (i, p) in parts.iter().enumerate() {
        if i > 0 {
            base::push(&mut v, u16::from(b'\\'))?;
        }
        base::append(&mut v, p)?;
    }
    Ok(v)
}

pub fn ascii(s: &str) -> Result<Vector<u16>, u32> {
    let mut v = Vector::new_in(HEAP);
    s.encode_utf16().try_for_each(|c| base::push(&mut v, c))?;
    Ok(v)
}

/// `CLSID\{...}`, with `sub` below it when it is not empty.
pub fn class_path(clsid: &Guid, sub: &str) -> Result<Vector<u16>, u32> {
    let g = com::guid::format(clsid);
    let (root, sub) = (ascii("CLSID")?, ascii(sub)?);
    let id = &g[..g.len() - 1];
    if sub.is_empty() { path(&[&root, id]) } else { path(&[&root, id, &sub]) }
}

impl Key {
    /// The key at `path` below `HKEY_CLASSES_ROOT`; `None` when it cannot be
    /// read.
    pub fn classes(path: &[u16]) -> Option<Key> {
        Key::below(HKEY_CLASSES_ROOT, path)
    }

    /// The key at `path` below the machine's own classes, without the user's.
    pub fn machine_classes(path: &[u16]) -> Option<Key> {
        Key::below(HKEY_LOCAL_MACHINE, &self::path(&[&ascii("Software\\Classes").ok()?, path]).ok()?)
    }

    fn below(parent: HKey, path: &[u16]) -> Option<Key> {
        let (path, mut key) = (Wide::of(path).ok()?, HKey::NULL);
        let e = k::RegOpenKeyExW(parent, path.ptr(), 0, KEY_READ, GuestPtr::of(&mut key));
        (e == ERROR_SUCCESS).then_some(Key(key))
    }

    pub fn open(&self, path: &[u16]) -> Option<Key> {
        Key::below(self.0, path)
    }

    /// Create the key at `path` below `HKEY_CLASSES_ROOT`, or open it to
    /// write.
    pub fn create(path: &[u16]) -> Result<Key, u32> {
        let (path, mut key) = (Wide::of(path)?, HKey::NULL);
        let e = k::RegCreateKeyExW(
            HKEY_CLASSES_ROOT,
            path.ptr(),
            0,
            GuestPtr::null(),
            0,
            KEY_READ | KEY_WRITE,
            GuestPtr::null(),
            GuestPtr::of(&mut key),
            GuestPtr::null(),
        );
        if e == ERROR_SUCCESS { Ok(Key(key)) } else { Err(hr::REGDB_E_WRITEREGDB) }
    }

    /// The text of value `name` (empty: the default value).
    pub fn text(&self, name: &[u16]) -> Option<Vector<u16>> {
        let name = Wide::of(name).ok()?;
        let mut v = Vector::new_in(HEAP);
        // Its size, and then the text. Another program may give it a longer
        // one in between.
        loop {
            let (mut kind, mut n) = (0u32, 2 * v.len() as u32);
            let to = if v.is_empty() { GuestPtr::null() } else { start_of_mut(&mut v).cast() };
            let (kind_at, n_at) = (GuestPtr::of(&mut kind), GuestPtr::of(&mut n));
            let e = k::RegQueryValueExW(self.0, name.ptr(), GuestPtr::null(), kind_at, to, n_at);
            if e == ERROR_SUCCESS && (n == 0 || !v.is_empty()) {
                v.truncate(n as usize / 2);
                if let Some(end) = v.iter().position(|&c| c == 0) {
                    v.truncate(end);
                }
                return matches!(kind, REG_SZ | REG_EXPAND_SZ).then_some(v);
            }
            let units = n.div_ceil(2) as usize;
            if !matches!(e, ERROR_SUCCESS | ERROR_MORE_DATA) || n > MAX_TEXT || units <= v.len() {
                return None;
            }
            v.try_reserve_exact(units - v.len()).ok()?;
            v.resize(units, 0u16);
        }
    }

    pub fn set_text(&self, name: &[u16], text: &[u16]) -> Result<(), u32> {
        let (name, text) = (Wide::of(name)?, Wide::of(text)?);
        let n = u32::try_from(2 * (text.units().len() + 1)).map_err(|_| hr::E_INVALIDARG)?;
        match k::RegSetValueExW(self.0, name.ptr(), 0, REG_SZ, text.ptr().cast(), n) {
            ERROR_SUCCESS => Ok(()),
            _ => Err(hr::REGDB_E_WRITEREGDB),
        }
    }

    /// The name of subkey `i`; `None` after the last.
    pub fn subkey(&self, i: u32) -> Option<Vector<u16>> {
        let (mut name, mut n) = ([0u16; NAME], NAME as u32);
        let (to, n_at) = (start_of_mut(&mut name), GuestPtr::of(&mut n));
        let (none, time) = (GuestPtr::null(), GuestPtr::null());
        let e = k::RegEnumKeyExW(self.0, i, to, n_at, none, GuestPtr::null(), GuestPtr::null(), time);
        if e == ERROR_SUCCESS { base::copied(&name[..(n as usize).min(NAME)]).ok() } else { None }
    }
}

/// Remove the key at `path` below `HKEY_CLASSES_ROOT`, with all it holds.
pub fn remove(path: &[u16]) -> Result<(), u32> {
    let path = Wide::of(path)?;
    match k::RegDeleteTreeW(HKEY_CLASSES_ROOT, path.ptr()) {
        ERROR_SUCCESS | ERROR_FILE_NOT_FOUND => Ok(()),
        _ => Err(hr::REGDB_E_WRITEREGDB),
    }
}
