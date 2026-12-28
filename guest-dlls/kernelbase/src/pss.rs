//! Process snapshots (`processsnapshot.h`, D1326): what a process was at one
//! moment, to be asked about later.
//!
//! A snapshot is one range of memory of its own, never the process heap. Its
//! lists of regions, handles and threads grow up from the start, and the names
//! and contexts their entries point to grow down from the end; a pointer is an
//! offset until a walk hands it out. The memory itself is not cloned, so what a
//! program wants of it it reads from the process.

use guest_common::field;
use nt_types::abi::{
    ClientId, FileTime, KernelUserTimes, MemoryBasicInformation, ObjectBasicInformation, ProcessBasicInformation,
    ThreadBasicInformation, UnicodeString,
};
use nt_types::debug::snapshot::*;
use nt_types::sync::{process as pr, thread as th};
use nt_types::{NtStatus, Ptr, memory as mm, narrow, pick, wide, wide_s};

use pe_core::image::{IMAGE_DOS_SIGNATURE, IMAGE_NT_SIGNATURE, ImageHeaders, Reader};

use crate::answer::{BAD_LENGTH, N, NO_MORE_ITEMS, R, Win32, check, given, of_status};
use crate::except::Context;
use crate::handle::Handle;
use crate::imports::{HeapBlock, VirtualRegion};
use crate::nt::{self, CURRENT_PROCESS, CURRENT_THREAD, Param, imports as ntdll};
use crate::owned::Owned;
use crate::process::of_this_process;
use crate::ptr::{self, FnPtr, GuestPtr, GuestSlice, Pod};
use crate::text::touch_out;

/// `ERROR_NOT_FOUND`, `ERROR_MORE_DATA` and `ERROR_PARTIAL_COPY`.
const NOT_FOUND: Win32 = Win32(1168);
const MORE_DATA: Win32 = Win32(234);
const PARTIAL_COPY: Win32 = Win32(299);

const SNAPSHOT: u64 = u64::from_le_bytes(*b"MWPSSNAP");
const MARKER: u64 = u64::from_le_bytes(*b"MWPSWALK");
/// What a snapshot reserves, and what of it is committed at once.
const RESERVE: usize = pick(64 << 20, 8 << 20) as usize;
const STEP: usize = 0x1_0000;
/// Room for the longest name a `UNICODE_STRING` counts, and its head.
const NAME_ROOM: usize = 0x1_0010;
/// So many values in a row that are no handles end the search for them.
const GAP: u32 = 0x4000;
const HEAD: usize = size_of::<PssSnapshot>();
/// `CONTEXT_XSTATE` without its machine.
const XSTATE: u32 = 0x40;

fn code(r: R<()>) -> Win32 {
    r.err().unwrap_or(Win32::SUCCESS)
}

fn filetime(t: u64) -> [u32; 2] {
    [t as u32, (t >> 32) as u32]
}

fn now() -> [u32; 2] {
    let mut t = FileTime::default();
    crate::time::GetSystemTimeAsFileTime(GuestPtr::of(&mut t));
    [t.low_date_time, t.high_date_time]
}

// ------------------------------------------------------------ its memory

/// A snapshot being made; dropped before it is done, it goes.
struct Making {
    memory: VirtualRegion,
    /// Used up to `low` and from `high`, both offsets.
    low: usize,
    high: usize,
    /// Committed up to `below` and from `above`.
    below: usize,
    above: usize,
    /// Room for what a query answers with.
    scratch: VirtualRegion,
}

impl Making {
    fn new() -> R<Making> {
        let none = |_: NtStatus| Win32::NOT_ENOUGH_MEMORY;
        let memory = VirtualRegion::reserve(RESERVE as u64).map_err(none)?;
        let scratch = VirtualRegion::commit(NAME_ROOM as u64).map_err(none)?;
        let mut m = Making { memory, low: 0, high: RESERVE, below: 0, above: RESERVE, scratch };
        m.push(HEAD)?;
        Ok(m)
    }

    /// The place at an offset.
    fn at<T>(&self, offset: usize) -> GuestPtr<T> {
        GuestPtr::<u8>::new(self.memory.addr()).add(offset).cast()
    }

    fn head(&self) -> GuestPtr<PssSnapshot> {
        self.at(0)
    }

    fn scratch(&self) -> GuestPtr<u8> {
        GuestPtr::new(self.scratch.addr())
    }

    fn commit(&self, from: usize, to: usize) -> R<()> {
        self.memory.commit_at(from as u64, (to - from) as u64).map_err(|_| Win32::NOT_ENOUGH_MEMORY)
    }

    /// The offset of `bytes` more at the start, zero.
    fn push(&mut self, bytes: usize) -> R<usize> {
        let (at, end) = (self.low, self.low + bytes);
        if end > self.high {
            return Err(Win32::NOT_ENOUGH_MEMORY);
        }
        if end > self.below {
            let to = end.next_multiple_of(STEP);
            self.commit(self.below, to)?;
            self.below = to;
        }
        self.low = end;
        Ok(at)
    }

    /// The offset of `bytes` more at the end, zero and on 16 bytes.
    fn room(&mut self, bytes: usize) -> R<usize> {
        let at = self.high.checked_sub(bytes).map(|a| a & !15).filter(|&a| a >= self.low);
        let at = at.ok_or(Win32::NOT_ENOUGH_MEMORY)?;
        if at < self.above {
            let to = at / STEP * STEP;
            self.commit(to, self.above)?;
            self.above = to;
        }
        self.high = at;
        Ok(at)
    }

    /// One more entry of the list that is being made.
    fn entry<T>(&mut self, list: &mut PssList) -> R<GuestPtr<T>> {
        let at = self.push(size_of::<T>())?;
        list.count += 1;
        Ok(self.at(at))
    }

    fn list(&mut self) -> PssList {
        self.low = self.low.next_multiple_of(8);
        PssList { at: self.low as u32, count: 0 }
    }

    /// The `UNICODE_STRING` that a query left in [`Making::scratch`].
    fn answered(&self) -> GuestSlice<u16> {
        let name = self.scratch().cast::<UnicodeString>().read();
        GuestSlice::new(name.buffer.into(), usize::from(name.length) / 2)
    }

    /// The bytes and the offset of a copy of [`Making::answered`].
    fn name(&mut self) -> R<(u16, Ptr)> {
        let name = self.answered();
        if name.is_empty() {
            return Ok((0, 0));
        }
        let at = self.room(name.byte_len() + 2)?;
        ptr::copy(self.at::<u8>(at).addr(), name.ptr().addr(), name.byte_len() as u64);
        Ok((name.byte_len() as u16, at as Ptr))
    }

    fn done(self) -> GuestPtr<PssSnapshot> {
        let head = self.head();
        field!(head, PssSnapshot.size).write(RESERVE as u64);
        field!(head, PssSnapshot.low).write(self.low as u64);
        field!(head, PssSnapshot.high).write(self.high as u64);
        field!(head, PssSnapshot.magic).write(SNAPSHOT);
        GuestPtr::new(self.memory.into_raw())
    }
}

/// End the snapshot, whose handle is none any more; only one thread does.
fn release(s: GuestPtr<PssSnapshot>) -> R<()> {
    if !field!(s, PssSnapshot.magic).compare_exchange(SNAPSHOT, 0) {
        return Err(Win32::INVALID_HANDLE);
    }
    drop(VirtualRegion::from_raw(s.addr()));
    Ok(())
}

// ------------------------------------------------------------ the process

fn process_query<T: Pod + Default>(process: Handle, class: u32) -> R<T> {
    nt::process_information(process, class).map_err(of_status)
}

fn thread_query<T: Pod + Default>(thread: Handle, class: u32) -> R<T> {
    nt::thread_information(thread, class).map_err(of_status)
}

fn wow64(process: Handle) -> u32 {
    let peb = process_query::<usize>(process, mm::PROCESS_WOW64_INFORMATION);
    if peb.is_ok_and(|peb| peb != 0) { PROCESS_WOW64 } else { 0 }
}

fn times(t: &KernelUserTimes) -> [[u32; 2]; 4] {
    [t.create_time, t.exit_time, t.kernel_time, t.user_time].map(|t| filetime(t as u64))
}

/// The memory counts are 0 for another process, as are the sizes of the
/// address space, the page faults and the execute flags for all (D1326).
fn process_information(m: &Making, process: Handle) -> R<()> {
    let basic: ProcessBasicInformation = process_query(process, mm::PROCESS_BASIC_INFORMATION)?;
    let kernel = process_query(process, mm::PROCESS_TIMES)?;
    let at = field!(m.head(), PssSnapshot.process);
    let mut p = at.read();
    p.exit_status = basic.exit_status;
    p.peb_base_address = basic.peb_base_address;
    p.affinity_mask = basic.affinity_mask;
    p.base_priority = basic.base_priority;
    p.process_id = wide_s(basic.unique_process_id) as u32;
    p.parent_process_id = wide_s(basic.inherited_from_unique_process_id) as u32;
    p.flags = wow64(process);
    p.times = times(&kernel);
    p.priority_class = crate::create::GetPriorityClass(process);
    if let Ok(memory) = crate::psapi::memory_info(process) {
        p.peak_working_set_size = memory.peak_working_set_size;
        p.working_set_size = memory.working_set_size;
        p.pagefile_usage = memory.pagefile_usage;
        p.peak_pagefile_usage = memory.peak_pagefile_usage;
        p.private_usage = memory.private_usage;
    }
    let class = mm::PROCESS_IMAGE_FILE_NAME_WIN32;
    let asked = ntdll::NtQueryInformationProcess(process, class, m.scratch(), NAME_ROOM as u32, GuestPtr::null());
    if asked == NtStatus::SUCCESS {
        p.image_file_name[..MAX_PATH - 1].iter_mut().zip(m.answered().iter()).for_each(|(to, unit)| *to = unit);
    }
    at.write(p);
    Ok(())
}

// ------------------------------------------------------------ its memory's regions

/// The headers of an image in the process.
struct Remote(Handle);

impl Reader for Remote {
    type Error = NtStatus;

    fn read_u16(&self, at: u64) -> N<u16> {
        fetch(self.0, GuestPtr::new(at))
    }

    fn read_u32(&self, at: u64) -> N<u32> {
        fetch(self.0, GuestPtr::new(at))
    }
}

/// The `T` at `at` in the process.
fn fetch<T: Pod + Default>(process: Handle, at: GuestPtr<T>) -> N<T> {
    let mut v = T::default();
    let to = GuestPtr::of(&mut v).cast();
    match ntdll::NtReadVirtualMemory(process, at.cast(), to, size_of::<T>(), GuestPtr::null()) {
        NtStatus::SUCCESS => Ok(v),
        status => Err(status),
    }
}

/// The time stamp, the size and the checksum of the image at `base`.
fn image(process: Handle, base: GuestPtr<u8>) -> N<Option<[u32; 3]>> {
    let base = base.addr();
    let r = Remote(process);
    if ImageHeaders::dos_magic(&r, base)? != IMAGE_DOS_SIGNATURE {
        return Ok(None);
    }
    let h = ImageHeaders::new(&r, base + u64::from(ImageHeaders::e_lfanew(&r, base)?));
    if h.signature()? != IMAGE_NT_SIGNATURE {
        return Ok(None);
    }
    Ok(Some([h.time_date_stamp()?, h.size_of_image()?, h.check_sum()?]))
}

/// What an entry says of the file its allocation is mapped from.
fn section(m: &mut Making, process: Handle, e: &mut PssVaSpaceEntry) -> R<()> {
    let base = GuestPtr::new(wide(e.allocation_base));
    if e.type_ == mm::MEM_IMAGE
        && let Ok(Some(of)) = image(process, base)
    {
        [e.time_date_stamp, e.size_of_image, e.check_sum] = of;
        e.image_base = e.allocation_base;
    }
    let class = mm::MEMORY_MAPPED_FILENAME_INFORMATION;
    let asked = ntdll::NtQueryVirtualMemory(process, base, class, m.scratch(), NAME_ROOM, GuestPtr::null());
    if asked == NtStatus::SUCCESS {
        (e.mapped_file_name_length, e.mapped_file_name) = m.name()?;
    }
    Ok(())
}

/// Every region, the free ones too (inferred).
fn regions(m: &mut Making, process: Handle, sections: bool) -> R<PssList> {
    let mut list = m.list();
    // The regions of one allocation are of one file.
    let mut last = PssVaSpaceEntry::default();
    let mut at = 0u64;
    loop {
        let mut mbi = MemoryBasicInformation::default();
        let (to, size) = (GuestPtr::of(&mut mbi).cast(), size_of::<MemoryBasicInformation>());
        match ntdll::NtQueryVirtualMemory(process, GuestPtr::new(at), 0, to, size, GuestPtr::null()) {
            NtStatus::SUCCESS if mbi.region_size != 0 => {}
            // The call has no answer for a process this one does not debug.
            NtStatus::INVALID_HANDLE if at == 0 => return Err(Win32::NOT_SUPPORTED),
            status if at == 0 => check(status)?,
            // Past the end.
            _ => return Ok(list),
        }
        let mut e = PssVaSpaceEntry {
            base_address: mbi.base_address,
            allocation_base: mbi.allocation_base,
            allocation_protect: mbi.allocation_protect,
            region_size: mbi.region_size,
            state: mbi.state,
            protect: mbi.protect,
            type_: mbi.type_,
            ..Default::default()
        };
        if sections && matches!(e.type_, mm::MEM_IMAGE | mm::MEM_MAPPED) {
            if last.allocation_base != e.allocation_base || last.type_ != e.type_ {
                last = e;
                section(m, process, &mut last)?;
            }
            e.time_date_stamp = last.time_date_stamp;
            e.size_of_image = last.size_of_image;
            e.image_base = last.image_base;
            e.check_sum = last.check_sum;
            e.mapped_file_name_length = last.mapped_file_name_length;
            e.mapped_file_name = last.mapped_file_name;
        }
        m.entry::<PssVaSpaceEntry>(&mut list)?.write(e);
        match mbi.base_address.checked_add(mbi.region_size) {
            Some(next) if wide(next) > at => at = wide(next),
            _ => return Ok(list),
        }
    }
}

// ------------------------------------------------------------ its handles

/// `PSS_OBJECT_TYPE` of an object type's name.
fn object_type(name: GuestSlice<u16>) -> u32 {
    const NAMES: [&str; 6] = ["Process", "Thread", "Mutant", "Event", "Section", "Semaphore"];
    NAMES.iter().position(|n| n.encode_utf16().eq(name.iter())).map_or(0, |i| i as u32 + 1)
}

/// What only objects of the handle's type have. The handle may not have the
/// right to ask.
fn specific(e: &PssHandleEntry, out: GuestPtr<u8>) -> R<()> {
    let h = Handle::from_wide(wide(e.handle));
    match e.object_type {
        1 => {
            let b: ProcessBasicInformation = process_query(h, mm::PROCESS_BASIC_INFORMATION)?;
            out.cast().write(PssProcessObject {
                exit_status: b.exit_status,
                peb_base_address: b.peb_base_address,
                affinity_mask: b.affinity_mask,
                base_priority: b.base_priority,
                process_id: wide_s(b.unique_process_id) as u32,
                parent_process_id: wide_s(b.inherited_from_unique_process_id) as u32,
                flags: wow64(h),
                ..Default::default()
            });
        }
        2 => {
            let b: ThreadBasicInformation = thread_query(h, th::BASIC_INFORMATION)?;
            out.cast().write(PssThreadObject {
                exit_status: b.exit_status,
                teb_base_address: b.teb_base_address,
                process_id: wide_s(b.client_id.unique_process) as u32,
                thread_id: wide_s(b.client_id.unique_thread) as u32,
                affinity_mask: b.affinity_mask,
                priority: b.priority,
                base_priority: b.base_priority,
                // With a right more than the rest needs.
                win32_start_address: thread_query(h, th::QUERY_SET_WIN32_START_ADDRESS).unwrap_or(0),
                ..Default::default()
            });
        }
        3 => {
            // The count, "the caller owns it" and "abandoned".
            let [count, state] = object_query::<[u32; 2]>(|to, size| ntdll::NtQueryMutant(h, 0, to, size, NONE))?;
            let owner: ClientId = object_query(|to, size| ntdll::NtQueryMutant(h, 1, to, size, NONE))?;
            let [process, thread] = [owner.unique_process, owner.unique_thread].map(|id| wide_s(id) as u32);
            out.cast().write([count, u32::from(state >> 8 & 0xFF != 0), process, thread]);
        }
        4 => {
            let [kind, set] = object_query::<[u32; 2]>(|to, size| ntdll::NtQueryEvent(h, 0, to, size, NONE))?;
            out.cast().write([u32::from(kind == 0), set]);
        }
        5 => {
            let b: SectionBasic =
                object_query(|to, size| ntdll::NtQuerySection(h, 0, to, size as usize, GuestPtr::null()))?;
            out.cast().write(PssSectionObject {
                base_address: b.base,
                allocation_attributes: b.attributes,
                maximum_size: b.size,
                ..Default::default()
            });
        }
        6 => {
            let b = object_query::<[u32; 2]>(|to, size| ntdll::NtQuerySemaphore(h, 0, to, size, NONE))?;
            out.cast().write(b);
        }
        _ => return Err(Win32::NOT_SUPPORTED),
    }
    Ok(())
}

const NONE: GuestPtr<u32> = GuestPtr::null();

/// `SECTION_BASIC_INFORMATION`.
#[derive(Clone, Copy, Debug, Default)]
#[repr(C)]
pub struct SectionBasic {
    base: Ptr,
    attributes: u32,
    _pad: [u32; pick(1, 0) as usize],
    size: i64,
}

/// The `T` that `ask` answers with (a place and its length).
fn object_query<T: Pod + Default>(ask: impl FnOnce(GuestPtr<u8>, u32) -> NtStatus) -> R<T> {
    let mut v = T::default();
    check(ask(GuestPtr::of(&mut v).cast(), size_of::<T>() as u32))?;
    Ok(v)
}

/// The handles of this process: each value is tried until as many are found as
/// there are. An entry's flags say which parts of it could be had.
fn handles(m: &mut Making, flags: u32) -> R<PssList> {
    const NAME: u32 = 1;
    const TYPE: u32 = 2;
    let ask =
        |h, class, m: &Making| ntdll::NtQueryObject(h, class, m.scratch(), NAME_ROOM as u32, NONE) == NtStatus::SUCCESS;
    let mut list = m.list();
    let open: u32 = process_query(CURRENT_PROCESS, mm::PROCESS_HANDLE_COUNT)?;
    let mut missed = 0;
    for h in (4..).step_by(4).map(Handle::from_wide) {
        if list.count >= open || missed >= GAP {
            break;
        }
        let basic = object_query::<ObjectBasicInformation>(|to, size| ntdll::NtQueryObject(h, 0, to, size, NONE));
        let Ok(basic) = basic else {
            missed += 1;
            continue;
        };
        missed = 0;
        let at = m.entry::<PssHandleEntry>(&mut list)?;
        let mut e = at.read();
        e.handle = narrow(h.wide());
        e.capture_time = now();
        if ask(h, TYPE, m) {
            e.object_type = object_type(m.answered());
            (e.type_name_length, e.type_name) = m.name()?;
            e.flags |= have::TYPE;
        }
        if flags & capture::HANDLE_NAME != 0 && ask(h, NAME, m) {
            (e.object_name_length, e.object_name) = m.name()?;
            e.flags |= have::NAME;
        }
        if flags & capture::HANDLE_BASIC != 0 {
            e.attributes = basic.attributes;
            e.granted_access = basic.granted_access;
            e.handle_count = basic.handle_count;
            e.pointer_count = basic.pointer_count;
            e.paged_pool_charge = basic.paged_pool_charge;
            e.non_paged_pool_charge = basic.non_paged_pool_charge;
            e.creation_time = filetime(basic.creation_time as u64);
            e.flags |= have::BASIC;
        }
        at.write(e);
        let own = field!(at, PssHandleEntry.specific).cast();
        if flags & capture::HANDLE_TYPE_SPECIFIC != 0 && specific(&e, own).is_ok() {
            field!(at, PssHandleEntry.flags).write(e.flags | have::TYPE_SPECIFIC);
        }
    }
    Ok(list)
}

// ------------------------------------------------------------ its threads

/// A thread that does not run while this is there.
struct Stopped {
    thread: Handle,
    /// How often it was suspended before.
    before: u32,
}

impl Stopped {
    fn stop(thread: Handle) -> R<Stopped> {
        let mut before = 0;
        check(ntdll::NtSuspendThread(thread, GuestPtr::of(&mut before)))?;
        Ok(Stopped { thread, before })
    }
}

impl Drop for Stopped {
    fn drop(&mut self) {
        ntdll::NtResumeThread(self.thread, GuestPtr::null());
    }
}

/// The offset of the thread's context, and how often it was suspended. Another
/// thread is stopped for it.
fn context(m: &mut Making, thread: Handle, own: bool, flags: u32) -> R<(usize, u32)> {
    let at = m.room(size_of::<Context>())?;
    let c = m.at::<Context>(at);
    field!(c, Context.context_flags).write(flags);
    let stopped = if own { None } else { Some(Stopped::stop(thread)?) };
    check(ntdll::NtGetContextThread(thread, c))?;
    Ok((at, stopped.map_or(0, |stopped| stopped.before)))
}

/// The entry of `thread`. No system call's number is known: 0.
fn thread_entry(m: &mut Making, list: &mut PssList, thread: Handle, flags: Option<u32>) -> R<()> {
    let basic: ThreadBasicInformation = thread_query(thread, th::BASIC_INFORMATION)?;
    let id = wide_s(basic.client_id.unique_thread) as u32;
    let mut e = PssThreadEntry {
        exit_status: basic.exit_status,
        teb_base_address: basic.teb_base_address,
        process_id: wide_s(basic.client_id.unique_process) as u32,
        thread_id: id,
        affinity_mask: basic.affinity_mask,
        priority: basic.priority,
        base_priority: basic.base_priority,
        capture_time: now(),
        ..Default::default()
    };
    // A thread may end meanwhile: what is left out then stays 0.
    if let Ok(kernel) = thread_query(thread, th::TIMES) {
        e.times = times(&kernel);
    }
    e.win32_start_address = thread_query(thread, th::QUERY_SET_WIN32_START_ADDRESS).unwrap_or(0);
    let mut suspended: u32 = thread_query(thread, th::SUSPEND_COUNT).unwrap_or(0);
    let running = || thread_query::<u32>(thread, th::IS_TERMINATED).is_ok_and(|ended| ended == 0);
    if let Some(flags) = flags
        && running()
    {
        match context(m, thread, id == crate::process::GetCurrentThreadId(), flags) {
            Ok((at, count)) => {
                (e.context_record, suspended) = (at as Ptr, count);
                e.size_of_context_record = size_of::<Context>() as u16;
            }
            Err(e) if running() => return Err(e),
            Err(_) => {}
        }
    }
    if !running() {
        e.flags = THREAD_TERMINATED;
    }
    e.suspend_count = suspended as u16;
    m.entry::<PssThreadEntry>(list)?.write(e);
    Ok(())
}

fn threads(m: &mut Making, process: Handle, flags: Option<u32>) -> R<PssList> {
    let mut list = m.list();
    let mut last: Option<Owned> = None;
    loop {
        let (after, mut next) = (last.as_ref().map_or(Handle::NULL, Owned::handle), Handle::NULL);
        match ntdll::NtGetNextThread(process, after, th::ALL_ACCESS, 0, 0, GuestPtr::of(&mut next)) {
            NtStatus::NO_MORE_ENTRIES => return Ok(list),
            status => check(status)?,
        }
        thread_entry(m, &mut list, last.insert(Owned::new(next)).handle(), flags)?;
    }
}

// ------------------------------------------------------------ the snapshot

/// The cycles of this thread and the time in microseconds.
fn clock() -> PssCost {
    let mut c = PssCost::default();
    crate::cycles::QueryThreadCycleTime(CURRENT_THREAD, GuestPtr::of(&mut c.cycles));
    let (mut counter, mut frequency) = (0, 0);
    ntdll::NtQueryPerformanceCounter(GuestPtr::of(&mut counter), GuestPtr::of(&mut frequency));
    c.period = (u128::from(counter) * 1_000_000 / u128::from(frequency.max(1))) as u64;
    c
}

/// Run `f` and put what it took in `cost`.
fn measured<T>(cost: &mut PssCost, f: impl FnOnce() -> R<T>) -> R<T> {
    let from = clock();
    let r = f()?;
    let to = clock();
    *cost = PssCost { cycles: to.cycles.saturating_sub(from.cycles), period: to.period.saturating_sub(from.period) };
    Ok(r)
}

/// The clone and the extended registers of a context, which minwine cannot
/// capture, are `ERROR_NOT_SUPPORTED`. A flag without the one it adds to says
/// nothing, and there is never a handle trace or a processor trace of a process
/// to capture. Of the others Windows refuses 0x8000 to 0x04000000 (native run
/// 52106714478, D1417; that the last goes with `BREAKAWAY` is inferred).
fn allowed(flags: u32, context_flags: u32) -> R<()> {
    use capture::*;
    const REFUSED: u32 = BREAKAWAY_OPTIONAL - 0x8000;
    if flags & REFUSED != 0 || flags & (BREAKAWAY_OPTIONAL | BREAKAWAY) == BREAKAWAY_OPTIONAL {
        return Err(Win32::INVALID_PARAMETER);
    }
    let contexts = flags & (THREADS | THREAD_CONTEXT) == THREADS | THREAD_CONTEXT;
    if flags & VA_CLONE != 0 || contexts && context_flags & XSTATE != 0 {
        return Err(Win32::NOT_SUPPORTED);
    }
    Ok(())
}

fn snapshot(process: Handle, flags: u32, context_flags: u32) -> R<GuestPtr<PssSnapshot>> {
    allowed(flags, context_flags)?;
    // The handles of another process cannot be listed here.
    if flags & capture::HANDLES != 0 {
        of_this_process(process)?;
    }
    let mut m = Making::new()?;
    let head = m.head();
    let mut costs = PssPerformanceCounters::default();
    let PssPerformanceCounters { total, va_space, handles: handle_cost, threads: thread_cost, .. } = &mut costs;
    measured(total, || {
        process_information(&m, process)?;
        if flags & capture::VA_SPACE != 0 {
            let sections = flags & capture::VA_SPACE_SECTIONS != 0;
            let list = measured(va_space, || regions(&mut m, process, sections))?;
            field!(head, PssSnapshot.regions).write(list);
        }
        if flags & capture::HANDLES != 0 {
            let list = measured(handle_cost, || handles(&mut m, flags))?;
            field!(head, PssSnapshot.handles).write(list);
        }
        if flags & capture::THREADS != 0 {
            let contexts = (flags & capture::THREAD_CONTEXT != 0).then_some(context_flags);
            let list = measured(thread_cost, || threads(&mut m, process, contexts))?;
            field!(head, PssSnapshot.threads).write(list);
            let length = contexts.map_or(0, |_| size_of::<Context>() as u32);
            field!(head, PssSnapshot.context_length).write(length);
        }
        Ok(())
    })?;
    field!(head, PssSnapshot.flags).write(flags);
    field!(head, PssSnapshot.costs).write(costs);
    Ok(m.done())
}

/// `DWORD PssCaptureSnapshot(HANDLE ProcessHandle, PSS_CAPTURE_FLAGS
/// CaptureFlags, DWORD ThreadContextFlags, HPSS *SnapshotHandle)`: of this
/// process, or one it debugs without the handles (D1326). The threads are read
/// one after the other, not all at one moment. No place for the handle is an
/// access violation (native run 52106714478, D1417), before anything is captured.
#[unsafe(no_mangle)]
pub extern "system" fn PssCaptureSnapshot(
    process: Handle,
    flags: u32,
    context_flags: u32,
    out: GuestPtr<GuestPtr<PssSnapshot>>,
) -> Win32 {
    // Also for NULL (run B30): a snapshot that has no place would be lost.
    out.probe_write();
    code(snapshot(process, flags, context_flags).map(|s| out.write(s)))
}

/// The snapshot of a handle.
fn taken(at: GuestPtr<PssSnapshot>) -> R<GuestPtr<PssSnapshot>> {
    let is = !at.is_null() && fetch(CURRENT_PROCESS, field!(at, PssSnapshot.magic)) == Ok(SNAPSHOT);
    if is { Ok(at) } else { Err(Win32::INVALID_HANDLE) }
}

/// The handle to a process that holds snapshots has the rights Learn asks for.
fn holder(process: Handle, need: u32) -> R<()> {
    of_this_process(process)?;
    if crate::psapi::granted(process) & need == need { Ok(()) } else { Err(Win32::ACCESS_DENIED) }
}

/// `DWORD PssFreeSnapshot(HANDLE ProcessHandle, HPSS SnapshotHandle)`: another
/// process holds none, which is `ERROR_PARTIAL_COPY` (native run 52106714478,
/// D1417).
#[unsafe(no_mangle)]
pub extern "system" fn PssFreeSnapshot(process: Handle, handle: GuestPtr<PssSnapshot>) -> Win32 {
    let here = holder(process, pr::VM_READ | pr::VM_OPERATION | pr::DUP_HANDLE);
    let here = here.map_err(|e| if e == Win32::NOT_SUPPORTED { PARTIAL_COPY } else { e });
    code(here.and_then(|()| release(taken(handle)?)))
}

/// `DWORD PssDuplicateSnapshot(HANDLE SourceProcessHandle, HPSS SnapshotHandle,
/// HANDLE TargetProcessHandle, HPSS *TargetSnapshotHandle, PSS_DUPLICATE_FLAGS
/// Flags)`: both processes must be this one.
#[unsafe(no_mangle)]
pub extern "system" fn PssDuplicateSnapshot(
    source: Handle,
    handle: GuestPtr<PssSnapshot>,
    target: Handle,
    out: GuestPtr<GuestPtr<PssSnapshot>>,
    flags: u32,
) -> Win32 {
    const CLOSE_SOURCE: u32 = 1;
    let copy = || {
        let out = given(out)?;
        if flags & !CLOSE_SOURCE != 0 {
            return Err(Win32::INVALID_PARAMETER);
        }
        holder(source, pr::VM_READ | pr::DUP_HANDLE)?;
        holder(target, pr::VM_OPERATION | pr::VM_WRITE | pr::DUP_HANDLE)?;
        let from = taken(handle)?;
        touch_out(out);
        let s = from.read();
        let (low, high, size) = (s.low as usize, s.high as usize, s.size as usize);
        let mut new = Making::new()?;
        let ends = (low.next_multiple_of(STEP), high / STEP * STEP);
        new.commit(0, ends.0)?;
        if ends.1 < size {
            new.commit(ends.1, size)?;
        }
        ptr::copy(new.head().addr(), from.addr(), s.low);
        ptr::copy(new.at::<u8>(high).addr(), from.addr() + s.high, s.size - s.high);
        (new.low, new.high) = (low, high);
        out.write(new.done());
        if flags & CLOSE_SOURCE != 0 {
            release(from)?;
        }
        Ok(())
    };
    code(copy())
}

// ------------------------------------------------------------ its questions

/// `PSS_QUERY_INFORMATION_CLASS`.
mod query {
    pub const PROCESS: u32 = 0;
    pub const VA_SPACE: u32 = 3;
    pub const HANDLES: u32 = 4;
    pub const THREADS: u32 = 5;
    pub const PERFORMANCE: u32 = 7;
}

fn put<T: Pod>(out: GuestPtr<u8>, length: u32, value: T) -> R<()> {
    if length as usize != size_of::<T>() {
        return Err(BAD_LENGTH);
    }
    given(out)?.cast().write(value);
    Ok(())
}

/// `DWORD PssQuerySnapshot(HPSS SnapshotHandle, PSS_QUERY_INFORMATION_CLASS
/// InformationClass, void *Buffer, DWORD BufferLength)`: what was not captured
/// is `ERROR_NOT_FOUND`.
#[unsafe(no_mangle)]
pub extern "system" fn PssQuerySnapshot(
    handle: GuestPtr<PssSnapshot>,
    class: u32,
    out: GuestPtr<u8>,
    length: u32,
) -> Win32 {
    let answer = || {
        let s = taken(handle)?.read();
        let has = |flag: u32| if s.flags & flag != 0 { Ok(()) } else { Err(NOT_FOUND) };
        match class {
            query::PROCESS => put(out, length, s.process),
            query::VA_SPACE => has(capture::VA_SPACE).and_then(|()| put(out, length, s.regions.count)),
            query::HANDLES => has(capture::HANDLES).and_then(|()| put(out, length, s.handles.count)),
            query::THREADS => {
                has(capture::THREADS).and_then(|()| put(out, length, [s.threads.count, s.context_length]))
            }
            query::PERFORMANCE => has(capture::MEASURE_PERFORMANCE).and_then(|()| put(out, length, s.costs)),
            // The clone, the auxiliary pages and the handle trace.
            1 | 2 | 6 => Err(NOT_FOUND),
            _ => Err(Win32::INVALID_PARAMETER),
        }
    };
    code(answer())
}

// ------------------------------------------------------------ the walks

type Marker = GuestPtr<PssWalkMarker>;

fn marker(at: Marker) -> R<Marker> {
    let is = !at.is_null() && fetch(CURRENT_PROCESS, field!(at, PssWalkMarker.magic)) == Ok(MARKER);
    if is { Ok(at) } else { Err(Win32::INVALID_HANDLE) }
}

/// `PSS_ALLOCATOR.AllocRoutine`, with a size, and `FreeRoutine`.
type AllocRoutine = extern "system" fn(Param, u32) -> GuestPtr<u8>;
type FreeRoutine = extern "system" fn(Param, GuestPtr<u8>);

/// Memory of the program's allocator, or of the process heap.
fn new_block(w: &PssWalkMarker, size: usize) -> R<GuestPtr<u8>> {
    let block = match FnPtr::<AllocRoutine>::new(w.alloc_routine).get() {
        None => HeapBlock::new(size as u64).map_or(GuestPtr::null(), |block| GuestPtr::new(block.into_raw())),
        Some(allocate) => allocate.call((Param::new(narrow(w.context)), size as u32)),
    };
    if block.is_null() { Err(Win32::NOT_ENOUGH_MEMORY) } else { Ok(block) }
}

fn free_block(w: &PssWalkMarker, at: GuestPtr<u8>) {
    match FnPtr::<FreeRoutine>::new(w.free_routine).get() {
        None => drop(HeapBlock::from_raw(at.addr())),
        Some(free) => free.call((Param::new(narrow(w.context)), at)),
    }
}

/// `DWORD PssWalkMarkerCreate(PSS_ALLOCATOR const *Allocator, HPSSWALK
/// *WalkMarkerHandle)`
#[unsafe(no_mangle)]
pub extern "system" fn PssWalkMarkerCreate(allocator: GuestPtr<PssAllocator>, out: GuestPtr<Marker>) -> Win32 {
    let create = || {
        let out = given(out)?;
        let a = if allocator.is_null() { PssAllocator::default() } else { allocator.read() };
        if !allocator.is_null() && (a.alloc_routine == 0 || a.free_routine == 0) {
            return Err(Win32::INVALID_PARAMETER);
        }
        touch_out(out);
        let w = PssWalkMarker {
            magic: MARKER,
            position: 0,
            blocks: 0,
            context: wide(a.context),
            alloc_routine: wide(a.alloc_routine),
            free_routine: wide(a.free_routine),
        };
        let at = new_block(&w, size_of::<PssWalkMarker>())?.cast();
        at.write(w);
        out.write(at);
        Ok(())
    };
    code(create())
}

/// `DWORD PssWalkMarkerFree(HPSSWALK WalkMarkerHandle)`: and all its walks'
/// entries point to.
#[unsafe(no_mangle)]
pub extern "system" fn PssWalkMarkerFree(handle: Marker) -> Win32 {
    code(marker(handle).and_then(|at| {
        let w = at.read();
        if !field!(at, PssWalkMarker.magic).compare_exchange(MARKER, 0) {
            return Err(Win32::INVALID_HANDLE);
        }
        let mut block = GuestPtr::<GuestPtr<u64>>::new(w.blocks);
        while !block.is_null() {
            let next = block.read();
            free_block(&w, block.cast());
            block = next.cast();
        }
        free_block(&w, at.cast());
        Ok(())
    }))
}

/// `DWORD PssWalkMarkerGetPosition(HPSSWALK WalkMarkerHandle, ULONG_PTR
/// *Position)`: the number of the next entry.
#[unsafe(no_mangle)]
pub extern "system" fn PssWalkMarkerGetPosition(handle: Marker, out: GuestPtr<usize>) -> Win32 {
    code(marker(handle).and_then(|w| {
        given(out)?.write(field!(w, PssWalkMarker.position).read() as usize);
        Ok(())
    }))
}

/// `DWORD PssWalkMarkerSetPosition(HPSSWALK WalkMarkerHandle, ULONG_PTR
/// Position)`
#[unsafe(no_mangle)]
pub extern "system" fn PssWalkMarkerSetPosition(handle: Marker, position: usize) -> Win32 {
    code(marker(handle).map(|w| field!(w, PssWalkMarker.position).write(position as u64)))
}

/// `DWORD PssWalkMarkerSeekToBeginning(HPSSWALK WalkMarkerHandle)`
#[unsafe(no_mangle)]
pub extern "system" fn PssWalkMarkerSeekToBeginning(handle: Marker) -> Win32 {
    PssWalkMarkerSetPosition(handle, 0)
}

/// `PSS_WALK_INFORMATION_CLASS`.
mod walk {
    pub const AUXILIARY_PAGES: u32 = 0;
    pub const VA_SPACE: u32 = 1;
    pub const HANDLES: u32 = 2;
    pub const THREADS: u32 = 3;
}

/// A copy of `bytes` of the snapshot at the offset, which lives as long as the
/// marker.
fn kept(w: Marker, s: GuestPtr<PssSnapshot>, offset: Ptr, bytes: usize) -> R<Ptr> {
    if offset == 0 {
        return Ok(0);
    }
    // The next block's address before it, and a context on 16 bytes.
    let block = new_block(&w.read(), bytes + 32)?;
    let blocks = field!(w, PssWalkMarker.blocks);
    block.cast::<u64>().write(blocks.read());
    blocks.write(block.addr());
    let at = (block.addr() + 8).next_multiple_of(16);
    ptr::copy(at, s.addr() + wide(offset), bytes as u64);
    Ok(narrow(at))
}

/// `DWORD PssWalkSnapshot(HPSS SnapshotHandle, PSS_WALK_INFORMATION_CLASS
/// InformationClass, HPSSWALK WalkMarkerHandle, void *Buffer, DWORD
/// BufferLength)`: the entry at the marker, which moves on. With no buffer,
/// `ERROR_MORE_DATA` says that there is one.
#[unsafe(no_mangle)]
pub extern "system" fn PssWalkSnapshot(
    handle: GuestPtr<PssSnapshot>,
    class: u32,
    walk_marker: Marker,
    out: GuestPtr<u8>,
    length: u32,
) -> Win32 {
    let step = || {
        let at = taken(handle)?;
        let s = at.read();
        let (flag, list, size) = match class {
            walk::VA_SPACE => (capture::VA_SPACE, s.regions, size_of::<PssVaSpaceEntry>()),
            walk::HANDLES => (capture::HANDLES, s.handles, size_of::<PssHandleEntry>()),
            walk::THREADS => (capture::THREADS, s.threads, size_of::<PssThreadEntry>()),
            walk::AUXILIARY_PAGES => (0, PssList::default(), 0),
            _ => return Err(Win32::INVALID_PARAMETER),
        };
        let w = marker(walk_marker)?;
        if s.flags & flag == 0 {
            return Err(NOT_FOUND);
        }
        let position = field!(w, PssWalkMarker.position);
        let i = position.read();
        if i >= u64::from(list.count) {
            return Err(NO_MORE_ITEMS);
        }
        if out.is_null() {
            return Err(MORE_DATA);
        }
        if length as usize != size {
            return Err(BAD_LENGTH);
        }
        // Before anything is kept for it.
        touch_out(out);
        let first = at.cast::<u8>().add(list.at as usize);
        // A name has its NUL after the length it says.
        let text = |bytes: u16| usize::from(bytes) + 2;
        match class {
            walk::VA_SPACE => {
                let mut e = first.cast::<PssVaSpaceEntry>().add(i as usize).read();
                e.mapped_file_name = kept(w, at, e.mapped_file_name, text(e.mapped_file_name_length))?;
                out.cast().write(e);
            }
            walk::HANDLES => {
                let mut e = first.cast::<PssHandleEntry>().add(i as usize).read();
                e.type_name = kept(w, at, e.type_name, text(e.type_name_length))?;
                e.object_name = kept(w, at, e.object_name, text(e.object_name_length))?;
                out.cast().write(e);
            }
            _ => {
                let mut e = first.cast::<PssThreadEntry>().add(i as usize).read();
                e.context_record = kept(w, at, e.context_record, e.size_of_context_record.into())?;
                out.cast().write(e);
            }
        }
        position.write(i + 1);
        Ok(())
    };
    code(step())
}
