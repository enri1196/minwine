//! The virtual-memory `Local` calls on the VA manager (plan M3):
//! `Nt{Allocate,Free,Protect,Query}VirtualMemory`.
//!
//! Arguments arrive decoded by `nt_abi::local`; results go back as an
//! `NtReply` that the dispatcher copies out. Status values follow the
//! oracle where Windows documents nothing else (D42): for example
//! committing in free memory is `STATUS_NOT_MAPPED_VIEW`, protecting free
//! memory or freeing an image view `STATUS_INVALID_PARAMETER`.

use guest_mem::GuestPtr;
use nt_abi::local::LocalRequest;
use nt_abi::{NtReply, Output};
use nt_types::layout::{GUEST_END, GUEST_START, PAGE_SIZE, memory_basic_information as mbi};
use nt_types::memory::*;
use nt_types::{Handle, NtStatus};

use crate::vm::{Host, MemType, Protect, State, Vm, VmError};

/// `STATUS_INVALID_PARAMETER_3`: a bad `ZeroBits`.
const STATUS_INVALID_PARAMETER_3: NtStatus = NtStatus(0xC000_00F1);

/// One past the last `MEMORY_INFORMATION_CLASS` treated as known.
const MAX_MEMORY_CLASS: u32 = 16;

fn protect_status(e: VmError) -> NtStatus {
    match e {
        VmError::WriteExecute | VmError::InvalidProtection(_) => NtStatus::INVALID_PAGE_PROTECTION,
        VmError::InvalidParameter | VmError::OutOfRange { .. } => NtStatus::INVALID_PARAMETER,
        VmError::Conflict { .. } => NtStatus::CONFLICTING_ADDRESSES,
        VmError::NoMemory { .. } | VmError::Host(_) => NtStatus::NO_MEMORY,
        VmError::NotReserved { .. } => NtStatus::MEMORY_NOT_ALLOCATED,
        VmError::NotCommitted { .. } => NtStatus::NOT_COMMITTED,
        VmError::AccessDenied { .. } => NtStatus::ACCESS_DENIED,
        VmError::NotAtBase { .. } => NtStatus::FREE_VM_NOT_AT_BASE,
    }
}

/// The page protection for a request. `PAGE_WRITECOPY` exists only for
/// mapped and image memory.
fn protection(v: u32, kind: MemType) -> Result<Protect, NtStatus> {
    let p = Protect::from_win32(v).map_err(protect_status)?;
    if p == Protect::WriteCopy && kind == MemType::Private {
        return Err(NtStatus::INVALID_PAGE_PROTECTION);
    }
    Ok(p)
}

/// The highest address `ZeroBits` allows, as the oracle computes it:
/// 1 to 21 are counted from bit 31, 32 and up are a mask.
pub fn zero_bits_limit(zero_bits: u64) -> Result<Option<u64>, NtStatus> {
    match zero_bits {
        0 => Ok(None),
        1..=21 => Ok(Some((1u64 << (32 - zero_bits)) - 1)),
        22..=31 => Err(STATUS_INVALID_PARAMETER_3),
        mask => Ok(Some(u64::MAX >> mask.leading_zeros())),
    }
}

fn page_bounds(addr: u64, size: u64) -> Option<(u64, u64)> {
    let start = addr & !(PAGE_SIZE - 1);
    let end = addr.checked_add(size)?.checked_next_multiple_of(PAGE_SIZE)?;
    Some((start, end))
}

/// The reply of a call that writes back a base address and a size.
fn base_and_size(base_ptr: GuestPtr<u64>, base: u64, size_ptr: GuestPtr<u64>, size: u64) -> NtReply {
    NtReply::Out { status: NtStatus::SUCCESS, outputs: vec![Output::u64(base_ptr, base), Output::u64(size_ptr, size)] }
}

/// Handle a virtual-memory request. `Ldr*` requests are the module
/// loader's (`crate::modules`) and are refused here.
pub fn handle<H: Host>(vm: &mut Vm<H>, req: LocalRequest) -> NtReply {
    let r = match req {
        LocalRequest::AllocateVirtualMemory {
            process,
            base_ptr,
            base,
            zero_bits,
            size_ptr,
            size,
            allocation_type,
            protect,
        } => current(process)
            .and_then(|()| allocate(vm, base, zero_bits, size, allocation_type, protect))
            .map(|(b, s)| base_and_size(base_ptr, b, size_ptr, s)),
        LocalRequest::FreeVirtualMemory { process, base_ptr, base, size_ptr, size, free_type } => current(process)
            .and_then(|()| free(vm, base, size, free_type))
            .map(|(b, s)| base_and_size(base_ptr, b, size_ptr, s)),
        LocalRequest::ProtectVirtualMemory { process, base_ptr, base, size_ptr, size, new_protect, old_protect } => {
            current(process).and_then(|()| protect_range(vm, base, size, new_protect)).map(|(b, s, old)| NtReply::Out {
                status: NtStatus::SUCCESS,
                outputs: vec![Output::u64(base_ptr, b), Output::u64(size_ptr, s), Output::u32(old_protect, old)],
            })
        }
        LocalRequest::QueryVirtualMemory { process, address, class, buffer, length, return_length } => {
            current(process).and_then(|()| query(vm, address, class, buffer.addr(), length)).map(|data| {
                let mut outputs = vec![Output::new(buffer.addr(), data)];
                if let Some(rl) = return_length {
                    outputs.push(Output::u64(rl, mbi::SIZE as u64));
                }
                NtReply::Out { status: NtStatus::SUCCESS, outputs }
            })
        }
        LocalRequest::LoadDll { .. } | LocalRequest::GetDllHandle { .. } | LocalRequest::GetProcedureAddress { .. } => {
            Err(NtStatus::NOT_IMPLEMENTED)
        }
    };
    r.unwrap_or_else(NtReply::Status)
}

/// Only the current process: there are no other process handles (plan §1).
fn current(process: Handle) -> Result<(), NtStatus> {
    if process == Handle::CURRENT_PROCESS { Ok(()) } else { Err(NtStatus::INVALID_HANDLE) }
}

fn allocate<H: Host>(
    vm: &mut Vm<H>,
    base: u64,
    zero_bits: u64,
    size: u64,
    allocation_type: u32,
    protect: u32,
) -> Result<(u64, u64), NtStatus> {
    const KNOWN: u32 = MEM_COMMIT | MEM_RESERVE | MEM_TOP_DOWN | MEM_RESET | MEM_RESET_UNDO;
    if allocation_type & (MEM_WRITE_WATCH | MEM_PHYSICAL | MEM_LARGE_PAGES) != 0 {
        return Err(NtStatus::NOT_SUPPORTED);
    }
    if allocation_type & !KNOWN != 0 || size == 0 {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    let limit = zero_bits_limit(zero_bits)?;
    let reset = allocation_type & (MEM_RESET | MEM_RESET_UNDO);
    if reset != 0 {
        // MEM_RESET and MEM_RESET_UNDO stand alone. Keeping the contents is
        // a valid way to "discard" them, so on committed pages both are
        // no-ops.
        if allocation_type != reset || reset == MEM_RESET | MEM_RESET_UNDO {
            return Err(NtStatus::INVALID_PARAMETER);
        }
        let (start, end) = page_bounds(base, size).ok_or(NtStatus::INVALID_PARAMETER)?;
        for page in (start..end).step_by(PAGE_SIZE as usize) {
            match vm.query(page).map_err(protect_status)?.state {
                State::Committed(_) => {}
                _ => return Err(NtStatus::NOT_COMMITTED),
            }
        }
        return Ok((start, end - start));
    }
    if allocation_type & (MEM_COMMIT | MEM_RESERVE) == 0 {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    let prot = protection(protect, MemType::Private)?;
    let reserve = allocation_type & MEM_RESERVE != 0 || base == 0;
    if reserve {
        let at = (base != 0).then_some(base);
        let start = vm.reserve(at, size, MemType::Private, prot).map_err(protect_status)?;
        let end = match at {
            Some(a) => page_bounds(a, size).ok_or(NtStatus::INVALID_PARAMETER)?.1,
            None => start + size.next_multiple_of(PAGE_SIZE),
        };
        if limit.is_some_and(|l| end - 1 > l) {
            let _ = vm.release(start);
            return Err(NtStatus::NO_MEMORY);
        }
        if allocation_type & MEM_COMMIT != 0
            && let Err(e) = vm.commit(start, end - start, prot)
        {
            let _ = vm.release(start);
            return Err(protect_status(e));
        }
        return Ok((start, end - start));
    }
    // Commit inside an existing reservation. Pages already committed get
    // the new protection, as under the oracle (D36).
    let (start, end) = page_bounds(base, size).ok_or(NtStatus::INVALID_PARAMETER)?;
    if start < GUEST_START || end > GUEST_END {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    match vm.region_at(start) {
        Some((rb, rs, kind)) if end <= rb + rs => {
            let prot = protection(protect, kind)?;
            vm.commit(start, end - start, prot).map_err(protect_status)?;
            Ok((start, end - start))
        }
        _ => Err(NtStatus::NOT_MAPPED_VIEW),
    }
}

fn free<H: Host>(vm: &mut Vm<H>, base: u64, size: u64, free_type: u32) -> Result<(u64, u64), NtStatus> {
    let release = match free_type {
        MEM_RELEASE => true,
        MEM_DECOMMIT => false,
        _ => return Err(NtStatus::INVALID_PARAMETER),
    };
    let page = base & !(PAGE_SIZE - 1);
    let (rb, rs, kind) = vm.region_at(page).ok_or(NtStatus::MEMORY_NOT_ALLOCATED)?;
    if kind == MemType::Image {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    if size == 0 {
        if release {
            if page != rb {
                return Err(NtStatus::FREE_VM_NOT_AT_BASE);
            }
            vm.release(rb).map_err(protect_status)?;
            return Ok((rb, rs));
        }
        // Decommit from the address to the end of the reservation.
        let len = rb + rs - page;
        vm.decommit(page, len).map_err(protect_status)?;
        return Ok((page, len));
    }
    let (start, end) = page_bounds(base, size).ok_or(NtStatus::INVALID_PARAMETER)?;
    if end > rb + rs {
        return Err(NtStatus::MEMORY_NOT_ALLOCATED);
    }
    if release {
        vm.release_range(start, end - start).map_err(protect_status)?;
    } else {
        vm.decommit(start, end - start).map_err(protect_status)?;
    }
    Ok((start, end - start))
}

fn protect_range<H: Host>(vm: &mut Vm<H>, base: u64, size: u64, new: u32) -> Result<(u64, u64, u32), NtStatus> {
    // A size of 0 still names the page holding `base`.
    let (start, end) = page_bounds(base, size.max(1)).ok_or(NtStatus::INVALID_PARAMETER)?;
    let (rb, rs, kind) = vm.region_at(start).ok_or(NtStatus::INVALID_PARAMETER)?;
    if end > rb + rs {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    let prot = protection(new, kind)?;
    let old = vm.protect(start, end - start, prot).map_err(protect_status)?;
    Ok((start, end - start, old.to_win32()))
}

fn query<H: Host>(vm: &Vm<H>, address: u64, class: u32, buffer: u64, length: u64) -> Result<Vec<u8>, NtStatus> {
    match class {
        MEMORY_BASIC_INFORMATION => {}
        c if c < MAX_MEMORY_CLASS => return Err(NtStatus::NOT_IMPLEMENTED),
        _ => return Err(NtStatus::INVALID_INFO_CLASS),
    }
    if length < mbi::SIZE as u64 {
        return Err(NtStatus::INFO_LENGTH_MISMATCH);
    }
    if !buffer.is_multiple_of(8) {
        return Err(NtStatus::DATATYPE_MISALIGNMENT);
    }
    if address >= GUEST_END {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    let page = address & !(PAGE_SIZE - 1);
    let (base, alloc_base, alloc_prot, region, state, prot, kind) = if address < GUEST_START {
        // Below the guest range: free and inaccessible, as the first
        // 64 KiB on Windows.
        (page, 0, 0, GUEST_START - page, MEM_FREE, PAGE_NOACCESS, 0)
    } else {
        let q = vm.query(address).map_err(protect_status)?;
        let (state, prot) = match q.state {
            State::Free => (MEM_FREE, PAGE_NOACCESS),
            State::Reserved => (MEM_RESERVE, 0),
            State::Committed(p) => (MEM_COMMIT, p.to_win32()),
        };
        (
            q.base,
            q.allocation_base,
            q.allocation_protect,
            q.region_size,
            state,
            prot,
            q.kind.map_or(0, MemType::to_win32),
        )
    };
    let mut out = vec![0u8; mbi::SIZE];
    let mut put = |off: usize, v: &[u8]| out[off..off + v.len()].copy_from_slice(v);
    put(mbi::BASE_ADDRESS, &base.to_le_bytes());
    put(mbi::ALLOCATION_BASE, &alloc_base.to_le_bytes());
    put(mbi::ALLOCATION_PROTECT, &alloc_prot.to_le_bytes());
    put(mbi::REGION_SIZE, &region.to_le_bytes());
    put(mbi::STATE, &state.to_le_bytes());
    put(mbi::PROTECT, &prot.to_le_bytes());
    put(mbi::TYPE, &kind.to_le_bytes());
    Ok(out)
}

#[cfg(test)]
mod tests;
