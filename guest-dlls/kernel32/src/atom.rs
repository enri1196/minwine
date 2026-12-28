//! The atom functions (M11, D862), kernel32's own as on Windows (native run
//! 49113584341: each is code in Windows' kernel32): the local table
//! (`AddAtom`, `FindAtom`, `DeleteAtom`, `GetAtomName`) and the global one
//! (`GlobalAddAtom` ...), which window properties' names share (D378). Both
//! tables are the process's, kept by the host behind the private window
//! bridge's atom operation (`nt_types::window::atom`); the naming rules are
//! `rtl::atom`'s and the table's `nt_layer::atoms`'.
//!
//! The caller's string is copied here first; the host gets at most 256 units
//! of it (one more than the longest name, so a longer one is refused there). A
//! bad pointer faults in the caller's thread. A name is copied out here too.
//! The ANSI forms convert through the process's ANSI code page, in which a unit
//! has up to three bytes: a manifest can make it UTF-8 (D314).

use nt_types::window::{self as op, atom as sel};
use nt_types::{NtStatus, RawCall, Sysno};

use crate::error::*;
use crate::ptr::{self, GuestPtr, GuestSlice};
use crate::text::Char;

/// `ERROR_NOACCESS`: the bridge itself failed.
const NOACCESS: Win32 = Win32(998);

/// The most characters of a name that count: in UTF-8 a unit has at most three.
const NAME: usize = 3 * sel::NAME_UNITS;

/// An `ATOM` in a register: its low 16 bits count, and the upper ones of an
/// argument are undefined (Win64).
#[derive(Clone, Copy, Debug)]
#[repr(transparent)]
pub struct Atom(u32);

impl Atom {
    const NONE: Atom = Atom(0);

    fn number(self) -> u16 {
        self.0 as u16
    }
}

/// The atom, or 0 with the error.
fn or_none(r: R<Atom>) -> Atom {
    or(r, Atom::NONE)
}

/// One of the process's two tables.
#[derive(Clone, Copy, Debug)]
#[repr(u64)]
enum Table {
    Local = sel::LOCAL,
    Global = sel::GLOBAL,
}

impl Table {
    /// One operation: the value.
    fn call(self, selector: u64, what: u64, more: u64) -> R<u64> {
        let args = [selector, self as u64, what, more, 0, 0, 0, 0, 0, 0, 0, 0];
        let (mut request, mut result) = (op::WindowCall { args }, op::WindowResult::default());
        let status = ptr::gate_call(&RawCall::new(
            Sysno::MinwineWindow,
            &[u64::from(op::ATOM), GuestPtr::of(&mut request).addr(), GuestPtr::of(&mut result).addr()],
        ));
        if status != NtStatus::SUCCESS {
            return Err(NOACCESS);
        }
        Win32(result.error).ok().map(|()| result.value)
    }

    /// `ADD` or `FIND` of a name argument: an atom (`MAKEINTATOM`, at most
    /// 0xFFFF) or a string.
    fn named<T: Char + PartialEq>(self, selector: u64, name: GuestPtr<T>) -> R<Atom> {
        if name.addr() <= 0xFFFF {
            return self.call(selector, name.addr(), 0).map(|atom| Atom(atom as u32));
        }
        let mut own = [T::default(); NAME];
        let mut n = 0;
        for unit in own.iter_mut().take(NAME / size_of::<T>()) {
            *unit = name.add(n).read();
            if *unit == T::default() {
                break;
            }
            n += 1;
        }
        let units = T::read(GuestSlice::new(ptr::start_of(&own), n))?;
        let n = units.len().min(sel::NAME_UNITS);
        self.call(selector, ptr::start_of(&units).addr(), n as u64).map(|atom| Atom(atom as u32))
    }

    fn add<T: Char + PartialEq>(self, name: GuestPtr<T>) -> Atom {
        or_none(self.named(sel::ADD, name))
    }

    fn find<T: Char + PartialEq>(self, name: GuestPtr<T>) -> Atom {
        or_none(self.named(sel::FIND, name))
    }

    /// 0, or the atom with the error.
    fn delete(self, atom: Atom) -> Atom {
        let atom = Atom(atom.number().into());
        or(self.call(sel::DELETE, atom.0.into(), 0).map(|_| Atom::NONE), atom)
    }

    /// The name of `atom` copied to `out` with a NUL, at most `size - 1`
    /// characters: how many. In UTF-8 one that does not fit is an error, and as
    /// many whole characters as fit are there (native run 52188316749).
    fn name<T: Char + From<u8>>(self, atom: Atom, out: GuestPtr<T>, size: i32) -> R<u32> {
        let mut units = [0; sel::NAME_UNITS];
        let n = self.call(sel::NAME, atom.number().into(), ptr::start_of_mut(&mut units).addr())?;
        // On the stack: nothing is held if `out` is bad.
        let mut name = [T::default(); NAME];
        let n = {
            let converted = T::of(&units[..(n as usize).min(sel::NAME_UNITS - 1)])?;
            name[..converted.len()].copy_from_slice(&converted);
            converted.len()
        };
        let (name, size) = (&name[..n], size.max(0) as usize);
        let whole = T::fitting(name, size.saturating_sub(1));
        let copied = rtl::atom::copy_name(&name[..whole.unwrap_or_else(|n| n)], size, |i, c| out.add(i).write(c));
        // Also a size of 0 (the error is inferred).
        if whole.is_err() {
            Err(Win32::INSUFFICIENT_BUFFER)
        } else {
            copied.map(|n| n as u32).ok_or(Win32::INSUFFICIENT_BUFFER)
        }
    }
}

// ------------------------------------------------------------ global atoms

/// `BOOL InitAtomTable(DWORD nSize)` (D1305): the local table is there from
/// the start and has no buckets to number, which is the call's documented
/// success for a table already made.
#[unsafe(no_mangle)]
pub extern "system" fn InitAtomTable(_size: u32) -> u32 {
    1
}

/// `ATOM GlobalAddAtomW(LPCWSTR lpString)`.
#[unsafe(no_mangle)]
pub extern "system" fn GlobalAddAtomW(name: GuestPtr<u16>) -> Atom {
    Table::Global.add(name)
}

/// `ATOM GlobalAddAtomA(LPCSTR lpString)`.
#[unsafe(no_mangle)]
pub extern "system" fn GlobalAddAtomA(name: GuestPtr<u8>) -> Atom {
    Table::Global.add(name)
}

/// `ATOM GlobalAddAtomExW(LPCWSTR lpString, DWORD Flags)`: Learn names no
/// flag, so any is ignored (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn GlobalAddAtomExW(name: GuestPtr<u16>, _flags: u32) -> Atom {
    Table::Global.add(name)
}

/// `ATOM GlobalAddAtomExA(LPCSTR lpString, DWORD Flags)`.
#[unsafe(no_mangle)]
pub extern "system" fn GlobalAddAtomExA(name: GuestPtr<u8>, _flags: u32) -> Atom {
    Table::Global.add(name)
}

/// `ATOM GlobalFindAtomW(LPCWSTR lpString)`.
#[unsafe(no_mangle)]
pub extern "system" fn GlobalFindAtomW(name: GuestPtr<u16>) -> Atom {
    Table::Global.find(name)
}

/// `ATOM GlobalFindAtomA(LPCSTR lpString)`.
#[unsafe(no_mangle)]
pub extern "system" fn GlobalFindAtomA(name: GuestPtr<u8>) -> Atom {
    Table::Global.find(name)
}

/// `ATOM GlobalDeleteAtom(ATOM nAtom)`: 0, or `nAtom` on failure (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn GlobalDeleteAtom(atom: Atom) -> Atom {
    Table::Global.delete(atom)
}

/// `UINT GlobalGetAtomNameW(ATOM nAtom, LPWSTR lpBuffer, int nSize)`.
#[unsafe(no_mangle)]
pub extern "system" fn GlobalGetAtomNameW(atom: Atom, out: GuestPtr<u16>, size: i32) -> u32 {
    or(Table::Global.name(atom, out, size), 0)
}

/// `UINT GlobalGetAtomNameA(ATOM nAtom, LPSTR lpBuffer, int nSize)`.
#[unsafe(no_mangle)]
pub extern "system" fn GlobalGetAtomNameA(atom: Atom, out: GuestPtr<u8>, size: i32) -> u32 {
    or(Table::Global.name(atom, out, size), 0)
}

// ------------------------------------------------------------ local atoms

/// `ATOM AddAtomW(LPCWSTR lpString)`.
#[unsafe(no_mangle)]
pub extern "system" fn AddAtomW(name: GuestPtr<u16>) -> Atom {
    Table::Local.add(name)
}

/// `ATOM AddAtomA(LPCSTR lpString)`.
#[unsafe(no_mangle)]
pub extern "system" fn AddAtomA(name: GuestPtr<u8>) -> Atom {
    Table::Local.add(name)
}

/// `ATOM FindAtomW(LPCWSTR lpString)`.
#[unsafe(no_mangle)]
pub extern "system" fn FindAtomW(name: GuestPtr<u16>) -> Atom {
    Table::Local.find(name)
}

/// `ATOM FindAtomA(LPCSTR lpString)`.
#[unsafe(no_mangle)]
pub extern "system" fn FindAtomA(name: GuestPtr<u8>) -> Atom {
    Table::Local.find(name)
}

/// `ATOM DeleteAtom(ATOM nAtom)`: 0, or `nAtom` on failure (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn DeleteAtom(atom: Atom) -> Atom {
    Table::Local.delete(atom)
}

/// `UINT GetAtomNameW(ATOM nAtom, LPWSTR lpBuffer, int nSize)`.
#[unsafe(no_mangle)]
pub extern "system" fn GetAtomNameW(atom: Atom, out: GuestPtr<u16>, size: i32) -> u32 {
    or(Table::Local.name(atom, out, size), 0)
}

/// `UINT GetAtomNameA(ATOM nAtom, LPSTR lpBuffer, int nSize)`.
#[unsafe(no_mangle)]
pub extern "system" fn GetAtomNameA(atom: Atom, out: GuestPtr<u8>, size: i32) -> u32 {
    or(Table::Local.name(atom, out, size), 0)
}
