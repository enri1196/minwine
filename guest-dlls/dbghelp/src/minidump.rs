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
//! - `ThreadListStream`: one thread, the excepting one (or the caller, its
//!   context captured here), with its stack from `Rsp` to the end of the
//!   stack's region (at most 256 KiB);
//! - `ModuleListStream`: each loaded module's base, size, checksum, time
//!   stamp and full path, no version or CodeView record;
//! - `MemoryListStream`: that stack;
//! - `MiscInfoStream` (D786): Learn's first `MINIDUMP_MISC_INFO`, the
//!   process id and its creation, user and kernel times.
//!
//! Partial against Windows, whose dump of m10_witcher_imports has 13
//! streams to minwine's 6 (native run 48571346960, D786): other threads,
//! handle data, unloaded modules, the later `MINIDUMP_MISC_INFO` forms and
//! the dump types' extra streams are not written (each `DumpType` bit is
//! accepted). Only the calling process can be dumped; another process
//! is `ERROR_NOT_SUPPORTED` (inferred). A dump is written at the file's
//! start, as the handle's own position is not used (inferred).

use guest_common::field;
use guest_common::ptr::{self, GuestPtr, addr_of, set_last_error};
use nt_types::Ptr;
use nt_types::SPtr;
use nt_types::abi::{
    ExceptionPointers, ExceptionRecord, IoStatusBlock, KernelUserTimes, LdrDataTableEntry, MemoryBasicInformation, Peb,
    PebLdrData, Teb,
};
use nt_types::memory::PROCESS_TIMES;
use pe_core::image::ImageDosHeader;

use crate::imports;

const TRUE: u32 = 1;
const FALSE: u32 = 0;
const ERROR_INVALID_PARAMETER: u32 = 87;
const ERROR_NOT_SUPPORTED: u32 = 50;
const ERROR_WRITE_FAULT: u32 = 29;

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
/// The most modules listed.
const MAX_MODULES: usize = 512;
/// `sizeof(CONTEXT)`, `MINIDUMP_MODULE`, `MINIDUMP_THREAD`.
const CONTEXT_SIZE: u32 = size_of::<Context>() as u32;
const MODULE_SIZE: u32 = 108;
const THREAD_SIZE: u32 = 48;

/// What an x64 process's dump has.
#[cfg(not(target_arch = "x86"))]
mod machine {
    use guest_common::field;
    use guest_common::ptr::GuestPtr;
    pub use nt_types::abi::Context;
    pub use pe_core::image::ImageNtHeaders64 as ImageNtHeaders;

    /// `PROCESSOR_ARCHITECTURE_AMD64`.
    pub const ARCHITECTURE: u16 = 9;

    /// `MINIDUMP_EXCEPTION_INFORMATION` at `at`, packed at 4: `ThreadId` and
    /// `ExceptionPointers` (`ClientPointers` is not used).
    pub fn exception(at: u64) -> (u32, u64) {
        let words = GuestPtr::<[u32; 4]>::new(at).read();
        (words[0], u64::from(words[1]) | u64::from(words[2]) << 32)
    }

    pub fn stack_pointer(context: u64) -> u64 {
        field!(GuestPtr::<Context>::new(context), Context.rsp).read()
    }

    /// `ProcessorLevel` and `ProcessorRevision`, then the `CPU_INFORMATION`.
    pub fn cpu() -> ([u16; 2], [u32; 6]) {
        ([0; 2], [0; 6])
    }
}

/// What a 32-bit process's dump has (D1193).
#[cfg(target_arch = "x86")]
mod machine {
    use core::arch::x86::__cpuid;
    use guest_common::field;
    use guest_common::ptr::GuestPtr;
    pub use nt_types::abi::Context32 as Context;
    pub use pe_core::image::ImageNtHeaders32 as ImageNtHeaders;

    /// `PROCESSOR_ARCHITECTURE_INTEL`.
    pub const ARCHITECTURE: u16 = 0;

    /// As the x64 one, with a 4-byte pointer.
    pub fn exception(at: u64) -> (u32, u64) {
        let words = GuestPtr::<[u32; 2]>::new(at).read();
        (words[0], u64::from(words[1]))
    }

    pub fn stack_pointer(context: u64) -> u64 {
        u64::from(field!(GuestPtr::<Context>::new(context), Context.esp).read())
    }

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

use machine::{Context, ImageNtHeaders};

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

/// The dump file: writes at given offsets, remembering a failure.
struct File {
    handle: u64,
    ok: bool,
}

impl File {
    fn write_at(&mut self, offset: u64, data: &[u8]) {
        self.write_raw(offset, data.as_ptr() as u64, data.len() as u32);
    }
    fn write_raw(&mut self, offset: u64, addr: u64, len: u32) {
        if !self.ok || len == 0 {
            return;
        }
        let mut iosb = IoStatusBlock::default();
        let mut at = offset;
        let s = imports::NtWriteFile(self.handle, 0, 0, 0, addr_of(&mut iosb), addr, len, addr_of(&mut at), 0);
        self.ok = s == 0 && iosb.information == nt_types::narrow(u64::from(len));
    }
}

/// A `MINIDUMP_LOCATION_DESCRIPTOR`.
fn location<const N: usize>(b: &mut Bytes<N>, size: u32, rva: u32) {
    b.u32(size).u32(rva);
}

/// The loaded modules: base, size, `LDR_DATA_TABLE_ENTRY` address.
fn modules(out: &mut [(u64, u32, u64); MAX_MODULES]) -> usize {
    let mut n = 0;
    let mut cookie = 0u64;
    let locked = imports::LdrLockLoaderLock(0, 0, addr_of(&mut cookie)) == 0;
    let ldr = GuestPtr::<PebLdrData>::new(nt_types::wide(field!(ptr::peb(), Peb.ldr).read()));
    let head = field!(ldr, PebLdrData.in_load_order_module_list).addr();
    let mut link = ptr::read_ptr(head);
    while link != head && link != 0 && n < MAX_MODULES {
        let e = GuestPtr::<LdrDataTableEntry>::new(link);
        out[n] = (
            nt_types::wide(field!(e, LdrDataTableEntry.dll_base).read()),
            field!(e, LdrDataTableEntry.size_of_image).read(),
            link,
        );
        n += 1;
        link = ptr::read_ptr(link);
    }
    if locked {
        imports::LdrUnlockLoaderLock(0, cookie);
    }
    n
}

/// A module's checksum and time stamp from its headers.
fn stamps(base: u64) -> (u32, u32) {
    let dos = GuestPtr::<ImageDosHeader>::new(base).read();
    if dos.e_magic != 0x5A4D {
        return (0, 0);
    }
    let nt = GuestPtr::<ImageNtHeaders>::new(base + u64::from(dos.e_lfanew)).read();
    (nt.optional_header.check_sum, nt.file_header.time_date_stamp)
}

/// `BOOL MiniDumpWriteDump(HANDLE hProcess, DWORD ProcessId, HANDLE hFile,
/// MINIDUMP_TYPE DumpType, PMINIDUMP_EXCEPTION_INFORMATION ExceptionParam,
/// PMINIDUMP_USER_STREAM_INFORMATION UserStreamParam,
/// PMINIDUMP_CALLBACK_INFORMATION CallbackParam)`: the user streams and the
/// callback are not used (inferred).
#[unsafe(no_mangle)]
pub extern "system" fn MiniDumpWriteDump(
    _process: SPtr,
    pid: u32,
    file: SPtr,
    dump_type: u32,
    exception: Ptr,
    _user: Ptr,
    _callback: Ptr,
) -> u32 {
    let file = nt_types::wide_s(file);
    let exception = nt_types::wide(exception);
    if file == 0 {
        set_last_error(ERROR_INVALID_PARAMETER);
        return FALSE;
    }
    let teb = GuestPtr::<Teb>::new(ptr::teb());
    let me = field!(teb, Teb.client_id).read();
    if u64::from(pid) != nt_types::wide(me.unique_process) {
        set_last_error(ERROR_NOT_SUPPORTED);
        return FALSE;
    }
    // The excepting thread and its context, or this thread's own.
    let mut captured = Context::default();
    let (thread_id, record, context) = if exception != 0 {
        let (thread, pointers) = machine::exception(exception);
        let p = GuestPtr::<ExceptionPointers>::new(pointers).read();
        (thread, nt_types::wide(p.exception_record), nt_types::wide(p.context_record))
    } else {
        imports::RtlCaptureContext(addr_of(&mut captured));
        (me.unique_thread as u32, 0, addr_of(&mut captured))
    };
    let rsp = machine::stack_pointer(context);
    let mut mbi = MemoryBasicInformation::default();
    let stack_len = if imports::NtQueryVirtualMemory(
        u64::MAX,
        rsp,
        0,
        addr_of(&mut mbi),
        size_of::<MemoryBasicInformation>() as u64,
        0,
    ) == 0
    {
        let end = nt_types::wide(mbi.base_address) + nt_types::wide(mbi.region_size);
        end.saturating_sub(rsp).min(STACK_MAX)
    } else {
        0
    };
    let mut list = [(0u64, 0u32, 0u64); MAX_MODULES];
    let n = modules(&mut list);
    let peb = ptr::peb();

    // Layout.
    let streams: u32 = if record != 0 { 6 } else { 5 };
    let dir = 32u32;
    let sysinfo = dir + 12 * streams;
    let csd = sysinfo + 56;
    let misc = (csd + 8 + 3) & !3;
    let exc = misc + 24;
    let ctx = (exc + if record != 0 { 168 } else { 0 } + 15) & !15;
    let threads = ctx + CONTEXT_SIZE;
    let module_list = threads + 4 + THREAD_SIZE;
    let names = module_list + 4 + MODULE_SIZE * n as u32;
    let mut f = File { handle: file, ok: true };
    // The names first, to learn where the memory list goes.
    let mut name_rvas = [0u32; MAX_MODULES];
    let mut at = names;
    for (i, &(_, _, entry)) in list[..n].iter().enumerate() {
        let name = field!(GuestPtr::<LdrDataTableEntry>::new(entry), LdrDataTableEntry.full_dll_name).read();
        let len = u32::from(name.length);
        name_rvas[i] = at;
        let mut b = Bytes::<64>::new();
        b.u32(len);
        f.write_at(u64::from(at), b.bytes());
        f.write_raw(u64::from(at) + 4, name.buffer.addr(), len);
        f.write_at(u64::from(at) + 4 + u64::from(len), &[0, 0]);
        at = (at + 4 + len + 2 + 3) & !3;
    }
    let memory_list = at;
    let stack = memory_list + 4 + 16;

    // The header and directory.
    let mut b = Bytes::<64>::new();
    b.u32(SIGNATURE).u32(VERSION).u32(streams).u32(dir).u32(0);
    let mut now = 0u64;
    imports::NtQuerySystemTime(addr_of(&mut now));
    let unix = (now / TICKS).saturating_sub(EPOCH_1970);
    b.u32(unix as u32).u64(u64::from(dump_type));
    f.write_at(0, b.bytes());
    let mut d = Bytes::<96>::new();
    let mut entries = [
        (SYSTEM_INFO, 56, sysinfo),
        (THREAD_LIST, 4 + THREAD_SIZE, threads),
        (MODULE_LIST, 4 + MODULE_SIZE * n as u32, module_list),
        (MEMORY_LIST, 4 + 16, memory_list),
        (MISC_INFO, 24, misc),
        (EXCEPTION, 168, exc),
    ];
    let used = streams as usize;
    for e in &mut entries[..used] {
        d.u32(e.0);
        location(&mut d, e.1, e.2);
    }
    f.write_at(u64::from(dir), d.bytes());

    // MINIDUMP_SYSTEM_INFO and its empty CSD string.
    let mut s = Bytes::<64>::new();
    let (part, cpu) = machine::cpu();
    s.u16(machine::ARCHITECTURE).u16(part[0]).u16(part[1]);
    s.put(&[field!(peb, Peb.number_of_processors).read().min(255) as u8, 1]);
    s.u32(field!(peb, Peb.os_major_version).read())
        .u32(field!(peb, Peb.os_minor_version).read())
        .u32(u32::from(field!(peb, Peb.os_build_number).read()))
        .u32(field!(peb, Peb.os_platform_id).read())
        .u32(csd)
        .u16(0)
        .u16(0);
    for v in cpu {
        s.u32(v);
    }
    f.write_at(u64::from(sysinfo), s.bytes());
    f.write_at(u64::from(csd), &[0; 6]);

    // MINIDUMP_MISC_INFO: the process id and times (Learn's first form).
    let mut times = KernelUserTimes::default();
    let timed = imports::NtQueryInformationProcess(
        u64::MAX,
        PROCESS_TIMES,
        addr_of(&mut times),
        size_of::<KernelUserTimes>() as u32,
        0,
    ) == 0;
    let mut m = Bytes::<64>::new();
    m.u32(24).u32(if timed { MISC1_PROCESS_ID | MISC1_PROCESS_TIMES } else { MISC1_PROCESS_ID }).u32(pid);
    let secs = |t: i64| (t.max(0) as u64 / TICKS) as u32;
    let created = (times.create_time.max(0) as u64 / TICKS).saturating_sub(EPOCH_1970) as u32;
    m.u32(created).u32(secs(times.user_time)).u32(secs(times.kernel_time));
    f.write_at(u64::from(misc), m.bytes());

    // MINIDUMP_EXCEPTION_STREAM.
    if record != 0 {
        let r = GuestPtr::<ExceptionRecord>::new(record).read();
        let mut e = Bytes::<168>::new();
        e.u32(thread_id).u32(0);
        e.u32(r.exception_code)
            .u32(r.exception_flags)
            .u64(nt_types::wide(r.exception_record))
            .u64(nt_types::wide(r.exception_address))
            .u32(r.number_parameters)
            .u32(0);
        for v in r.exception_information {
            e.u64(nt_types::wide(v));
        }
        e.u32(CONTEXT_SIZE).u32(ctx);
        f.write_at(u64::from(exc), e.bytes());
    }
    f.write_raw(u64::from(ctx), context, CONTEXT_SIZE);

    // MINIDUMP_THREAD_LIST: the one thread.
    let teb_addr = if u64::from(thread_id) == nt_types::wide(me.unique_thread) { ptr::teb() } else { 0 };
    let mut t = Bytes::<64>::new();
    t.u32(1).u32(thread_id).u32(0).u32(0).u32(0).u64(teb_addr);
    t.u64(rsp).u32(stack_len as u32).u32(stack);
    t.u32(CONTEXT_SIZE).u32(ctx);
    f.write_at(u64::from(threads), t.bytes());

    // MINIDUMP_MODULE_LIST.
    let mut c = Bytes::<64>::new();
    c.u32(n as u32);
    f.write_at(u64::from(module_list), c.bytes());
    for (i, &(base, size, _)) in list[..n].iter().enumerate() {
        let (sum, stamp) = stamps(base);
        let mut m = Bytes::<MODULE_SIZE_USIZE>::new();
        m.u64(base).u32(size).u32(sum).u32(stamp).u32(name_rvas[i]);
        // VS_FIXEDFILEINFO, CvRecord, MiscRecord, Reserved0, Reserved1.
        m.zeros(52 + 8 + 8 + 8 + 8);
        f.write_at(u64::from(module_list) + 4 + u64::from(MODULE_SIZE) * i as u64, m.bytes());
    }

    // MINIDUMP_MEMORY_LIST: the stack.
    let mut l = Bytes::<64>::new();
    l.u32(1).u64(rsp).u32(stack_len as u32).u32(stack);
    f.write_at(u64::from(memory_list), l.bytes());
    f.write_raw(u64::from(stack), rsp, stack_len as u32);

    if f.ok {
        TRUE
    } else {
        set_last_error(ERROR_WRITE_FAULT);
        FALSE
    }
}

const MODULE_SIZE_USIZE: usize = MODULE_SIZE as usize;
