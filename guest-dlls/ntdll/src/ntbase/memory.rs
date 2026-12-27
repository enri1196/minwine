//! Memory calls ntdll can make of others (D1301).

use nt_types::abi::{MemoryBasicInformation, UnicodeString};
use nt_types::{Handle, NtStatus, Ptr, SPtr, Sysno, narrow, pick, wide, wide_s};

use super::{code, copy, put, take};
use crate::heap::HeapBlock;
use crate::ptr::{GuestPtr, GuestSlice, addr_of};
use crate::stubs::{NtQueryVirtualMemory, call};

/// `MemoryBasicInformation`, `MemoryMappedFilenameInformation`.
const BASIC: u32 = 0;
const MAPPED_FILENAME: u32 = 2;
/// `MEM_IMAGE`, `MEM_MAPPED`, `MEM_FREE`.
const IMAGE: u32 = 0x0100_0000;
const MAPPED: u32 = 0x0004_0000;
const FREE: u32 = 0x0001_0000;
/// Room for the longest name a `UNICODE_STRING` counts, and its head.
const NAME_ROOM: u32 = 0x1_0010;
/// `ViewUnmap`: a child does not get the view.
const VIEW_UNMAP: u64 = 2;
/// `MEM_EXTENDED_PARAMETER_TYPE`: `MemExtendedParameterNumaNode`.
const NUMA_NODE: u64 = 2;
/// `MEM_UNMAP_WITH_TRANSIENT_BOOST`, `MEM_PRESERVE_PLACEHOLDER`.
const TRANSIENT_BOOST: u32 = 1;
const PRESERVE_PLACEHOLDER: u32 = 2;

fn region(at: u64) -> Result<MemoryBasicInformation, NtStatus> {
    let mut m = MemoryBasicInformation::default();
    let len = size_of::<MemoryBasicInformation>() as u64;
    let out = narrow(addr_of(&mut m));
    match NtQueryVirtualMemory(narrow(Handle::CURRENT_PROCESS.0), narrow(at), BASIC, out, narrow(len), 0) {
        0 if m.state != FREE => Ok(m),
        _ => Err(NtStatus::INVALID_ADDRESS),
    }
}

/// The name of the file mapped at `at`: the block that holds it, its
/// address and its units.
fn name(at: u64) -> Result<(HeapBlock, GuestSlice<u16>), NtStatus> {
    let b = HeapBlock::new_zeroed(NAME_ROOM.into()).ok_or(NtStatus::NO_MEMORY)?;
    let (process, room) = (narrow(Handle::CURRENT_PROCESS.0), narrow(NAME_ROOM.into()));
    match NtQueryVirtualMemory(process, narrow(at), MAPPED_FILENAME, narrow(b.addr()), room, 0) {
        0 => {}
        s => return Err(NtStatus(s)),
    }
    let s = GuestPtr::<UnicodeString>::new(b.addr()).read();
    Ok((b, GuestSlice::new(s.buffer.into(), usize::from(s.length) / 2)))
}

/// Is the image at `image` a mapping of the file mapped at `data`? Two views
/// of data are not (`STATUS_NOT_SAME_DEVICE`), and memory of no file is
/// `STATUS_CONFLICTING_ADDRESSES` (phnt). The files are told apart by their
/// names, so one file under two names counts as two (`limit
/// mapped-file-names`).
fn same_file(image: u64, data: u64) -> Result<(), NtStatus> {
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
fn parameters(at: u64, count: u32) -> Result<(), NtStatus> {
    if (at == 0) != (count == 0) {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    for i in 0..u64::from(count) {
        let mut head = [0u8; 8];
        take(at.wrapping_add(16 * i), &mut head)?;
        match u64::from_le_bytes(head) & 0xFF {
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
fn bulk(process: u64, mut at: u64, out: u64, length: u64, written: u64) -> Result<(), NtStatus> {
    /// The two kinds there are answer alike.
    const FLAGS: u32 = 3;
    const HEAD: u64 = pick(16, 12) as u64;
    /// The x64 head, which the 32-bit call takes room for too.
    const LEAST: u64 = 16;
    const ENTRY: u64 = size_of::<MemoryBasicInformation>() as u64;
    if length < LEAST {
        return Err(NtStatus::INFO_LENGTH_MISMATCH);
    }
    if !out.is_multiple_of(8) {
        return Err(NtStatus::DATATYPE_MISALIGNMENT);
    }
    let mut flags = [0u8; 4];
    take(out, &mut flags)?;
    let returned = |bytes: u64| if written != 0 { put(written, &narrow(bytes).to_le_bytes()) } else { Ok(()) };
    match u32::from_le_bytes(flags) {
        0 => return returned(0).and(Err(NtStatus::INVALID_PARAMETER)),
        f if f & !FLAGS != 0 => return returned(0).and(Err(NtStatus::NOT_SUPPORTED)),
        _ => {}
    }
    let mut count = 0u32;
    let more = loop {
        let mut m = MemoryBasicInformation::default();
        let (address, entry) = (narrow(at), narrow(addr_of(&mut m)));
        match NtQueryVirtualMemory(narrow(process), address, BASIC, entry, narrow(ENTRY), 0) {
            0 => {}
            s if count == 0 && s == NtStatus::INVALID_PARAMETER.0 => return Err(NtStatus::INVALID_ADDRESS),
            s if count == 0 => return Err(NtStatus(s)),
            // Past the last region.
            _ => break false,
        }
        let to = HEAD + u64::from(count) * ENTRY;
        if to + ENTRY > length {
            break true;
        }
        copy(Sysno::NtWriteVirtualMemory, out.wrapping_add(to), addr_of(&mut m), ENTRY as usize)?;
        count += 1;
        match m.base_address.checked_add(m.region_size) {
            Some(next) if wide(next) > at => at = wide(next),
            _ => break false,
        }
    };
    put(out.wrapping_add(4), &count.to_le_bytes())?;
    // Past the last region too, where the next call finds nothing.
    put(out.wrapping_add(8), &narrow(at).to_le_bytes())?;
    returned(HEAD + u64::from(count) * ENTRY)?;
    if more { Err(NtStatus::MORE_ENTRIES) } else { Ok(()) }
}

super::calls! {
    /// `NTSTATUS NtPssCaptureVaSpaceBulk(HANDLE ProcessHandle, PVOID BaseAddress,
    /// PNTPSS_MEMORY_BULK_INFORMATION BulkInformation, SIZE_T
    /// BulkInformationLength, PSIZE_T ReturnLength)`
    fn NtPssCaptureVaSpaceBulk raw_NtPssCaptureVaSpaceBulk(
        process: SPtr, base: Ptr, out: Ptr, length: Ptr, written: Ptr
    ) {
        code(bulk(wide_s(process), wide(base), wide(out), wide(length), wide(written)))
    }
    /// `NTSTATUS NtAreMappedFilesTheSame(PVOID File1MappedAsAnImage, PVOID
    /// File2MappedAsFile)`
    fn NtAreMappedFilesTheSame raw_NtAreMappedFilesTheSame(image: Ptr, data: Ptr) {
        code(same_file(wide(image), wide(data)))
    }
    /// `NTSTATUS NtReadVirtualMemoryEx(HANDLE ProcessHandle, PVOID BaseAddress,
    /// PVOID Buffer, SIZE_T NumberOfBytesToRead, PSIZE_T NumberOfBytesRead,
    /// ULONG Flags)`: Windows takes the flags 0, 1 and 2 (phnt), whose last two
    /// nothing describes. 1 reads as 0 does (run 52106714478, D1417).
    fn NtReadVirtualMemoryEx raw_NtReadVirtualMemoryEx(
        process: SPtr, base: Ptr, buffer: Ptr, size: Ptr, read: Ptr, flags: u32
    ) {
        match flags {
            0 | 1 => call(
                Sysno::NtReadVirtualMemory,
                &[wide_s(process), wide(base), wide(buffer), wide(size), wide(read)],
            ),
            2 => NtStatus::NOT_SUPPORTED.0,
            _ => NtStatus::INVALID_PARAMETER.0,
        }
    }
    /// `NTSTATUS NtMapViewOfSectionEx(HANDLE SectionHandle, HANDLE
    /// ProcessHandle, PVOID *BaseAddress, PLARGE_INTEGER SectionOffset, PSIZE_T
    /// ViewSize, ULONG AllocationType, ULONG PageProtection,
    /// PMEM_EXTENDED_PARAMETER ExtendedParameters, ULONG
    /// ExtendedParameterCount)`
    fn NtMapViewOfSectionEx raw_NtMapViewOfSectionEx(
        section: SPtr, process: SPtr, base: Ptr, offset: Ptr, size: Ptr, kind: u32, protect: u32, list: Ptr,
        count: u32
    ) {
        if let Err(s) = parameters(wide(list), count) {
            return s.0;
        }
        let (section, process) = (wide_s(section), wide_s(process));
        let view = [wide(base), 0, 0, wide(offset), wide(size), VIEW_UNMAP];
        let [base, zero_bits, commit, offset, size, inherit] = view;
        let args = [section, process, base, zero_bits, commit, offset, size, inherit, kind.into(), protect.into()];
        call(Sysno::NtMapViewOfSection, &args)
    }
    /// `NTSTATUS NtUnmapViewOfSectionEx(HANDLE ProcessHandle, PVOID
    /// BaseAddress, ULONG Flags)`. No view replaces a placeholder here, so none
    /// can be left in its place.
    fn NtUnmapViewOfSectionEx raw_NtUnmapViewOfSectionEx(process: SPtr, base: Ptr, flags: u32) {
        match flags {
            0 | TRANSIENT_BOOST => call(Sysno::NtUnmapViewOfSection, &[wide_s(process), wide(base)]),
            f if f & !(TRANSIENT_BOOST | PRESERVE_PLACEHOLDER) != 0 => NtStatus::INVALID_PARAMETER_3.0,
            _ => NtStatus::NOT_SUPPORTED.0,
        }
    }
}
