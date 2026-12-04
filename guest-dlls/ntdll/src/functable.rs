//! Dynamic function tables (M7, D77): `RtlAddFunctionTable`, the
//! callbacks of `RtlInstallFunctionTableCallback`, the growable tables and
//! their deletes.
//!
//! Each table is a `DYNAMIC_FUNCTION_TABLE` on the process heap, on a
//! doubly linked list whose head `RtlGetFunctionTableListHead` returns,
//! under an SRW lock. The exception lookup consults the list after the
//! inverted table misses, as Windows does. Callbacks are called outside
//! the lock (D81).

use core::mem::size_of;
use core::sync::atomic::{AtomicU64, Ordering};

use guest_common::field;
use nt_types::NtStatus;
use nt_types::abi::{DynamicFunctionTable, ListEntry, function_table_type};
use rtl::except::Lookup;
use rtl::unwind::{self, RuntimeFunction};

use crate::except::Raw;
use crate::heap::HeapBlock;
use crate::ptr::{self, GuestPtr, GuestSlice};
use crate::sync;

nt_types::abi_struct! {
    // The offsets functable.rs's `mod t` had (`MAXIMUM_ENTRY_COUNT` 0x88,
    // `UNWIND_LO` 0x90, `UNWIND_HI` 0x98, `SIZE` 0xA0; D683 item 7).
    #[layout(size = 0xA0, no_padding)]
    /// A table's block (D683 item 7): Windows' `DYNAMIC_FUNCTION_TABLE`
    /// (phnt `ntrtl.h`), which a program walking the list
    /// `RtlGetFunctionTableListHead` returns sees whole, then minwine's own
    /// fields after its end. Its size is the one programs have had since D683
    /// (D688 rule 3). Windows' `TreeNodeMin` and `TreeNodeMax` hold its tree of
    /// tables by address; minwine keeps no tree, so both stay zero, as
    /// `TimeStamp` does. A zeroed process-heap block, filled field by field
    /// before `insert` links it and reached by address only (D688 rule 1):
    /// never built in Rust.
    #[allow(dead_code)]
    #[repr(C)]
    struct DynamicTable {
        head: DynamicFunctionTable = 0,
        /// The growable table's maximum; 0 for the others.
        maximum_entry_count: u64 = 0x88,
        /// Where the entries' unwind information lies, `[lo, hi)`: it may be
        /// outside the code range (generated code often keeps it after the
        /// code).
        unwind_lo: u64 = 0x90,
        unwind_hi: u64 = 0x98,
    }
}

/// The table block at `e`.
fn block(e: u64) -> GuestPtr<DynamicTable> {
    GuestPtr::new(e)
}

/// The Windows part of the table at `e`.
fn windows(e: u64) -> GuestPtr<DynamicFunctionTable> {
    field!(block(e), DynamicTable.head)
}

/// The `LIST_ENTRY` at `at`: the list head, or a table's `ListEntry`. That
/// is the table's first field (asserted above and in `nt_types::abi`), so a
/// link is also the table's address.
fn links(at: u64) -> GuestPtr<ListEntry> {
    GuestPtr::new(at)
}

/// `RUNTIME_FUNCTION` in a program's table: `BeginAddress`, `EndAddress`,
/// `UnwindData`. `rtl::unwind::RuntimeFunction` is its value, read field
/// by field; it is not `#[repr(C)]` yet (the step 7 audit's §G unit 3), so
/// an entry is reached here as its three `u32`s.
type Entry = [u32; 3];
const BEGIN: usize = 0;
const END: usize = 1;
const UNWIND_DATA: usize = 2;
const _: () = assert!(size_of::<Entry>() as u64 == RuntimeFunction::SIZE);

/// Entry `i` of the table at `at`.
fn entry(at: u64, i: u64) -> GuestSlice<u32> {
    GuestSlice::from(GuestPtr::<Entry>::new(at).add(i as usize))
}

/// The list head (`LIST_ENTRY`), self-linked once used; and its lock.
static HEAD: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];
static LOCK: AtomicU64 = AtomicU64::new(0);

fn head() -> u64 {
    HEAD.as_ptr() as u64
}

fn lock_word() -> u64 {
    LOCK.as_ptr() as u64
}

/// The head, linked to itself the first time.
fn ensure_head() -> u64 {
    let h = head();
    if field!(links(h), ListEntry.flink).read() == 0 {
        field!(links(h), ListEntry.flink).write(h);
        field!(links(h), ListEntry.blink).write(h);
    }
    h
}

/// The tables, in insertion order, under the lock held as `exclusive`
/// says; `f` returns true to stop.
fn each(exclusive: bool, mut f: impl FnMut(u64) -> bool) {
    if exclusive {
        sync::RtlAcquireSRWLockExclusive(lock_word());
    } else {
        sync::RtlAcquireSRWLockShared(lock_word());
    }
    let h = head();
    let mut e = field!(links(h), ListEntry.flink).read();
    while e != 0 && e != h {
        let next = field!(links(e), ListEntry.flink).read();
        if f(e) {
            break;
        }
        e = next;
    }
    if exclusive {
        sync::RtlReleaseSRWLockExclusive(lock_word());
    } else {
        sync::RtlReleaseSRWLockShared(lock_word());
    }
}

/// Link a filled table at the tail.
/// List the table `e`, the list's until `remove`; its address.
fn insert(e: HeapBlock) -> u64 {
    let e = e.into_raw();
    sync::RtlAcquireSRWLockExclusive(lock_word());
    let h = ensure_head();
    let last = field!(links(h), ListEntry.blink).read();
    field!(links(e), ListEntry.flink).write(h);
    field!(links(e), ListEntry.blink).write(last);
    field!(links(last), ListEntry.flink).write(e);
    field!(links(h), ListEntry.blink).write(e);
    sync::RtlReleaseSRWLockExclusive(lock_word());
    e
}

/// Unlink the first table `pick` accepts and free it.
fn remove(pick: impl Fn(u64) -> bool) -> bool {
    let mut found = 0;
    each(true, |e| {
        if !pick(e) {
            return false;
        }
        let (next, prev) = (field!(links(e), ListEntry.flink).read(), field!(links(e), ListEntry.blink).read());
        field!(links(prev), ListEntry.flink).write(next);
        field!(links(next), ListEntry.blink).write(prev);
        found = e;
        true
    });
    // Unlinked: the list's no more.
    drop(HeapBlock::from_raw(found));
    found != 0
}

/// The most an `UNWIND_INFO` takes: the header, 255 codes (padded to an
/// even count), and a chained `RUNTIME_FUNCTION` after them.
const MAX_UNWIND_INFO: u64 = 4 + 2 * 256 + RuntimeFunction::SIZE;

/// Note where the first `count` entries' unwind information lies.
fn set_unwind_span(e: u64, count: u32) {
    let w = windows(e);
    let (table, base) =
        (field!(w, DynamicFunctionTable.function_table).read(), field!(w, DynamicFunctionTable.base_address).read());
    let (mut lo, mut hi) = (u32::MAX, 0u32);
    for i in 0..count as u64 {
        let at = entry(table, i).get(UNWIND_DATA) & !1;
        lo = lo.min(at);
        hi = hi.max(at);
    }
    if count != 0 {
        field!(block(e), DynamicTable.unwind_lo).write(base + lo as u64);
        field!(block(e), DynamicTable.unwind_hi).write(base + hi as u64 + MAX_UNWIND_INFO);
    }
}

fn new_table(kind: u32, table: u64, base: u64, min: u64, max: u64, count: u32) -> Option<HeapBlock> {
    let b = HeapBlock::new_zeroed(size_of::<DynamicTable>() as u64)?;
    let e = b.addr();
    let w = windows(e);
    field!(w, DynamicFunctionTable.function_table).write(table);
    field!(w, DynamicFunctionTable.base_address).write(base);
    field!(w, DynamicFunctionTable.minimum_address).write(min);
    field!(w, DynamicFunctionTable.maximum_address).write(max);
    field!(w, DynamicFunctionTable.type_).write(kind);
    field!(w, DynamicFunctionTable.entry_count).write(count);
    if kind != function_table_type::CALLBACK {
        set_unwind_span(e, count);
    }
    Some(b)
}

/// `BOOLEAN RtlAddFunctionTable(PRUNTIME_FUNCTION FunctionTable, DWORD EntryCount, DWORD64 BaseAddress)`:
/// the range covers the entries; an unsorted table is searched linearly.
#[unsafe(no_mangle)]
pub extern "system" fn RtlAddFunctionTable(table: u64, count: u32, base: u64) -> u8 {
    let (mut min, mut max, mut sorted, mut last) = (u32::MAX, 0u32, true, 0u32);
    for i in 0..count as u64 {
        let e = entry(table, i);
        let (begin, end) = (e.get(BEGIN), e.get(END));
        min = min.min(begin);
        max = max.max(end);
        sorted &= begin >= last;
        last = begin;
    }
    if count == 0 {
        min = 0;
    }
    let kind = if sorted { function_table_type::SORTED } else { function_table_type::UNSORTED };
    let Some(e) = new_table(kind, table, base, base + min as u64, base + max as u64, count) else { return 0 };
    insert(e);
    1
}

/// `BOOLEAN RtlInstallFunctionTableCallback(DWORD64 TableIdentifier, DWORD64 BaseAddress,
/// DWORD Length, PGET_RUNTIME_FUNCTION_CALLBACK Callback, PVOID Context, PCWSTR OutOfProcessCallbackDll)`:
/// the identifier's two low bits must be set.
#[unsafe(no_mangle)]
pub extern "system" fn RtlInstallFunctionTableCallback(
    id: u64,
    base: u64,
    length: u32,
    callback: u64,
    context: u64,
    dll: u64,
) -> u8 {
    if id & 3 != 3 || callback == 0 {
        return 0;
    }
    let Some(e) = new_table(function_table_type::CALLBACK, id, base, base, base + length as u64, 0) else { return 0 };
    let w = windows(e.addr());
    field!(w, DynamicFunctionTable.callback).write(callback);
    field!(w, DynamicFunctionTable.context).write(context);
    field!(w, DynamicFunctionTable.out_of_process_callback_dll).write(dll);
    insert(e);
    1
}

/// `BOOLEAN RtlDeleteFunctionTable(PRUNTIME_FUNCTION FunctionTable)`: a
/// table added with `RtlAddFunctionTable`, or a callback's identifier.
#[unsafe(no_mangle)]
pub extern "system" fn RtlDeleteFunctionTable(table: u64) -> u8 {
    remove(|e| {
        field!(windows(e), DynamicFunctionTable.function_table).read() == table
            && field!(block(e), DynamicTable.maximum_entry_count).read() == 0
    }) as u8
}

/// `DWORD RtlAddGrowableFunctionTable(PVOID *DynamicTable, PRUNTIME_FUNCTION FunctionTable,
/// DWORD EntryCount, DWORD MaximumEntryCount, ULONG_PTR RangeBase, ULONG_PTR RangeEnd)`:
/// a sorted table that `RtlGrowFunctionTable` extends.
#[unsafe(no_mangle)]
pub extern "system" fn RtlAddGrowableFunctionTable(
    out: u64,
    table: u64,
    count: u32,
    max_count: u32,
    range_base: u64,
    range_end: u64,
) -> u32 {
    if out == 0 || max_count == 0 || count > max_count || range_end <= range_base {
        return NtStatus::INVALID_PARAMETER.to_raw();
    }
    let Some(e) = new_table(function_table_type::SORTED, table, range_base, range_base, range_end, count) else {
        return NtStatus::NO_MEMORY.to_raw();
    };
    field!(block(e.addr()), DynamicTable.maximum_entry_count).write(max_count as u64);
    GuestPtr::<u64>::new(out).write(insert(e));
    NtStatus::SUCCESS.to_raw()
}

/// `VOID RtlGrowFunctionTable(PVOID DynamicTable, DWORD NewEntryCount)`:
/// counts that shrink or pass the maximum are ignored.
#[unsafe(no_mangle)]
pub extern "system" fn RtlGrowFunctionTable(table: u64, count: u32) {
    each(true, |e| {
        if e != table {
            return false;
        }
        let max = field!(block(e), DynamicTable.maximum_entry_count).read() as u32;
        let entry_count = field!(windows(e), DynamicFunctionTable.entry_count);
        if count >= entry_count.read() && count <= max {
            entry_count.write(count);
            set_unwind_span(e, count);
        }
        true
    });
}

/// `VOID RtlDeleteGrowableFunctionTable(PVOID DynamicTable)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlDeleteGrowableFunctionTable(table: u64) {
    remove(|e| e == table && field!(block(e), DynamicTable.maximum_entry_count).read() != 0);
}

/// `PLIST_ENTRY RtlGetFunctionTableListHead(VOID)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlGetFunctionTableListHead() -> u64 {
    sync::RtlAcquireSRWLockExclusive(lock_word());
    let h = ensure_head();
    sync::RtlReleaseSRWLockExclusive(lock_word());
    h
}

/// A table that covers `pc`, copied out of the list.
#[derive(Clone, Copy, Default)]
struct Found {
    kind: u32,
    table: u64,
    base: u64,
    count: u32,
    callback: u64,
    context: u64,
}

/// The function entry for `pc` in the dynamic tables, if one covers it:
/// `Lookup::Leaf` when a table covers `pc` without an entry for it.
pub(crate) fn lookup(pc: u64) -> Option<Lookup> {
    if HEAD[0].load(Ordering::Acquire) == 0 {
        return None;
    }
    let mut found = None;
    each(false, |e| {
        let w = windows(e);
        if pc < field!(w, DynamicFunctionTable.minimum_address).read()
            || pc >= field!(w, DynamicFunctionTable.maximum_address).read()
        {
            return false;
        }
        found = Some(Found {
            kind: field!(w, DynamicFunctionTable.type_).read(),
            table: field!(w, DynamicFunctionTable.function_table).read(),
            base: field!(w, DynamicFunctionTable.base_address).read(),
            count: field!(w, DynamicFunctionTable.entry_count).read(),
            callback: field!(w, DynamicFunctionTable.callback).read(),
            context: field!(w, DynamicFunctionTable.context).read(),
        });
        true
    });
    let f = found?;
    let hit = match f.kind {
        function_table_type::CALLBACK => {
            let entry = ptr::call2(f.callback, pc, f.context);
            if entry == 0 { None } else { RuntimeFunction::read(&Raw, entry).ok().map(|r| (entry, r)) }
        }
        function_table_type::SORTED => unwind::search_table(&Raw, f.table, f.count, f.base, pc).ok().flatten(),
        _ => unwind::scan_table(&Raw, f.table, f.count, f.base, pc).ok().flatten(),
    };
    Some(match hit {
        Some((entry_addr, entry)) => Lookup::Function { image_base: f.base, entry_addr, entry },
        None => Lookup::Leaf,
    })
}

/// Does a dynamic table cover `[addr, end)`: its code range, its entry
/// array or its entries' unwind information? The dispatcher reads unwind
/// data there.
pub(crate) fn covers(addr: u64, end: u64) -> bool {
    if HEAD[0].load(Ordering::Acquire) == 0 {
        return false;
    }
    let mut yes = false;
    each(false, |e| {
        let w = windows(e);
        let (lo, hi) = (
            field!(w, DynamicFunctionTable.minimum_address).read(),
            field!(w, DynamicFunctionTable.maximum_address).read(),
        );
        let table = field!(w, DynamicFunctionTable.function_table).read();
        let table_end =
            GuestPtr::<Entry>::new(table).add(field!(w, DynamicFunctionTable.entry_count).read() as usize).addr();
        let base = field!(w, DynamicFunctionTable.base_address).read();
        let t = block(e);
        let (unwind_lo, unwind_hi) =
            (field!(t, DynamicTable.unwind_lo).read(), field!(t, DynamicTable.unwind_hi).read());
        yes = (addr >= lo && end <= hi)
            || (field!(w, DynamicFunctionTable.type_).read() != function_table_type::CALLBACK
                && addr >= table
                && end <= table_end)
            || (addr >= base && end <= hi)
            || (addr >= unwind_lo && end <= unwind_hi);
        yes
    });
    yes
}
