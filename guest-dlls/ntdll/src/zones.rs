//! ntdll's memory zones and block lookasides (D1275), over [`rtl::zone`].
//!
//! A zone, a lookaside and their locks are in memory that ntdll gave the program, which may be
//! gone: a fault gives the lock back. Memory is taken and given back without the lock, but
//! a zone's pages are pinned under it (D1430).

use core::ffi::c_void;

use nt_types::{NtStatus, Ptr};
use rtl::zone::{self, Lookaside, Zone};

use crate::mem::{Guest, Stocked, locked, locked_with_memory, making};
use crate::ptr::{self, GuestPtr};
use crate::secdesc::code;
use crate::sync::SrwLock;

/// `PRTL_MEMORY_ZONE`.
type ZonePtr = GuestPtr<Zone<Ptr>>; // raw-address: this width's layout
/// `PRTL_MEMORY_BLOCK_LOOKASIDE`.
type LookasidePtr = GuestPtr<Lookaside<Ptr>>; // raw-address: this width's layout
/// The program's memory in a zone.
type Block = GuestPtr<c_void>;

fn zone_lock(at: ZonePtr) -> GuestPtr<SrwLock> {
    GuestPtr::new(zone::lock::<Guest>(at.addr())) // raw-address: `rtl`'s zones have numbers
}

fn lookaside_lock(at: LookasidePtr) -> GuestPtr<SrwLock> {
    GuestPtr::new(zone::lookaside_lock::<Guest>(at.addr())) // raw-address: `rtl`'s zones have numbers
}

/// Run `f` with the lock of the zone at `at` held, on its number.
fn with_zone<R>(at: ZonePtr, f: impl FnOnce(u64) -> R) -> R {
    locked(zone_lock(at), || f(at.addr())) // raw-address: `rtl`'s zones have numbers
}

/// Run `f` with the lock of the lookaside at `at` held, on its number.
fn with_lookaside<R>(at: LookasidePtr, f: impl FnOnce(u64) -> R) -> R {
    locked(lookaside_lock(at), || f(at.addr())) // raw-address: `rtl`'s zones have numbers
}

/// `NTSTATUS RtlCreateMemoryZone(PRTL_MEMORY_ZONE *MemoryZone, SIZE_T InitialSize, ULONG Flags)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlCreateMemoryZone(out: GuestPtr<ZonePtr>, size: usize, flags: u32) -> NtStatus {
    if flags != 0 {
        return NtStatus::INVALID_PARAMETER;
    }
    code(making(|m| zone::create(m, size as u64).map(|at| out.write(ZonePtr::new(at))))) // raw-address: `rtl`'s zones have numbers
}

/// `NTSTATUS RtlDestroyMemoryZone(PRTL_MEMORY_ZONE MemoryZone)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlDestroyMemoryZone(at: ZonePtr) -> NtStatus {
    zone::destroy(&mut Guest, at.addr()); // raw-address: `rtl`'s zones have numbers
    NtStatus::SUCCESS
}

/// `NTSTATUS RtlAllocateMemoryZone(PRTL_MEMORY_ZONE MemoryZone, SIZE_T BlockSize, PVOID *Block)`:
/// NULL with a failure.
#[unsafe(no_mangle)]
pub extern "system" fn RtlAllocateMemoryZone(at: ZonePtr, size: usize, block: GuestPtr<Block>) -> NtStatus {
    block.write(Block::null());
    let new = with_zone(at, |zone| zone::allocate(&mut Guest, zone, size as u64));
    code(new.map(|new| block.write(Block::new(new))))
}

/// `NTSTATUS RtlExtendMemoryZone(PRTL_MEMORY_ZONE MemoryZone, SIZE_T RequestedSize)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlExtendMemoryZone(at: ZonePtr, size: usize) -> NtStatus {
    locked_with_memory(zone_lock(at), |m| zone::extend(m, at.addr(), size as u64)) // raw-address: `rtl`'s zones have numbers
}

/// `NTSTATUS RtlResetMemoryZone(PRTL_MEMORY_ZONE MemoryZone)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlResetMemoryZone(at: ZonePtr) -> NtStatus {
    with_zone(at, |zone| zone::reset(&mut Guest, zone));
    NtStatus::SUCCESS
}

/// `NTSTATUS RtlLockMemoryZone(PRTL_MEMORY_ZONE MemoryZone)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlLockMemoryZone(at: ZonePtr) -> NtStatus {
    with_zone(at, |zone| zone::pin(&mut Guest, zone, true))
}

/// `NTSTATUS RtlUnlockMemoryZone(PRTL_MEMORY_ZONE MemoryZone)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlUnlockMemoryZone(at: ZonePtr) -> NtStatus {
    with_zone(at, |zone| zone::pin(&mut Guest, zone, false))
}

/// `NTSTATUS RtlCreateMemoryBlockLookaside(PVOID *MemoryBlockLookaside, ULONG Flags, SIZE_T InitialSize, SIZE_T MinimumBlockSize, SIZE_T MaximumBlockSize)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlCreateMemoryBlockLookaside(
    out: GuestPtr<LookasidePtr>,
    flags: u32,
    size: usize,
    min: usize,
    max: usize,
) -> NtStatus {
    if flags != 0 {
        return NtStatus::INVALID_PARAMETER;
    }
    let (size, min, max) = (size as u64, min as u64, max as u64);
    code(making(|m| zone::lookaside_create(m, size, min, max).map(|at| out.write(LookasidePtr::new(at))))) // raw-address: `rtl`'s zones have numbers
}

/// `NTSTATUS RtlDestroyMemoryBlockLookaside(PVOID MemoryBlockLookaside)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlDestroyMemoryBlockLookaside(at: LookasidePtr) -> NtStatus {
    zone::lookaside_destroy(&mut Guest, at.addr()); // raw-address: `rtl`'s zones have numbers
    NtStatus::SUCCESS
}

/// `NTSTATUS RtlAllocateMemoryBlockLookaside(PVOID MemoryBlockLookaside, SIZE_T BlockSize, PVOID *Block)`:
/// `Block` stays with a failure.
#[unsafe(no_mangle)]
pub extern "system" fn RtlAllocateMemoryBlockLookaside(
    at: LookasidePtr,
    size: usize,
    block: GuestPtr<Block>,
) -> NtStatus {
    let new = with_lookaside(at, |look| zone::lookaside_allocate(&mut Guest, look, size as u64));
    code(new.map(|new| ptr::give(block, Block::new(new), || _ = free(at, new))))
}

fn free(at: LookasidePtr, block: u64) -> NtStatus {
    with_lookaside(at, |look| zone::lookaside_free(&mut Guest, look, block))
}

/// `NTSTATUS RtlFreeMemoryBlockLookaside(PVOID MemoryBlockLookaside, PVOID Block)`: a block
/// that is not the lookaside's, or is free already, is refused, where Windows raises or takes
/// it twice (run A46).
#[unsafe(no_mangle)]
pub extern "system" fn RtlFreeMemoryBlockLookaside(at: LookasidePtr, block: Block) -> NtStatus {
    free(at, block.addr()) // raw-address: `rtl`'s zones have numbers
}

/// Run `f` with the lock of the lookaside at `at` held, on its zone's number.
fn on_its_zone(at: LookasidePtr, mut f: impl FnMut(&mut Stocked, u64) -> NtStatus) -> NtStatus {
    locked_with_memory(lookaside_lock(at), |m| {
        let zone = zone::lookaside_zone(m, at.addr()); // raw-address: `rtl`'s zones have numbers
        f(m, zone)
    })
}

/// `NTSTATUS RtlExtendMemoryBlockLookaside(PVOID MemoryBlockLookaside, SIZE_T Increment)`:
/// bytes, for the zone.
#[unsafe(no_mangle)]
pub extern "system" fn RtlExtendMemoryBlockLookaside(at: LookasidePtr, increment: usize) -> NtStatus {
    on_its_zone(at, |m, zone| zone::extend(m, zone, increment as u64))
}

/// `NTSTATUS RtlResetMemoryBlockLookaside(PVOID MemoryBlockLookaside)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlResetMemoryBlockLookaside(at: LookasidePtr) -> NtStatus {
    with_lookaside(at, |look| zone::lookaside_reset(&mut Guest, look));
    NtStatus::SUCCESS
}

/// `NTSTATUS RtlLockMemoryBlockLookaside(PVOID MemoryBlockLookaside)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlLockMemoryBlockLookaside(at: LookasidePtr) -> NtStatus {
    on_its_zone(at, |m, zone| zone::pin(m, zone, true))
}

/// `NTSTATUS RtlUnlockMemoryBlockLookaside(PVOID MemoryBlockLookaside)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlUnlockMemoryBlockLookaside(at: LookasidePtr) -> NtStatus {
    on_its_zone(at, |m, zone| zone::pin(m, zone, false))
}
