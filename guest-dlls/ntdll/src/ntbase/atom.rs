//! The global atom table's calls (D1301): the table kernel32's
//! `GlobalAddAtom` and window properties use (D862, D378), kept by the
//! runtime behind the private window bridge's atom operation.

use nt_types::window::{self as op, atom as sel};
use nt_types::{NtStatus, Sysno};

use super::{checked, code, put, put_bytes};
use crate::ptr::GuestPtr;
use crate::stubs::{Slot, call};

/// `ATOM_FLAG_GLOBAL`, which phnt names for `NtAddAtomEx`.
const FLAG_GLOBAL: u32 = 2;
/// `AtomBasicInformation`, `AtomTableInformation`.
const BASIC: u32 = 0;
const TABLE: u32 = 1;
/// `ATOM_BASIC_INFORMATION`: `UsageCount`, `Flags`, `NameLength`, then the
/// name.
const BASIC_NAME: usize = 6;

/// One operation on the global table.
fn operate(selector: u64, a: u64, b: u64) -> Result<u64, NtStatus> {
    let mut request = op::WindowCall { args: [selector, sel::GLOBAL, a, b, 0, 0, 0, 0, 0, 0, 0, 0] };
    let mut result = op::WindowResult::default();
    let args = [op::ATOM.slot(), GuestPtr::of(&mut request).slot(), GuestPtr::of(&mut result).slot()];
    checked(call(Sysno::MinwineWindow, &args))?;
    // `nt_layer::atoms`' Win32 errors, and the bridge's for a bad pointer.
    Err(match result.error {
        0 => return Ok(result.value),
        2 => NtStatus::OBJECT_NAME_NOT_FOUND,
        6 => NtStatus::INVALID_HANDLE,
        8 => NtStatus::NO_MEMORY,
        123 => NtStatus::OBJECT_NAME_INVALID,
        998 => NtStatus::ACCESS_VIOLATION,
        _ => NtStatus::INVALID_PARAMETER,
    })
}

/// Add or find the atom of a name of `length` bytes, or of an integer atom
/// given as the name's address (`MAKEINTATOM`). Without a length there is no
/// name, integer or not, and an odd one is no error (run 52106714478, D1417):
/// its last byte is left out (inferred).
fn named(selector: u64, name: GuestPtr<u16>, length: u32, atom: GuestPtr<u16>) -> NtStatus {
    code((|| {
        if length == 0 {
            return Err(NtStatus::OBJECT_NAME_INVALID);
        }
        // One more than the longest name is enough to be refused.
        let units = u64::from(length / 2).min(sel::NAME_UNITS as u64);
        let a = operate(selector, name.slot(), units)? as u16;
        // The atom may not be wanted (inferred, from RtlAddAtomToAtomTable).
        if atom.is_null() { Ok(()) } else { put(atom, a) }
    })())
}

fn basic(atom: u16, info: GuestPtr<u8>, length: u32, ret: GuestPtr<u32>) -> Result<(), NtStatus> {
    // The name and its NUL, after the head.
    let mut name = [0u16; sel::NAME_UNITS];
    let n = operate(sel::NAME, atom.into(), GuestPtr::of(&mut name).slot())? as usize;
    // An integer atom counts as one reference and never goes (as
    // RtlQueryAtomInAtomTable says it).
    let count = if rtl::atom::is_integer(atom) { 1 | sel::PINNED } else { operate(sel::COUNT, atom.slot(), 0)? };
    let room = (length as usize).checked_sub(BASIC_NAME + 2).ok_or(NtStatus::INFO_LENGTH_MISMATCH)? / 2;
    // A longer name is cut, and what is told is the size of what is left;
    // without room for any of it nothing is stored and the size is the head's,
    // as an error (run 52106714478, D1417; that the head is not stored is
    // inferred).
    let cut = n.min(room);
    if !ret.is_null() {
        let size = if cut == 0 { BASIC_NAME } else { BASIC_NAME + 2 * cut + 2 };
        put(ret, size as u32)?;
    }
    if cut == 0 {
        return Err(NtStatus::BUFFER_TOO_SMALL);
    }
    let mut out = [0u8; BASIC_NAME + 2 * sel::NAME_UNITS];
    let references = u16::try_from(count as u32).unwrap_or(u16::MAX);
    let head = [references, u16::from(count & sel::PINNED != 0), 2 * cut as u16];
    for (to, v) in out.as_chunks_mut::<2>().0.iter_mut().zip(head.iter().chain(&name[..cut])) {
        *to = v.to_le_bytes();
    }
    put_bytes(info, &out[..BASIC_NAME + 2 * cut + 2])
}

fn table(info: GuestPtr<u8>, length: u32, ret: GuestPtr<u32>) -> Result<(), NtStatus> {
    let room = (length / 2).saturating_sub(2);
    // The list goes to the caller's buffer at once; its count comes first.
    let room_for = if info.is_null() { 0 } else { u64::from(room) };
    let list = if room_for == 0 { 0 } else { info.slot().checked_add(4).ok_or(NtStatus::ACCESS_VIOLATION)? };
    let n = operate(sel::LIST, list, room_for)? as u32;
    if !ret.is_null() {
        put(ret, 4 + 2 * n)?;
    }
    if length < 4 || n > room {
        return Err(NtStatus::INFO_LENGTH_MISMATCH);
    }
    put(info.cast(), n)
}

super::calls! {
    /// `NTSTATUS NtAddAtom(PCWSTR AtomName, ULONG Length, PRTL_ATOM Atom)`;
    /// `Length` is in bytes, without a NUL.
    fn NtAddAtom raw_NtAddAtom(name: GuestPtr<u16>, length: u32, atom: GuestPtr<u16>) {
        named(sel::ADD, name, length, atom)
    }
    /// `NTSTATUS NtAddAtomEx(PCWSTR AtomName, ULONG Length, PRTL_ATOM Atom,
    /// ULONG Flags)`. A flag phnt does not name is refused (inferred).
    fn NtAddAtomEx raw_NtAddAtomEx(name: GuestPtr<u16>, length: u32, atom: GuestPtr<u16>, flags: u32) {
        if flags & !FLAG_GLOBAL != 0 {
            return NtStatus::INVALID_PARAMETER;
        }
        named(sel::ADD, name, length, atom)
    }
    /// `NTSTATUS NtFindAtom(PCWSTR AtomName, ULONG Length, PRTL_ATOM Atom)`
    fn NtFindAtom raw_NtFindAtom(name: GuestPtr<u16>, length: u32, atom: GuestPtr<u16>) {
        named(sel::FIND, name, length, atom)
    }
    /// `NTSTATUS NtDeleteAtom(RTL_ATOM Atom)`
    fn NtDeleteAtom raw_NtDeleteAtom(atom: u16) {
        code(operate(sel::DELETE, atom.into(), 0).map(|_| ()))
    }
    /// `NTSTATUS NtQueryInformationAtom(RTL_ATOM Atom, ATOM_INFORMATION_CLASS
    /// AtomInformationClass, PVOID AtomInformation, ULONG
    /// AtomInformationLength, PULONG ReturnLength)`
    fn NtQueryInformationAtom raw_NtQueryInformationAtom(atom: u16, class: u32, info: GuestPtr<u8>, length: u32, ret: GuestPtr<u32>) {
        // Both classes' structures are aligned as a ULONG is (the same run).
        if length != 0 && !info.slot().is_multiple_of(4) {
            return NtStatus::DATATYPE_MISALIGNMENT;
        }
        code(match class {
            BASIC => basic(atom, info, length, ret),
            TABLE => table(info, length, ret),
            _ => Err(NtStatus::INVALID_INFO_CLASS),
        })
    }
}
