//! `AddReg` and `DelReg` (Learn, "INF AddReg Directive", "INF DelReg
//! Directive"): lines `root,[subkey],[value],[flags],[data…]`.

use alloc::vec::Vec;

use guest_common::log::log;
use guest_common::win32::Win32;

use crate::error::Error;
use crate::imports::{self as k, ProcessHeap};
use crate::inffile::InfFile;
use crate::install::directive;
use crate::ptr::{GuestPtr, start_of, start_of_mut};
use crate::set::HKey;
use crate::units::{Units, z};

/// `FLG_ADDREG_*`.
mod flag {
    pub const BINARY: u32 = 0x1;
    pub const NO_CLOBBER: u32 = 0x2;
    pub const DELETE: u32 = 0x4;
    pub const APPEND: u32 = 0x8;
    pub const KEY_ONLY: u32 = 0x10;
    pub const OVERWRITE_ONLY: u32 = 0x20;
    pub const KEY64: u32 = 0x1000;
    /// `FLG_ADDREG_KEYONLY_COMMON`: of both directives, the key alone.
    pub const KEY_ONLY_COMMON: u32 = 0x2000;
    pub const KEY32: u32 = 0x4000;
    /// `FLG_ADDREG_DELREG_BIT`: the operation is one of `DelReg`'s.
    pub const DELREG: u32 = 0x8000;
    /// `FLG_DELREG_OPERATION_MASK`.
    pub const DELREG_OPERATION: u32 = 0xFE;
    /// `FLG_DELREG_MULTI_SZ_DELSTRING`: the type `REG_MULTI_SZ`, the bit above
    /// and the operation 2.
    pub const DELETE_STRING: u32 = 0x1_8002;
    /// What says which operation of `DelReg` a line is.
    pub const DELREG_WHAT: u32 = 0xFFFF_0000 | DELREG | DELREG_OPERATION;
}

const REG_SZ: u32 = 1;
const REG_EXPAND_SZ: u32 = 2;
const REG_BINARY: u32 = 3;
const REG_DWORD: u32 = 4;
const REG_MULTI_SZ: u32 = 7;

type Bytes = Vec<u8, ProcessHeap>;

/// A key opened for a line, closed at its end.
struct Key(HKey);

impl Drop for Key {
    fn drop(&mut self) {
        k::RegCloseKey(self.0);
    }
}

fn ok(status: u32) -> Result<(), Error> {
    Win32(status).ok().map_err(Error::Other)
}

/// An `ERROR_FILE_NOT_FOUND` is no error where something is to go.
fn gone(status: u32) -> Result<(), Error> {
    const FILE_NOT_FOUND: u32 = 2;
    if status == FILE_NOT_FOUND { Ok(()) } else { ok(status) }
}

/// The line's root key.
fn root(name: &[u16], relative: HKey) -> Result<HKey, Error> {
    const ROOTS: [(&str, u32); 4] = [("HKCR", 0), ("HKCU", 1), ("HKLM", 2), ("HKU", 3)];
    if inf::is(name, "HKR") {
        return if relative.is_null() { Err(Error::InvalidHandle) } else { Ok(relative) };
    }
    let found = ROOTS.iter().find(|(root, _)| inf::is(name, root)).ok_or(Error::InvalidData)?;
    // `HKEY_CLASSES_ROOT` and the next, sign-extended on 64 bits.
    Ok(HKey::from_wide(0xFFFF_FFFF_8000_0000 | u64::from(found.1)))
}

/// One line of an `AddReg` or `DelReg` section.
struct Line<'a> {
    file: &'a InfFile,
    section: u32,
    line: u32,
    root: HKey,
    key: Units,
    /// The value's name; `None` for a line without that field.
    value: Option<Units>,
    flags: u32,
}

impl Line<'_> {
    /// `KEY_WOW64_64KEY` or `KEY_WOW64_32KEY`, if the flags ask for a view.
    fn view(&self) -> u32 {
        if self.flags & flag::KEY64 != 0 {
            0x100
        } else if self.flags & flag::KEY32 != 0 {
            0x200
        } else {
            0
        }
    }

    /// `KEY_ALL_ACCESS`, in that view.
    fn access(&self) -> u32 {
        0xF_003F | self.view()
    }

    fn open(&self) -> Result<Option<Key>, Error> {
        const FILE_NOT_FOUND: u32 = 2;
        let mut key = HKey::NULL;
        match k::RegOpenKeyExW(self.root, start_of(&self.key), 0, self.access(), GuestPtr::of(&mut key)) {
            FILE_NOT_FOUND => Ok(None),
            status => ok(status).map(|()| Some(Key(key))),
        }
    }

    fn create(&self) -> Result<Key, Error> {
        let none = GuestPtr::null();
        let mut key = HKey::NULL;
        let to = GuestPtr::of(&mut key);
        ok(k::RegCreateKeyExW(
            self.root,
            start_of(&self.key),
            0,
            none,
            0,
            self.access(),
            GuestPtr::null(),
            to,
            GuestPtr::null(),
        ))?;
        Ok(Key(key))
    }

    /// The value's name for a function: the default value's is empty.
    fn name(&self) -> GuestPtr<u16> {
        self.value.as_ref().map_or(GuestPtr::null(), |v| start_of(v))
    }

    /// Delete the value, or without one the key, with all under it.
    fn delete(&self) -> Result<(), Error> {
        let Some(key) = self.open()? else { return Ok(()) };
        match self.value {
            Some(_) => gone(k::RegDeleteValueW(key.0, self.name())),
            None => self.delete_key(key),
        }
    }

    fn delete_key(&self, key: Key) -> Result<(), Error> {
        // Never a whole root.
        if self.key.len() <= 1 {
            return Err(Error::InvalidData);
        }
        // `RegDeleteTree` takes no view with a key's name: `key` is in the right
        // one already.
        ok(k::RegDeleteTreeW(key.0, GuestPtr::null()))?;
        drop(key);
        gone(k::RegDeleteKeyExW(self.root, start_of(&self.key), self.view(), 0))
    }

    /// A line of `DelReg`.
    fn remove(&self) -> Result<(), Error> {
        if self.flags & flag::DELREG_WHAT == flag::DELETE_STRING {
            return self.delete_strings();
        }
        if self.flags & flag::DELREG_OPERATION != 0 {
            log(&[b"setupapi.dll: limit delreg-operations: a DelReg line of an INF asks for an unknown operation"]);
            return Err(Error::NotImplemented);
        }
        if self.flags & flag::KEY_ONLY_COMMON != 0 {
            return self.open()?.map_or(Ok(()), |key| self.delete_key(key));
        }
        self.delete()
    }

    /// Take every string that is the line's, in any case, out of a
    /// `REG_MULTI_SZ`. A value of another type stays as it is.
    fn delete_strings(&self) -> Result<(), Error> {
        let string = self.fields().next().transpose()?.filter(|s| !s.is_empty()).ok_or(Error::InvalidData)?;
        let Some(key) = self.open()? else { return Ok(()) };
        let before = self.before(&key)?;
        let old = || before.split(|&u| u == 0).filter(|s| !s.is_empty());
        if !old().any(|s| inf::same(s, &string)) {
            return Ok(());
        }
        // No longer than before, and the end's 0.
        let mut left = crate::units::empty();
        left.try_reserve_exact(before.len() + 1).map_err(|_| Error::NotEnoughMemory)?;
        for s in old().filter(|s| !inf::same(s, &string)) {
            left.extend_from_slice(s);
            left.push(0);
        }
        left.push(0);
        ok(k::RegSetValueExW(key.0, self.name(), 0, REG_MULTI_SZ, start_of(&left).cast(), 2 * left.len() as u32))
    }

    fn fields(&self) -> impl Iterator<Item = Result<Units, Error>> {
        /// The first field of the data.
        const DATA: u32 = 5;
        let n = self.file.inf.field_count(self.section, self.line).unwrap_or(0);
        (DATA..=n).map(|i| self.file.field(self.section, self.line, i))
    }

    /// The type and data a line gives its value.
    fn data(&self, key: &Key) -> Result<(u32, Bytes), Error> {
        let mut out: Bytes = Vec::new_in(ProcessHeap::new());
        let mut units = |text: &[u16]| {
            out.try_reserve(2 * text.len()).map_err(|_| Error::NotEnoughMemory)?;
            text.iter().for_each(|u| out.extend_from_slice(&u.to_le_bytes()));
            Ok::<(), Error>(())
        };
        let kind = self.flags >> 16;
        if self.flags & flag::BINARY == 0 {
            if kind != 1 {
                let text = self.fields().next().transpose()?;
                units(&z(text.as_deref().unwrap_or(&[]))?)?;
                return Ok((if kind == 2 { REG_EXPAND_SZ } else { REG_SZ }, out));
            }
            let before = if self.flags & flag::APPEND != 0 { self.before(key)? } else { crate::units::empty() };
            let old = || before.split(|&u| u == 0).filter(|s| !s.is_empty());
            old().try_for_each(|s| units(&z(s)?))?;
            for s in self.fields() {
                let s = s?;
                if !s.is_empty() && !old().any(|o| inf::same(o, &s)) {
                    units(&z(&s)?)?;
                }
            }
            units(&[0])?;
            return Ok((REG_MULTI_SZ, out));
        }
        let kind = match kind {
            0 => REG_BINARY,
            1 => REG_DWORD,
            2 => 0,
            other => other,
        };
        let count = self.fields().count();
        if kind == REG_DWORD && count <= 1 {
            let n = self.fields().next().transpose()?;
            let n = n.map_or(Some(0), |n| if n.is_empty() { Some(0) } else { inf::number(&n) });
            units(&[])?;
            out.try_reserve(4).map_err(|_| Error::NotEnoughMemory)?;
            out.extend_from_slice(&n.ok_or(Error::InvalidData)?.to_le_bytes());
            return Ok((kind, out));
        }
        out.try_reserve(count).map_err(|_| Error::NotEnoughMemory)?;
        for byte in self.fields() {
            // Two hexadecimal digits, with or without `0x`.
            let byte = byte?;
            let digits = match &byte[..] {
                [z, x, rest @ ..] if *z == b'0' as u16 && *x | 0x20 == b'x' as u16 => rest,
                all => all,
            };
            let n = digits.iter().try_fold(0u32, |n, &u| Some(n << 4 | char::from_u32(u.into())?.to_digit(16)?));
            out.push(n.and_then(|n| u8::try_from(n).ok()).ok_or(Error::InvalidData)?);
        }
        Ok((kind, out))
    }

    /// The strings a value has already.
    fn before(&self, key: &Key) -> Result<Units, Error> {
        let mut out = crate::units::empty();
        let (none, mut kind, mut len) = (GuestPtr::null(), 0, 0);
        let what = GuestPtr::of(&mut kind);
        if k::RegQueryValueExW(key.0, self.name(), none, what, GuestPtr::null(), GuestPtr::of(&mut len)) != 0
            || kind != REG_MULTI_SZ
        {
            return Ok(out);
        }
        out.try_reserve_exact(len as usize / 2 + 1).map_err(|_| Error::NotEnoughMemory)?;
        out.resize(len as usize / 2 + 1, 0);
        let to = start_of_mut(&mut out).cast();
        ok(k::RegQueryValueExW(key.0, self.name(), none, GuestPtr::null(), to, GuestPtr::of(&mut len)))?;
        Ok(out)
    }

    fn add(&self) -> Result<(), Error> {
        let has = |bits: u32| self.flags & bits != 0;
        if has(flag::DELREG) {
            return self.remove();
        }
        if has(flag::DELETE) {
            return self.delete();
        }
        let key = if has(flag::OVERWRITE_ONLY) {
            let Some(key) = self.open()? else { return Ok(()) };
            key
        } else {
            self.create()?
        };
        // A line that names neither a value nor data makes the key alone.
        let bare = self.value.is_none() && self.fields().next().is_none();
        if has(flag::KEY_ONLY | flag::KEY_ONLY_COMMON) || bare {
            return Ok(());
        }
        let none = GuestPtr::null();
        let there = k::RegQueryValueExW(key.0, self.name(), none, none, GuestPtr::null(), none) == 0;
        if there && has(flag::NO_CLOBBER) || !there && has(flag::OVERWRITE_ONLY) {
            return Ok(());
        }
        let (kind, data) = self.data(&key)?;
        ok(k::RegSetValueExW(key.0, self.name(), 0, kind, start_of(&data), data.len() as u32))
    }
}

/// Carry out the lines of the sections that `name` directives name.
fn lines(
    file: &InfFile,
    section: u32,
    name: &str,
    relative: HKey,
    act: impl Fn(&Line) -> Result<(), Error>,
) -> Result<(), Error> {
    directive(file, section, name, |value| {
        let Some(section) = file.inf.section(value) else { return Ok(()) };
        (0..file.inf.line_count(section)).try_for_each(|line| {
            let field = |n| file.field(section, line, n);
            let flags = field(4)?;
            let value = file.text(section, line, 3)?.filter(|v| !v.is_empty());
            act(&Line {
                file,
                section,
                line,
                root: root(&field(1)?, relative)?,
                key: z(&field(2)?)?,
                value: value.map(|v| z(&v)).transpose()?,
                flags: if flags.is_empty() { 0 } else { inf::number(&flags).ok_or(Error::InvalidData)? as u32 },
            })
        })
    })
}

pub fn install(file: &InfFile, section: u32, relative: HKey) -> Result<(), Error> {
    lines(file, section, "DelReg", relative, |line| line.remove())?;
    lines(file, section, "AddReg", relative, |line| line.add())
}
