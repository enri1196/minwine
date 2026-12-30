//! ntdll's private atom tables (D1275), over [`rtl::atom_table`].
//!
//! Under a table's lock no heap memory is taken or given back, and nothing of the program's is
//! touched (D1427): a name is copied before, and what is answered is written after. A
//! bad name or place answers `STATUS_ACCESS_VIOLATION` (native run A46, D1430).

use nt_types::{NtStatus, Ptr};
use rtl::atom_table::{self as table, AtomTable, Query};

use crate::mem::{Guest, locked, locked_with_memory, making};
use crate::ptr::{GuestPtr, GuestSlice, attempt};
use crate::secdesc::code;
use crate::sync::SrwLock;
use crate::text::{self, Text};

/// `PVOID AtomTableHandle`.
type TablePtr = GuestPtr<AtomTable<Ptr>>; // raw-address: this width's layout

/// `STATUS_INVALID_PARAMETER` for something else than an atom table.
fn table_at(handle: TablePtr) -> Result<(u64, GuestPtr<SrwLock>), NtStatus> {
    let at = handle.addr(); // raw-address: `rtl`'s atom tables have numbers
    if !table::is_table(&Guest, at) {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    Ok((at, GuestPtr::new(table::lock::<Guest>(at)))) // raw-address: `rtl`'s atom tables have numbers
}

/// What the program names an atom with: a number below 0x10000, or a text.
enum Name {
    Number(u16),
    Short([u16; Name::SHORT]),
    Text(Text),
}

impl Name {
    /// The units of most names, with their terminator.
    const SHORT: usize = 64;

    /// The name at `name`, copied with a terminator.
    fn of(name: GuestPtr<u16>) -> Result<Name, NtStatus> {
        let low = u16::try_from(name.addr()); // raw-address: a low number is an atom
        if let Ok(number) = low {
            return Ok(Name::Number(number));
        }
        let mut short = [0; Name::SHORT];
        let read = |(i, unit): (usize, &mut u16)| {
            *unit = name.add(i).read_once();
            *unit == 0
        };
        if attempt(|| short.iter_mut().enumerate().any(read)).ok_or(NtStatus::ACCESS_VIOLATION)? {
            return Ok(Name::Short(short));
        }
        // The copy owns nothing when the text is read for the first time, and faults then.
        let units = attempt(|| text::terminated(name)).ok_or(NtStatus::ACCESS_VIOLATION)?;
        let mut copy = text::zeroed(units.len() + 1)?;
        let to = &mut copy[..units.len()];
        attempt(|| units.read_into(to)).ok_or(NtStatus::ACCESS_VIOLATION)?;
        Ok(Name::Text(copy))
    }

    /// The number that `rtl` reads it by.
    fn addr(&self) -> u64 {
        match self {
            Name::Number(number) => (*number).into(),
            Name::Short(text) => text.as_ptr() as u64,
            Name::Text(text) => text.as_ptr() as u64,
        }
    }
}

/// Write the atom a function answers, if both sides want that.
fn answer(atom: GuestPtr<u16>, value: Option<u16>) -> Result<(), NtStatus> {
    match value {
        Some(value) if !atom.is_null() => attempt(|| atom.write(value)).ok_or(NtStatus::ACCESS_VIOLATION),
        _ => Ok(()),
    }
}

/// `NTSTATUS RtlCreateAtomTable(ULONG NumberOfBuckets, PVOID *AtomTableHandle)`:
/// a table that is there already stays.
#[unsafe(no_mangle)]
pub extern "system" fn RtlCreateAtomTable(buckets: u32, handle: GuestPtr<TablePtr>) -> NtStatus {
    if !handle.read_once().is_null() {
        return NtStatus::SUCCESS;
    }
    code(making(|m| match table::create(m, buckets) {
        0 => Err(NtStatus::NO_MEMORY),
        at => {
            handle.write(TablePtr::new(at)); // raw-address: `rtl`'s atom tables have numbers
            Ok(())
        }
    }))
}

/// `NTSTATUS RtlDestroyAtomTable(PVOID AtomTableHandle)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlDestroyAtomTable(handle: TablePtr) -> NtStatus {
    code(table_at(handle).map(|(at, _)| table::destroy(&mut Guest, at)))
}

/// `NTSTATUS RtlEmptyAtomTable(PVOID AtomTableHandle, BOOLEAN IncludePinnedAtoms)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlEmptyAtomTable(handle: TablePtr, pinned: u8) -> NtStatus {
    code(table_at(handle).map(|(at, lock)| locked_with_memory(lock, |m| table::empty(m, at, pinned != 0))))
}

/// `NTSTATUS RtlAddAtomToAtomTable(PVOID AtomTableHandle, PCWSTR AtomName, PRTL_ATOM Atom)`: with
/// a bad place for the atom the table is as it was.
#[unsafe(no_mangle)]
pub extern "system" fn RtlAddAtomToAtomTable(handle: TablePtr, name: GuestPtr<u16>, atom: GuestPtr<u16>) -> NtStatus {
    let add = || {
        let (at, lock) = table_at(handle)?;
        let name = Name::of(name)?;
        let (status, value) = locked_with_memory(lock, |m| table::add(m, at, name.addr())); // raw-address: as above
        answer(atom, value).inspect_err(|_| {
            if let (NtStatus::SUCCESS, Some(value)) = (status, value) {
                locked_with_memory(lock, |m| table::delete(m, at, value));
            }
        })?;
        Ok(status)
    };
    add().unwrap_or_else(|status| status)
}

/// `NTSTATUS RtlLookupAtomInAtomTable(PVOID AtomTableHandle, PCWSTR AtomName, PRTL_ATOM Atom)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlLookupAtomInAtomTable(
    handle: TablePtr,
    name: GuestPtr<u16>,
    atom: GuestPtr<u16>,
) -> NtStatus {
    let lookup = || {
        let (at, lock) = table_at(handle)?;
        let name = Name::of(name)?;
        let (status, value) = locked(lock, || table::lookup(&Guest, at, name.addr())); // raw-address: as above
        answer(atom, value)?;
        Ok(status)
    };
    lookup().unwrap_or_else(|status| status)
}

/// `NTSTATUS RtlDeleteAtomFromAtomTable(PVOID AtomTableHandle, RTL_ATOM Atom)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlDeleteAtomFromAtomTable(handle: TablePtr, atom: u16) -> NtStatus {
    match table_at(handle) {
        Ok((at, lock)) => locked_with_memory(lock, |m| table::delete(m, at, atom)),
        Err(status) => status,
    }
}

/// `NTSTATUS RtlPinAtomInAtomTable(PVOID AtomTableHandle, RTL_ATOM Atom)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlPinAtomInAtomTable(handle: TablePtr, atom: u16) -> NtStatus {
    match table_at(handle) {
        Ok((at, lock)) => locked(lock, || table::pin(&mut Guest, at, atom)),
        Err(status) => status,
    }
}

/// What a table knows of an atom.
struct Known {
    usage: u32,
    flags: u32,
    name: [u16; Known::ROOM],
    /// The units of the name, without its terminator.
    len: usize,
}

impl Known {
    /// The longest name and a terminator.
    const ROOM: usize = rtl::atom::MAX_NAME + 1;

    fn of((at, lock): (u64, GuestPtr<SrwLock>), atom: u16) -> Result<Known, NtStatus> {
        let mut known = Known { usage: 0, flags: 0, name: [0; Known::ROOM], len: 0 };
        let mut bytes = size_of_val(&known.name) as u32;
        let q = Query {
            usage: GuestPtr::of(&mut known.usage).addr(), // raw-address: `rtl`'s atom tables have numbers
            flags: GuestPtr::of(&mut known.flags).addr(), // raw-address: as above
            name: GuestPtr::of(&mut known.name).addr(),   // raw-address: as above
            name_length: GuestPtr::of(&mut bytes).addr(), // raw-address: as above
        };
        match locked(lock, || table::query(&mut Guest, at, atom, q)) {
            NtStatus::SUCCESS => {
                known.len = (bytes as usize / 2).min(Known::ROOM - 1);
                Ok(known)
            }
            status => Err(status),
        }
    }

    /// Tell the program, in Windows' order: the length is read first.
    fn give(&self, usage: GuestPtr<u32>, flags: GuestPtr<u32>, name: GuestPtr<u16>, length: GuestPtr<u32>) -> NtStatus {
        let wanted = !name.is_null() && !length.is_null();
        let bytes = if wanted { length.read_once() } else { 0 };
        if !usage.is_null() {
            usage.write(self.usage);
        }
        if !flags.is_null() {
            flags.write(self.flags);
        }
        if !wanted {
            return NtStatus::SUCCESS;
        }
        let units = &self.name[..self.len];
        match bytes / 2 {
            0 => {
                length.write(size_of_val(units) as u32);
                NtStatus::BUFFER_TOO_SMALL
            }
            1 => NtStatus::BUFFER_TOO_SMALL,
            room => {
                let units = &units[..units.len().min(room as usize - 1)];
                GuestSlice::new(name, units.len()).copy_from(units);
                name.add(units.len()).write(0);
                length.write(size_of_val(units) as u32);
                NtStatus::SUCCESS
            }
        }
    }
}

/// `NTSTATUS RtlQueryAtomInAtomTable(PVOID AtomTableHandle, RTL_ATOM Atom, PULONG AtomUsage, PULONG AtomFlags, PWSTR AtomName, PULONG AtomNameLength)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlQueryAtomInAtomTable(
    handle: TablePtr,
    atom: u16,
    usage: GuestPtr<u32>,
    flags: GuestPtr<u32>,
    name: GuestPtr<u16>,
    name_length: GuestPtr<u32>,
) -> NtStatus {
    match table_at(handle).and_then(|table| Known::of(table, atom)) {
        Ok(known) => attempt(|| known.give(usage, flags, name, name_length)).unwrap_or(NtStatus::ACCESS_VIOLATION),
        Err(status) => status,
    }
}

/// `BOOLEAN RtlGetIntegerAtom(PCWSTR AtomName, PUSHORT IntegerAtom)`: 0xC000
/// for `#` and a number that is no atom. A bad name or place raises.
#[unsafe(no_mangle)]
pub extern "system" fn RtlGetIntegerAtom(name: GuestPtr<u16>, atom: GuestPtr<u16>) -> u8 {
    let value = table::integer_atom(&Guest, name.addr()); // raw-address: `rtl`'s atom tables have numbers
    if let Some(value) = value
        && !atom.is_null()
    {
        atom.write(value);
    }
    value.is_some().into()
}
