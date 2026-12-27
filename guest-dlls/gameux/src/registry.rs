//! Registry keys, all of the 64-bit view: one list for programs of either
//! width.

use guest_common::ptr::{start_of, start_of_mut, wcslen};

use crate::error::Win32;
use crate::imports as k;
use crate::text::Text;
use crate::{GuestPtr, Handle};

const KEY_WOW64_64KEY: u32 = 0x100;

/// What a key is opened for.
#[derive(Clone, Copy)]
#[repr(u32)]
pub enum Access {
    /// `KEY_READ`.
    Read = 0x2_0019 | KEY_WOW64_64KEY,
    /// `KEY_ALL_ACCESS`.
    All = 0xF_003F | KEY_WOW64_64KEY,
}

/// An open key, closed when dropped.
pub struct Key(Handle);

impl Drop for Key {
    fn drop(&mut self) {
        let _ = k::RegCloseKey(self.0);
    }
}

/// `HKEY_CURRENT_USER` and `HKEY_LOCAL_MACHINE`.
#[derive(Clone, Copy)]
#[repr(u64)]
pub enum Root {
    User = 0xFFFF_FFFF_8000_0001,
    Machine = 0xFFFF_FFFF_8000_0002,
}

impl Root {
    fn key(self) -> Handle {
        Handle::from_wide(self as u64)
    }

    pub fn open(self, path: &'static [u16], access: Access) -> Result<Key, Win32> {
        let mut key = Handle::NULL;
        k::RegOpenKeyExW(self.key(), start_of(path), 0, access as u32, GuestPtr::of(&mut key)).ok()?;
        Ok(Key(key))
    }

    /// Open the key at `path`, made if it is not there.
    pub fn create(self, path: &'static [u16]) -> Result<Key, Win32> {
        create(self.key(), path)
    }
}

fn create(under: Handle, name: &[u16]) -> Result<Key, Win32> {
    let mut key = Handle::NULL;
    let (none, any_user) = (GuestPtr::null(), GuestPtr::null());
    let access = Access::All as u32;
    k::RegCreateKeyExW(under, start_of(name), 0, none, 0, access, any_user, GuestPtr::of(&mut key), GuestPtr::null())
        .ok()?;
    Ok(Key(key))
}

impl Key {
    pub fn create(&self, name: &[u16]) -> Result<Key, Win32> {
        create(self.0, name)
    }

    /// Remove the key `name` below it.
    pub fn delete(&self, name: &[u16]) -> Result<(), Win32> {
        k::RegDeleteKeyExW(self.0, start_of(name), KEY_WOW64_64KEY, 0).ok()
    }

    /// The names of the keys below it that fit in `N` units with their NUL.
    pub fn names<const N: usize>(&self) -> impl Iterator<Item = [u16; N]> {
        let name = |i: u32| {
            let (mut name, mut units) = ([0; N], N as u32);
            let (reserved, class, class_units, written) =
                (GuestPtr::null(), GuestPtr::null(), GuestPtr::null(), GuestPtr::null());
            let (at, units) = (start_of_mut(&mut name), GuestPtr::of(&mut units));
            match k::RegEnumKeyExW(self.0, i, at, units, reserved, class, class_units, written) {
                Win32::SUCCESS => Some(Some(name)),
                Win32::MORE_DATA => Some(None),
                _ => None,
            }
        };
        (0..).map_while(name).flatten()
    }

    /// String value `name` of the key `sub` below it.
    pub fn string(&self, sub: &[u16], name: &'static [u16]) -> Option<Text> {
        const RRF_RT_REG_SZ: u32 = 2;
        let read = |to: GuestPtr<u16>, bytes: &mut u32| {
            let (sub, name, ty) = (start_of(sub), start_of(name), GuestPtr::null());
            k::RegGetValueW(self.0, sub, name, RRF_RT_REG_SZ, ty, to, GuestPtr::of(bytes))
        };
        let mut bytes = 0;
        if !matches!(read(GuestPtr::null(), &mut bytes), Win32::SUCCESS | Win32::MORE_DATA) {
            return None;
        }
        let mut text = Text::zeroed(bytes as usize / 2 + 1).ok()?;
        let units = text.units_mut();
        bytes = 2 * units.len() as u32;
        read(start_of_mut(units), &mut bytes).ok().ok()?;
        Some(text)
    }

    /// Store the program's string `text` as value `name`.
    pub fn set_string(&self, name: &'static [u16], text: GuestPtr<u16>) -> Result<(), Win32> {
        const REG_SZ: u32 = 1;
        let bytes = 2 * (wcslen(text.addr()) + 1);
        k::RegSetValueExW(self.0, start_of(name), 0, REG_SZ, text, bytes as u32).ok()
    }
}
