//! Files and registry keys, which are closed when they drop (D1489).

use com::hr;
use guest_common::ptr::{GuestPtr, start_of, start_of_mut};

use crate::base::{HEAP, Vector, copied, with_nul, zeroed};
use crate::handle::{FileHandle, HKey};
use crate::imports as k;

/// An open file.
#[derive(Debug)]
pub struct File(FileHandle);

impl Drop for File {
    fn drop(&mut self) {
        k::CloseHandle(self.0.into());
    }
}

impl File {
    fn open(path: &[u16], access: u32, share: u32, how: u32) -> Option<File> {
        const FILE_ATTRIBUTE_NORMAL: u32 = 0x80;
        let path = with_nul(path).ok()?;
        let none = GuestPtr::null();
        let h = k::CreateFileW(start_of(&path), access, share, none, how, FILE_ATTRIBUTE_NORMAL, FileHandle::NULL);
        (!h.is_invalid() && !h.is_null()).then_some(File(h))
    }

    /// A file to read.
    pub fn existing(path: &[u16]) -> Option<File> {
        const GENERIC_READ: u32 = 0x8000_0000;
        const FILE_SHARE_READ: u32 = 1;
        const OPEN_EXISTING: u32 = 3;
        File::open(path, GENERIC_READ, FILE_SHARE_READ, OPEN_EXISTING)
    }

    /// An empty file to write, in the place of one that is there.
    pub fn new(path: &[u16], share: u32) -> Option<File> {
        const GENERIC_WRITE: u32 = 0x4000_0000;
        const CREATE_ALWAYS: u32 = 2;
        File::open(path, GENERIC_WRITE, share, CREATE_ALWAYS)
    }

    pub fn size(&self) -> Option<u64> {
        let mut size = 0u64;
        (k::GetFileSizeEx(self.0, GuestPtr::of(&mut size)) != 0).then_some(size)
    }

    /// The next `n` bytes, or as many as there are; `Err` when the first cannot be
    /// read.
    pub fn read(&self, n: usize) -> Result<Vector<u8>, u32> {
        let mut b = zeroed(n)?;
        let mut done = 0;
        while done < n {
            let (part, mut got) = (&mut b[done..], 0u32);
            let want = u32::try_from(part.len()).unwrap_or(1 << 30);
            let read = k::ReadFile(self.0, start_of_mut(part), want, GuestPtr::of(&mut got), GuestPtr::null()) != 0;
            if !read && done == 0 {
                return Err(hr::from_win32(k::GetLastError()));
            }
            if !read || got == 0 {
                break;
            }
            done += got as usize;
        }
        b.truncate(done);
        Ok(b)
    }

    pub fn write(&self, mut b: &[u8]) -> Result<(), u32> {
        while !b.is_empty() {
            let (n, mut done) = (u32::try_from(b.len()).unwrap_or(1 << 30), 0u32);
            if k::WriteFile(self.0, start_of(b), n, GuestPtr::of(&mut done), GuestPtr::null()) == 0 || done == 0 {
                return Err(hr::STG_E_MEDIUMFULL);
            }
            b = &b[(done as usize).min(b.len())..];
        }
        Ok(())
    }
}

/// An open key.
#[derive(Debug)]
pub struct Key(HKey);

impl Drop for Key {
    fn drop(&mut self) {
        k::RegCloseKey(self.0);
    }
}

/// What a registry function answers, as an `HRESULT`.
fn registry(e: u32) -> Result<(), u32> {
    if e == 0 { Ok(()) } else { Err(hr::from_win32(e)) }
}

const REG_SZ: u32 = 1;
const REG_EXPAND_SZ: u32 = 2;

impl Key {
    pub fn open(root: HKey, name: &[u16]) -> Option<Key> {
        const KEY_READ: u32 = 0x2_0019;
        let (name, mut h) = (with_nul(name).ok()?, HKey::NULL);
        let r = k::RegOpenKeyExW(root, start_of(&name), 0, KEY_READ, GuestPtr::of(&mut h));
        (r == 0).then_some(Key(h))
    }

    /// The key, which is made if it is not there, to set values of.
    fn made(root: HKey, name: &[u16]) -> Result<Key, u32> {
        const KEY_SET_VALUE: u32 = 2;
        let (name, mut h) = (with_nul(name)?, HKey::NULL);
        registry(k::RegCreateKeyExW(
            root,
            start_of(&name),
            0,
            GuestPtr::null(),
            0,
            KEY_SET_VALUE,
            GuestPtr::null(),
            GuestPtr::of(&mut h),
            GuestPtr::null(),
        ))?;
        Ok(Key(h))
    }

    pub fn handle(&self) -> HKey {
        self.0
    }

    /// The name of its `i`th key.
    pub fn child(&self, i: u32) -> Option<Vector<u16>> {
        // Names of 255 characters are the longest that there are.
        let mut name = [0u16; 256];
        let mut n = name.len() as u32;
        let (at, len) = (start_of_mut(&mut name), GuestPtr::of(&mut n));
        let r = k::RegEnumKeyExW(
            self.0,
            i,
            at,
            len,
            GuestPtr::null(),
            GuestPtr::null(),
            GuestPtr::null(),
            GuestPtr::null(),
        );
        if r == 0 { copied(name.get(..n as usize)?).ok() } else { None }
    }

    /// Its text.
    pub fn value(&self) -> Option<Vector<u16>> {
        let (mut kind, mut n) = (0u32, 0u32);
        let mut read = |to, n: &mut u32| {
            let none = GuestPtr::null();
            k::RegQueryValueExW(self.0, none, GuestPtr::null(), GuestPtr::of(&mut kind), to, GuestPtr::of(n)) == 0
        };
        if !read(GuestPtr::null(), &mut n) {
            return None;
        }
        let mut v = Vector::new_in(HEAP);
        v.try_reserve_exact(n as usize / 2 + 1).ok()?;
        v.resize(n as usize / 2 + 1, 0u16);
        let read = read(start_of_mut(&mut v).cast(), &mut n);
        let end = v.iter().position(|&c| c == 0)?;
        v.truncate(end);
        (read && (kind == REG_SZ || kind == REG_EXPAND_SZ)).then_some(v)
    }

    /// Set the text of its value `name`.
    fn set(&self, name: Option<&[u16]>, text: &[u16]) -> Result<(), u32> {
        let (name, text) = (name.map(with_nul).transpose()?, with_nul(text)?);
        let name = name.as_ref().map_or(GuestPtr::null(), |n| start_of(n));
        let n = 2 * text.len() as u32;
        registry(k::RegSetValueExW(self.0, name, 0, REG_SZ, start_of(&text).cast(), n))
    }
}

/// Set value `name` of the key under `root`, and make the key first.
pub fn set(root: HKey, key: &[u16], name: Option<&[u16]>, text: &[u16]) -> Result<(), u32> {
    Key::made(root, key)?.set(name, text)
}

/// Remove a key and all in it. One that is not there is no error.
pub fn remove(root: HKey, key: &[u16]) -> Result<(), u32> {
    const ERROR_FILE_NOT_FOUND: u32 = 2;
    match k::RegDeleteTreeW(root, start_of(&with_nul(key)?)) {
        ERROR_FILE_NOT_FOUND => Ok(()),
        e => registry(e),
    }
}
