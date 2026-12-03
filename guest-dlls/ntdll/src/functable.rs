//! Dynamic function tables (M7, D77): `RtlAddFunctionTable`, the
//! callbacks of `RtlInstallFunctionTableCallback`, the growable tables and
//! their deletes.
//!
//! Each table is a `DYNAMIC_FUNCTION_TABLE` on the process heap, on a
//! doubly linked list whose head `RtlGetFunctionTableListHead` returns,
//! under an SRW lock. The exception lookup consults the list after the
//! inverted table misses, as Windows does. Callbacks are called outside
//! the lock (D81).

use core::sync::atomic::{AtomicU64, Ordering};

use nt_types::NtStatus;
use rtl::except::Lookup;
use rtl::unwind::{self, RuntimeFunction};

use crate::except::Raw;
use crate::heap::HeapBlock;
use crate::ptr::{self, read_u32, read_u64, write_u32, write_u64};
use crate::sync;

/// `DYNAMIC_FUNCTION_TABLE` (x64) as phnt's `ntrtl.h` lays it out, then
/// minwine's own fields after its end (D683): a program walking the list
/// `RtlGetFunctionTableListHead` returns sees Windows' structure whole.
mod t {
    pub const FLINK: u64 = 0x00;
    pub const BLINK: u64 = 0x08;
    pub const FUNCTION_TABLE: u64 = 0x10;
    pub const MINIMUM_ADDRESS: u64 = 0x20;
    pub const MAXIMUM_ADDRESS: u64 = 0x28;
    pub const BASE_ADDRESS: u64 = 0x30;
    pub const CALLBACK: u64 = 0x38;
    pub const CONTEXT: u64 = 0x40;
    pub const OUT_OF_PROCESS_DLL: u64 = 0x48;
    pub const TYPE: u64 = 0x50;
    pub const ENTRY_COUNT: u64 = 0x54;
    /// `RTL_BALANCED_NODE TreeNodeMin` and `TreeNodeMax` (24 bytes each):
    /// Windows' tree of tables by address. minwine keeps no tree, so both
    /// stay zero.
    pub const TREE_NODE_MIN: u64 = 0x58;
    pub const TREE_NODE_MAX: u64 = 0x70;
    /// Windows' structure ends here.
    pub const WINDOWS_SIZE: u64 = 0x88;
    /// minwine's: the growable table's maximum.
    pub const MAXIMUM_ENTRY_COUNT: u64 = WINDOWS_SIZE;
    /// Where the entries' unwind information lies, `[lo, hi)`: it may be
    /// outside the code range (generated code often keeps it after the
    /// code).
    pub const UNWIND_LO: u64 = WINDOWS_SIZE + 0x08;
    pub const UNWIND_HI: u64 = WINDOWS_SIZE + 0x10;
    pub const SIZE: u64 = WINDOWS_SIZE + 0x18;
    const _: () = assert!(TREE_NODE_MAX + 24 == WINDOWS_SIZE && TREE_NODE_MIN + 24 == TREE_NODE_MAX);

    /// `FUNCTION_TABLE_TYPE`.
    pub const SORTED: u32 = 0;
    pub const UNSORTED: u32 = 1;
    pub const CALLBACK_TYPE: u32 = 2;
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
    if read_u64(h + t::FLINK) == 0 {
        write_u64(h + t::FLINK, h);
        write_u64(h + t::BLINK, h);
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
    let mut e = read_u64(h + t::FLINK);
    while e != 0 && e != h {
        let next = read_u64(e + t::FLINK);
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
    let last = read_u64(h + t::BLINK);
    write_u64(e + t::FLINK, h);
    write_u64(e + t::BLINK, last);
    write_u64(last + t::FLINK, e);
    write_u64(h + t::BLINK, e);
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
        let (next, prev) = (read_u64(e + t::FLINK), read_u64(e + t::BLINK));
        write_u64(prev + t::FLINK, next);
        write_u64(next + t::BLINK, prev);
        found = e;
        true
    });
    // Unlinked: the list's no more.
    drop(HeapBlock::from_raw(found));
    found != 0
}

/// The most an `UNWIND_INFO` takes: the header, 255 codes (padded to an
/// even count), and a chained `RUNTIME_FUNCTION` after them.
const MAX_UNWIND_INFO: u64 = 4 + 2 * 256 + 12;

/// Note where the first `count` entries' unwind information lies.
fn set_unwind_span(e: u64, count: u32) {
    let (table, base) = (read_u64(e + t::FUNCTION_TABLE), read_u64(e + t::BASE_ADDRESS));
    let (mut lo, mut hi) = (u32::MAX, 0u32);
    for i in 0..count as u64 {
        let at = read_u32(table + 12 * i + 8) & !1;
        lo = lo.min(at);
        hi = hi.max(at);
    }
    if count != 0 {
        write_u64(e + t::UNWIND_LO, base + lo as u64);
        write_u64(e + t::UNWIND_HI, base + hi as u64 + MAX_UNWIND_INFO);
    }
}

fn new_table(kind: u32, table: u64, base: u64, min: u64, max: u64, count: u32) -> Option<HeapBlock> {
    let b = HeapBlock::new_zeroed(t::SIZE)?;
    let e = b.addr();
    write_u64(e + t::FUNCTION_TABLE, table);
    write_u64(e + t::BASE_ADDRESS, base);
    write_u64(e + t::MINIMUM_ADDRESS, min);
    write_u64(e + t::MAXIMUM_ADDRESS, max);
    write_u32(e + t::TYPE, kind);
    write_u32(e + t::ENTRY_COUNT, count);
    if kind != t::CALLBACK_TYPE {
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
        let (begin, end) = (read_u32(table + 12 * i), read_u32(table + 12 * i + 4));
        min = min.min(begin);
        max = max.max(end);
        sorted &= begin >= last;
        last = begin;
    }
    if count == 0 {
        min = 0;
    }
    let kind = if sorted { t::SORTED } else { t::UNSORTED };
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
    let Some(e) = new_table(t::CALLBACK_TYPE, id, base, base, base + length as u64, 0) else { return 0 };
    write_u64(e.addr() + t::CALLBACK, callback);
    write_u64(e.addr() + t::CONTEXT, context);
    write_u64(e.addr() + t::OUT_OF_PROCESS_DLL, dll);
    insert(e);
    1
}

/// `BOOLEAN RtlDeleteFunctionTable(PRUNTIME_FUNCTION FunctionTable)`: a
/// table added with `RtlAddFunctionTable`, or a callback's identifier.
#[unsafe(no_mangle)]
pub extern "system" fn RtlDeleteFunctionTable(table: u64) -> u8 {
    remove(|e| read_u64(e + t::FUNCTION_TABLE) == table && read_u64(e + t::MAXIMUM_ENTRY_COUNT) == 0) as u8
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
    let Some(e) = new_table(t::SORTED, table, range_base, range_base, range_end, count) else {
        return NtStatus::NO_MEMORY.to_raw();
    };
    write_u64(e.addr() + t::MAXIMUM_ENTRY_COUNT, max_count as u64);
    write_u64(out, insert(e));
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
        let max = read_u64(e + t::MAXIMUM_ENTRY_COUNT) as u32;
        if count >= read_u32(e + t::ENTRY_COUNT) && count <= max {
            write_u32(e + t::ENTRY_COUNT, count);
            set_unwind_span(e, count);
        }
        true
    });
}

/// `VOID RtlDeleteGrowableFunctionTable(PVOID DynamicTable)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlDeleteGrowableFunctionTable(table: u64) {
    remove(|e| e == table && read_u64(e + t::MAXIMUM_ENTRY_COUNT) != 0);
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
        if pc < read_u64(e + t::MINIMUM_ADDRESS) || pc >= read_u64(e + t::MAXIMUM_ADDRESS) {
            return false;
        }
        found = Some(Found {
            kind: read_u32(e + t::TYPE),
            table: read_u64(e + t::FUNCTION_TABLE),
            base: read_u64(e + t::BASE_ADDRESS),
            count: read_u32(e + t::ENTRY_COUNT),
            callback: read_u64(e + t::CALLBACK),
            context: read_u64(e + t::CONTEXT),
        });
        true
    });
    let f = found?;
    let hit = match f.kind {
        t::CALLBACK_TYPE => {
            let entry = ptr::call2(f.callback, pc, f.context);
            if entry == 0 { None } else { RuntimeFunction::read(&Raw, entry).ok().map(|r| (entry, r)) }
        }
        t::SORTED => unwind::search_table(&Raw, f.table, f.count, f.base, pc).ok().flatten(),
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
        let (lo, hi) = (read_u64(e + t::MINIMUM_ADDRESS), read_u64(e + t::MAXIMUM_ADDRESS));
        let table = read_u64(e + t::FUNCTION_TABLE);
        let table_end = table + 12 * read_u32(e + t::ENTRY_COUNT) as u64;
        let base = read_u64(e + t::BASE_ADDRESS);
        let (unwind_lo, unwind_hi) = (read_u64(e + t::UNWIND_LO), read_u64(e + t::UNWIND_HI));
        yes = (addr >= lo && end <= hi)
            || (read_u32(e + t::TYPE) != t::CALLBACK_TYPE && addr >= table && end <= table_end)
            || (addr >= base && end <= hi)
            || (addr >= unwind_lo && end <= unwind_hi);
        yes
    });
    yes
}
