//! ntdll's private atom tables (D1165), over [`rtl::atom_table`].

use nt_types::status::NtStatus;
use nt_types::{Ptr, wide};
use rtl::atom_table::{self as table, Query};
use rtl::mem::{At, Memory};

use crate::mem::{Guest, locked_at};
use crate::ptr::{read_ptr, write_ptr};

/// Run `f` with the table's lock held; `STATUS_INVALID_PARAMETER` for
/// something else.
fn with(at: u64, f: impl FnOnce(&mut Guest) -> NtStatus) -> u32 {
    if !table::is_table(&Guest, at) {
        return NtStatus::INVALID_PARAMETER.0;
    }
    locked_at(table::lock::<Guest>(at), || f(&mut Guest)).0
}

/// Write the atom a function answers, if both sides want that.
fn answer(m: &mut Guest, atom: Ptr, (status, value): (NtStatus, Option<u16>)) -> NtStatus {
    if let (at, Some(value)) = (wide(atom), value)
        && at != 0
    {
        m.set(At::new(at), value);
    }
    status
}

/// `NTSTATUS RtlCreateAtomTable(ULONG NumberOfBuckets, PVOID *AtomTableHandle)`:
/// a table that is there already stays.
#[unsafe(no_mangle)]
pub extern "system" fn RtlCreateAtomTable(buckets: u32, handle: Ptr) -> u32 {
    let handle = wide(handle);
    if read_ptr(handle) == 0 {
        let at = table::create(&mut Guest, buckets);
        if at == 0 {
            return NtStatus::NO_MEMORY.0;
        }
        write_ptr(handle, at);
    }
    NtStatus::SUCCESS.0
}

/// `NTSTATUS RtlDestroyAtomTable(PVOID AtomTableHandle)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlDestroyAtomTable(handle: Ptr) -> u32 {
    let at = wide(handle);
    if !table::is_table(&Guest, at) {
        return NtStatus::INVALID_PARAMETER.0;
    }
    table::destroy(&mut Guest, at);
    NtStatus::SUCCESS.0
}

/// `NTSTATUS RtlEmptyAtomTable(PVOID AtomTableHandle, BOOLEAN IncludePinnedAtoms)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlEmptyAtomTable(handle: Ptr, pinned: u8) -> u32 {
    let at = wide(handle);
    with(at, |m| {
        table::empty(m, at, pinned != 0);
        NtStatus::SUCCESS
    })
}

/// `NTSTATUS RtlAddAtomToAtomTable(PVOID AtomTableHandle, PCWSTR AtomName, PRTL_ATOM Atom)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlAddAtomToAtomTable(handle: Ptr, name: Ptr, atom: Ptr) -> u32 {
    let at = wide(handle);
    with(at, |m| {
        let added = table::add(m, at, wide(name));
        answer(m, atom, added)
    })
}

/// `NTSTATUS RtlLookupAtomInAtomTable(PVOID AtomTableHandle, PCWSTR AtomName, PRTL_ATOM Atom)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlLookupAtomInAtomTable(handle: Ptr, name: Ptr, atom: Ptr) -> u32 {
    let at = wide(handle);
    with(at, |m| {
        let found = table::lookup(m, at, wide(name));
        answer(m, atom, found)
    })
}

/// `NTSTATUS RtlDeleteAtomFromAtomTable(PVOID AtomTableHandle, RTL_ATOM Atom)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlDeleteAtomFromAtomTable(handle: Ptr, atom: u16) -> u32 {
    let at = wide(handle);
    with(at, |m| table::delete(m, at, atom))
}

/// `NTSTATUS RtlPinAtomInAtomTable(PVOID AtomTableHandle, RTL_ATOM Atom)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlPinAtomInAtomTable(handle: Ptr, atom: u16) -> u32 {
    let at = wide(handle);
    with(at, |m| table::pin(m, at, atom))
}

/// `NTSTATUS RtlQueryAtomInAtomTable(PVOID AtomTableHandle, RTL_ATOM Atom, PULONG AtomUsage, PULONG AtomFlags, PWSTR AtomName, PULONG AtomNameLength)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlQueryAtomInAtomTable(
    handle: Ptr,
    atom: u16,
    usage: Ptr,
    flags: Ptr,
    name: Ptr,
    name_length: Ptr,
) -> u32 {
    let at = wide(handle);
    let q = Query { usage: wide(usage), flags: wide(flags), name: wide(name), name_length: wide(name_length) };
    with(at, |m| table::query(m, at, atom, q))
}

/// `BOOLEAN RtlGetIntegerAtom(PCWSTR AtomName, PUSHORT IntegerAtom)`: 0xC000
/// for `#` and a number that is no atom.
#[unsafe(no_mangle)]
pub extern "system" fn RtlGetIntegerAtom(name: Ptr, atom: Ptr) -> u8 {
    let value = table::integer_atom(&Guest, wide(name));
    answer(&mut Guest, atom, (NtStatus::SUCCESS, value));
    value.is_some().into()
}
