//! Memory calls ntdll can make of others (D1301).

use core::ffi::c_void;

use guest_common::field;
use guest_common::handle::Handle;
use nt_types::NtStatus;
use nt_types::abi::{MemoryBasicInformation, UnicodeString};

use super::{checked, code, put, take};
use crate::heap::HeapBlock;
use crate::ptr::{GuestPtr, GuestSlice};
use crate::stubs::{self, MemExtendedParameter, NtQueryVirtualMemory, Slot};

/// `MemoryBasicInformation`, `MemoryMappedFilenameInformation`.
const BASIC: u32 = 0;
const MAPPED_FILENAME: u32 = 2;
/// `MEM_IMAGE`, `MEM_MAPPED`, `MEM_FREE`.
const IMAGE: u32 = 0x0100_0000;
const MAPPED: u32 = 0x0004_0000;
const FREE: u32 = 0x0001_0000;
/// Room for the longest name a `UNICODE_STRING` counts, and its head.
const NAME_ROOM: usize = 0x1_0010;
/// `ViewUnmap`: a child does not get the view.
const VIEW_UNMAP: u32 = 2;
/// `MEM_EXTENDED_PARAMETER_TYPE`: `MemExtendedParameterNumaNode`.
const NUMA_NODE: u64 = 2;
/// `MEM_UNMAP_WITH_TRANSIENT_BOOST`, `MEM_PRESERVE_PLACEHOLDER`.
const TRANSIENT_BOOST: u32 = 1;
const PRESERVE_PLACEHOLDER: u32 = 2;

nt_types::abi_struct! {
    #[layout(size = 16, x86 = 12, no_padding)]
    /// `NTPSS_MEMORY_BULK_INFORMATION`, which the entries follow.
    #[repr(C)]
    pub struct BulkInformation {
        flags: u32 = 0 | 0,
        count: u32 = 4 | 4,
        next: GuestPtr<c_void> = 8 | 8,
    }
}

/// The region of `process` at `at`, whatever it is.
fn region_at(process: Handle, at: GuestPtr<c_void>) -> Result<MemoryBasicInformation, NtStatus> {
    let mut m = MemoryBasicInformation::default();
    let out = GuestPtr::of(&mut m).cast();
    checked(NtQueryVirtualMemory(process, at, BASIC, out, size_of::<MemoryBasicInformation>(), GuestPtr::null()))?;
    Ok(m)
}

fn region(at: GuestPtr<c_void>) -> Result<MemoryBasicInformation, NtStatus> {
    region_at(Handle::CURRENT_PROCESS, at).ok().filter(|m| m.state != FREE).ok_or(NtStatus::INVALID_ADDRESS)
}

/// The name of the file mapped at `at`: the block that holds it, its
/// address and its units.
fn name(at: GuestPtr<c_void>) -> Result<(HeapBlock, GuestSlice<u16>), NtStatus> {
    let b = HeapBlock::new_zeroed(NAME_ROOM as u64).ok_or(NtStatus::NO_MEMORY)?;
    let process = Handle::CURRENT_PROCESS;
    checked(NtQueryVirtualMemory(process, at, MAPPED_FILENAME, b.start(), NAME_ROOM, GuestPtr::null()))?;
    let s = b.start::<UnicodeString>().read();
    Ok((b, GuestSlice::new(s.buffer.into(), usize::from(s.length) / 2)))
}

/// Is the image at `image` a mapping of the file mapped at `data`? Two views
/// of data are not (`STATUS_NOT_SAME_DEVICE`), and memory of no file is
/// `STATUS_CONFLICTING_ADDRESSES` (phnt). The files are told apart by their
/// names, so one file under two names counts as two (`limit
/// mapped-file-names`).
fn same_file(image: GuestPtr<c_void>, data: GuestPtr<c_void>) -> Result<(), NtStatus> {
    let (a, b) = (region(image)?, region(data)?);
    if [&a, &b].iter().any(|m| m.type_ != IMAGE && m.type_ != MAPPED) {
        return Err(NtStatus::CONFLICTING_ADDRESSES);
    }
    if a.allocation_base == b.allocation_base {
        return Ok(());
    }
    let no_file = |s: NtStatus| if s == NtStatus::NOT_SUPPORTED { s } else { NtStatus::CONFLICTING_ADDRESSES };
    let ((_first, x), (_second, y)) = (name(image).map_err(no_file)?, name(data).map_err(no_file)?);
    let same = (a.type_ == IMAGE || b.type_ == IMAGE) && x.len() == y.len() && x.iter().eq(y.iter());
    if same { Ok(()) } else { Err(NtStatus::NOT_SAME_DEVICE) }
}

/// The `count` `MEM_EXTENDED_PARAMETER`s at `at` that a view may have: a
/// preferred NUMA node, which changes nothing here. The others are not done.
fn parameters(at: GuestPtr<MemExtendedParameter>, count: u32) -> Result<(), NtStatus> {
    if at.is_null() != (count == 0) {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    for i in 0..count as usize {
        // The type is in the first word: the second one is its value.
        match take(at.add(i).cast::<u64>())? & 0xFF {
            NUMA_NODE => {}
            1..=7 => return Err(NtStatus::NOT_SUPPORTED),
            _ => return Err(NtStatus::INVALID_PARAMETER),
        }
    }
    Ok(())
}

/// The regions of the process from `at` on, as many as `length` bytes have room
/// for after the head of `out`, which says what there is from there on. phnt has
/// the structure, `NTPSS_MEMORY_BULK_INFORMATION`: the kind of entries asked
/// for, their number, the next address. The statuses are native run
/// 52106714478's (D1417); it had no 32-bit buffer on 8 bytes, so what is
/// answered in one is inferred.
fn bulk(
    process: Handle,
    mut at: GuestPtr<c_void>,
    out: GuestPtr<BulkInformation>,
    length: usize,
    written: GuestPtr<usize>,
) -> Result<(), NtStatus> {
    /// The two kinds there are answer alike.
    const FLAGS: u32 = 3;
    const HEAD: usize = size_of::<BulkInformation>();
    /// The x64 head, which the 32-bit call takes room for too.
    const LEAST: usize = 16;
    const ENTRY: usize = size_of::<MemoryBasicInformation>();
    if length < LEAST {
        return Err(NtStatus::INFO_LENGTH_MISMATCH);
    }
    if !out.slot().is_multiple_of(8) {
        return Err(NtStatus::DATATYPE_MISALIGNMENT);
    }
    let returned = |bytes: usize| if written.is_null() { Ok(()) } else { put(written, bytes) };
    match take(field!(out, BulkInformation.flags))? {
        0 => return returned(0).and(Err(NtStatus::INVALID_PARAMETER)),
        f if f & !FLAGS != 0 => return returned(0).and(Err(NtStatus::NOT_SUPPORTED)),
        _ => {}
    }
    let entries = out.add(1).cast::<MemoryBasicInformation>();
    let mut count = 0;
    let more = loop {
        let m = match region_at(process, at) {
            Ok(m) => m,
            Err(NtStatus::INVALID_PARAMETER) if count == 0 => return Err(NtStatus::INVALID_ADDRESS),
            Err(s) if count == 0 => return Err(s),
            // Past the last region.
            Err(_) => break false,
        };
        if HEAD + (count + 1) * ENTRY > length {
            break true;
        }
        put(entries.add(count), m)?;
        count += 1;
        // The last region of 32-bit memory ends where an address does.
        let next = m.base_address.checked_add(m.region_size);
        let next = next.map(|next| GuestPtr::new(nt_types::wide(next))); // raw-address: MEMORY_BASIC_INFORMATION has numbers
        match next {
            Some(next) if next.slot() > at.slot() => at = next,
            _ => break false,
        }
    };
    put(field!(out, BulkInformation.count), count as u32)?;
    // Past the last region too, where the next call finds nothing.
    put(field!(out, BulkInformation.next), at)?;
    returned(HEAD + count * ENTRY)?;
    if more { Err(NtStatus::MORE_ENTRIES) } else { Ok(()) }
}

super::calls! {
    /// `NTSTATUS NtPssCaptureVaSpaceBulk(HANDLE ProcessHandle, PVOID BaseAddress,
    /// PNTPSS_MEMORY_BULK_INFORMATION BulkInformation, SIZE_T
    /// BulkInformationLength, PSIZE_T ReturnLength)`
    fn NtPssCaptureVaSpaceBulk raw_NtPssCaptureVaSpaceBulk(
        process: Handle, base: GuestPtr<c_void>, out: GuestPtr<BulkInformation>, length: usize, written: GuestPtr<usize>
    ) {
        code(bulk(process, base, out, length, written))
    }
    /// `NTSTATUS NtAreMappedFilesTheSame(PVOID File1MappedAsAnImage, PVOID
    /// File2MappedAsFile)`
    fn NtAreMappedFilesTheSame raw_NtAreMappedFilesTheSame(image: GuestPtr<c_void>, data: GuestPtr<c_void>) {
        code(same_file(image, data))
    }
    /// `NTSTATUS NtReadVirtualMemoryEx(HANDLE ProcessHandle, PVOID BaseAddress,
    /// PVOID Buffer, SIZE_T NumberOfBytesToRead, PSIZE_T NumberOfBytesRead,
    /// ULONG Flags)`: Windows takes the flags 0, 1 and 2 (phnt), whose last two
    /// nothing describes. 1 reads as 0 does (run 52106714478, D1417).
    fn NtReadVirtualMemoryEx raw_NtReadVirtualMemoryEx(
        process: Handle, base: GuestPtr<c_void>, buffer: GuestPtr<u8>, size: usize, read: GuestPtr<usize>, flags: u32
    ) {
        match flags {
            0 | 1 => stubs::NtReadVirtualMemory(process, base, buffer, size, read),
            2 => NtStatus::NOT_SUPPORTED,
            _ => NtStatus::INVALID_PARAMETER,
        }
    }
    /// `NTSTATUS NtMapViewOfSectionEx(HANDLE SectionHandle, HANDLE
    /// ProcessHandle, PVOID *BaseAddress, PLARGE_INTEGER SectionOffset, PSIZE_T
    /// ViewSize, ULONG AllocationType, ULONG PageProtection,
    /// PMEM_EXTENDED_PARAMETER ExtendedParameters, ULONG
    /// ExtendedParameterCount)`
    fn NtMapViewOfSectionEx raw_NtMapViewOfSectionEx(
        section: Handle, process: Handle, base: GuestPtr<GuestPtr<c_void>>, offset: GuestPtr<i64>, size: GuestPtr<usize>, kind: u32, protect: u32, list: GuestPtr<MemExtendedParameter>,
        count: u32
    ) {
        if let Err(s) = parameters(list, count) {
            return s;
        }
        stubs::NtMapViewOfSection(section, process, base, 0, 0, offset, size, VIEW_UNMAP, kind, protect)
    }
    /// `NTSTATUS NtUnmapViewOfSectionEx(HANDLE ProcessHandle, PVOID
    /// BaseAddress, ULONG Flags)`. No view replaces a placeholder here, so none
    /// can be left in its place.
    fn NtUnmapViewOfSectionEx raw_NtUnmapViewOfSectionEx(process: Handle, base: GuestPtr<c_void>, flags: u32) {
        match flags {
            0 | TRANSIENT_BOOST => stubs::NtUnmapViewOfSection(process, base),
            f if f & !(TRANSIENT_BOOST | PRESERVE_PLACEHOLDER) != 0 => NtStatus::INVALID_PARAMETER_3,
            _ => NtStatus::NOT_SUPPORTED,
        }
    }
}
