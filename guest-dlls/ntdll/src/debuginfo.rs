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

use guest_common::field;
use guest_common::handle::HHeap;
use nt_types::abi::{ClientId, LdrDataTableEntry, ObjectAttributes, RtlHeapWalkEntry, Teb};
use nt_types::debug::query::{
    AuxModuleExtendedInfo, HEAPS_AT, MODULES_AT, RtlDebugInformation, RtlHeapEntry, RtlHeapInformation,
    RtlProcessModuleInformation, RtlProcessModuleInformationEx, flags,
};
use nt_types::sync::process as pr;
use nt_types::{NtStatus, Ptr, narrow, pick, wide};
use pe_core::image::{ImageHeaders, Infallibly};
use rtl::heap::{BadEntry, Heap};

use crate::dllnotify::LoaderLock;
use crate::heap::{Guest, VirtualRegion, heaps, held_heaps};
use crate::image::{RtlImageNtHeader, entries};
use crate::ptr::{self, GuestImage, GuestPtr, addr_of};
use crate::stubs;

const PAGE: u64 = 0x1000;
/// What a query buffer reserves if its maker does not say.
const RESERVE: u64 = pick(64 << 20, 16 << 20) as u64;

// ------------------------------------------------------------ the buffer

type Buffer = GuestPtr<RtlDebugInformation>;
const HEAD: u64 = size_of::<RtlDebugInformation>() as u64;

/// `PRTL_DEBUG_INFORMATION RtlCreateQueryDebugBuffer(ULONG MaximumCommit,
/// BOOLEAN UseEventPair)`: the event pair is for the thread that repeated
/// queries of another process keep there, which there are none of.
#[unsafe(no_mangle)]
pub extern "system" fn RtlCreateQueryDebugBuffer(maximum: u32, _event_pair: u8) -> u64 {
    let size = if maximum == 0 { RESERVE } else { (u64::from(maximum) + HEAD).next_multiple_of(PAGE) };
    let Ok(region) = VirtualRegion::reserve(size) else { return 0 };
    if region.commit_at(0, PAGE).is_err() {
        return 0;
    }
    let base = region.into_raw();
    Buffer::new(base).write(RtlDebugInformation {
        view_base_client: narrow(base),
        offset_free: narrow(HEAD),
        commit_size: narrow(PAGE),
        view_size: narrow(size),
        ..RtlDebugInformation::default()
    });
    base
}

/// `NTSTATUS RtlDestroyQueryDebugBuffer(PRTL_DEBUG_INFORMATION Buffer)`
#[unsafe(no_mangle)]
pub extern "system" fn RtlDestroyQueryDebugBuffer(buffer: Ptr) -> u32 {
    let region = VirtualRegion::from_raw(wide(buffer)).ok_or(NtStatus::INVALID_PARAMETER);
    crate::ntbase::code(region.and_then(VirtualRegion::release))
}

/// Does `f` work on the pages of the buffer, which stays its maker's?
fn pages(b: Buffer, f: impl FnOnce(&VirtualRegion) -> Result<(), NtStatus>) -> bool {
    let Some(region) = VirtualRegion::from_raw(b.addr()) else { return false };
    let done = f(&region).is_ok();
    region.into_raw();
    done
}

/// `PVOID RtlCommitDebugInfo(PRTL_DEBUG_INFORMATION Buffer, SIZE_T Size)`:
/// `Size` more bytes of the buffer, zero, or NULL if it has no room.
#[unsafe(no_mangle)]
pub extern "system" fn RtlCommitDebugInfo(buffer: Ptr, size: Ptr) -> u64 {
    let b = Buffer::new(wide(buffer));
    let info = b.read();
    let (at, committed) = (wide(info.offset_free), wide(info.commit_size));
    let Some(end) = wide(size).checked_add(7).map(|n| n & !7).and_then(|n| n.checked_add(at)) else { return 0 };
    if end > wide(info.view_size) {
        return 0;
    }
    if end > committed {
        let more = (end - committed).next_multiple_of(PAGE);
        if !pages(b, |r| r.commit_at(committed, more)) {
            return 0;
        }
        field!(b, RtlDebugInformation.commit_size).write(narrow(committed + more));
    }
    field!(b, RtlDebugInformation.offset_free).write(narrow(end));
    b.addr() + at
}

/// `VOID RtlDeCommitDebugInfo(PRTL_DEBUG_INFORMATION Buffer, PVOID p, SIZE_T
/// Size)`: give the last piece back. Another one stays.
#[unsafe(no_mangle)]
pub extern "system" fn RtlDeCommitDebugInfo(buffer: Ptr, p: Ptr, size: Ptr) {
    let b = Buffer::new(wide(buffer));
    let at = wide(p).wrapping_sub(b.addr());
    let bytes = wide(size).wrapping_add(7) & !7;
    if at >= HEAD && at.checked_add(bytes) == Some(wide(field!(b, RtlDebugInformation.offset_free).read())) {
        empty_from(b, at);
    }
}

/// The buffer ends at offset `at`: what is behind goes, and is zero when it
/// comes again.
fn empty_from(b: Buffer, at: u64) {
    let committed = wide(field!(b, RtlDebugInformation.commit_size).read());
    let keep = at.next_multiple_of(PAGE);
    if keep < committed && pages(b, |r| r.decommit_at(keep, committed - keep)) {
        field!(b, RtlDebugInformation.commit_size).write(narrow(keep));
    }
    ptr::fill(b.addr() + at, keep.min(committed) - at, 0);
    field!(b, RtlDebugInformation.offset_free).write(narrow(at));
}

/// `bytes` of the buffer, or `STATUS_NO_MEMORY`.
fn room(b: Buffer, bytes: u64) -> Result<u64, NtStatus> {
    match RtlCommitDebugInfo(narrow(b.addr()), narrow(bytes)) {
        0 => Err(NtStatus::NO_MEMORY),
        at => Ok(at),
    }
}

// ------------------------------------------------------------ the modules

/// The path of the module `e` in ANSI with its NUL, cut to fit, and where its
/// file name starts.
fn path(e: GuestPtr<LdrDataTableEntry>) -> ([u8; 256], u16) {
    let name = field!(e, LdrDataTableEntry.full_dll_name).read();
    let mut path = [0u8; 256];
    let out = narrow(addr_of(&mut path));
    crate::convert::RtlUnicodeToMultiByteN(out, 255, 0, narrow(name.buffer.addr()), name.length.into());
    let file = path.iter().rposition(|&b| b == b'\\').map_or(0, |at| at + 1);
    (path, file as u16)
}

/// Where the module at `base` is in the initialisation order, from 1 on: 0 for
/// one that is not in it, as the program.
fn init_order(base: Ptr) -> u16 {
    crate::image::init_order().position(|b| b == base).map_or(0, |i| i as u16 + 1)
}

fn module(i: usize, e: GuestPtr<LdrDataTableEntry>) -> RtlProcessModuleInformation {
    let (full_path_name, offset_to_file_name) = path(e);
    let image_base = field!(e, LdrDataTableEntry.dll_base).read();
    RtlProcessModuleInformation {
        section: 0,
        mapped_base: 0,
        image_base,
        image_size: field!(e, LdrDataTableEntry.size_of_image).read(),
        flags: field!(e, LdrDataTableEntry.flags).read(),
        load_order_index: i as u16,
        init_order_index: init_order(image_base),
        load_count: field!(e, LdrDataTableEntry.obsolete_load_count).read(),
        offset_to_file_name,
        full_path_name,
    }
}

/// The bytes of `RTL_PROCESS_MODULES` with `n` modules.
fn modules_size(n: usize) -> u64 {
    (MODULES_AT + n * size_of::<RtlProcessModuleInformation>()) as u64
}

fn write_modules(at: u64, n: usize) {
    ptr::write_u32(at, n as u32);
    let first = GuestPtr::<RtlProcessModuleInformation>::new(at + MODULES_AT as u64);
    entries().take(n).enumerate().for_each(|(i, e)| first.add(i).write(module(i, e)));
}

/// `NTSTATUS LdrQueryProcessModuleInformation(PRTL_PROCESS_MODULES
/// ModuleInformation, ULONG Size, PULONG ReturnedSize)`: all modules, or none
/// and `STATUS_INFO_LENGTH_MISMATCH` with the size they need.
#[unsafe(no_mangle)]
pub extern "system" fn LdrQueryProcessModuleInformation(out: Ptr, size: u32, returned: Ptr) -> u32 {
    let _loader = LoaderLock::take();
    let n = entries().count();
    let needed = modules_size(n);
    if returned != 0 {
        ptr::write_u32(wide(returned), needed as u32);
    }
    if u64::from(size) < needed {
        return NtStatus::INFO_LENGTH_MISMATCH.0;
    }
    write_modules(wide(out), n);
    NtStatus::SUCCESS.0
}

/// `NTSTATUS RtlQueryModuleInformation(PULONG InformationLength, ULONG
/// SizePerModule, PVOID InformationBuffer)`: a base address or an
/// `AUX_MODULE_EXTENDED_INFO` for each of the system's drivers (native run
/// 52106714478, D1417), of which minwine has none and makes up none (D1118).
#[unsafe(no_mangle)]
pub extern "system" fn RtlQueryModuleInformation(_length: Ptr, each: u32, _out: Ptr) -> u32 {
    if ![size_of::<AuxModuleExtendedInfo>(), size_of::<Ptr>()].contains(&(each as usize)) {
        return NtStatus::INVALID_PARAMETER_2.0;
    }
    NtStatus::NOT_SUPPORTED.0
}

fn modules(b: Buffer) -> Result<(), NtStatus> {
    let _loader = LoaderLock::take();
    let n = entries().count();
    let at = room(b, modules_size(n))?;
    write_modules(at, n);
    field!(b, RtlDebugInformation.modules).write(narrow(at));
    Ok(())
}

fn modules_ex(b: Buffer) -> Result<(), NtStatus> {
    const EACH: usize = size_of::<RtlProcessModuleInformationEx>();
    let _loader = LoaderLock::take();
    // The last one, whose `next_offset` is 0, names no module.
    let at = room(b, (EACH * (entries().count() + 1)) as u64)?;
    for (i, e) in entries().enumerate() {
        let base = module(i, e);
        let (time_date_stamp, image_checksum) = match RtlImageNtHeader(base.image_base) {
            0 => (0, 0),
            nt => {
                let h = ImageHeaders::new(&GuestImage, nt);
                (h.time_date_stamp().infallible(), h.check_sum().infallible())
            }
        };
        GuestPtr::<RtlProcessModuleInformationEx>::new(at).add(i).write(RtlProcessModuleInformationEx {
            next_offset: EACH as u16,
            _pad: Default::default(),
            base,
            image_checksum,
            time_date_stamp,
            default_base: field!(e, LdrDataTableEntry.original_base).read(),
        });
    }
    field!(b, RtlDebugInformation.modules).write(narrow(at));
    Ok(())
}

// ------------------------------------------------------------ the heaps

/// Call `f` with each entry of the heap `h`, whose lock is held.
fn walk(h: HHeap, mut f: impl FnMut(&RtlHeapWalkEntry) -> Result<(), NtStatus>) -> Result<(), NtStatus> {
    let mut at = RtlHeapWalkEntry::default();
    loop {
        match Heap(h.wide()).walk(&Guest, &at) {
            Ok(Some(next)) => at = next,
            Ok(None) => return Ok(()),
            Err(BadEntry) => return Err(NtStatus::INVALID_PARAMETER),
        }
        f(&at)?;
    }
}

/// What the block at `e` takes, by Windows' count: with its 8 bytes of
/// overhead, in units of 16 bytes or 8 (native run 52106714478, D1417).
fn block_size(e: &RtlHeapWalkEntry) -> u64 {
    (wide(e.data_size) + 8).next_multiple_of(pick(16, 8) as u64)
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

/// The heap `h`, and with `list` its entries in the buffer.
fn heap(b: Buffer, h: HHeap, list: bool) -> Result<RtlHeapInformation, NtStatus> {
    /// What goes before each block.
    const OVERHEAD: u16 = 16;
    /// `HEAP_CLASS_1`: a heap `RtlCreateHeap` made for the program.
    const PRIVATE: u32 = 0x1000;
    let u = Heap(h.wide()).usage(&Guest).map_err(|BadEntry| NtStatus::INVALID_HANDLE)?;
    let (mut n, mut allocated) = (0u32, 0);
    walk(h, |e| {
        n += 1;
        allocated += if e.flags & RtlHeapWalkEntry::BUSY != 0 { block_size(e) } else { 0 };
        Ok(())
    })?;
    let mut at = 0;
    if list {
        at = room(b, u64::from(n) * size_of::<RtlHeapEntry>() as u64)?;
        let mut i = 0;
        walk(h, |e| {
            GuestPtr::<RtlHeapEntry>::new(at).add(i).write(heap_entry(e));
            i += 1;
            Ok(())
        })?;
    }
    Ok(RtlHeapInformation {
        base_address: h.raw(),
        flags: Heap(h.wide()).flags(&Guest) | if h == crate::heap::process_heap() { 0 } else { PRIVATE },
        entry_overhead: OVERHEAD,
        bytes_allocated: narrow(allocated),
        bytes_committed: narrow(u.committed),
        number_of_entries: n,
        entries: narrow(at),
        ..RtlHeapInformation::default()
    })
}

/// `NTSTATUS RtlQueryProcessHeapInformation(PRTL_DEBUG_INFORMATION Buffer)`: the
/// heaps, with their entries if the buffer's flags ask for them. minwine's heaps
/// have no tags.
#[unsafe(no_mangle)]
pub extern "system" fn RtlQueryProcessHeapInformation(buffer: Ptr) -> u32 {
    crate::ntbase::code(query_heaps(Buffer::new(wide(buffer))))
}

fn query_heaps(b: Buffer) -> Result<(), NtStatus> {
    let list = field!(b, RtlDebugInformation.flags).read() & flags::HEAP_ENTRIES != 0;
    let most = heaps().count();
    let at = room(b, (HEAPS_AT + most * size_of::<RtlHeapInformation>()) as u64)?;
    let first = GuestPtr::<RtlHeapInformation>::new(at + HEAPS_AT as u64);
    let mut n = 0;
    for held in held_heaps().take(most) {
        // Bad memory in the buffer lets the heap go.
        match ptr::keeping(held, |held| heap(b, held.heap, list)).1 {
            Ok(info) => first.add(n).write(info),
            // Overwritten by the program.
            Err(NtStatus::INVALID_HANDLE) => continue,
            Err(s) => return Err(s),
        }
        n += 1;
    }
    ptr::write_u32(at, n as u32);
    field!(b, RtlDebugInformation.heaps).write(narrow(at));
    field!(b, RtlDebugInformation.process_heap).write(crate::heap::process_heap().raw());
    Ok(())
}

// ------------------------------------------------------------ the rest

/// `NTSTATUS RtlQueryProcessLockInformation(PRTL_DEBUG_INFORMATION Buffer)`: the
/// critical sections with debug information, which minwine gives none, as Windows
/// gives it none but on request: a list of 0.
#[unsafe(no_mangle)]
pub extern "system" fn RtlQueryProcessLockInformation(buffer: Ptr) -> u32 {
    let b = Buffer::new(wide(buffer));
    crate::ntbase::code(room(b, 8).map(|at| field!(b, RtlDebugInformation.locks).write(narrow(at))))
}

/// `NTSTATUS RtlQueryProcessBackTraceInformation(PRTL_DEBUG_INFORMATION
/// Buffer)`: there is no database of back traces, which Windows keeps for a
/// program marked with gflags alone, so `BackTraces` stays NULL.
#[unsafe(no_mangle)]
pub extern "system" fn RtlQueryProcessBackTraceInformation(buffer: Ptr) -> u32 {
    field!(Buffer::new(wide(buffer)), RtlDebugInformation.back_traces).write(0);
    NtStatus::SUCCESS.0
}

/// Is `pid` this process? Another one is an error of its own if it is not
/// there.
fn own(pid: Ptr) -> Result<(), NtStatus> {
    if pid == field!(ptr::this_teb(), Teb.client_id).read().unique_process {
        return Ok(());
    }
    let mut id = ClientId { unique_process: pid, unique_thread: 0 };
    let mut oa = ObjectAttributes::new(0, 0);
    let mut h: Ptr = 0;
    let (out, oa, id) = (narrow(addr_of(&mut h)), narrow(addr_of(&mut oa)), narrow(addr_of(&mut id)));
    let s = stubs::NtOpenProcess(out, pr::QUERY_LIMITED_INFORMATION, oa, id);
    match NtStatus(s) {
        NtStatus::SUCCESS => {}
        // No process has the id (native run 52106714478, D1417).
        NtStatus::INVALID_PARAMETER => return Err(NtStatus::INVALID_CID),
        s => return Err(s),
    }
    stubs::NtClose(GuestPtr::<Ptr>::new(addr_of(&mut h)).read() as nt_types::SPtr);
    Err(NtStatus::NOT_SUPPORTED)
}

/// `NTSTATUS RtlQueryProcessDebugInformation(HANDLE UniqueProcessId, ULONG
/// Flags, PRTL_DEBUG_INFORMATION Buffer)`: the buffer has the answer of the last
/// query alone. What minwine has nothing of leaves nothing there, as an unknown
/// flag does: no code is verified, and there are no 32-bit modules beside those
/// of 64 bits.
#[unsafe(no_mangle)]
pub extern "system" fn RtlQueryProcessDebugInformation(pid: Ptr, asked: u32, buffer: Ptr) -> u32 {
    /// What would have an answer that minwine does not give.
    const MISSING: u32 = flags::HEAP_SEGMENTS | flags::CS_OWNER | flags::NONINVASIVE_CS_OWNER;
    let b = Buffer::new(wide(buffer));
    let query = || {
        own(pid)?;
        if asked & MISSING != 0 {
            return Err(NtStatus::NOT_SUPPORTED);
        }
        let of_the_view = b.read();
        b.write(RtlDebugInformation {
            view_base_client: of_the_view.view_base_client,
            target_process_id: pid,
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
        if asked & (flags::HEAP_SUMMARY | flags::HEAP_TAGS | flags::HEAP_ENTRIES) != 0 {
            query_heaps(b)?;
        }
        let status = |s: u32| if s == 0 { Ok(()) } else { Err(NtStatus(s)) };
        if asked & flags::LOCKS != 0 {
            status(RtlQueryProcessLockInformation(buffer))?;
        }
        if asked & flags::BACKTRACES != 0 {
            status(RtlQueryProcessBackTraceInformation(buffer))?;
        }
        Ok(())
    };
    crate::ntbase::code(query())
}

/// `NTSTATUS RtlSetProcessDebugInformation(HANDLE UniqueProcessId, ULONG Flags,
/// PRTL_DEBUG_INFORMATION Buffer)`: only the options of the verifier can be set
/// (inferred), which minwine has none of. The other flags change nothing, as in
/// native run 52106714478 (D1417).
#[unsafe(no_mangle)]
pub extern "system" fn RtlSetProcessDebugInformation(pid: Ptr, asked: u32, _buffer: Ptr) -> u32 {
    let verifier = asked & flags::VERIFIER_OPTIONS != 0;
    crate::ntbase::code(own(pid).and(if verifier { Err(NtStatus::NOT_SUPPORTED) } else { Ok(()) }))
}
