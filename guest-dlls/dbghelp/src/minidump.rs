//! `MiniDumpWriteDump` (M10, D782): the minidump The target program's crash
//! handler writes, for the calling process. The 32-bit DLL writes the x86
//! form (D1193): what differs is in [`machine`].
//!
//! The file follows Learn's `minidumpapiset.h` layout: a
//! `MINIDUMP_HEADER` ("MDMP", `MINIDUMP_VERSION`), its stream directory,
//! and six streams:
//! - `SystemInfoStream`: AMD64, the processor count and the Windows version
//!   the PEB carries; no CPU vendor data (zero, inferred), but in the x86
//!   form, where the SDK header says what CPUID gives;
//! - `ExceptionStream`, when `ExceptionParam` is given: the thread id, the
//!   exception record and the thread's context;
//! - `ThreadListStream`: every thread, the caller first, the others stopped
//!   for as long as the dump is written (D1254): the context each has then,
//!   and its stack from `Rsp` to the end of the stack's region (at most
//!   256 KiB), which is empty if `Rsp` points to no memory (D1358);
//! - `ModuleListStream`: each loaded module's base, size, checksum, time
//!   stamp and full path, no version or CodeView record;
//! - `MemoryListStream`: those stacks;
//! - `MiscInfoStream` (D786): Learn's first `MINIDUMP_MISC_INFO`, the
//!   process id and its creation, user and kernel times.
//!
//! Partial against Windows, whose dump of m10_witcher_imports has 13
//! streams to minwine's 6 (native run 48571346960, D786): handle data, unloaded modules, the later `MINIDUMP_MISC_INFO` forms and
//! the dump types' extra streams are not written (each `DumpType` bit is
//! accepted). Only the calling process can be dumped; another process
//! is `ERROR_NOT_SUPPORTED` (inferred). A dump is written at the file's
//! start, as the handle's own position is not used (inferred).
//!
//! A process writes one dump at a time, and the module list is locked while
//! it does (D1358). Nothing here takes memory from the heap: a stopped thread
//! may hold its lock, and a crash may have broken it.

use core::sync::atomic::{AtomicBool, Ordering};

use guest_common::field;
use guest_common::handle::Handle;
use nt_types::NtStatus;
use nt_types::abi::{
    ExceptionPointers, ExceptionRecord, IoStatusBlock, KernelUserTimes, MemoryBasicInformation, Peb, Teb,
    ThreadBasicInformation,
};
use nt_types::memory::{MEM_COMMIT, PAGE_EXECUTE, PAGE_GUARD, PAGE_NOACCESS, PROCESS_TIMES};
use nt_types::sync::{event, thread as th};
use pe_core::image::{ImageFileHeader, ImageNtHeaders64, ImageOptionalHeader64};

use crate::answer::{Error, bool_of};
use crate::imports::{self, CURRENT_PROCESS};
use crate::modules::{self, Module, Modules};
use crate::ptr::{self, GuestPtr};
use crate::walk::{self, Context};

/// "MDMP" and `MINIDUMP_VERSION`.
const SIGNATURE: u32 = 0x504D_444D;
const VERSION: u32 = 42899;
/// `MINIDUMP_STREAM_TYPE`.
const THREAD_LIST: u32 = 3;
const MODULE_LIST: u32 = 4;
const MEMORY_LIST: u32 = 5;
const EXCEPTION: u32 = 6;
const SYSTEM_INFO: u32 = 7;
const MISC_INFO: u32 = 15;
/// `MINIDUMP_MISC1_PROCESS_ID`, `MINIDUMP_MISC1_PROCESS_TIMES`.
const MISC1_PROCESS_ID: u32 = 1;
const MISC1_PROCESS_TIMES: u32 = 2;
/// FILETIME's 100 ns ticks in a second, and from 1601 to 1970 in seconds.
const TICKS: u64 = 10_000_000;
const EPOCH_1970: u64 = 11_644_473_600;
/// The most stack written.
const STACK_MAX: u64 = 256 << 10;
/// The most modules and threads listed.
const MAX_MODULES: usize = 512;
const MAX_THREADS: usize = 256;
/// `sizeof(CONTEXT)`, `MINIDUMP_MODULE`, `MINIDUMP_THREAD`,
/// `MINIDUMP_MEMORY_DESCRIPTOR`, `MINIDUMP_DIRECTORY`,
/// `MINIDUMP_EXCEPTION_STREAM`.
const CONTEXT_SIZE: u32 = size_of::<Context>() as u32;
const MODULE_SIZE: u32 = 108;
const THREAD_SIZE: u32 = 48;
const MEMORY_SIZE: u32 = 16;
const DIRECTORY_SIZE: u32 = 12;
const EXCEPTION_SIZE: u32 = 168;

/// `MINIDUMP_EXCEPTION_INFORMATION`, packed at 4. `client_pointers` is not
/// used.
#[repr(C, packed(4))]
#[derive(Clone, Copy)]
pub struct ExceptionInformation {
    thread_id: u32,
    pointers: GuestPtr<ExceptionPointers>,
    client_pointers: u32,
}

/// What the program may give and dbghelp does not look at (partial).
pub mod untouched {
    /// `MINIDUMP_USER_STREAM_INFORMATION`.
    pub struct UserStreams;
    /// `MINIDUMP_CALLBACK_INFORMATION`.
    pub struct Callback;
}

/// What an x64 process's dump has.
#[cfg(not(target_arch = "x86"))]
mod machine {
    /// `PROCESSOR_ARCHITECTURE_AMD64`.
    pub const ARCHITECTURE: u16 = 9;

    /// `ProcessorLevel` and `ProcessorRevision`, then the `CPU_INFORMATION`.
    pub fn cpu() -> ([u16; 2], [u32; 6]) {
        ([0; 2], [0; 6])
    }
}

/// What a 32-bit process's dump has (D1193).
#[cfg(target_arch = "x86")]
mod machine {
    use core::arch::x86::__cpuid;

    /// `PROCESSOR_ARCHITECTURE_INTEL`.
    pub const ARCHITECTURE: u16 = 0;

    /// "Auth", the first word of "AuthenticAMD".
    const AMD: u32 = u32::from_le_bytes(*b"Auth");

    /// The processor's family, its model and stepping, then what the SDK's
    /// `minidumpapiset.h` says of the x86 `CPU_INFORMATION`: the vendor,
    /// CPUID 1's version and features, and an AMD processor's extended ones.
    pub fn cpu() -> ([u16; 2], [u32; 6]) {
        let (id, one) = (__cpuid(0), __cpuid(1));
        let extended = if id.ebx == AMD { __cpuid(0x8000_0001).ebx } else { 0 };
        let part = |shift: u32, mask: u32| (one.eax >> shift & mask) as u16;
        let base = part(8, 0xF);
        let family = if base == 0xF { base + part(20, 0xFF) } else { base };
        let model = part(4, 0xF) | if base == 6 || base == 0xF { part(16, 0xF) << 4 } else { 0 };
        ([family, model << 8 | part(0, 0xF)], [id.ebx, id.edx, id.ecx, one.eax, one.edx, extended])
    }
}

/// Little-endian bytes built in a fixed buffer.
struct Bytes<const N: usize> {
    b: [u8; N],
    n: usize,
}

impl<const N: usize> Bytes<N> {
    fn new() -> Self {
        Bytes { b: [0; N], n: 0 }
    }
    fn put(&mut self, v: &[u8]) -> &mut Self {
        self.b[self.n..self.n + v.len()].copy_from_slice(v);
        self.n += v.len();
        self
    }
    fn u16(&mut self, v: u16) -> &mut Self {
        self.put(&v.to_le_bytes())
    }
    fn u32(&mut self, v: u32) -> &mut Self {
        self.put(&v.to_le_bytes())
    }
    fn u64(&mut self, v: u64) -> &mut Self {
        self.put(&v.to_le_bytes())
    }
    fn zeros(&mut self, n: usize) -> &mut Self {
        self.n += n;
        self
    }
    fn bytes(&self) -> &[u8] {
        &self.b[..self.n]
    }
}

/// A part of the dump: a `MINIDUMP_LOCATION_DESCRIPTOR`.
#[derive(Clone, Copy)]
struct Part {
    size: u32,
    rva: u32,
}

impl Part {
    /// The first offset after it that `align`, a power of two, divides.
    fn end(self, align: u32) -> u32 {
        (self.rva + self.size).next_multiple_of(align)
    }

    /// The `i`th of the records of `size` bytes that follow a count.
    fn record(self, i: u32, size: u32) -> u32 {
        self.rva + 4 + size * i
    }

    fn put<const N: usize>(self, b: &mut Bytes<N>) {
        b.u32(self.size).u32(self.rva);
    }
}

/// The dump file: writes at given offsets, remembering a failure.
struct DumpFile {
    handle: Handle,
    /// Set when a write is done, for a file opened for overlapped I/O.
    written: Handle,
    whole: bool,
}

impl DumpFile {
    fn new(handle: Handle) -> DumpFile {
        let mut written = Handle::NULL;
        // A notification event.
        imports::NtCreateEvent(GuestPtr::of(&mut written), event::ALL_ACCESS, 0, 0, 0);
        DumpFile { handle, written, whole: true }
    }

    fn bytes(&mut self, at: u32, data: &[u8]) {
        self.memory(at, ptr::start_of(data), data.len() as u32);
    }

    /// Write `len` bytes of the program's memory.
    fn memory(&mut self, at: u32, from: GuestPtr<u8>, len: u32) {
        if !self.whole || len == 0 {
            return;
        }
        let mut iosb = IoStatusBlock::default();
        let (iosb, mut at) = (GuestPtr::of(&mut iosb), i64::from(at));
        let null = GuestPtr::null();
        let mut status =
            imports::NtWriteFile(self.handle, self.written, 0, 0, iosb, from, len, GuestPtr::of(&mut at), null);
        if NtStatus(status) == NtStatus::PENDING {
            // `iosb` is written until the event is set.
            imports::NtWaitForSingleObject(self.written, 0, GuestPtr::null());
            status = nt_types::wide(field!(iosb, IoStatusBlock.status).read()) as u32;
        }
        let information = nt_types::wide(field!(iosb, IoStatusBlock.information).read());
        self.whole = NtStatus(status).is_success() && information == u64::from(len);
    }
}

impl Drop for DumpFile {
    fn drop(&mut self) {
        imports::NtClose(self.written);
    }
}

/// This process's turn to write a dump. Two threads that wrote one at once
/// would each stop the other. It is no spin lock, whose waiters nothing can
/// stop.
struct Turn(());

static TAKEN: AtomicBool = AtomicBool::new(false);

impl Turn {
    fn take() -> Turn {
        while TAKEN.swap(true, Ordering::Acquire) {
            modules::sleep();
        }
        Turn(())
    }
}

impl Drop for Turn {
    fn drop(&mut self) {
        TAKEN.store(false, Ordering::Release);
    }
}

/// A module's checksum and time stamp from its headers.
fn stamps(m: Module<'_>) -> (u32, u32) {
    let Some(headers) = m.headers() else { return (0, 0) };
    let sum = field!(field!(headers, ImageNtHeaders64.optional_header), ImageOptionalHeader64.check_sum);
    let stamp = field!(field!(headers, ImageNtHeaders64.file_header), ImageFileHeader.time_date_stamp);
    (sum.read(), stamp.read())
}

/// The bytes from `sp` to the end of its region, at most [`STACK_MAX`]; none
/// if `sp`, which may be anything after a crash, points to nothing readable.
fn stack_length(sp: GuestPtr<u8>) -> u32 {
    let mut region = MemoryBasicInformation::default();
    let size = size_of::<MemoryBasicInformation>() as u64;
    let status =
        imports::NtQueryVirtualMemory(CURRENT_PROCESS, sp, 0, GuestPtr::of(&mut region), size, GuestPtr::null());
    if !NtStatus(status).is_success()
        || region.state != MEM_COMMIT
        || region.protect & (PAGE_NOACCESS | PAGE_EXECUTE | PAGE_GUARD) != 0
    {
        return 0;
    }
    let end = nt_types::wide(region.base_address) + nt_types::wide(region.region_size);
    end.saturating_sub(sp.addr()).min(STACK_MAX) as u32
}

/// A thread in the dump.
#[derive(Clone, Copy)]
struct Thread {
    /// Of a thread stopped here; `NtCurrentThread()` for the caller.
    handle: Handle,
    id: u32,
    /// Its suspend count before the dump.
    suspended: u32,
    teb: GuestPtr<Teb>,
}

/// `UniqueThread` of a `CLIENT_ID`.
fn thread_id(id: nt_types::Ptr) -> u32 {
    nt_types::wide(id) as u32
}

/// The process's threads: the caller, then the others, stopped until this
/// drops. The caller must not wait meanwhile for anything a stopped thread may
/// hold.
struct Threads {
    list: [Thread; MAX_THREADS],
    count: usize,
}

impl Threads {
    /// The caller alone.
    fn caller() -> Threads {
        let teb = ptr::this_teb();
        let id = thread_id(field!(teb, Teb.client_id).read().unique_thread);
        let handle = Handle::from_wide(nt_types::Handle::CURRENT_THREAD.0);
        Threads { list: [Thread { handle, id, suspended: 0, teb }; MAX_THREADS], count: 1 }
    }

    /// Stop the others, as many as fit. One that ends meanwhile is left out.
    fn stop_others(&mut self) {
        let access = th::SUSPEND_RESUME | th::GET_CONTEXT | th::QUERY_INFORMATION;
        let mut last = Handle::NULL;
        while self.count < MAX_THREADS {
            let mut next = Handle::NULL;
            let status = imports::NtGetNextThread(CURRENT_PROCESS, last, access, 0, 0, GuestPtr::of(&mut next));
            // `last` is only the place to go on from, or a thread of the list.
            if !last.is_null() && self.list[self.count - 1].handle != last {
                imports::NtClose(last);
            }
            if !NtStatus(status).is_success() {
                return;
            }
            last = next;
            if let Some(t) = self.stop(next) {
                self.list[self.count] = t;
                self.count += 1;
            }
        }
    }

    /// Stop the thread behind `handle`, unless it is the caller.
    fn stop(&self, handle: Handle) -> Option<Thread> {
        let mut info = ThreadBasicInformation::default();
        let size = size_of::<ThreadBasicInformation>() as u32;
        let out = GuestPtr::of(&mut info);
        let status = imports::NtQueryInformationThread(handle, th::BASIC_INFORMATION, out, size, GuestPtr::null());
        let id = thread_id(info.client_id.unique_thread);
        let mut suspended = 0;
        let stopped = NtStatus(status).is_success()
            && id != self.list[0].id
            && NtStatus(imports::NtSuspendThread(handle, GuestPtr::of(&mut suspended))).is_success();
        let teb = GuestPtr::new(nt_types::wide(info.teb_base_address));
        stopped.then_some(Thread { handle, id, suspended, teb })
    }

    fn all(&self) -> &[Thread] {
        &self.list[..self.count]
    }
}

impl Drop for Threads {
    fn drop(&mut self) {
        for t in &self.all()[1..] {
            imports::NtResumeThread(t.handle, GuestPtr::null());
            imports::NtClose(t.handle);
        }
    }
}

/// An exception to describe: its thread, its record and its registers.
struct Exception {
    thread_id: u32,
    record: ExceptionRecord,
    context: GuestPtr<Context>,
}

impl Exception {
    /// `None` without an `ExceptionParam`, or with one that has no exception
    /// (inferred).
    fn of(given: GuestPtr<ExceptionInformation>) -> Option<Exception> {
        if given.is_null() {
            return None;
        }
        let ExceptionInformation { thread_id, pointers, .. } = given.read();
        if pointers.is_null() {
            return None;
        }
        let ExceptionPointers { exception_record, context_record } = pointers.read();
        let record = GuestPtr::<ExceptionRecord>::new(nt_types::wide(exception_record));
        let context = GuestPtr::new(nt_types::wide(context_record));
        (!record.is_null()).then(|| Exception { thread_id, record: record.read(), context })
    }
}

/// `BOOL MiniDumpWriteDump(HANDLE hProcess, DWORD ProcessId, HANDLE hFile,
/// MINIDUMP_TYPE DumpType, PMINIDUMP_EXCEPTION_INFORMATION ExceptionParam,
/// PMINIDUMP_USER_STREAM_INFORMATION UserStreamParam,
/// PMINIDUMP_CALLBACK_INFORMATION CallbackParam)`: the user streams and the
/// callback are not used (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn MiniDumpWriteDump(
    _process: Handle,
    pid: u32,
    file: Handle,
    dump_type: u32,
    exception: GuestPtr<ExceptionInformation>,
    _user: GuestPtr<untouched::UserStreams>,
    _callback: GuestPtr<untouched::Callback>,
) -> u32 {
    if file.is_null() {
        return bool_of(Err(Error::InvalidParameter));
    }
    let me = field!(ptr::this_teb(), Teb.client_id).read();
    if u64::from(pid) != nt_types::wide(me.unique_process) {
        return bool_of(Err(Error::NotSupported));
    }
    let exception = Exception::of(exception);
    let mut file = DumpFile::new(file);
    write(&mut file, pid, dump_type, exception.as_ref());
    bool_of(if file.whole { Ok(()) } else { Err(Error::WriteFault) })
}

/// Seconds of a time in FILETIME's ticks.
fn seconds(ticks: i64) -> u64 {
    ticks.max(0) as u64 / TICKS
}

/// The dump: every part, at the place the header and the directory say.
fn write(f: &mut DumpFile, pid: u32, dump_type: u32, exception: Option<&Exception>) {
    let _turn = Turn::take();
    // Locked before the others stop: one of them may hold the lock.
    let modules = Modules::lock();
    let mut threads = Threads::caller();
    threads.stop_others();
    let count = threads.count as u32;
    let module_count = modules.iter().take(MAX_MODULES).count() as u32;

    // Layout.
    let streams: u32 = if exception.is_some() { 6 } else { 5 };
    let directory = Part { size: DIRECTORY_SIZE * streams, rva: 32 };
    let system = Part { size: 56, rva: directory.end(1) };
    // The empty CSD string: its length and its NUL.
    let csd = Part { size: 8, rva: system.end(1) };
    let misc = Part { size: 24, rva: csd.end(4) };
    let described = Part { size: if exception.is_some() { EXCEPTION_SIZE } else { 0 }, rva: misc.end(1) };
    let registers = Part { size: if exception.is_some() { CONTEXT_SIZE } else { 0 }, rva: described.end(16) };
    let contexts = Part { size: CONTEXT_SIZE * count, rva: registers.end(1) };
    let thread_list = Part { size: 4 + THREAD_SIZE * count, rva: contexts.end(1) };
    let module_list = Part { size: 4 + MODULE_SIZE * module_count, rva: thread_list.end(1) };

    // MINIDUMP_MODULE_LIST, and the names after it.
    f.bytes(module_list.rva, &module_count.to_le_bytes());
    let mut free = module_list.end(1);
    for (i, m) in (0..module_count).zip(modules.iter()) {
        let (path, (sum, stamp)) = (m.path(), stamps(m));
        let name = Part { size: 2 * path.len() as u32, rva: free + 4 };
        f.bytes(free, &name.size.to_le_bytes());
        f.memory(name.rva, path.ptr().cast(), name.size);
        f.bytes(name.end(1), &[0, 0]);
        let mut b = Bytes::<{ MODULE_SIZE as usize }>::new();
        b.u64(m.base().wide()).u32(m.size()).u32(sum).u32(stamp).u32(free);
        // VS_FIXEDFILEINFO, CvRecord, MiscRecord, Reserved0, Reserved1.
        b.zeros(52 + 8 + 8 + 8 + 8);
        f.bytes(module_list.record(i, MODULE_SIZE), b.bytes());
        free = (name.end(1) + 2).next_multiple_of(4);
    }
    let memory_list = Part { size: 4 + MEMORY_SIZE * count, rva: free };

    // The header and directory.
    let mut now = 0;
    imports::NtQuerySystemTime(GuestPtr::of(&mut now));
    let mut b = Bytes::<32>::new();
    b.u32(SIGNATURE).u32(VERSION).u32(streams).u32(directory.rva).u32(0);
    b.u32(seconds(now).saturating_sub(EPOCH_1970) as u32).u64(dump_type.into());
    f.bytes(0, b.bytes());
    let entries = [
        (SYSTEM_INFO, system),
        (THREAD_LIST, thread_list),
        (MODULE_LIST, module_list),
        (MEMORY_LIST, memory_list),
        (MISC_INFO, misc),
        (EXCEPTION, described),
    ];
    let mut b = Bytes::<96>::new();
    for &(kind, part) in &entries[..streams as usize] {
        part.put(b.u32(kind));
    }
    f.bytes(directory.rva, b.bytes());

    write_system(f, system, csd);
    write_misc(f, misc, pid);
    if let Some(e) = exception {
        write_exception(f, described, registers, e);
    }

    // MINIDUMP_THREAD_LIST and MINIDUMP_MEMORY_LIST: each thread and its stack.
    f.bytes(thread_list.rva, &count.to_le_bytes());
    f.bytes(memory_list.rva, &count.to_le_bytes());
    let mut free = memory_list.end(1);
    for (i, t) in (0..count).zip(threads.all()) {
        let mut c = Context { context_flags: Context::ALL, ..Context::default() };
        let mut sp = GuestPtr::null();
        if NtStatus(imports::NtGetContextThread(t.handle, GuestPtr::of(&mut c))).is_success() {
            sp = GuestPtr::new(walk::registers(&c).stack.get());
        }
        let context = Part { size: CONTEXT_SIZE, rva: contexts.rva + CONTEXT_SIZE * i };
        f.memory(context.rva, GuestPtr::of(&mut c).cast(), context.size);
        let stack = Part { size: stack_length(sp), rva: free };
        f.memory(stack.rva, sp, stack.size);
        free = stack.end(1);
        let mut b = Bytes::<{ THREAD_SIZE as usize }>::new();
        // PriorityClass and Priority are left 0.
        b.u32(t.id).u32(t.suspended).u32(0).u32(0).u64(t.teb.addr());
        stack.put(b.u64(sp.addr()));
        context.put(&mut b);
        f.bytes(thread_list.record(i, THREAD_SIZE), b.bytes());
        let mut b = Bytes::<{ MEMORY_SIZE as usize }>::new();
        stack.put(b.u64(sp.addr()));
        f.bytes(memory_list.record(i, MEMORY_SIZE), b.bytes());
    }
}

/// `MINIDUMP_SYSTEM_INFO` and its empty CSD string.
fn write_system(f: &mut DumpFile, at: Part, csd: Part) {
    let peb = ptr::peb();
    let ([level, revision], cpu) = machine::cpu();
    let mut b = Bytes::<56>::new();
    b.u16(machine::ARCHITECTURE).u16(level).u16(revision);
    b.put(&[field!(peb, Peb.number_of_processors).read().min(255) as u8, 1]);
    b.u32(field!(peb, Peb.os_major_version).read())
        .u32(field!(peb, Peb.os_minor_version).read())
        .u32(field!(peb, Peb.os_build_number).read().into())
        .u32(field!(peb, Peb.os_platform_id).read())
        .u32(csd.rva)
        .u16(0)
        .u16(0);
    for v in cpu {
        b.u32(v);
    }
    f.bytes(at.rva, b.bytes());
    f.bytes(csd.rva, &[0; 6]);
}

/// `MINIDUMP_MISC_INFO`: the process id and times (Learn's first form).
fn write_misc(f: &mut DumpFile, at: Part, pid: u32) {
    let mut times = KernelUserTimes::default();
    let (out, size) = (GuestPtr::of(&mut times).cast(), size_of::<KernelUserTimes>() as u32);
    let status = imports::NtQueryInformationProcess(CURRENT_PROCESS, PROCESS_TIMES, out, size, GuestPtr::null());
    let timed = if NtStatus(status).is_success() { MISC1_PROCESS_TIMES } else { 0 };
    let mut b = Bytes::<24>::new();
    b.u32(at.size).u32(MISC1_PROCESS_ID | timed).u32(pid);
    b.u32(seconds(times.create_time).saturating_sub(EPOCH_1970) as u32);
    b.u32(seconds(times.user_time) as u32).u32(seconds(times.kernel_time) as u32);
    f.bytes(at.rva, b.bytes());
}

/// `MINIDUMP_EXCEPTION_STREAM` and the exception's registers.
fn write_exception(f: &mut DumpFile, at: Part, registers: Part, e: &Exception) {
    let r = &e.record;
    let mut b = Bytes::<{ EXCEPTION_SIZE as usize }>::new();
    b.u32(e.thread_id).u32(0);
    b.u32(r.exception_code)
        .u32(r.exception_flags)
        .u64(nt_types::wide(r.exception_record))
        .u64(nt_types::wide(r.exception_address))
        .u32(r.number_parameters)
        .u32(0);
    for v in r.exception_information {
        // Sign-extended in 32-bit code (native run 51756426351, D1254).
        b.u64(nt_types::wide_s(v));
    }
    registers.put(&mut b);
    f.bytes(at.rva, b.bytes());
    f.memory(registers.rva, e.context.cast(), registers.size);
}
