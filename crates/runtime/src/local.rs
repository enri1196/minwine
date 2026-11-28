//! The virtual-memory `Local` calls on the VA manager (plan M3):
//! `Nt{Allocate,Free,Protect,Query}VirtualMemory`, and the VA side of the
//! section views (D170): the placement of `NtMapViewOfSection`,
//! `NtUnmapViewOfSection` and `NtFlushVirtualMemory`, which the dispatcher
//! drives because they also need the NT layer, guest copies and host I/O
//! outside the VA manager's lock.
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

use crate::vm::{Host, MemType, Protect, State, View, Vm, VmError};

/// `STATUS_INVALID_PARAMETER_3`: a bad `ZeroBits`.
const STATUS_INVALID_PARAMETER_3: NtStatus = NtStatus(0xC000_00F1);

/// One past the last `MEMORY_INFORMATION_CLASS` treated as known.
const MAX_MEMORY_CLASS: u32 = 16;

fn protect_status(e: VmError) -> NtStatus {
    match e {
        VmError::InvalidProtection(_) => NtStatus::INVALID_PAGE_PROTECTION,
        VmError::InvalidParameter | VmError::OutOfRange { .. } => NtStatus::INVALID_PARAMETER,
        VmError::Conflict { .. } => NtStatus::CONFLICTING_ADDRESSES,
        VmError::NoMemory { .. } | VmError::Host(_) => NtStatus::NO_MEMORY,
        VmError::NotReserved { .. } => NtStatus::MEMORY_NOT_ALLOCATED,
        VmError::NotCommitted { .. } => NtStatus::NOT_COMMITTED,
        VmError::AccessDenied { .. } => NtStatus::ACCESS_DENIED,
        VmError::NotAtBase { .. } => NtStatus::FREE_VM_NOT_AT_BASE,
    }
}

/// The page protection for a request. `PAGE_WRITECOPY` and
/// `PAGE_EXECUTE_WRITECOPY` exist only for mapped and image memory.
fn protection(v: u32, kind: MemType) -> Result<Protect, NtStatus> {
    let p = Protect::from_win32(v).map_err(protect_status)?;
    if p.write_copy() && kind == MemType::Private {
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

/// Handle a virtual-memory request. The other local requests are the
/// dispatcher's (`crate::dispatch`) and are refused here.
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
            let protected = current(process).and_then(|()| protect_range(vm, base, size, new_protect));
            if let Err(status) = protected
                && process == Handle::CURRENT_PROCESS
                && vm.view_at(base).is_some()
            {
                // D176: guarded NT copy-out supports the observed Win32
                // failure output without changing private-memory behavior.
                return NtReply::Out { status, outputs: vec![Output::u32(old_protect, PAGE_NOACCESS)] };
            }
            protected.map(|(b, s, old)| NtReply::Out {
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
        // The loader's and the time calls are the dispatcher's.
        _ => Err(NtStatus::NOT_IMPLEMENTED),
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
        // MEM_COMMIT with it commits the whole reservation: one host mapping.
        let commit = allocation_type & MEM_COMMIT != 0;
        let start = if commit {
            vm.reserve_committed(at, size, MemType::Private, prot)
        } else {
            vm.reserve(at, size, MemType::Private, prot)
        }
        .map_err(protect_status)?;
        let end = match at {
            Some(a) => page_bounds(a, size).ok_or(NtStatus::INVALID_PARAMETER)?.1,
            None => start + size.next_multiple_of(PAGE_SIZE),
        };
        if limit.is_some_and(|l| end - 1 > l) {
            let _ = vm.release(start);
            return Err(NtStatus::NO_MEMORY);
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
            // An image view's pages change protection as a module's do.
            if let Some((_, _, v)) = vm.view_at(start).filter(|_| kind != MemType::Image) {
                within_view(prot, v.max, v.shared)?;
            }
            vm.commit(start, end - start, prot).map_err(protect_status)?;
            Ok((start, end - start))
        }
        _ => Err(NtStatus::NOT_MAPPED_VIEW),
    }
}

fn free<H: Host>(vm: &mut Vm<H>, base: u64, size: u64, free_type: u32) -> Result<(u64, u64), NtStatus> {
    if base >= GUEST_END {
        return Err(NtStatus::INVALID_PARAMETER); // Server 2025 K3.
    }
    let release = match free_type {
        MEM_RELEASE => true,
        MEM_DECOMMIT => false,
        _ => return Err(NtStatus::INVALID_PARAMETER),
    };
    let page = base & !(PAGE_SIZE - 1);
    let (rb, rs, kind) = vm.region_at(page).ok_or(NtStatus::MEMORY_NOT_ALLOCATED)?;
    if kind == MemType::Mapped {
        return Err(if release && base != rb {
            NtStatus::FREE_VM_NOT_AT_BASE
        } else {
            NtStatus::UNABLE_TO_DELETE_SECTION
        });
    }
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
    // An image view's pages change protection as a module's do (D445).
    if let Some((_, _, v)) = vm.view_at(start).filter(|_| kind != MemType::Image) {
        within_view(prot, v.max, v.shared)?;
    }
    let old = vm.protect(start, end - start, prot).map_err(protect_status)?;
    Ok((start, end - start, old.to_win32()))
}

/// The exact map-time compatibility bound (D173). Shared-to-COW
/// conversion remains visibly unsupported under the approved subset.
fn within_view(p: Protect, max: Protect, shared: bool) -> Result<(), NtStatus> {
    if !nt_types::section::view_compatible(max.to_win32(), p.to_win32()) {
        return Err(NtStatus::SECTION_PROTECTION);
    }
    if shared && p.write_copy() {
        return Err(NtStatus::NOT_SUPPORTED);
    }
    Ok(())
}

/// Where and how large a view is, from `NtMapViewOfSection`'s arguments
/// (D170 steps 8 to 11).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ViewPlan {
    /// The requested base; `None` lets the VA manager place it.
    pub base: Option<u64>,
    pub offset: u64,
    /// A page multiple.
    pub size: u64,
    /// The zero-bits limit on the view's last byte.
    pub limit: Option<u64>,
}

/// D170 steps 8 to 11: zero bits, alignment, range and size, against the
/// section's exact `section_size`.
pub fn plan_view(base: u64, zero_bits: u64, offset: u64, size: u64, section_size: u64) -> Result<ViewPlan, NtStatus> {
    use nt_types::layout::ALLOCATION_GRANULARITY;
    if (22..=32).contains(&zero_bits) || size > GUEST_END {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    let limit = zero_bits_limit(zero_bits).map_err(|_| NtStatus::INVALID_PARAMETER)?;
    if !offset.is_multiple_of(ALLOCATION_GRANULARITY) || !base.is_multiple_of(ALLOCATION_GRANULARITY) {
        return Err(NtStatus::MAPPED_ALIGNMENT);
    }
    if base != 0 && !(GUEST_START..GUEST_END).contains(&base) {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    if offset >= section_size {
        return Err(NtStatus::INVALID_VIEW_SIZE);
    }
    let bytes = if size == 0 { section_size - offset } else { size };
    if bytes > section_size - offset {
        return Err(NtStatus::INVALID_VIEW_SIZE);
    }
    let size = bytes.checked_next_multiple_of(PAGE_SIZE).ok_or(NtStatus::INVALID_VIEW_SIZE)?;
    if base != 0 && base.checked_add(size).is_none_or(|end| end > GUEST_END) {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    Ok(ViewPlan { base: (base != 0).then_some(base), offset, size, limit })
}

/// A failed map: the status, and a view that was placed and removed again
/// (to be dropped outside the lock).
pub type MapFailure<S> = (NtStatus, Option<View<S>>);

/// D170 steps 12 and 13: place and map the view. Returns its base and id.
/// On failure nothing is mapped. A view placed above the zero-bits limit is
/// removed again and returned with the error, for the caller to drop after
/// releasing the lock.
pub fn map_view<H: Host>(
    vm: &mut Vm<H>,
    plan: &ViewPlan,
    protect: u32,
    source: H::Source,
    shared: bool,
) -> Result<(u64, u64), MapFailure<H::Source>> {
    let prot = Protect::from_win32(protect).map_err(|e| (protect_status(e), None))?;
    let (base, id) = vm.map_view(plan.base, plan.size, prot, source, plan.offset, shared).map_err(|e| {
        let status = match e {
            VmError::Conflict { .. } => NtStatus::CONFLICTING_ADDRESSES,
            VmError::AccessDenied { .. } => NtStatus::ACCESS_DENIED,
            VmError::InvalidParameter | VmError::OutOfRange { .. } => NtStatus::INVALID_PARAMETER,
            _ => NtStatus::NO_MEMORY,
        };
        (status, None)
    })?;
    if plan.limit.is_some_and(|l| base + plan.size - 1 > l) {
        let removed = vm.unmap_view(base, Some(id)).ok();
        return Err((NtStatus::NO_MEMORY, removed));
    }
    Ok((base, id))
}

/// What an image view needs from its section (D445).
#[derive(Clone, Debug)]
pub struct ImageViewPlan {
    /// Each page's `PAGE_*` protection.
    pub pages: Vec<u32>,
    pub preferred_base: u64,
    /// `IMAGE_FILE_RELOCS_STRIPPED`: no other base will do.
    pub relocs_stripped: bool,
    pub machine: u16,
}

/// `IMAGE_FILE_MACHINE_AMD64`: the process's own machine.
const MACHINE_AMD64: u16 = 0x8664;

/// Map a view of an image section (D445): at the requested base, else at
/// the image's preferred base when it is free, else, unless its
/// relocations are stripped, wherever there is room. The memory manager
/// applies no relocations; a view elsewhere succeeds with
/// `STATUS_IMAGE_NOT_AT_BASE` ("local fixes must be performed"), and an
/// image of another machine with `STATUS_IMAGE_MACHINE_TYPE_MISMATCH`.
/// Returns the base, the view's id and the success status.
pub fn map_image_view<H: Host>(
    vm: &mut Vm<H>,
    plan: &ViewPlan,
    image: &ImageViewPlan,
    source: H::Source,
) -> Result<(u64, u64, NtStatus), MapFailure<H::Source>> {
    let pages = image
        .pages
        .iter()
        .map(|&p| Protect::from_win32(p))
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| (protect_status(e), None))?;
    let preferred = image.preferred_base;
    let in_limit = |b: u64| plan.limit.is_none_or(|l| b.checked_add(plan.size - 1).is_some_and(|e| e <= l));
    let try_preferred = plan.base.is_none() && in_limit(preferred);
    // A stripped image goes nowhere but its base (choice, D445).
    if image.relocs_stripped && (plan.base.is_some_and(|b| b != preferred) || plan.base.is_none() && !try_preferred) {
        return Err((NtStatus::CONFLICTING_ADDRESSES, None));
    }
    let placed =
        vm.map_image_view(plan.base, try_preferred.then_some(preferred), !image.relocs_stripped, &pages, source);
    let (base, id) = placed.map_err(|e| {
        let status = match e {
            VmError::Conflict { .. } => NtStatus::CONFLICTING_ADDRESSES,
            VmError::AccessDenied { .. } => NtStatus::ACCESS_DENIED,
            VmError::InvalidParameter | VmError::OutOfRange { .. } if plan.base.is_some() => {
                NtStatus::INVALID_PARAMETER
            }
            // A stripped image whose base is unusable cannot go elsewhere.
            VmError::InvalidParameter | VmError::OutOfRange { .. } => NtStatus::CONFLICTING_ADDRESSES,
            _ => NtStatus::NO_MEMORY,
        };
        (status, None)
    })?;
    if !in_limit(base) {
        let removed = vm.unmap_view(base, Some(id)).ok();
        return Err((NtStatus::NO_MEMORY, removed));
    }
    let status = if image.machine != MACHINE_AMD64 {
        NtStatus::IMAGE_MACHINE_TYPE_MISMATCH
    } else if base != preferred {
        NtStatus::IMAGE_NOT_AT_BASE
    } else {
        NtStatus::SUCCESS
    };
    Ok((base, id, status))
}

/// `NtUnmapViewOfSection`: any address inside a view unmaps all of it,
/// image views (D445) included; a module the loader mapped is not a view.
/// Returns the removed view, for the caller to drop after releasing the
/// lock. A failed host unmap keeps the region (`STATUS_NO_MEMORY`).
pub fn unmap_view<H: Host>(vm: &mut Vm<H>, process: Handle, base: u64) -> Result<View<H::Source>, NtStatus> {
    current(process)?;
    match vm.region_at(base) {
        Some((rb, _, MemType::Mapped)) => vm.unmap_view(rb, None).map_err(|_| NtStatus::NO_MEMORY),
        Some((rb, _, MemType::Image)) if vm.view_at(rb).is_some() => {
            vm.unmap_view(rb, None).map_err(|_| NtStatus::NO_MEMORY)
        }
        Some((_, _, MemType::Image)) => Err(NtStatus::NOT_SUPPORTED),
        _ => Err(NtStatus::NOT_MAPPED_VIEW),
    }
}

/// What `NtFlushVirtualMemory` reports and writes back.
#[derive(Debug)]
pub struct Flush<S> {
    pub status: NtStatus,
    pub base: u64,
    pub size: u64,
    /// The file range to write, for a shared file view: the source, the
    /// offset and the length.
    pub sync: Option<(S, u64, u64)>,
}

/// D173: the base rounded down, size preserved; zero means the rest of
/// one view. A boundary failure still publishes the rounded base.
pub fn flush_plan<H: Host>(vm: &Vm<H>, process: Handle, base: u64, size: u64) -> Result<Flush<H::Source>, NtStatus> {
    current(process)?;
    if base != 0 && !(GUEST_START..GUEST_END).contains(&base) {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    let start = base & !(PAGE_SIZE - 1);
    let failure = |status| Flush { status, base: start, size, sync: None };
    let Some((rb, rs, kind)) = vm.region_at(start) else {
        return Ok(failure(NtStatus::NOT_MAPPED_VIEW));
    };
    if kind == MemType::Private {
        return if size > GUEST_END {
            Err(NtStatus::INVALID_PARAMETER)
        } else {
            Ok(failure(NtStatus::NOT_MAPPED_VIEW))
        };
    }
    if kind == MemType::Image {
        return Ok(failure(NtStatus::NOT_MAPPED_DATA));
    }
    let region_end = rb + rs;
    let end = match size {
        0 => region_end,
        n => match base.checked_add(n).and_then(|e| e.checked_next_multiple_of(PAGE_SIZE)) {
            Some(end) if end <= region_end => end,
            _ => return Ok(failure(NtStatus::NOT_MAPPED_VIEW)),
        },
    };
    let (_, _, v) = vm.view_at(start).expect("a mapped region is a view");
    if H::source_is_anonymous(&v.source) {
        return Ok(failure(NtStatus::NOT_MAPPED_DATA));
    }
    let sync = v.shared.then(|| (v.source.clone(), v.offset + (start - rb), end - start));
    Ok(Flush { status: NtStatus::SUCCESS, base: start, size, sync })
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
