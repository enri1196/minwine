//! What the process says of itself to a tool (D1326): its modules and heaps, in
//! the caller's buffer or in a query buffer that grows with what goes in.
//!
//! phnt has the prototypes and structures of all but `RtlQueryProcessHeap`-,
//! `Lock`- and `BackTraceInformation`, which take the query buffer, and
//! `RtlQueryModuleInformation`, whose are those Learn gives for the drivers'
//! `AuxKlibQueryModuleInformation`. The calls are undocumented: the statuses and
//! the heaps' sizes and flags are native run 52106714478's (D1417); what a
//! buffer reserves and the numbering of the modules are inferred. Another
//! process is `STATUS_NOT_SUPPORTED`.
//!
//! While a heap is held nothing of the program's is read or written (D1428): its entries go
//! to pages of ntdll's own and from there to the buffer.

use guest_common::field;
use guest_common::handle::HModule;
use nt_types::abi::{ClientId, LdrDataTableEntry, ObjectAttributes, RtlHeapWalkEntry, Teb};
use nt_types::debug::query::{
    AuxModuleExtendedInfo, HEAPS_AT, MODULES_AT, RtlDebugInformation, RtlHeapEntry, RtlHeapInformation,
    RtlProcessModuleInformation, RtlProcessModuleInformationEx, flags,
};
use nt_types::layout::PAGE_SIZE;
use nt_types::sync::process as pr;
use nt_types::{NtStatus, Ptr, narrow, pick, wide};
use pe_core::image::Infallibly;
use rtl::heap::{BadEntry, Heap};

use crate::dllnotify::LoaderLock;
use crate::heap::{Guest, HeldHeap, VirtualRegion, heaps, held_heaps};
use crate::image::{self, Entry, RtlImageNtHeader, base_of, entries, headers};
use crate::ownhandle::OwnedHandle;
use crate::pathextra::status;
use crate::ptr::{self, GuestPtr, GuestSlice};
use crate::stubs;

const PAGE: usize = PAGE_SIZE as usize;
/// What a query buffer reserves if its maker does not say.
const RESERVE: usize = pick(64 << 20, 16 << 20);

// ------------------------------------------------------------ the buffer

type Buffer = GuestPtr<RtlDebugInformation>;
const HEAD: usize = size_of::<RtlDebugInformation>();

/// `PRTL_DEBUG_INFORMATION RtlCreateQueryDebugBuffer(ULONG MaximumCommit,
/// BOOLEAN UseEventPair)`: the event pair is for the thread that repeated
/// queries of another process keep there, which there are none of.
#[unsafe(no_mangle)]
pub extern "system" fn RtlCreateQueryDebugBuffer(maximum: u32, _event_pair: u8) -> Buffer {
    let asked = u64::from(maximum) + HEAD as u64;
    let size = if maximum == 0 { RESERVE as u64 } else { asked.next_multiple_of(PAGE_SIZE) };
    let Ok(region) = VirtualRegion::reserve(size) else { return Buffer::null() };
    if region.commit_at(0, PAGE_SIZE).is_err() {
        return Buffer::null();
    }
    let b = Buffer::new(region.into_raw());
    b.write(RtlDebugInformation {
        view_base_client: b.arg(),
        offset_free: HEAD as Ptr, // raw-address: a size, as wide as a pointer
        commit_size: PAGE as Ptr, // raw-address: a size, as wide as a pointer
        view_size: narrow(size),
        ..RtlDebugInformation::default()
    });
    b
}

/// The pages of the buffer `b`.
fn region(b: Buffer) -> Option<VirtualRegion> {
    VirtualRegion::from_raw(b.addr()) // raw-address: a region has a number
}

/// `NTSTATUS RtlDestroyQueryDebugBuffer(PRTL_DEBUG_INFORMATION Buffer)`: NULL is an access
/// violation (run A35).
#[unsafe(no_mangle)]
pub extern "system" fn RtlDestroyQueryDebugBuffer(buffer: Buffer) -> NtStatus {
    field!(buffer, RtlDebugInformation.view_base_client).read_once();
    status(region(buffer).ok_or(NtStatus::INVALID_PARAMETER).and_then(VirtualRegion::release))
}

/// Does `f` work on the pages of the buffer, which stays its maker's?
fn pages(b: Buffer, f: impl FnOnce(&VirtualRegion) -> Result<(), NtStatus>) -> bool {
    let Some(region) = region(b) else { return false };
    let done = f(&region).is_ok();
    region.into_raw();
    done
}

/// `size`, rounded up to the 8 bytes that every piece of the buffer is a multiple of.
fn rounded(size: usize) -> Option<usize> {
    size.checked_next_multiple_of(8)
}

/// `PVOID RtlCommitDebugInfo(PRTL_DEBUG_INFORMATION Buffer, SIZE_T Size)`:
/// `Size` more bytes of the buffer, zero, or NULL if it has no room.
#[unsafe(no_mangle)]
pub extern "system" fn RtlCommitDebugInfo(buffer: Buffer, size: usize) -> GuestPtr<u8> {
    let info = buffer.read();
    let (at, committed) = (info.offset_free as usize, info.commit_size as usize);
    let Some(end) = rounded(size).and_then(|n| n.checked_add(at)).filter(|&end| end <= info.view_size as usize) else {
        return GuestPtr::null();
    };
    if end > committed {
        let more = (end - committed).next_multiple_of(PAGE);
        if !pages(buffer, |r| r.commit_at(committed as u64, more as u64)) {
            return GuestPtr::null();
        }
        field!(buffer, RtlDebugInformation.commit_size).write((committed + more) as Ptr); // raw-address: a size, as wide as a pointer
    }
    field!(buffer, RtlDebugInformation.offset_free).write(end as Ptr); // raw-address: a size, as wide as a pointer
    buffer.cast::<u8>().add(at)
}

/// `VOID RtlDeCommitDebugInfo(PRTL_DEBUG_INFORMATION Buffer, PVOID p, SIZE_T
/// Size)`: give the last piece back. Another one stays.
#[unsafe(no_mangle)]
pub extern "system" fn RtlDeCommitDebugInfo(buffer: Buffer, p: GuestPtr<u8>, size: usize) {
    // One before the buffer is behind every end.
    let at = wide(p.arg().wrapping_sub(buffer.arg())) as usize; // raw-address: a size, as wide as a pointer
    let end = rounded(size).and_then(|n| n.checked_add(at));
    if at >= HEAD && end == Some(field!(buffer, RtlDebugInformation.offset_free).read() as usize) {
        empty_from(buffer, at);
    }
}

/// The buffer ends at offset `at`: what is behind goes, and is zero when it
/// comes again.
fn empty_from(b: Buffer, at: usize) {
    let committed = field!(b, RtlDebugInformation.commit_size).read() as usize;
    let keep = at.next_multiple_of(PAGE);
    if keep < committed && pages(b, |r| r.decommit_at(keep as u64, (committed - keep) as u64)) {
        field!(b, RtlDebugInformation.commit_size).write(keep as Ptr); // raw-address: a size, as wide as a pointer
    }
    let left = keep.min(committed) - at;
    ptr::fill(b.cast::<u8>().add(at).addr(), left as u64, 0); // raw-address: `ptr::fill` has numbers
    field!(b, RtlDebugInformation.offset_free).write(at as Ptr); // raw-address: a size, as wide as a pointer
}

/// `bytes` of the buffer for a `T`, or `STATUS_NO_MEMORY`.
fn room<T>(b: Buffer, bytes: usize) -> Result<GuestPtr<T>, NtStatus> {
    let at = RtlCommitDebugInfo(b, bytes);
    if at.is_null() { Err(NtStatus::NO_MEMORY) } else { Ok(at.cast()) }
}

// ------------------------------------------------------------ the modules

/// `RTL_PROCESS_MODULES`: a count, and that many of [`RtlProcessModuleInformation`] at
/// [`MODULES_AT`].
pub enum Modules {}

/// The path of the module `e` in ANSI with its NUL, cut to fit, and where its
/// file name starts.
fn path(e: Entry) -> ([u8; 256], u16) {
    let name = field!(e, LdrDataTableEntry.full_dll_name).read();
    let mut path = [0u8; 256];
    let out = GuestPtr::of(&mut path).cast();
    crate::convert::RtlUnicodeToMultiByteN(out, 255, GuestPtr::null(), name.buffer.into(), name.length.into());
    let file = path.iter().rposition(|&b| b == b'\\').map_or(0, |at| at + 1);
    (path, file as u16)
}

/// The module `e`, number `i` in load order. In the order of initialisation they count from 1
/// on, and one that is not in it, as the program, has 0.
fn module(lock: &LoaderLock, i: usize, e: Entry) -> RtlProcessModuleInformation {
    let (full_path_name, offset_to_file_name) = path(e);
    let base = base_of(e);
    RtlProcessModuleInformation {
        section: 0,
        mapped_base: 0,
        image_base: base.arg(),
        image_size: field!(e, LdrDataTableEntry.size_of_image).read(),
        flags: field!(e, LdrDataTableEntry.flags).read(),
        load_order_index: i as u16,
        init_order_index: image::init_order(lock).position(|b| b == base).map_or(0, |i| i as u16 + 1),
        load_count: field!(e, LdrDataTableEntry.obsolete_load_count).read(),
        offset_to_file_name,
        full_path_name,
    }
}

/// The bytes of `RTL_PROCESS_MODULES` with `n` modules.
fn modules_size(n: usize) -> usize {
    MODULES_AT + n * size_of::<RtlProcessModuleInformation>()
}

/// Write how many modules there are, and as many of them as fit in `size` bytes.
fn write_modules(lock: &LoaderLock, out: GuestPtr<Modules>, size: usize) {
    let Some(size) = size.checked_sub(MODULES_AT) else { return };
    out.cast::<u32>().write(entries(lock).count() as u32);
    let first = out.cast::<u8>().add(MODULES_AT).cast::<RtlProcessModuleInformation>();
    let fit = size / size_of::<RtlProcessModuleInformation>();
    entries(lock).take(fit).enumerate().for_each(|(i, e)| first.add(i).write(module(lock, i, e)));
}

/// What `f` does while no module comes or goes. Bad memory in it lets the lock go.
fn with_modules<R>(f: impl FnOnce(&LoaderLock) -> R) -> R {
    ptr::keeping(LoaderLock::take(), |lock| f(lock)).1
}

/// `NTSTATUS LdrQueryProcessModuleInformation(PRTL_PROCESS_MODULES
/// ModuleInformation, ULONG Size, PULONG ReturnedSize)`: all modules, or
/// `STATUS_INFO_LENGTH_MISMATCH` with the size they need, their number and those that fit
/// (run A35).
#[unsafe(no_mangle)]
pub extern "system" fn LdrQueryProcessModuleInformation(
    out: GuestPtr<Modules>,
    size: u32,
    returned: GuestPtr<u32>,
) -> NtStatus {
    with_modules(|lock| {
        let needed = modules_size(entries(lock).count()) as u32;
        if !returned.is_null() {
            returned.write(needed);
        }
        write_modules(lock, out, size as usize);
        if size < needed { NtStatus::INFO_LENGTH_MISMATCH } else { NtStatus::SUCCESS }
    })
}

/// `NTSTATUS RtlQueryModuleInformation(PULONG InformationLength, ULONG
/// SizePerModule, PVOID InformationBuffer)`: a base address or an
/// `AUX_MODULE_EXTENDED_INFO` for each of the system's drivers (native run
/// 52106714478, D1417), of which minwine has none and makes up none (D1118).
#[unsafe(no_mangle)]
pub extern "system" fn RtlQueryModuleInformation(_length: GuestPtr<u32>, each: u32, _out: GuestPtr<u8>) -> NtStatus {
    if ![size_of::<AuxModuleExtendedInfo>(), size_of::<HModule>()].contains(&(each as usize)) {
        return NtStatus::INVALID_PARAMETER_2;
    }
    NtStatus::NOT_SUPPORTED
}

fn modules(b: Buffer) -> Result<(), NtStatus> {
    with_modules(|lock| {
        let size = modules_size(entries(lock).count());
        let at = room(b, size)?;
        write_modules(lock, at, size);
        field!(b, RtlDebugInformation.modules).write(at.arg());
        Ok(())
    })
}

fn modules_ex(b: Buffer) -> Result<(), NtStatus> {
    const EACH: usize = size_of::<RtlProcessModuleInformationEx>();
    with_modules(|lock| {
        // The last one, whose `next_offset` is 0, names no module.
        let at = room::<RtlProcessModuleInformationEx>(b, EACH * (entries(lock).count() + 1))?;
        for (i, e) in entries(lock).enumerate() {
            let nt = RtlImageNtHeader(base_of(e));
            let (time_date_stamp, image_checksum) = if nt.is_null() {
                (0, 0)
            } else {
                (headers(nt).time_date_stamp().infallible(), headers(nt).check_sum().infallible())
            };
            at.add(i).write(RtlProcessModuleInformationEx {
                next_offset: EACH as u16,
                _pad: Default::default(),
                base: module(lock, i, e),
                image_checksum,
                time_date_stamp,
                default_base: field!(e, LdrDataTableEntry.original_base).read(),
            });
        }
        field!(b, RtlDebugInformation.modules).write(at.arg());
        Ok(())
    })
}

// ------------------------------------------------------------ the heaps

/// Call `f` with each entry of the heap `held`.
fn walk(held: &HeldHeap, mut f: impl FnMut(&RtlHeapWalkEntry)) -> Result<(), NtStatus> {
    let heap = Heap(held.heap.wide()); // raw-address: `rtl`'s heap has numbers
    let mut at = RtlHeapWalkEntry::default();
    loop {
        match heap.walk(&Guest, &at) {
            Ok(Some(next)) => at = next,
            Ok(None) => return Ok(()),
            Err(BadEntry) => return Err(NtStatus::INVALID_PARAMETER),
        }
        f(&at);
    }
}

/// What the block at `e` takes, by Windows' count: with its 8 bytes of
/// overhead, in units of 16 bytes or 8 (native run 52106714478, D1417).
fn block_size(e: &RtlHeapWalkEntry) -> u64 {
    (wide(e.data_size) + 8).next_multiple_of(pick(16, 8) as u64) // raw-address: a size, as wide as a pointer
}

fn heap_entry(e: &RtlHeapWalkEntry) -> RtlHeapEntry {
    let segment = e.flags & RtlHeapWalkEntry::SEGMENT != 0;
    let flags = match e.flags {
        f if f & RtlHeapWalkEntry::UNCOMMITTED_RANGE != 0 => RtlHeapEntry::UNCOMMITTED_RANGE,
        f => f & (RtlHeapWalkEntry::BUSY | RtlHeapWalkEntry::SEGMENT),
    };
    RtlHeapEntry {
        size: if flags & RtlHeapWalkEntry::BUSY != 0 { narrow(block_size(e)) } else { e.data_size },
        flags,
        value: if segment { narrow(e.committed_size.into()) } else { 0 },
        second: if segment { e.first_entry } else { 0 },
        ..RtlHeapEntry::default()
    }
}

/// Pages of ntdll's own for the entries of a heap, so that they are in no heap themselves.
#[derive(Default)]
struct Entries {
    pages: Option<VirtualRegion>,
    room: usize,
}

impl Entries {
    fn with_room(room: usize) -> Result<Entries, NtStatus> {
        let bytes = room as u64 * size_of::<RtlHeapEntry>() as u64;
        Ok(Entries { pages: Some(VirtualRegion::commit(bytes)?), room })
    }

    fn first(&self, n: usize) -> GuestSlice<RtlHeapEntry> {
        let start = self.pages.as_ref().map_or(GuestPtr::null(), |pages| GuestPtr::new(pages.addr())); // raw-address: `VirtualRegion` has numbers
        GuestSlice::new(start, n.min(self.room))
    }
}

/// The heap `held`, with as many of its entries in `list` as there is room for.
fn look(held: &HeldHeap, list: &Entries) -> Result<RtlHeapInformation, NtStatus> {
    /// What goes before each block.
    const OVERHEAD: u16 = 16;
    /// `HEAP_CLASS_1`: a heap `RtlCreateHeap` made for the program.
    const PRIVATE: u32 = 0x1000;
    let heap = Heap(held.heap.wide()); // raw-address: `rtl`'s heap has numbers
    let committed = heap.usage(&Guest).map_err(|BadEntry| NtStatus::INVALID_HANDLE)?.committed;
    let own = list.first(list.room);
    let (mut n, mut allocated) = (0usize, 0);
    walk(held, |e| {
        if n < own.len() {
            own.ptr().add(n).write(heap_entry(e));
        }
        n += 1;
        allocated += if e.flags & RtlHeapWalkEntry::BUSY != 0 { block_size(e) } else { 0 };
    })?;
    Ok(RtlHeapInformation {
        base_address: held.heap.raw(),
        flags: heap.flags(&Guest) | if held.heap == crate::heap::process_heap() { 0 } else { PRIVATE },
        entry_overhead: OVERHEAD,
        bytes_allocated: narrow(allocated),
        bytes_committed: narrow(committed),
        number_of_entries: n as u32,
        ..RtlHeapInformation::default()
    })
}

/// `NTSTATUS RtlQueryProcessHeapInformation(PRTL_DEBUG_INFORMATION Buffer)`: the
/// heaps, with their entries if the buffer's flags ask for them. minwine's heaps
/// have no tags.
#[unsafe(no_mangle)]
pub extern "system" fn RtlQueryProcessHeapInformation(buffer: Buffer) -> NtStatus {
    // Bad memory in the buffer lets the pages go.
    status(ptr::building(Entries::default(), |list| query_heaps(buffer, list)).1)
}

fn query_heaps(b: Buffer, list: &mut ptr::Building<Entries>) -> Result<(), NtStatus> {
    let listed = field!(b, RtlDebugInformation.flags).read() & flags::HEAP_ENTRIES != 0;
    let most = heaps().count();
    let at = room::<u8>(b, HEAPS_AT + most * size_of::<RtlHeapInformation>())?;
    let first = at.add(HEAPS_AT).cast::<RtlHeapInformation>();
    let mut n = 0;
    let mut all = held_heaps();
    while n < most
        && let Some(held) = all.next()
    {
        // What the program overwrote of the heap may be bad memory.
        let (held, found) = ptr::keeping(held, |held| look(held, list));
        drop(held);
        let mut info = match found {
            Ok(info) => info,
            // Overwritten by the program.
            Err(NtStatus::INVALID_HANDLE) => continue,
            Err(status) => return Err(status),
        };
        if listed {
            let count = info.number_of_entries as usize;
            if count > list.room {
                // More room than it takes now, for the heap may grow until it is held again.
                let more = Entries::with_room(count + count / 4 + 16)?;
                list.change(|list| *list = more);
                all.again();
                continue;
            }
            let out = room::<RtlHeapEntry>(b, count * size_of::<RtlHeapEntry>())?;
            list.first(count).iter().enumerate().for_each(|(i, e)| out.add(i).write(e));
            info.entries = out.arg();
        }
        first.add(n).write(info);
        n += 1;
    }
    at.cast::<u32>().write(n as u32);
    field!(b, RtlDebugInformation.heaps).write(at.arg());
    field!(b, RtlDebugInformation.process_heap).write(crate::heap::process_heap().raw());
    Ok(())
}

// ------------------------------------------------------------ the rest

/// `NTSTATUS RtlQueryProcessLockInformation(PRTL_DEBUG_INFORMATION Buffer)`: the
/// critical sections with debug information, which minwine gives none, as Windows
/// gives it none but on request: a list of 0.
#[unsafe(no_mangle)]
pub extern "system" fn RtlQueryProcessLockInformation(buffer: Buffer) -> NtStatus {
    status(room::<u8>(buffer, 8).map(|at| field!(buffer, RtlDebugInformation.locks).write(at.arg())))
}

/// `NTSTATUS RtlQueryProcessBackTraceInformation(PRTL_DEBUG_INFORMATION
/// Buffer)`: there is no database of back traces, which Windows keeps for a
/// program marked with gflags alone, so `BackTraces` stays NULL.
#[unsafe(no_mangle)]
pub extern "system" fn RtlQueryProcessBackTraceInformation(buffer: Buffer) -> NtStatus {
    field!(buffer, RtlDebugInformation.back_traces).write(0);
    NtStatus::SUCCESS
}

/// Is `pid` this process? Another one is an error of its own if it is not
/// there.
fn own(pid: usize) -> Result<(), NtStatus> {
    let pid = pid as Ptr; // raw-address: a process id
    if pid == field!(ptr::this_teb(), Teb.client_id).read().unique_process {
        return Ok(());
    }
    if pid == 0 {
        // Run A35.
        return Err(NtStatus::INVALID_HANDLE);
    }
    let mut id = ClientId { unique_process: pid, unique_thread: 0 };
    let mut attributes = ObjectAttributes::new(0, 0);
    let (attributes, id) = (GuestPtr::of(&mut attributes), GuestPtr::of(&mut id));
    let opened = OwnedHandle::made(|out| stubs::NtOpenProcess(out, pr::QUERY_LIMITED_INFORMATION, attributes, id));
    match opened {
        Ok(_) => Err(NtStatus::NOT_SUPPORTED),
        // No process has the id (native run 52106714478, D1417).
        Err(NtStatus::INVALID_PARAMETER) => Err(NtStatus::INVALID_CID),
        Err(status) => Err(status),
    }
}

/// `NTSTATUS RtlQueryProcessDebugInformation(HANDLE UniqueProcessId, ULONG
/// Flags, PRTL_DEBUG_INFORMATION Buffer)`: the buffer has the answer of the last
/// query alone. What minwine has nothing of leaves nothing there, as an unknown
/// flag does: no code is verified, and there are no 32-bit modules beside those
/// of 64 bits.
#[unsafe(no_mangle)]
pub extern "system" fn RtlQueryProcessDebugInformation(pid: usize, asked: u32, buffer: Buffer) -> NtStatus {
    status(query(pid, asked, buffer))
}

fn query(pid: usize, asked: u32, b: Buffer) -> Result<(), NtStatus> {
    /// What would have an answer that minwine does not give.
    const MISSING: u32 = flags::HEAP_SEGMENTS | flags::CS_OWNER | flags::NONINVASIVE_CS_OWNER;
    own(pid)?;
    if asked & MISSING != 0 {
        return Err(NtStatus::NOT_SUPPORTED);
    }
    let of_the_view = b.read();
    b.write(RtlDebugInformation {
        view_base_client: of_the_view.view_base_client,
        target_process_id: pid as Ptr, // raw-address: a process id
        flags: asked,
        offset_free: of_the_view.offset_free,
        commit_size: of_the_view.commit_size,
        view_size: of_the_view.view_size,
        ..RtlDebugInformation::default()
    });
    empty_from(b, HEAD);
    // Both lists have one place: the longer one's.
    if asked & flags::MODULESEX != 0 {
        modules_ex(b)?;
    } else if asked & flags::MODULES != 0 {
        modules(b)?;
    }
    let done = |status| if status == NtStatus::SUCCESS { Ok(()) } else { Err(status) };
    if asked & (flags::HEAP_SUMMARY | flags::HEAP_TAGS | flags::HEAP_ENTRIES) != 0 {
        done(RtlQueryProcessHeapInformation(b))?;
    }
    if asked & flags::LOCKS != 0 {
        done(RtlQueryProcessLockInformation(b))?;
    }
    if asked & flags::BACKTRACES != 0 {
        done(RtlQueryProcessBackTraceInformation(b))?;
    }
    Ok(())
}

/// `NTSTATUS RtlSetProcessDebugInformation(HANDLE UniqueProcessId, ULONG Flags,
/// PRTL_DEBUG_INFORMATION Buffer)`: only the options of the verifier can be set
/// (inferred), which minwine has none of. The other flags change nothing, as in
/// native run 52106714478 (D1417).
#[unsafe(no_mangle)]
pub extern "system" fn RtlSetProcessDebugInformation(pid: usize, asked: u32, _buffer: Buffer) -> NtStatus {
    let verifier = asked & flags::VERIFIER_OPTIONS != 0;
    status(own(pid).and(if verifier { Err(NtStatus::NOT_SUPPORTED) } else { Ok(()) }))
}
