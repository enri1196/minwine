//! Dynamic function tables (M7, D77, D1431): `RtlAddFunctionTable`, the
//! callbacks of `RtlInstallFunctionTableCallback`, the growable tables and
//! their deletes.
//!
//! Each table is a `DYNAMIC_FUNCTION_TABLE` on the process heap, on a
//! doubly linked list whose head `RtlGetFunctionTableListHead` returns,
//! under an SRW lock. The exception lookup consults the list after the
//! inverted table misses, as Windows does, and reads the entries under the
//! lock: once a delete has returned, nobody reads the table's memory. No
//! exception comes out of that read ([`Tried`]), so the lock is never left
//! held. Callbacks are called outside it (D81).

use core::ffi::c_void;
use core::iter::successors;
use core::mem::size_of;

use guest_common::atomic::Atomic;
use guest_common::field;
use nt_types::NtStatus;
use nt_types::abi::function_table_type;
use rtl::except::Lookup;
use rtl::unwind::{self, RuntimeFunction};

use crate::except::{RtlRaiseStatus, Tried, search};
use crate::heap::HeapBlock;
use crate::ptr::{self, FnPtr, GuestPtr, GuestSlice};
use crate::sync::RwLock;

/// `PGET_RUNTIME_FUNCTION_CALLBACK`: the entry of the code at `pc`, or NULL.
type FindEntry = extern "system" fn(pc: u64, context: GuestPtr<c_void>) -> GuestPtr<RuntimeFunction>;

nt_types::abi_struct! {
    #[layout(size = 0xA0, no_padding)]
    /// `DYNAMIC_FUNCTION_TABLE` (phnt `ntrtl.h`), which a program that walks the
    /// list `RtlGetFunctionTableListHead` returns sees whole. Its block is as
    /// large as programs have had it since D683 (D688 rule 3). Windows' tree
    /// nodes hold its tree of tables; minwine keeps none, so they stay zero, as
    /// `TimeStamp` does.
    #[repr(C)]
    #[derive(Clone, Copy)]
    pub struct Table {
        next: GuestPtr<Table> = 0x00,
        previous: GuestPtr<Table> = 0x08,
        /// The program's; for a callback, the identifier that it chose.
        entries: GuestPtr<RuntimeFunction> = 0x10,
        time_stamp: i64 = 0x18,
        /// The code that it covers, `[start, end)`.
        start: u64 = 0x20,
        end: u64 = 0x28,
        /// What the entries' offsets are from.
        base: u64 = 0x30,
        callback: FnPtr<FindEntry> = 0x38,
        context: GuestPtr<c_void> = 0x40,
        out_of_process_callback_dll: GuestPtr<u16> = 0x48,
        /// [`function_table_type`].
        kind: u32 = 0x50,
        entry_count: u32 = 0x54,
        tree_nodes: [u64; 6] = 0x58,
        unused: [u64; 3] = 0x88,
    }
}

impl Table {
    /// The table of `count` entries for the code between `start` and `end`.
    #[inline(always)]
    fn new(kind: u32, entries: GuestPtr<RuntimeFunction>, count: u32, base: u64, start: u64, end: u64) -> Table {
        Table {
            next: GuestPtr::null(),
            previous: GuestPtr::null(),
            entries,
            time_stamp: 0,
            start,
            end,
            base,
            callback: FnPtr::null(),
            context: GuestPtr::null(),
            out_of_process_callback_dll: GuestPtr::null(),
            kind,
            entry_count: count,
            tree_nodes: [0; 6],
            unused: [0; 3],
        }
    }

    /// A block that holds it, for the list.
    #[inline(always)]
    fn boxed(self) -> Option<HeapBlock> {
        let block = HeapBlock::new(size_of::<Table>() as u64)?;
        block.start().write(self);
        Some(block)
    }
}

/// The list's `LIST_ENTRY`: the first table and the last one, or itself; NULL
/// until the list is used. It is where a program finds it.
static HEAD: [Atomic<GuestPtr<Table>>; 2] = [const { Atomic::zero() }; 2];

/// The right to use the list's links, which its lock gives. The tables in it
/// are the list's.
struct Tables;

static TABLES: RwLock<Tables> = RwLock::new(Tables);

/// The list's head as the neighbour of a table: only its links exist.
fn head() -> GuestPtr<Table> {
    HEAD[0].ptr().cast()
}

/// Let `next` follow `t`. If `t` is the head, [`lookup`] reads that link without the lock,
/// and needs no order: who has code to look up has seen its table added.
fn link(t: GuestPtr<Table>, next: GuestPtr<Table>) {
    field!(t, Table.next).cast::<u64>().store_relaxed(next.addr()); // raw-address: the word of the link.
}

impl Tables {
    fn after(&self, t: GuestPtr<Table>) -> Option<GuestPtr<Table>> {
        let next = field!(t, Table.next).read();
        (!next.is_null() && next != head()).then_some(next)
    }

    /// The tables, in the order they were added.
    fn iter(&self) -> impl Iterator<Item = GuestPtr<Table>> {
        successors(self.after(head()), |t| self.after(*t))
    }

    /// The head, linked to itself the first time.
    fn head(&mut self) -> GuestPtr<Table> {
        if HEAD[0].load().is_null() {
            HEAD[1].store(head());
            HEAD[0].store(head());
        }
        head()
    }

    /// Put the table in `block` at the end.
    fn add(&mut self, block: HeapBlock) {
        let t = block.into_ptr::<Table>();
        let head = self.head();
        let last = field!(head, Table.previous).read();
        field!(t, Table.next).write(head);
        field!(t, Table.previous).write(last);
        link(last, t);
        field!(head, Table.previous).write(t);
    }

    /// Take out the first table that `which` picks.
    fn take(&mut self, which: impl Fn(GuestPtr<Table>) -> bool) -> Option<HeapBlock> {
        let t = self.iter().find(|t| which(*t))?;
        let (next, previous) = (field!(t, Table.next).read(), field!(t, Table.previous).read());
        link(previous, next);
        field!(next, Table.previous).write(previous);
        HeapBlock::from_ptr(t)
    }
}

/// Take the first table that `which` picks out of the list; false if there is none.
fn remove(which: impl Fn(GuestPtr<Table>) -> bool) -> bool {
    // The lock is let go before the block is freed.
    let table = TABLES.write().take(which);
    table.is_some()
}

/// `BOOLEAN RtlAddFunctionTable(PRUNTIME_FUNCTION FunctionTable, DWORD EntryCount, DWORD64 BaseAddress)`:
/// the range covers the entries; an unsorted table is searched linearly. The first
/// entry is read even if there is none, as on Windows (run A48).
#[unsafe(no_mangle)]
pub extern "system" fn RtlAddFunctionTable(table: GuestPtr<RuntimeFunction>, count: u32, base: u64) -> u8 {
    let first = table.read_once().begin_address;
    let (mut start, mut end, mut sorted, mut last) = (first, first, true, 0);
    for e in GuestSlice::new(table, count as usize).iter() {
        start = start.min(e.begin_address);
        end = end.max(e.end_address);
        sorted &= e.begin_address >= last;
        last = e.begin_address;
    }
    let kind = if sorted { function_table_type::SORTED } else { function_table_type::UNSORTED };
    let (start, end) = (base.wrapping_add(start.into()), base.wrapping_add(end.into()));
    let Some(block) = Table::new(kind, table, count, base, start, end).boxed() else { return 0 };
    TABLES.write().add(block);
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
    callback: FnPtr<FindEntry>,
    context: GuestPtr<c_void>,
    dll: GuestPtr<u16>,
) -> u8 {
    if id & 3 != 3 {
        return 0;
    }
    let end = base.wrapping_add(length.into());
    // A number: an identifier is where the entries of the others are.
    let table = Table::new(function_table_type::CALLBACK, GuestPtr::new(id), 0, base, base, end); // raw-address: an identifier is where the entries of the others are
    let table = Table { callback, context, out_of_process_callback_dll: dll, ..table };
    let Some(block) = table.boxed() else { return 0 };
    TABLES.write().add(block);
    1
}

/// `BOOLEAN RtlDeleteFunctionTable(PRUNTIME_FUNCTION FunctionTable)`: the first
/// table with these entries, a growable one too (run A48), or a callback's
/// identifier.
#[unsafe(no_mangle)]
pub extern "system" fn RtlDeleteFunctionTable(table: GuestPtr<RuntimeFunction>) -> u8 {
    remove(|t| field!(t, Table.entries).read() == table).into()
}

/// `DWORD RtlAddGrowableFunctionTable(PVOID *DynamicTable, PRUNTIME_FUNCTION FunctionTable,
/// DWORD EntryCount, DWORD MaximumEntryCount, ULONG_PTR RangeBase, ULONG_PTR RangeEnd)`:
/// a sorted table that `RtlGrowFunctionTable` extends.
#[unsafe(no_mangle)]
pub extern "system" fn RtlAddGrowableFunctionTable(
    out: GuestPtr<GuestPtr<Table>>,
    table: GuestPtr<RuntimeFunction>,
    count: u32,
    max_count: u32,
    start: u64,
    end: u64,
) -> NtStatus {
    if count > max_count || end <= start {
        return NtStatus::INVALID_PARAMETER;
    }
    let table = Table::new(function_table_type::SORTED, table, count, start, start, end);
    let Some(block) = table.boxed() else { return NtStatus::NO_MEMORY };
    // Given out first: if it cannot be, there is no table.
    let (block, ()) = ptr::keeping(block, |block| out.write(block.start()));
    TABLES.write().add(block);
    NtStatus::SUCCESS
}

/// `VOID RtlGrowFunctionTable(PVOID DynamicTable, DWORD NewEntryCount)`: a count
/// over the maximum is taken as any other, and a smaller one than before raises
/// `STATUS_INVALID_PARAMETER` (run A48).
#[unsafe(no_mangle)]
pub extern "system" fn RtlGrowFunctionTable(table: GuestPtr<Table>, count: u32) {
    let shrinks = {
        let tables = TABLES.read();
        let Some(t) = tables.iter().find(|t| *t == table) else { return };
        let entry_count = field!(t, Table.entry_count);
        let shrinks = count < entry_count.load();
        if !shrinks {
            // Under the shared lock: a lookup sees the old count or the new one.
            entry_count.store(count);
        }
        shrinks
    };
    if shrinks {
        RtlRaiseStatus(NtStatus::INVALID_PARAMETER);
    }
}

/// `VOID RtlDeleteGrowableFunctionTable(PVOID DynamicTable)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlDeleteGrowableFunctionTable(table: GuestPtr<Table>) {
    remove(|t| t == table);
}

/// `PLIST_ENTRY RtlGetFunctionTableListHead(VOID)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlGetFunctionTableListHead() -> GuestPtr<Table> {
    TABLES.write().head()
}

/// The function entry for `pc` in the dynamic tables, if one covers it:
/// `Lookup::Leaf` when a table covers `pc` without an entry for it, or cannot be
/// read.
pub(crate) fn lookup(pc: u64) -> Option<Lookup> {
    let first = HEAD[0].load();
    if first.is_null() || first == head() {
        return None;
    }
    let tables = TABLES.read();
    let covers = |t: &GuestPtr<Table>| pc >= field!(*t, Table.start).read() && pc < field!(*t, Table.end).read();
    let t = tables.iter().find(covers)?;
    let (kind, base) = (field!(t, Table.kind).read(), field!(t, Table.base).read());
    let hit = if kind == function_table_type::CALLBACK {
        let (callback, context) = (field!(t, Table.callback).read(), field!(t, Table.context).read());
        drop(tables);
        let entry = callback.get().map_or(GuestPtr::null(), |f| f.call((pc, context)));
        if entry.is_null() { None } else { ptr::try_read(entry).map(|e| (entry.addr(), e)) } // raw-address: `rtl` has numbers
    } else {
        let (entries, count) = (field!(t, Table.entries).read(), field!(t, Table.entry_count).load());
        if kind == function_table_type::SORTED {
            search(entries, count, base, pc)
        } else {
            unwind::scan_table(&Tried, entries.addr(), count, base, pc).ok().flatten() // raw-address: rtl's.
        }
    };
    Some(match hit {
        Some((entry_addr, entry)) => Lookup::Function { image_base: base, entry_addr, entry },
        None => Lookup::Leaf,
    })
}
