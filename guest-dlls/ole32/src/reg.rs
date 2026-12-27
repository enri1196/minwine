//! The registry, as ole32 reads and writes it.

use com::hr;

use crate::imports as k;
use crate::old::base::{self, HEAP, Vector, with_nul};
use crate::ptr::addr_of;

/// `HKEY_CLASSES_ROOT`.
pub const CLASSES: u64 = nt_types::wide_s(nt_types::narrow(0xFFFF_FFFF_8000_0000));
/// `HKEY_LOCAL_MACHINE`.
const MACHINE: u64 = nt_types::wide_s(nt_types::narrow(0xFFFF_FFFF_8000_0002));
const KEY_READ: u32 = 0x2_0019;
const KEY_WRITE: u32 = 0x2_0006;
const REG_SZ: u32 = 1;
const REG_EXPAND_SZ: u32 = 2;
/// A key's name has 255 units at most.
const NAME: usize = 256;
/// The longest text read here, in bytes; a longer one is no answer.
const MAX_TEXT: u32 = 1 << 16;

/// An open key.
#[derive(Debug)]
pub struct Key(u64);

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
pub fn class_path(clsid: &[u8; 16], sub: &str) -> Result<Vector<u16>, u32> {
    let g = com::guid::format(clsid);
    let (root, sub) = (ascii("CLSID")?, ascii(sub)?);
    let id = &g[..g.len() - 1];
    if sub.is_empty() { path(&[&root, id]) } else { path(&[&root, id, &sub]) }
}

impl Key {
    /// The key at `path` below `HKEY_CLASSES_ROOT`; `None` when it cannot be
    /// read.
    pub fn classes(path: &[u16]) -> Option<Key> {
        Key::below(CLASSES, path, KEY_READ)
    }

    /// The key at `path` below the machine's own classes, without the user's.
    pub fn machine_classes(path: &[u16]) -> Option<Key> {
        Key::below(MACHINE, &self::path(&[&ascii("Software\\Classes").ok()?, path]).ok()?, KEY_READ)
    }

    fn below(parent: u64, path: &[u16], access: u32) -> Option<Key> {
        let (path, mut h) = (with_nul(path).ok()?, 0u64);
        let e = k::RegOpenKeyExW(parent, path.as_ptr() as u64, 0, access, addr_of(&mut h));
        (e == 0).then_some(Key(h))
    }

    pub fn open(&self, path: &[u16]) -> Option<Key> {
        Key::below(self.0, path, KEY_READ)
    }

    /// Create the key at `path` below `HKEY_CLASSES_ROOT`, or open it to
    /// write.
    pub fn create(path: &[u16]) -> Result<Key, u32> {
        let (path, mut h) = (with_nul(path)?, 0u64);
        match k::RegCreateKeyExW(CLASSES, path.as_ptr() as u64, 0, 0, 0, KEY_READ | KEY_WRITE, 0, addr_of(&mut h), 0) {
            0 => Ok(Key(h)),
            _ => Err(hr::REGDB_E_WRITEREGDB),
        }
    }

    /// The text of value `name` (empty: the default value).
    pub fn text(&self, name: &[u16]) -> Option<Vector<u16>> {
        let name = with_nul(name).ok()?;
        let (mut kind, mut n) = (0u32, 0u32);
        let at = name.as_ptr() as u64;
        if k::RegQueryValueExW(self.0, at, 0, addr_of(&mut kind), 0, addr_of(&mut n)) != 0 || n > MAX_TEXT {
            return None;
        }
        let mut v = Vector::new_in(HEAP);
        let units = n as usize / 2;
        v.try_reserve_exact(units).ok()?;
        v.resize(units, 0u16);
        n = 2 * units as u32;
        let e = k::RegQueryValueExW(self.0, at, 0, addr_of(&mut kind), v.as_mut_ptr() as u64, addr_of(&mut n));
        if e != 0 || !matches!(kind, REG_SZ | REG_EXPAND_SZ) {
            return None;
        }
        v.truncate(n as usize / 2);
        if let Some(end) = v.iter().position(|&c| c == 0) {
            v.truncate(end);
        }
        Some(v)
    }

    pub fn set_text(&self, name: &[u16], text: &[u16]) -> Result<(), u32> {
        let (name, text) = (with_nul(name)?, with_nul(text)?);
        let n = u32::try_from(2 * text.len()).map_err(|_| hr::E_INVALIDARG)?;
        match k::RegSetValueExW(self.0, name.as_ptr() as u64, 0, REG_SZ, text.as_ptr() as u64, n) {
            0 => Ok(()),
            _ => Err(hr::REGDB_E_WRITEREGDB),
        }
    }

    /// The name of subkey `i`; `None` after the last.
    pub fn subkey(&self, i: u32) -> Option<Vector<u16>> {
        let (mut name, mut n) = ([0u16; NAME], NAME as u32);
        let e = k::RegEnumKeyExW(self.0, i, addr_of(&mut name), addr_of(&mut n), 0, 0, 0, 0);
        if e == 0 { base::copied(&name[..(n as usize).min(NAME)]).ok() } else { None }
    }
}

/// Remove the key at `path` below `HKEY_CLASSES_ROOT`, with all it holds.
pub fn remove(path: &[u16]) -> Result<(), u32> {
    const NOT_FOUND: u32 = 2;
    let path = with_nul(path)?;
    match k::RegDeleteTreeW(CLASSES, path.as_ptr() as u64) {
        0 | NOT_FOUND => Ok(()),
        _ => Err(hr::REGDB_E_WRITEREGDB),
    }
}
