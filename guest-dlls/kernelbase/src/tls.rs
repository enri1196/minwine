//! Thread-local storage: TLS slots over the PEB's bitmaps and the TEB's
//! slots (`TlsSlots`, then `TlsExpansionSlots`), and fiber-local storage
//! over ntdll's `RtlFls*` (M6, D1445).
//!
//! The PEB lock guards the bitmaps, and each thread's `TlsExpansionSlots`
//! pointer against the zeroing of a cell in every thread (D1216): only its
//! own thread changes the pointer, and only with the lock.

use guest_common::field;
use nt_types::NtStatus;
use nt_types::abi::{Peb, Teb};
use nt_types::sync::thread as th;

use crate::answer::{self, NO_MORE_ITEMS, R, Win32, boolean, check, or};
use crate::imports::HeapBlock;
use crate::nt::{CURRENT_THREAD, Param, PebLock, imports as ntdll};
use crate::ptr::{self, FnPtr, GuestPtr};

/// `TLS_OUT_OF_INDEXES`, `FLS_OUT_OF_INDEXES`.
const OUT_OF_INDEXES: u32 = u32::MAX;
const SLOTS: u32 = Teb::TLS_SLOT_COUNT as u32;
const EXPANSION: u32 = Teb::TLS_EXPANSION_SLOT_COUNT as u32;

/// `PFLS_CALLBACK_FUNCTION`.
pub type FlsCallback = extern "system" fn(Param);

/// What a thread has in a slot: the program's own.
type Slot = GuestPtr<Param>;

/// A TLS index that there can be.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Index(u32);

impl Index {
    fn of(index: u32) -> R<Index> {
        if index < SLOTS + EXPANSION { Ok(Index(index)) } else { Err(Win32::INVALID_PARAMETER) }
    }

    /// Its place among the expansion slots, if it is one of them.
    fn expansion(self) -> Option<u32> {
        self.0.checked_sub(SLOTS)
    }

    /// The word of the bitmaps that has its bit, and the bit.
    fn bit(self) -> (GuestPtr<u32>, u32) {
        let peb = ptr::peb();
        let (words, n) = match self.expansion() {
            None => (field!(peb, Peb.tls_bitmap_bits).cast::<u32>(), self.0),
            Some(n) => (field!(peb, Peb.tls_expansion_bitmap_bits).cast::<u32>(), n),
        };
        (words.add((n / 32) as usize), 1 << (n % 32))
    }

    fn is_allocated(self, _: &PebLock) -> bool {
        let (word, bit) = self.bit();
        word.read() & bit != 0
    }

    fn mark(self, allocated: bool, _: &PebLock) {
        let (word, bit) = self.bit();
        word.write(if allocated { word.read() | bit } else { word.read() & !bit });
    }

    /// The calling thread's slot, if it has it: one of
    /// `TlsSlots`, or of the `TlsExpansionSlots` block.
    fn slot(self) -> Option<Slot> {
        let teb = ptr::this_teb();
        let Some(n) = self.expansion() else {
            return Some(field!(teb, Teb.tls_slots).cast::<Param>().add(self.0 as usize));
        };
        let slots = expansion_slots().read();
        (!slots.is_null()).then(|| slots.add(n as usize))
    }

    /// The calling thread's slot, which it gets if it has it not.
    fn slot_made(self) -> R<Slot> {
        if let Some(slot) = self.slot() {
            return Ok(slot);
        }
        // The TEB's until the thread ends (`free_expansion_slots`).
        let slots = HeapBlock::new_zeroed((size_of::<Param>() * EXPANSION as usize) as u64);
        let slots = Slot::new(slots.ok_or(Win32::NOT_ENOUGH_MEMORY)?.into_raw());
        let lock = PebLock::take();
        expansion_slots().write(slots);
        drop(lock);
        Ok(slots.add((self.0 - SLOTS) as usize))
    }

    /// Free the index: the NT layer clears the cell in every
    /// thread (`ThreadZeroTlsCell`, D1216), and only then is the index free: a
    /// thread that gets it next finds 0, and no value it sets is cleared.
    fn free(self) -> R<()> {
        let mut cell = self.0;
        let lock = PebLock::take();
        if !self.is_allocated(&lock) {
            return Err(Win32::INVALID_PARAMETER);
        }
        check(ntdll::NtSetInformationThread(CURRENT_THREAD, th::ZERO_TLS_CELL, GuestPtr::of(&mut cell).cast(), 4))?;
        self.mark(false, &lock);
        Ok(())
    }
}

/// The place of the calling thread's pointer to its expansion slots.
fn expansion_slots() -> GuestPtr<Slot> {
    field!(ptr::this_teb(), Teb.tls_expansion_slots).cast()
}

/// The calling thread ends (kernelbase's detach): its expansion slots go. A
/// thread that another one ends keeps them, as it runs no detach.
pub(crate) fn free_expansion_slots() {
    if let Some(slots) = HeapBlock::from_raw(expansion_slots().read().addr()) {
        // With the lock, so that no `TlsFree` still writes to the block.
        let lock = PebLock::take();
        expansion_slots().write(Slot::null());
        drop(lock);
        drop(slots);
    }
}

fn allocate() -> R<Index> {
    let lock = PebLock::take();
    let index = (0..SLOTS + EXPANSION).map(Index).find(|index| !index.is_allocated(&lock)).ok_or(NO_MORE_ITEMS)?;
    index.mark(true, &lock);
    drop(lock);
    match index.slot_made() {
        Ok(slot) => slot.write(Param::NONE),
        Err(e) => {
            // Of an index that is allocated: nothing to say.
            let _ = index.free();
            return Err(e);
        }
    }
    Ok(index)
}

/// `DWORD TlsAlloc(void)`
#[unsafe(no_mangle)]
pub extern "system" fn TlsAlloc() -> u32 {
    or(allocate().map(|index| index.0), OUT_OF_INDEXES)
}

/// `BOOL TlsFree(DWORD dwTlsIndex)`
#[unsafe(no_mangle)]
pub extern "system" fn TlsFree(index: u32) -> u32 {
    boolean(Index::of(index).and_then(Index::free))
}

/// `LPVOID TlsGetValue2(DWORD dwTlsIndex)`: without touching the last
/// error, whatever the index (native run 52289337856).
#[unsafe(no_mangle)]
pub extern "system" fn TlsGetValue2(index: u32) -> Param {
    Index::of(index).ok().and_then(Index::slot).map_or(Param::NONE, Slot::read)
}

/// `LPVOID TlsGetValue(DWORD dwTlsIndex)`: sets the last error to 0 on
/// success, as documented.
#[unsafe(no_mangle)]
pub extern "system" fn TlsGetValue(index: u32) -> Param {
    let index = Index::of(index);
    answer::set_last(index.as_ref().err().copied().unwrap_or(Win32::SUCCESS));
    index.ok().and_then(Index::slot).map_or(Param::NONE, Slot::read)
}

/// `BOOL TlsSetValue(DWORD dwTlsIndex, LPVOID lpTlsValue)`
#[unsafe(no_mangle)]
pub extern "system" fn TlsSetValue(index: u32, value: Param) -> u32 {
    boolean(Index::of(index).and_then(Index::slot_made).map(|slot| slot.write(value)))
}

// ------------------------------------------------------------ FLS

/// `DWORD FlsAlloc(PFLS_CALLBACK_FUNCTION lpCallback)`: over ntdll's
/// `RtlFlsAlloc` (M6), which keeps the values and runs the callbacks when
/// a thread ends.
#[unsafe(no_mangle)]
pub extern "system" fn FlsAlloc(callback: FnPtr<FlsCallback>) -> u32 {
    let mut index = 0;
    let status = ntdll::RtlFlsAlloc(callback, GuestPtr::of(&mut index));
    or(if status == NtStatus::SUCCESS { Ok(index) } else { Err(NO_MORE_ITEMS) }, OUT_OF_INDEXES)
}

/// `BOOL FlsFree(DWORD dwFlsIndex)`: the callback runs for every thread's
/// value that is set.
#[unsafe(no_mangle)]
pub extern "system" fn FlsFree(index: u32) -> u32 {
    boolean(check(ntdll::RtlFlsFree(index)))
}

/// `FLS_MAXIMUM_AVAILABLE`.
const FLS_INDEXES: u32 = 4080;

/// The value, NULL for an index that nobody has allocated; an index that there cannot
/// be is an error (native run 52289337856).
fn fls_value(index: u32) -> R<Param> {
    let mut value = Param::NONE;
    match ntdll::RtlFlsGetValue(index, GuestPtr::of(&mut value)) {
        NtStatus::SUCCESS => Ok(value),
        _ if (1..FLS_INDEXES).contains(&index) => Ok(Param::NONE),
        _ => Err(Win32::INVALID_PARAMETER),
    }
}

/// `PVOID FlsGetValue(DWORD dwFlsIndex)`: sets the last error to 0 on success, as
/// `TlsGetValue` (native run 52289337856).
#[unsafe(no_mangle)]
pub extern "system" fn FlsGetValue(index: u32) -> Param {
    let value = fls_value(index);
    answer::set_last(value.as_ref().err().copied().unwrap_or(Win32::SUCCESS));
    value.unwrap_or(Param::NONE)
}

/// `PVOID FlsGetValue2(DWORD dwFlsIndex)`: without touching the last error.
#[unsafe(no_mangle)]
pub extern "system" fn FlsGetValue2(index: u32) -> Param {
    fls_value(index).unwrap_or(Param::NONE)
}

/// `BOOL FlsSetValue(DWORD dwFlsIndex, PVOID lpFlsData)`
#[unsafe(no_mangle)]
pub extern "system" fn FlsSetValue(index: u32, value: Param) -> u32 {
    boolean(check(ntdll::RtlFlsSetValue(index, value)))
}

/// The process is detaching: the main thread's FLS callbacks run, as they
/// do when any other thread ends (`RtlExitUserThread`).
pub(crate) fn run_fls_callbacks() {
    ntdll::RtlProcessFlsData(field!(ptr::this_teb(), Teb.fls_data).cast::<GuestPtr<FlsData>>().read(), 1);
}

/// A thread's FLS values, which only ntdll looks into.
pub enum FlsData {}
