//! Process snapshots (`processsnapshot.h`, D1326): what a process was at one
//! moment, to be asked about later.
//!
//! A snapshot is one range of memory of its own, never the process heap. Its
//! lists of regions, handles and threads grow up from the start, and the names
//! and contexts their entries point to grow down from the end; a pointer is an
//! offset until a walk hands it out. The memory itself is not cloned, so what a
//! program wants of it it reads from the process.

use guest_common::field;
use guest_common::ptr::{self, GuestPtr, addr_of};
#[cfg(not(target_arch = "x86"))]
use nt_types::abi::Context;
#[cfg(target_arch = "x86")]
use nt_types::abi::Context32 as Context;
use nt_types::abi::{
    ClientId, KernelUserTimes, MemoryBasicInformation, ObjectBasicInformation, ProcessBasicInformation,
    ProcessMemoryCountersEx, ThreadBasicInformation, UnicodeString,
};
use nt_types::debug::snapshot::*;
use nt_types::sync::{process as pr, thread as th};
use nt_types::{NtStatus, Ptr, SPtr, memory as mm, narrow, pick, wide, wide_s};

use pe_core::image::{IMAGE_DOS_SIGNATURE, IMAGE_NT_SIGNATURE, ImageHeaders, Reader};

use crate::base::{CURRENT_PROCESS, close, err};
use crate::imports::{self, HeapBlock, VirtualRegion};

const NOT_FOUND: u32 = 1168;
const BAD_LENGTH: u32 = 24;
const NO_MORE_ITEMS: u32 = 259;

const SNAPSHOT: u64 = u64::from_le_bytes(*b"MWPSSNAP");
const MARKER: u64 = u64::from_le_bytes(*b"MWPSWALK");
/// What a snapshot reserves, and what of it is committed at once.
const RESERVE: u64 = pick(64 << 20, 8 << 20) as u64;
const STEP: u64 = 0x1_0000;
/// Room for the longest name a `UNICODE_STRING` counts, and its head.
const NAME_ROOM: u64 = 0x1_0010;
/// So many values in a row that are no handles end the search for them.
const GAP: u32 = 0x4000;
const HEAD: u64 = size_of::<PssSnapshot>() as u64;
/// `CONTEXT_XSTATE` without its machine.
const XSTATE: u32 = 0x40;

/// The Win32 error of a status.
fn nt(status: u32) -> Result<(), u32> {
    if status == 0 { Ok(()) } else { Err(imports::RtlNtStatusToDosError(status)) }
}

fn code(r: Result<(), u32>) -> u32 {
    r.err().unwrap_or(err::SUCCESS)
}

fn filetime(t: u64) -> [u32; 2] {
    [t as u32, (t >> 32) as u32]
}

fn now() -> [u32; 2] {
    let mut t = 0u64;
    crate::time::GetSystemTimeAsFileTime(narrow(addr_of(&mut t)));
    filetime(t)
}

// ------------------------------------------------------------ its memory

/// A snapshot being made; dropped before it is done, it goes.
struct Making {
    memory: VirtualRegion,
    low: u64,
    high: u64,
    /// Committed up to `below` and from `above`.
    below: u64,
    above: u64,
    /// Room for what a query answers with.
    scratch: VirtualRegion,
}

impl Making {
    fn new() -> Result<Making, u32> {
        let none = |_: NtStatus| err::NOT_ENOUGH_MEMORY;
        let memory = VirtualRegion::reserve(RESERVE).map_err(none)?;
        let scratch = VirtualRegion::commit(NAME_ROOM).map_err(none)?;
        let mut m = Making { memory, low: 0, high: RESERVE, below: 0, above: RESERVE, scratch };
        m.push(HEAD)?;
        Ok(m)
    }

    fn base(&self) -> u64 {
        self.memory.addr()
    }

    fn head(&self) -> GuestPtr<PssSnapshot> {
        GuestPtr::new(self.base())
    }

    fn commit(&self, from: u64, to: u64) -> Result<(), u32> {
        self.memory.commit_at(from, to - from).map_err(|_| err::NOT_ENOUGH_MEMORY)
    }

    /// The offset of `bytes` more at the start, zero.
    fn push(&mut self, bytes: u64) -> Result<u64, u32> {
        let (at, end) = (self.low, self.low + bytes);
        if end > self.high {
            return Err(err::NOT_ENOUGH_MEMORY);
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
    fn room(&mut self, bytes: u64) -> Result<u64, u32> {
        let at = self.high.checked_sub(bytes).map(|a| a & !15).filter(|&a| a >= self.low);
        let at = at.ok_or(err::NOT_ENOUGH_MEMORY)?;
        if at < self.above {
            let to = at / STEP * STEP;
            self.commit(to, self.above)?;
            self.above = to;
        }
        self.high = at;
        Ok(at)
    }

    /// One more entry of the list that is being made.
    fn entry<T>(&mut self, list: &mut PssList) -> Result<GuestPtr<T>, u32> {
        let at = self.push(size_of::<T>() as u64)?;
        list.count += 1;
        Ok(GuestPtr::new(self.base() + at))
    }

    fn list(&mut self) -> PssList {
        self.low = self.low.next_multiple_of(8);
        PssList { at: self.low as u32, count: 0 }
    }

    /// The bytes and the offset of the `UNICODE_STRING` a query left in
    /// [`Making::scratch`].
    fn name(&mut self) -> Result<(u16, Ptr), u32> {
        let name = GuestPtr::<UnicodeString>::new(self.scratch.addr()).read();
        if name.length == 0 {
            return Ok((0, 0));
        }
        let at = self.room(u64::from(name.length) + 2)?;
        ptr::copy(self.base() + at, name.buffer.addr(), name.length.into());
        Ok((name.length, narrow(at)))
    }

    fn done(self) -> u64 {
        let head = self.head();
        field!(head, PssSnapshot.size).write(RESERVE);
        field!(head, PssSnapshot.low).write(self.low);
        field!(head, PssSnapshot.high).write(self.high);
        field!(head, PssSnapshot.magic).write(SNAPSHOT);
        self.memory.into_raw()
    }
}

/// End the snapshot, whose handle is none any more.
fn release(s: GuestPtr<PssSnapshot>) {
    field!(s, PssSnapshot.magic).write(0);
    drop(VirtualRegion::from_raw(s.addr()));
}

// ------------------------------------------------------------ the process

fn process_query<T>(process: u64, class: u32, out: &mut T) -> Result<(), u32> {
    nt(imports::NtQueryInformationProcess(process, class, addr_of(out), size_of::<T>() as u32, 0))
}

fn thread_query<T>(thread: u64, class: u32, out: &mut T) -> Result<(), u32> {
    nt(imports::NtQueryInformationThread(thread, class, addr_of(out), size_of::<T>() as u32, 0))
}

fn wow64(process: u64) -> u32 {
    let mut peb: Ptr = 0;
    let known = process_query(process, mm::PROCESS_WOW64_INFORMATION, &mut peb).is_ok();
    if known && peb != 0 { PROCESS_WOW64 } else { 0 }
}

fn times(t: &KernelUserTimes) -> [[u32; 2]; 4] {
    [t.create_time, t.exit_time, t.kernel_time, t.user_time].map(|t| filetime(t as u64))
}

/// The memory counts are 0 for another process, as are the sizes of the
/// address space, the page faults and the execute flags for all (D1326).
fn process_information(m: &Making, process: u64) -> Result<(), u32> {
    let mut basic = ProcessBasicInformation::default();
    process_query(process, mm::PROCESS_BASIC_INFORMATION, &mut basic)?;
    let mut kernel = KernelUserTimes::default();
    process_query(process, mm::PROCESS_TIMES, &mut kernel)?;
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
    p.priority_class = crate::create::GetPriorityClass(narrow(process));
    let mut memory = ProcessMemoryCountersEx::default();
    let size = size_of::<ProcessMemoryCountersEx>() as u32;
    if crate::psapi::K32GetProcessMemoryInfo(narrow(process), narrow(addr_of(&mut memory)), size) != 0 {
        p.peak_working_set_size = memory.peak_working_set_size;
        p.working_set_size = memory.working_set_size;
        p.pagefile_usage = memory.pagefile_usage;
        p.peak_pagefile_usage = memory.peak_pagefile_usage;
        p.private_usage = memory.private_usage;
    }
    let class = mm::PROCESS_IMAGE_FILE_NAME_WIN32;
    if imports::NtQueryInformationProcess(process, class, m.scratch.addr(), NAME_ROOM as u32, 0) == 0 {
        let name = GuestPtr::<UnicodeString>::new(m.scratch.addr()).read();
        let units = usize::from(name.length / 2).min(MAX_PATH - 1);
        p.image_file_name[..units].copy_from_slice(ptr::units(name.buffer.addr(), units));
    }
    at.write(p);
    Ok(())
}

// ------------------------------------------------------------ its memory's regions

/// The headers of an image in the process.
struct Remote(u64);

impl Reader for Remote {
    type Error = NtStatus;

    fn read_u16(&self, at: u64) -> Result<u16, NtStatus> {
        fetch(self.0, at)
    }

    fn read_u32(&self, at: u64) -> Result<u32, NtStatus> {
        fetch(self.0, at)
    }
}

/// The `T` at `at` in the process.
fn fetch<T: ptr::Pod + Default>(process: u64, at: u64) -> Result<T, NtStatus> {
    let mut v = T::default();
    match imports::NtReadVirtualMemory(process, at, addr_of(&mut v), size_of::<T>() as u64, 0) {
        0 => Ok(v),
        s => Err(NtStatus(s)),
    }
}

/// The time stamp, the size and the checksum of the image at `base`.
fn image(process: u64, base: u64) -> Result<Option<[u32; 3]>, NtStatus> {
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
fn section(m: &mut Making, process: u64, e: &mut PssVaSpaceEntry) -> Result<(), u32> {
    let base = wide(e.allocation_base);
    if e.type_ == mm::MEM_IMAGE
        && let Ok(Some(of)) = image(process, base)
    {
        [e.time_date_stamp, e.size_of_image, e.check_sum] = of;
        e.image_base = e.allocation_base;
    }
    let class = mm::MEMORY_MAPPED_FILENAME_INFORMATION;
    if imports::NtQueryVirtualMemory(process, base, class, m.scratch.addr(), NAME_ROOM, 0) == 0 {
        (e.mapped_file_name_length, e.mapped_file_name) = m.name()?;
    }
    Ok(())
}

/// Every region, the free ones too (inferred).
fn regions(m: &mut Making, process: u64, sections: bool) -> Result<PssList, u32> {
    let mut list = m.list();
    // The regions of one allocation are of one file.
    let mut last = PssVaSpaceEntry::default();
    let mut at = 0u64;
    loop {
        let mut mbi = MemoryBasicInformation::default();
        let size = size_of::<MemoryBasicInformation>() as u64;
        match imports::NtQueryVirtualMemory(process, at, 0, addr_of(&mut mbi), size, 0) {
            0 if mbi.region_size != 0 => {}
            s if at == 0 => nt(s)?,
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
fn object_type(name: &[u16]) -> u32 {
    const NAMES: [&str; 6] = ["Process", "Thread", "Mutant", "Event", "Section", "Semaphore"];
    NAMES.iter().position(|n| n.encode_utf16().eq(name.iter().copied())).map_or(0, |i| i as u32 + 1)
}

/// What only objects of the handle's type have. The handle may not have the
/// right to ask.
fn specific(e: &PssHandleEntry, out: GuestPtr<u8>) -> Result<(), u32> {
    let h = wide(e.handle);
    match e.object_type {
        1 => {
            let mut b = ProcessBasicInformation::default();
            process_query(h, mm::PROCESS_BASIC_INFORMATION, &mut b)?;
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
            let mut b = ThreadBasicInformation::default();
            thread_query(h, th::BASIC_INFORMATION, &mut b)?;
            let mut start: Ptr = 0;
            // With a right more than the rest needs.
            let _ = thread_query(h, th::QUERY_SET_WIN32_START_ADDRESS, &mut start);
            out.cast().write(PssThreadObject {
                exit_status: b.exit_status,
                teb_base_address: b.teb_base_address,
                process_id: wide_s(b.client_id.unique_process) as u32,
                thread_id: wide_s(b.client_id.unique_thread) as u32,
                affinity_mask: b.affinity_mask,
                priority: b.priority,
                base_priority: b.base_priority,
                win32_start_address: start,
                ..Default::default()
            });
        }
        3 => {
            // The count, "the caller owns it" and "abandoned".
            let (mut b, mut owner) = ([0u32; 2], ClientId::default());
            nt(imports::NtQueryMutant(h, 0, addr_of(&mut b), 8, 0))?;
            let size = size_of::<ClientId>() as u32;
            nt(imports::NtQueryMutant(h, 1, addr_of(&mut owner), size, 0))?;
            let [process, thread] = [owner.unique_process, owner.unique_thread].map(|id| wide_s(id) as u32);
            let abandoned = u32::from(b[1] >> 8 & 0xFF != 0);
            out.cast().write([b[0], abandoned, process, thread]);
        }
        4 => {
            let mut b = [0u32; 2];
            nt(imports::NtQueryEvent(h, 0, addr_of(&mut b), 8, 0))?;
            out.cast().write([u32::from(b[0] == 0), b[1]]);
        }
        5 => {
            let mut b = [0u32; 6];
            const SIZE: u64 = pick(24, 16) as u64;
            nt(imports::NtQuerySection(h, 0, addr_of(&mut b), SIZE, 0))?;
            let largest = |i: usize| i64::from(b[i]) | i64::from(b[i + 1]) << 32;
            out.cast().write(PssSectionObject {
                base_address: narrow(if pick(1, 0) == 1 { largest(0) as u64 } else { b[0].into() }),
                allocation_attributes: b[pick(2, 1)],
                maximum_size: largest(pick(4, 2)),
                ..Default::default()
            });
        }
        6 => {
            let mut b = [0u32; 2];
            nt(imports::NtQuerySemaphore(h, 0, addr_of(&mut b), 8, 0))?;
            out.cast().write(b);
        }
        _ => return Err(err::NOT_SUPPORTED),
    }
    Ok(())
}

/// The handles of this process: each value is tried until as many are found as
/// there are. An entry's flags say which parts of it could be had.
fn handles(m: &mut Making, flags: u32) -> Result<PssList, u32> {
    const NAME: u32 = 1;
    const TYPE: u32 = 2;
    let mut list = m.list();
    let mut open = 0u32;
    process_query(CURRENT_PROCESS, mm::PROCESS_HANDLE_COUNT, &mut open)?;
    let (mut h, mut missed) = (0u64, 0);
    while list.count < open && missed < GAP {
        h += 4;
        let mut basic = ObjectBasicInformation::default();
        let size = size_of::<ObjectBasicInformation>() as u32;
        if imports::NtQueryObject(h, 0, addr_of(&mut basic), size, 0) != 0 {
            missed += 1;
            continue;
        }
        missed = 0;
        let at = m.entry::<PssHandleEntry>(&mut list)?;
        let mut e = at.read();
        e.handle = narrow(h);
        e.capture_time = now();
        if imports::NtQueryObject(h, TYPE, m.scratch.addr(), NAME_ROOM as u32, 0) == 0 {
            let name = GuestPtr::<UnicodeString>::new(m.scratch.addr()).read();
            e.object_type = object_type(ptr::units(name.buffer.addr(), usize::from(name.length / 2)));
            (e.type_name_length, e.type_name) = m.name()?;
            e.flags |= have::TYPE;
        }
        if flags & capture::HANDLE_NAME != 0
            && imports::NtQueryObject(h, NAME, m.scratch.addr(), NAME_ROOM as u32, 0) == 0
        {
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

/// The thread's context at a new offset. Another thread is stopped for it; the
/// second number is how often it was suspended.
fn context(m: &mut Making, thread: u64, own: bool, flags: u32) -> Result<(u64, u32), u32> {
    let at = m.room(size_of::<Context>() as u64)?;
    let c = GuestPtr::<Context>::new(m.base() + at);
    field!(c, Context.context_flags).write(flags);
    let mut suspended = 0u32;
    if !own {
        nt(imports::NtSuspendThread(thread, addr_of(&mut suspended)))?;
    }
    let got = imports::NtGetContextThread(thread, c.addr());
    if !own {
        imports::NtResumeThread(thread, 0);
    }
    nt(got).map(|()| (at, suspended))
}

/// The entry of `thread`. No system call's number is known: 0.
fn thread_entry(m: &mut Making, list: &mut PssList, thread: u64, flags: Option<u32>) -> Result<(), u32> {
    let mut basic = ThreadBasicInformation::default();
    thread_query(thread, th::BASIC_INFORMATION, &mut basic)?;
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
    let mut kernel = KernelUserTimes::default();
    if thread_query(thread, th::TIMES, &mut kernel).is_ok() {
        e.times = times(&kernel);
    }
    let mut start: Ptr = 0;
    if thread_query(thread, th::QUERY_SET_WIN32_START_ADDRESS, &mut start).is_ok() {
        e.win32_start_address = start;
    }
    let mut suspended = 0u32;
    let _ = thread_query(thread, th::SUSPEND_COUNT, &mut suspended);
    let running = || {
        let mut ended = 0u32;
        thread_query(thread, th::IS_TERMINATED, &mut ended).is_ok() && ended == 0
    };
    if let Some(flags) = flags
        && running()
    {
        match context(m, thread, id == crate::process::GetCurrentThreadId(), flags) {
            Ok((at, count)) => {
                (e.context_record, suspended) = (narrow(at), count);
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

fn threads(m: &mut Making, process: u64, flags: Option<u32>) -> Result<PssList, u32> {
    let mut list = m.list();
    let mut last = 0u64;
    let r = loop {
        let mut next = 0u64;
        let s = imports::NtGetNextThread(process, last, th::ALL_ACCESS, 0, 0, addr_of(&mut next));
        if last != 0 {
            close(last);
        }
        if s != 0 {
            break if s == NtStatus::NO_MORE_ENTRIES.0 { Ok(()) } else { nt(s) };
        }
        last = next;
        if let Err(e) = thread_entry(m, &mut list, last, flags) {
            close(last);
            break Err(e);
        }
    };
    r.map(|()| list)
}

// ------------------------------------------------------------ the snapshot

/// The cycles of this thread and the time in microseconds.
fn clock() -> PssCost {
    let mut c = PssCost::default();
    crate::cycles::QueryThreadCycleTime(narrow(nt_types::Handle::CURRENT_THREAD.0), narrow(addr_of(&mut c.cycles)));
    let (mut counter, mut frequency) = (0u64, 0u64);
    imports::NtQueryPerformanceCounter(addr_of(&mut counter), addr_of(&mut frequency));
    c.period = (u128::from(counter) * 1_000_000 / u128::from(frequency.max(1))) as u64;
    c
}

/// Run `f` and put what it took in `cost`.
fn measured<T>(cost: &mut PssCost, f: impl FnOnce() -> Result<T, u32>) -> Result<T, u32> {
    let from = clock();
    let r = f()?;
    let to = clock();
    *cost = PssCost { cycles: to.cycles.saturating_sub(from.cycles), period: to.period.saturating_sub(from.period) };
    Ok(r)
}

/// What minwine cannot capture is `ERROR_NOT_SUPPORTED`; flags Windows does not
/// have, or a part of what is not asked for, `ERROR_INVALID_PARAMETER`
/// (inferred).
fn check(flags: u32, context_flags: u32) -> Result<(), u32> {
    use capture::*;
    const HANDLE_PARTS: u32 = HANDLE_NAME | HANDLE_BASIC | HANDLE_TYPE_SPECIFIC | HANDLE_TRACE;
    const CONTEXTS: u32 = THREAD_CONTEXT | THREAD_CONTEXT_EXTENDED;
    const HOW: u32 = USE_VM_ALLOCATIONS | MEASURE_PERFORMANCE | RELEASE_SECTION;
    const BREAK: u32 = BREAKAWAY_OPTIONAL | BREAKAWAY | FORCE_BREAKAWAY;
    const NOT_HERE: u32 = VA_CLONE | HANDLE_TRACE | IPT_TRACE | THREAD_CONTEXT_EXTENDED;
    const MAIN: u32 = HANDLES | THREADS | VA_SPACE;
    let without = |part: u32, whole: u32| flags & part != 0 && flags & whole == 0;
    let known = NOT_HERE | MAIN | HANDLE_PARTS | CONTEXTS | VA_SPACE_SECTIONS | HOW | BREAK;
    if flags & !known != 0
        || without(HANDLE_PARTS, HANDLES)
        || without(CONTEXTS, THREADS)
        || without(THREAD_CONTEXT_EXTENDED, THREAD_CONTEXT)
        || without(VA_SPACE_SECTIONS, VA_SPACE)
        || without(BREAKAWAY_OPTIONAL, BREAKAWAY)
    {
        return Err(err::INVALID_PARAMETER);
    }
    if flags & NOT_HERE != 0 || flags & THREAD_CONTEXT != 0 && context_flags & XSTATE != 0 {
        return Err(err::NOT_SUPPORTED);
    }
    Ok(())
}

fn snapshot(process: u64, flags: u32, context_flags: u32) -> Result<u64, u32> {
    check(flags, context_flags)?;
    // The handles of another process cannot be listed here.
    if flags & capture::HANDLES != 0 {
        crate::psapi::own(process)?;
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
/// one after the other, not all at one moment.
#[unsafe(no_mangle)]
pub extern "system" fn PssCaptureSnapshot(process: SPtr, flags: u32, context_flags: u32, out: Ptr) -> u32 {
    if out == 0 {
        return err::INVALID_PARAMETER;
    }
    code(snapshot(wide_s(process), flags, context_flags).map(|s| ptr::write_ptr(wide(out), s)))
}

/// The snapshot of a handle.
fn taken(handle: Ptr) -> Result<GuestPtr<PssSnapshot>, u32> {
    let at = wide(handle);
    if at != 0 && fetch(CURRENT_PROCESS, at) == Ok(SNAPSHOT) { Ok(GuestPtr::new(at)) } else { Err(err::INVALID_HANDLE) }
}

/// The handle to a process that holds snapshots has the rights Learn asks for.
fn holder(process: SPtr, need: u32) -> Result<(), u32> {
    let process = wide_s(process);
    crate::psapi::own(process)?;
    if crate::psapi::granted(process) & need == need { Ok(()) } else { Err(err::ACCESS_DENIED) }
}

/// `DWORD PssFreeSnapshot(HANDLE ProcessHandle, HPSS SnapshotHandle)`: one in
/// another process is `ERROR_NOT_SUPPORTED`.
#[unsafe(no_mangle)]
pub extern "system" fn PssFreeSnapshot(process: SPtr, handle: Ptr) -> u32 {
    code(holder(process, pr::VM_READ | pr::VM_OPERATION | pr::DUP_HANDLE).and_then(|()| {
        let s = taken(handle)?;
        release(s);
        Ok(())
    }))
}

/// `DWORD PssDuplicateSnapshot(HANDLE SourceProcessHandle, HPSS SnapshotHandle,
/// HANDLE TargetProcessHandle, HPSS *TargetSnapshotHandle, PSS_DUPLICATE_FLAGS
/// Flags)`: both processes must be this one.
#[unsafe(no_mangle)]
pub extern "system" fn PssDuplicateSnapshot(source: SPtr, handle: Ptr, target: SPtr, out: Ptr, flags: u32) -> u32 {
    const CLOSE_SOURCE: u32 = 1;
    let copy = || {
        if out == 0 || flags & !CLOSE_SOURCE != 0 {
            return Err(err::INVALID_PARAMETER);
        }
        holder(source, pr::VM_READ | pr::DUP_HANDLE)?;
        holder(target, pr::VM_OPERATION | pr::VM_WRITE | pr::DUP_HANDLE)?;
        let from = taken(handle)?;
        let s = from.read();
        let mut new = Making::new()?;
        let ends = (s.low.next_multiple_of(STEP), s.high / STEP * STEP);
        new.commit(0, ends.0)?;
        if ends.1 < s.size {
            new.commit(ends.1, s.size)?;
        }
        ptr::copy(new.base(), from.addr(), s.low);
        ptr::copy(new.base() + s.high, from.addr() + s.high, s.size - s.high);
        (new.low, new.high) = (s.low, s.high);
        ptr::write_ptr(wide(out), new.done());
        if flags & CLOSE_SOURCE != 0 {
            release(from);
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

fn put<T: ptr::Pod>(out: u64, length: u32, value: T) -> Result<(), u32> {
    if length as usize != size_of::<T>() {
        return Err(BAD_LENGTH);
    }
    if out == 0 {
        return Err(err::INVALID_PARAMETER);
    }
    GuestPtr::<T>::new(out).write(value);
    Ok(())
}

/// `DWORD PssQuerySnapshot(HPSS SnapshotHandle, PSS_QUERY_INFORMATION_CLASS
/// InformationClass, void *Buffer, DWORD BufferLength)`: what was not captured
/// is `ERROR_NOT_FOUND`.
#[unsafe(no_mangle)]
pub extern "system" fn PssQuerySnapshot(handle: Ptr, class: u32, out: Ptr, length: u32) -> u32 {
    let out = wide(out);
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
            _ => Err(err::INVALID_PARAMETER),
        }
    };
    code(answer())
}

// ------------------------------------------------------------ the walks

type Marker = GuestPtr<PssWalkMarker>;

fn marker(handle: Ptr) -> Result<Marker, u32> {
    let at = wide(handle);
    if at != 0 && fetch(CURRENT_PROCESS, at) == Ok(MARKER) { Ok(GuestPtr::new(at)) } else { Err(err::INVALID_HANDLE) }
}

/// Memory of the program's allocator, or of the process heap.
fn new_block(w: &PssWalkMarker, size: u32) -> Result<u64, u32> {
    let at = match w.alloc_routine {
        0 => HeapBlock::new(size.into()).map_or(0, HeapBlock::into_raw),
        f => wide(narrow(ptr::call2(f, w.context, size.into()))),
    };
    if at == 0 { Err(err::NOT_ENOUGH_MEMORY) } else { Ok(at) }
}

fn free_block(w: &PssWalkMarker, at: u64) {
    match w.free_routine {
        0 => drop(HeapBlock::from_raw(at)),
        f => {
            ptr::call2(f, w.context, at);
        }
    }
}

/// `DWORD PssWalkMarkerCreate(PSS_ALLOCATOR const *Allocator, HPSSWALK
/// *WalkMarkerHandle)`
#[unsafe(no_mangle)]
pub extern "system" fn PssWalkMarkerCreate(allocator: Ptr, out: Ptr) -> u32 {
    let create = || {
        if out == 0 {
            return Err(err::INVALID_PARAMETER);
        }
        let a = match wide(allocator) {
            0 => PssAllocator::default(),
            at => match GuestPtr::<PssAllocator>::new(at).read() {
                a if a.alloc_routine == 0 || a.free_routine == 0 => return Err(err::INVALID_PARAMETER),
                a => a,
            },
        };
        let w = PssWalkMarker {
            magic: MARKER,
            position: 0,
            blocks: 0,
            context: wide(a.context),
            alloc_routine: wide(a.alloc_routine),
            free_routine: wide(a.free_routine),
        };
        let at = new_block(&w, size_of::<PssWalkMarker>() as u32)?;
        Marker::new(at).write(w);
        ptr::write_ptr(wide(out), at);
        Ok(())
    };
    code(create())
}

/// `DWORD PssWalkMarkerFree(HPSSWALK WalkMarkerHandle)`: and all its walks'
/// entries point to.
#[unsafe(no_mangle)]
pub extern "system" fn PssWalkMarkerFree(handle: Ptr) -> u32 {
    code(marker(handle).map(|at| {
        let w = at.read();
        field!(at, PssWalkMarker.magic).write(0);
        let mut block = w.blocks;
        while block != 0 {
            let next = ptr::read_u64(block);
            free_block(&w, block);
            block = next;
        }
        free_block(&w, at.addr());
    }))
}

/// `DWORD PssWalkMarkerGetPosition(HPSSWALK WalkMarkerHandle, ULONG_PTR
/// *Position)`: the number of the next entry.
#[unsafe(no_mangle)]
pub extern "system" fn PssWalkMarkerGetPosition(handle: Ptr, out: Ptr) -> u32 {
    code(marker(handle).and_then(|w| match wide(out) {
        0 => Err(err::INVALID_PARAMETER),
        out => {
            ptr::write_ptr(out, field!(w, PssWalkMarker.position).read());
            Ok(())
        }
    }))
}

/// `DWORD PssWalkMarkerSetPosition(HPSSWALK WalkMarkerHandle, ULONG_PTR
/// Position)`
#[unsafe(no_mangle)]
pub extern "system" fn PssWalkMarkerSetPosition(handle: Ptr, position: Ptr) -> u32 {
    code(marker(handle).map(|w| field!(w, PssWalkMarker.position).write(wide(position))))
}

/// `DWORD PssWalkMarkerSeekToBeginning(HPSSWALK WalkMarkerHandle)`
#[unsafe(no_mangle)]
pub extern "system" fn PssWalkMarkerSeekToBeginning(handle: Ptr) -> u32 {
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
fn kept(w: Marker, s: GuestPtr<PssSnapshot>, offset: Ptr, bytes: u64) -> Result<Ptr, u32> {
    if offset == 0 {
        return Ok(0);
    }
    // The next block's address before it, and a context on 16 bytes.
    let block = new_block(&w.read(), bytes as u32 + 32)?;
    let blocks = field!(w, PssWalkMarker.blocks);
    ptr::write_u64(block, blocks.read());
    blocks.write(block);
    let at = (block + 8).next_multiple_of(16);
    ptr::copy(at, s.addr() + wide(offset), bytes);
    Ok(narrow(at))
}

/// `DWORD PssWalkSnapshot(HPSS SnapshotHandle, PSS_WALK_INFORMATION_CLASS
/// InformationClass, HPSSWALK WalkMarkerHandle, void *Buffer, DWORD
/// BufferLength)`: the entry at the marker, which moves on. With no buffer,
/// `ERROR_MORE_DATA` says that there is one.
#[unsafe(no_mangle)]
pub extern "system" fn PssWalkSnapshot(handle: Ptr, class: u32, walk_marker: Ptr, out: Ptr, length: u32) -> u32 {
    let step = || {
        let at = taken(handle)?;
        let s = at.read();
        let (flag, list, size) = match class {
            walk::VA_SPACE => (capture::VA_SPACE, s.regions, size_of::<PssVaSpaceEntry>()),
            walk::HANDLES => (capture::HANDLES, s.handles, size_of::<PssHandleEntry>()),
            walk::THREADS => (capture::THREADS, s.threads, size_of::<PssThreadEntry>()),
            walk::AUXILIARY_PAGES => (0, PssList::default(), 0),
            _ => return Err(err::INVALID_PARAMETER),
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
        let out = wide(out);
        if out == 0 {
            return Err(err::MORE_DATA);
        }
        if length as usize != size {
            return Err(BAD_LENGTH);
        }
        let first = at.addr() + u64::from(list.at);
        // A name has its NUL after the length it says.
        let text = |bytes: u16| u64::from(bytes) + 2;
        match class {
            walk::VA_SPACE => {
                let mut e = GuestPtr::<PssVaSpaceEntry>::new(first).add(i as usize).read();
                e.mapped_file_name = kept(w, at, e.mapped_file_name, text(e.mapped_file_name_length))?;
                GuestPtr::new(out).write(e);
            }
            walk::HANDLES => {
                let mut e = GuestPtr::<PssHandleEntry>::new(first).add(i as usize).read();
                e.type_name = kept(w, at, e.type_name, text(e.type_name_length))?;
                e.object_name = kept(w, at, e.object_name, text(e.object_name_length))?;
                GuestPtr::new(out).write(e);
            }
            _ => {
                let mut e = GuestPtr::<PssThreadEntry>::new(first).add(i as usize).read();
                e.context_record = kept(w, at, e.context_record, e.size_of_context_record.into())?;
                GuestPtr::new(out).write(e);
            }
        }
        position.write(i + 1);
        Ok(())
    };
    code(step())
}
