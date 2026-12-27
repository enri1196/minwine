//! The atom functions (M11, D862), kernel32's own as on Windows (native run
//! 49113584341: each is code in Windows' kernel32): the local table
//! (`AddAtom`, `FindAtom`, `DeleteAtom`, `GetAtomName`) and the global one
//! (`GlobalAddAtom` ...), which window properties' names share (D378). Both
//! tables are the process's, kept by the host behind the private window
//! bridge's atom operation (`nt_types::window::atom`); the naming rules are
//! `rtl::atom`'s and the table's `nt_layer::atoms`'.
//!
//! The caller's string is copied here first, at most 256 units (one more
//! than the longest name, so a longer one is refused by the host); a bad
//! pointer faults in the caller's thread. A name is copied out here too.
//! An ATOM argument is the low 16 bits of its register (Win64: the upper
//! bits of a small argument are undefined). The ANSI forms convert through the ANSI code page, which is single-byte
//! in minwine (D48), so a byte is a unit.

use guest_common::ptr::{self, GuestPtr};
use nt_types::window::{self as op, atom as sel};
use nt_types::{NtStatus, RawCall, Sysno};

use crate::imports;
use nt_types::Ptr;

/// `ERROR_INSUFFICIENT_BUFFER`: `GetAtomName` with a size of 0 (inferred).
const ERROR_INSUFFICIENT_BUFFER: u32 = 122;
/// `ERROR_NOACCESS`: the bridge itself failed.
const ERROR_NOACCESS: u32 = 998;

/// One atom operation: the value, or the Win32 error.
fn call(args: [u64; 4]) -> Result<u64, u32> {
    let mut request = op::WindowCall { args: [args[0], args[1], args[2], args[3], 0, 0, 0, 0, 0, 0, 0, 0] };
    let mut result = op::WindowResult::default();
    let status = ptr::gate_call(&RawCall::new(
        Sysno::MinwineWindow,
        &[u64::from(op::ATOM), ptr::addr_of(&mut request), ptr::addr_of(&mut result)],
    ));
    if status != NtStatus::SUCCESS {
        return Err(ERROR_NOACCESS);
    }
    match result.error {
        0 => Ok(result.value),
        e => Err(e),
    }
}

/// The value as an ATOM, or 0 with the error.
fn atom_or_zero(r: Result<u64, u32>) -> u32 {
    match r {
        Ok(a) => a as u32,
        Err(e) => {
            imports::SetLastError(e);
            0
        }
    }
}

/// A name argument's copy: at most `NAME_UNITS` units, read until the NUL.
struct Text {
    units: [u16; sel::NAME_UNITS],
    len: usize,
}

impl Text {
    fn wide(p: u64) -> Text {
        let mut t = Text { units: [0; sel::NAME_UNITS], len: 0 };
        let g = GuestPtr::<u16>::new(p);
        while t.len < sel::NAME_UNITS {
            let c = g.add(t.len).read();
            if c == 0 {
                break;
            }
            t.units[t.len] = c;
            t.len += 1;
        }
        t
    }

    fn ansi(p: u64) -> Text {
        let mut bytes = [0u8; sel::NAME_UNITS];
        let g = GuestPtr::<u8>::new(p);
        let mut n = 0;
        while n < sel::NAME_UNITS {
            let c = g.add(n).read();
            if c == 0 {
                break;
            }
            bytes[n] = c;
            n += 1;
        }
        let mut t = Text { units: [0; sel::NAME_UNITS], len: 0 };
        if n != 0 {
            let got = imports::MultiByteToWideChar(
                0,
                0,
                bytes.as_ptr() as u64,
                n as i32,
                t.units.as_mut_ptr() as u64,
                sel::NAME_UNITS as i32,
            );
            t.len = got.max(0) as usize;
        }
        t
    }
}

/// ADD or FIND of a name argument: an atom (`MAKEINTATOM`, at most 0xFFFF)
/// or a string read by `read`.
fn named(selector: u64, table: u64, name: u64, read: fn(u64) -> Text) -> u32 {
    if name <= 0xFFFF {
        return atom_or_zero(call([selector, table, name, 0]));
    }
    let t = read(name);
    atom_or_zero(call([selector, table, t.units.as_ptr() as u64, t.len as u64]))
}

/// DeleteAtom: 0, or the atom with the error.
fn delete(table: u64, atom: u16) -> u32 {
    match call([sel::DELETE, table, u64::from(atom), 0]) {
        Ok(_) => 0,
        Err(e) => {
            imports::SetLastError(e);
            u32::from(atom)
        }
    }
}

/// The name of `atom` into the local `buf`: its length in units.
fn name_of(table: u64, atom: u16, buf: &mut [u16; sel::NAME_UNITS]) -> Result<usize, u32> {
    call([sel::NAME, table, u64::from(atom), buf.as_mut_ptr() as u64]).map(|n| (n as usize).min(sel::NAME_UNITS - 1))
}

/// GetAtomNameW: the name copied with a NUL, at most `size - 1` units.
fn name_w(table: u64, atom: u16, out: u64, size: i32) -> u32 {
    let mut buf = [0u16; sel::NAME_UNITS];
    let n = match name_of(table, atom, &mut buf) {
        Ok(n) => n,
        Err(e) => {
            imports::SetLastError(e);
            return 0;
        }
    };
    let p = GuestPtr::<u16>::new(out);
    match rtl::atom::copy_name(&buf[..n], size.max(0) as usize, |i, c| p.add(i).write(c)) {
        Some(k) => k as u32,
        None => {
            imports::SetLastError(ERROR_INSUFFICIENT_BUFFER);
            0
        }
    }
}

/// GetAtomNameA: the name in the ANSI code page, counted in bytes.
fn name_a(table: u64, atom: u16, out: u64, size: i32) -> u32 {
    let mut buf = [0u16; sel::NAME_UNITS];
    let n = match name_of(table, atom, &mut buf) {
        Ok(n) => n,
        Err(e) => {
            imports::SetLastError(e);
            return 0;
        }
    };
    let mut bytes = [0u8; 2 * sel::NAME_UNITS];
    let m = if n == 0 {
        0
    } else {
        imports::WideCharToMultiByte(
            0,
            0,
            buf.as_ptr() as u64,
            n as i32,
            bytes.as_mut_ptr() as u64,
            bytes.len() as i32,
            0,
            0,
        )
        .max(0) as usize
    };
    let p = GuestPtr::<u8>::new(out);
    match rtl::atom::copy_name(&bytes[..m], size.max(0) as usize, |i, c| p.add(i).write(c)) {
        Some(k) => k as u32,
        None => {
            imports::SetLastError(ERROR_INSUFFICIENT_BUFFER);
            0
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
pub extern "system" fn GlobalAddAtomW(name: Ptr) -> u32 {
    let name = nt_types::wide(name);
    named(sel::ADD, sel::GLOBAL, name, Text::wide)
}

/// `ATOM GlobalAddAtomA(LPCSTR lpString)`.
#[unsafe(no_mangle)]
pub extern "system" fn GlobalAddAtomA(name: Ptr) -> u32 {
    let name = nt_types::wide(name);
    named(sel::ADD, sel::GLOBAL, name, Text::ansi)
}

/// `ATOM GlobalAddAtomExW(LPCWSTR lpString, DWORD Flags)`: Learn names no
/// flag, so any is ignored (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn GlobalAddAtomExW(name: Ptr, _flags: u32) -> u32 {
    let name = nt_types::wide(name);
    GlobalAddAtomW(nt_types::narrow(name))
}

/// `ATOM GlobalAddAtomExA(LPCSTR lpString, DWORD Flags)`.
#[unsafe(no_mangle)]
pub extern "system" fn GlobalAddAtomExA(name: Ptr, _flags: u32) -> u32 {
    let name = nt_types::wide(name);
    GlobalAddAtomA(nt_types::narrow(name))
}

/// `ATOM GlobalFindAtomW(LPCWSTR lpString)`.
#[unsafe(no_mangle)]
pub extern "system" fn GlobalFindAtomW(name: Ptr) -> u32 {
    let name = nt_types::wide(name);
    named(sel::FIND, sel::GLOBAL, name, Text::wide)
}

/// `ATOM GlobalFindAtomA(LPCSTR lpString)`.
#[unsafe(no_mangle)]
pub extern "system" fn GlobalFindAtomA(name: Ptr) -> u32 {
    let name = nt_types::wide(name);
    named(sel::FIND, sel::GLOBAL, name, Text::ansi)
}

/// `ATOM GlobalDeleteAtom(ATOM nAtom)`: 0, or `nAtom` on failure (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn GlobalDeleteAtom(atom: u32) -> u32 {
    let atom = u64::from(atom);
    delete(sel::GLOBAL, atom as u16)
}

/// `UINT GlobalGetAtomNameW(ATOM nAtom, LPWSTR lpBuffer, int nSize)`.
#[unsafe(no_mangle)]
pub extern "system" fn GlobalGetAtomNameW(atom: u32, out: Ptr, size: i32) -> u32 {
    let atom = u64::from(atom);
    let out = nt_types::wide(out);
    name_w(sel::GLOBAL, atom as u16, out, size)
}

/// `UINT GlobalGetAtomNameA(ATOM nAtom, LPSTR lpBuffer, int nSize)`.
#[unsafe(no_mangle)]
pub extern "system" fn GlobalGetAtomNameA(atom: u32, out: Ptr, size: i32) -> u32 {
    let atom = u64::from(atom);
    let out = nt_types::wide(out);
    name_a(sel::GLOBAL, atom as u16, out, size)
}

// ------------------------------------------------------------ local atoms

/// `ATOM AddAtomW(LPCWSTR lpString)`.
#[unsafe(no_mangle)]
pub extern "system" fn AddAtomW(name: Ptr) -> u32 {
    let name = nt_types::wide(name);
    named(sel::ADD, sel::LOCAL, name, Text::wide)
}

/// `ATOM AddAtomA(LPCSTR lpString)`.
#[unsafe(no_mangle)]
pub extern "system" fn AddAtomA(name: Ptr) -> u32 {
    let name = nt_types::wide(name);
    named(sel::ADD, sel::LOCAL, name, Text::ansi)
}

/// `ATOM FindAtomW(LPCWSTR lpString)`.
#[unsafe(no_mangle)]
pub extern "system" fn FindAtomW(name: Ptr) -> u32 {
    let name = nt_types::wide(name);
    named(sel::FIND, sel::LOCAL, name, Text::wide)
}

/// `ATOM FindAtomA(LPCSTR lpString)`.
#[unsafe(no_mangle)]
pub extern "system" fn FindAtomA(name: Ptr) -> u32 {
    let name = nt_types::wide(name);
    named(sel::FIND, sel::LOCAL, name, Text::ansi)
}

/// `ATOM DeleteAtom(ATOM nAtom)`: 0, or `nAtom` on failure (Learn).
#[unsafe(no_mangle)]
pub extern "system" fn DeleteAtom(atom: u32) -> u32 {
    let atom = u64::from(atom);
    delete(sel::LOCAL, atom as u16)
}

/// `UINT GetAtomNameW(ATOM nAtom, LPWSTR lpBuffer, int nSize)`.
#[unsafe(no_mangle)]
pub extern "system" fn GetAtomNameW(atom: u32, out: Ptr, size: i32) -> u32 {
    let atom = u64::from(atom);
    let out = nt_types::wide(out);
    name_w(sel::LOCAL, atom as u16, out, size)
}

/// `UINT GetAtomNameA(ATOM nAtom, LPSTR lpBuffer, int nSize)`.
#[unsafe(no_mangle)]
pub extern "system" fn GetAtomNameA(atom: u32, out: Ptr, size: i32) -> u32 {
    let atom = u64::from(atom);
    let out = nt_types::wide(out);
    name_a(sel::LOCAL, atom as u16, out, size)
}
