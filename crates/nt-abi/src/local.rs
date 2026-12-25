//! Decoding of the `Local` calls (plan §2, principle 2): the virtual-memory
//! calls and the loader's `Ldr*` calls. The guest runtime handles them in
//! the guest process; they are compatibility, not a security boundary. They
//! are decoded here anyway, so that guest arguments are copied in exactly
//! once and in one place, and the decoder fuzz target covers them.

use guest_mem::{GuestMemory, GuestMemoryExt, GuestPtr};
use nt_types::abi::{
    ClientId, CountedReasonContextHead, MemAddressRequirements, MemExtendedParameter, Plain, TimerBasicInformation,
    TimerSetCoalescableTimerInfo, UserApcRecord,
};
use nt_types::{Class, Handle, NtStatus, RawCall, Sysno};

use crate::platform::{Callback, Request};
use crate::{io_status_ptr, out_ptr, read_ansi_string, read_unicode_string};

/// The action of `MinwineUserApcFrame` (D252): 0 leaves, 1 enters an APC
/// dispatch frame of the calling thread; 2 asks whether one is on its stack.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ApcFrame {
    Leave,
    Enter,
    Query,
}

/// A decoded local request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LocalRequest {
    Window(crate::window::Request),
    Platform(Request),
    Callback(Callback),
    /// `NtAllocateVirtualMemory(ProcessHandle, *BaseAddress, ZeroBits,
    /// *RegionSize, AllocationType, Protect)`. `base` and `size` are the
    /// values read from the in/out pointers.
    AllocateVirtualMemory {
        process: Handle,
        base_ptr: GuestPtr<u64>,
        base: u64,
        zero_bits: u64,
        size_ptr: GuestPtr<u64>,
        size: u64,
        allocation_type: u32,
        protect: u32,
    },
    /// `NtAllocateVirtualMemoryEx(ProcessHandle, *BaseAddress, *RegionSize,
    /// AllocationType, PageProtection, ExtendedParameters, ParameterCount)`
    /// (D838): the extended parameters copied in and checked for shape.
    AllocateVirtualMemoryEx {
        process: Handle,
        base_ptr: GuestPtr<u64>,
        base: u64,
        size_ptr: GuestPtr<u64>,
        size: u64,
        allocation_type: u32,
        protect: u32,
        extended: ExtendedAllocation,
    },
    /// `NtFreeVirtualMemory(ProcessHandle, *BaseAddress, *RegionSize,
    /// FreeType)`.
    FreeVirtualMemory {
        process: Handle,
        base_ptr: GuestPtr<u64>,
        base: u64,
        size_ptr: GuestPtr<u64>,
        size: u64,
        free_type: u32,
    },
    /// `NtProtectVirtualMemory(ProcessHandle, *BaseAddress, *RegionSize,
    /// NewProtect, *OldProtect)`.
    ProtectVirtualMemory {
        process: Handle,
        base_ptr: GuestPtr<u64>,
        base: u64,
        size_ptr: GuestPtr<u64>,
        size: u64,
        new_protect: u32,
        old_protect: GuestPtr<u32>,
    },
    /// `NtQueryVirtualMemory(ProcessHandle, BaseAddress, Class, Buffer,
    /// Length, *ReturnLength)`.
    QueryVirtualMemory {
        process: Handle,
        address: u64,
        class: u32,
        buffer: GuestPtr<u8>,
        length: u64,
        return_length: Option<GuestPtr<u64>>,
    },
    /// `LdrLoadDll(DllPath, DllCharacteristics, DllName, *DllHandle)`.
    /// `search_flags` are the `LOAD_LIBRARY_SEARCH_*` flags when `DllPath`
    /// carries them (its low bit set); otherwise a non-NULL `DllPath` is a
    /// NUL-terminated `;`-separated directory list, `dll_path` (D908: ntdll
    /// passes the DLL directory of `SetDllDirectory` this way).
    /// `characteristics` is `*DllCharacteristics`, 0 when NULL.
    LoadDll {
        search_flags: Option<u32>,
        dll_path: Option<Vec<u16>>,
        characteristics: u32,
        name: Vec<u16>,
        handle_out: GuestPtr<u64>,
    },
    /// `LdrUnloadDll(DllHandle)`.
    UnloadDll {
        base: u64,
    },
    /// `LdrShutdownProcess()`.
    ShutdownProcess,
    /// `LdrAddRefDll(Flags, DllHandle)`.
    AddRefDll {
        flags: u32,
        base: u64,
    },
    /// `LdrDisableThreadCalloutsForDll(DllHandle)`.
    DisableThreadCallouts {
        base: u64,
    },
    /// The runtime's private call from a fail-closed import thunk (D54).
    FailClosedThunk {
        id: u32,
    },
    /// `NtQuerySystemTime(*SystemTime)`.
    QuerySystemTime {
        time_out: GuestPtr<u64>,
    },
    /// `NtQueryPerformanceCounter(*Counter, *Frequency)`.
    QueryPerformanceCounter {
        counter_out: GuestPtr<u64>,
        frequency_out: Option<GuestPtr<u64>>,
    },
    /// `NtFlushInstructionCache(ProcessHandle, BaseAddress, Length)`.
    FlushInstructionCache {
        process: Handle,
    },
    /// `LdrGetDllHandle(DllPath, DllCharacteristics, DllName, *DllHandle)`.
    GetDllHandle {
        name: Vec<u16>,
        handle_out: GuestPtr<u64>,
    },
    /// `LdrGetProcedureAddress(DllHandle, ProcedureName, ProcedureNumber,
    /// *ProcedureAddress)`. `name` is `None` for a lookup by ordinal.
    GetProcedureAddress {
        module: u64,
        name: Option<Vec<u8>>,
        ordinal: u32,
        address_out: GuestPtr<u64>,
    },
    /// `NtCreateThreadEx(ThreadHandle, DesiredAccess, ObjectAttributes,
    /// ProcessHandle, StartRoutine, Argument, CreateFlags, ZeroBits,
    /// StackSize, MaximumStackSize, AttributeList)` (D71). `attributes` are
    /// the `OBJECT_ATTRIBUTES` flags; the attribute list's client-id and
    /// TEB outputs are the only attributes taken.
    CreateThread(CreateThread),
    /// `NtDelayExecution(Alertable, DelayInterval)`: the `BOOLEAN` and the
    /// `LARGE_INTEGER`. An alertable delay runs user APCs (D245).
    Delay {
        alertable: bool,
        interval: i64,
    },
    /// `NtQueueApcThread(ThreadHandle, ApcRoutine, ApcArgument1,
    /// ApcArgument2, ApcArgument3)` (D245): guest values only; the routine
    /// is checked against the loaded images by the runtime.
    QueueApc {
        thread: Handle,
        routine: u64,
        arguments: [u64; 3],
    },
    /// `NtQueueApcThreadEx(ThreadHandle, UserApcReserveHandle, ApcRoutine,
    /// ApcArgument1, ApcArgument2, ApcArgument3)` (D349).
    QueueApcEx {
        thread: Handle,
        reserve: u64,
        routine: u64,
        arguments: [u64; 3],
    },
    /// `NtYieldExecution()`.
    Yield,
    /// `NtFlushProcessWriteBuffers()` (D832).
    FlushProcessWriteBuffers,
    /// `NtTestAlert()` (D246): take the calling thread's alert, or run its
    /// user APCs.
    TestAlert,
    /// `MinwineNextUserApc(Apc)` (D249): take the calling thread's oldest
    /// user APC into the 32-byte record at `apc` (routine, then its three
    /// arguments; [`UserApcRecord`], D705), for ntdll to call.
    NextUserApc {
        apc: GuestPtr<UserApcRecord>,
    },
    /// `MinwineUserApcFrame(Action)` (D252): enter or leave an APC dispatch
    /// frame of the calling thread, or ask whether one is on its stack.
    UserApcFrame {
        action: ApcFrame,
    },
    /// `NtSetTimer(TimerHandle, DueTime, TimerApcRoutine, TimerContext,
    /// ResumeTimer, Period, PreviousState)` (D253): `due` is `*DueTime`
    /// (negative relative, else an absolute system time), `period` in
    /// milliseconds (0 for one expiry). The routine is checked against the
    /// loaded images by the runtime, as an APC's is.
    SetTimer {
        timer: Handle,
        due: i64,
        routine: u64,
        context: u64,
        resume: bool,
        period: u32,
        previous: Option<GuestPtr<u8>>,
    },
    /// `MinwineCreateProcess(Request)` (D278): the request block, copied in.
    CreateProcess(CreateProcess),
    /// `NtQueryTimer(TimerHandle, TimerInformationClass, TimerInformation,
    /// TimerInformationLength, ReturnLength)` (D345): class 0
    /// (`TimerBasicInformation`, 16 bytes) only, checked by the decoder.
    QueryTimer {
        timer: Handle,
        buffer: GuestPtr<TimerBasicInformation>,
        return_length: Option<GuestPtr<u32>>,
    },
    /// `NtSetTimerEx(TimerHandle, TimerSetInformationClass,
    /// TimerSetInformation, TimerSetInformationLength)` (D345): class 0's
    /// `TIMER_SET_COALESCABLE_TIMER_INFO`, copied in. `wake` is a valid
    /// `WakeContext`; the tolerable delay is not kept.
    SetTimerEx {
        timer: Handle,
        due: i64,
        routine: u64,
        context: u64,
        wake: bool,
        period: u32,
        previous: Option<GuestPtr<u8>>,
    },
    /// `NtSetTimer2(TimerHandle, DueTime, Period, Parameters)` (D345): the
    /// due time as `NtSetTimer`'s, the period in 100 ns units (none when
    /// NULL or not positive).
    SetTimer2 {
        timer: Handle,
        due: i64,
        period: u64,
    },
    /// `NtSetTimerResolution(DesiredTime, SetResolution, ActualTime)`
    /// (D345): the `ULONG` output is required.
    SetTimerResolution {
        desired: u32,
        set: bool,
        current: GuestPtr<u32>,
    },
    /// `NtCancelTimer2(TimerHandle, Parameters)` (D345).
    CancelTimer2 {
        timer: Handle,
    },
    /// `NtCancelTimer(TimerHandle, CurrentState)` (D253).
    CancelTimer {
        timer: Handle,
        current: Option<GuestPtr<u8>>,
    },
    /// `NtWaitForAlertByThreadId(Address, Timeout)`.
    WaitForAlert {
        address: u64,
        timeout: Option<i64>,
    },
    /// `NtAlertThreadByThreadId(ThreadId)`.
    AlertThread {
        thread_id: u64,
    },
    /// `LdrShutdownThread()`.
    ShutdownThread,
    /// `LdrLockLoaderLock(Flags, Disposition, Cookie)`.
    LockLoaderLock {
        flags: u32,
        disposition: Option<GuestPtr<u32>>,
        cookie: GuestPtr<u64>,
    },
    /// `LdrUnlockLoaderLock(Flags, Cookie)`.
    UnlockLoaderLock {
        flags: u32,
        cookie: u64,
    },
    /// `NtMapViewOfSection(SectionHandle, ProcessHandle, *BaseAddress,
    /// ZeroBits, CommitSize, *SectionOffset, *ViewSize, InheritDisposition,
    /// AllocationType, Win32Protect)` (D170). `base`, `offset` and `size`
    /// are the values read from the in/out pointers (`offset` 0 when
    /// `SectionOffset` is NULL). `CommitSize` is checked against the computed view.
    MapViewOfSection(MapView),
    /// `NtUnmapViewOfSection(ProcessHandle, BaseAddress)`.
    UnmapViewOfSection {
        process: Handle,
        base: u64,
    },
    /// `NtFlushVirtualMemory(ProcessHandle, *BaseAddress, *RegionSize,
    /// IoStatusBlock)`.
    FlushVirtualMemory {
        process: Handle,
        base_ptr: GuestPtr<u64>,
        base: u64,
        size_ptr: GuestPtr<u64>,
        size: u64,
        io_status: GuestPtr<crate::IoStatusBlock>,
    },
    /// `NtGetWriteWatch(ProcessHandle, Flags, BaseAddress, RegionSize,
    /// UserAddressArray, EntriesInUserAddressArray, Granularity)` (D730).
    /// Guest values only: the runtime checks them in Windows' order and
    /// reads `*EntriesInUserAddressArray` itself, after the checks that come
    /// first (`addresses`, `count` and `granularity` are guest pointers).
    GetWriteWatch {
        process: Handle,
        flags: u32,
        base: u64,
        size: u64,
        addresses: u64,
        count: u64,
        granularity: u64,
    },
    /// `MinwineVulkan(Command, Block, Result)` (D754): a command index of
    /// `nt_types::vulkan::COMMANDS`, its argument block copied in, and the
    /// slot its result goes to.
    Vulkan {
        command: u16,
        block: [u64; nt_types::vulkan::BLOCK_SLOTS],
        result: GuestPtr<u64>,
    },
    /// `MinwineExtension(Extension, Operation, Block, BlockSize, Result)`
    /// (D837): a host extension's id, an operation the extension defines,
    /// its argument block copied in (at most
    /// [`nt_types::extension::MAX_BLOCK`] bytes), and the slot its result
    /// goes to.
    Extension {
        extension: u32,
        operation: u64,
        block: Vec<u8>,
        result: GuestPtr<u64>,
    },
    /// `NtResetWriteWatch(ProcessHandle, BaseAddress, RegionSize)` (D730).
    ResetWriteWatch {
        process: Handle,
        base: u64,
        size: u64,
    },
    /// `NtReadVirtualMemory(ProcessHandle, BaseAddress, Buffer,
    /// NumberOfBytesToRead, NumberOfBytesRead)` (D988). Guest values only:
    /// the runtime checks them against the address space in Windows' order.
    ReadVirtualMemory {
        process: Handle,
        address: u64,
        buffer: u64,
        length: u64,
        bytes_read: u64,
    },
    /// `NtWriteVirtualMemory(ProcessHandle, BaseAddress, Buffer,
    /// NumberOfBytesToWrite, NumberOfBytesWritten)` (D1111). Guest values
    /// only, as [`LocalRequest::ReadVirtualMemory`].
    WriteVirtualMemory {
        process: Handle,
        address: u64,
        buffer: u64,
        length: u64,
        bytes_written: u64,
    },
    /// `NtLockVirtualMemory` (`lock`) and `NtUnlockVirtualMemory`
    /// `(ProcessHandle, BaseAddress*, RegionSize*, MapType)` (D1111).
    LockVirtualMemory {
        lock: bool,
        process: Handle,
        base_ptr: GuestPtr<u64>,
        base: u64,
        size_ptr: GuestPtr<u64>,
        size: u64,
        map_type: u32,
    },
    /// `NtSetInformationVirtualMemory(VmPrefetchInformation)` (D1111): the
    /// ranges to bring in, copied once.
    PrefetchVirtualMemory {
        process: Handle,
        ranges: Vec<nt_types::procinfo::MemoryRange>,
    },
    /// `MinwineAdviseVirtualMemory(Operation, BaseAddress, Size)` (D1111):
    /// `nt_types::procinfo::advise`.
    AdviseVirtualMemory {
        operation: u32,
        base: u64,
        size: u64,
    },
    /// `NtCreateUserProcess` (D991), decoded.
    CreateUserProcess(CreateUserProcess),
    /// `MinwineDebugReport(ExceptionRecord, Context, How)` (D1326):
    /// the addresses of ntdll's own `EXCEPTION_RECORD` and `CONTEXT`, in the
    /// caller's width, which the runtime reads.
    DebugReport {
        record: u64,
        context: u64,
        /// `nt_types::debug::report`.
        how: u32,
    },
}

/// `NtCreateUserProcess(ProcessHandle, ThreadHandle, ProcessDesiredAccess,
/// ThreadDesiredAccess, ProcessObjectAttributes, ThreadObjectAttributes,
/// ProcessFlags, ThreadFlags, ProcessParameters, CreateInfo,
/// AttributeList)` (D991): the launch it asks for, as `MinwineCreateProcess`'s
/// (its `block` is unused), and where its outputs go.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CreateUserProcess {
    pub request: CreateProcess,
    pub process_out: GuestPtr<u64>,
    pub thread_out: GuestPtr<u64>,
    /// The `PS_CREATE_INFO`, its size checked.
    pub create_info: u64,
    /// The address of `PS_ATTRIBUTE_CLIENT_ID`'s `CLIENT_ID`, when asked
    /// for.
    pub client_id: Option<u64>,
}

/// `MinwineCreateProcess`'s request block (D278,
/// `nt_types::create_process`), decoded: every string copied once.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CreateProcess {
    /// The block, where the outputs go.
    pub block: GuestPtr<nt_types::create_process::CreateProcessRequest>,
    pub image: Vec<u16>,
    pub command_line: Vec<u16>,
    /// The whole block, its double NUL included.
    pub environment: Vec<u16>,
    pub current_directory: Vec<u16>,
    pub creation_flags: u32,
    pub startup_flags: u32,
    /// `STARTUPINFO.wShowWindow` with `STARTF_USESHOWWINDOW` (D1138).
    pub show_window: Option<u16>,
    /// `create_process::FLAG_*`.
    pub flags: u32,
    /// The handle list attribute's handles, when present.
    pub handle_list: Option<Vec<Handle>>,
    pub std_handles: [Handle; 3],
    /// The pseudoconsole attribute's `HPCON`, when present (D655 item 4).
    pub pseudoconsole: Option<u64>,
    /// `STARTUPINFO.lpReserved2`'s `cbReserved2` bytes, when present
    /// (D674 item 7): never empty.
    pub runtime_data: Option<Vec<u8>>,
    /// The parent process attribute's handle, when present (D1110).
    pub parent_process: Option<Handle>,
    /// The job list attribute's jobs, in order (D1110).
    pub job_list: Vec<Handle>,
    /// The debug object the child reports to (D1326).
    pub debug_object: Option<Handle>,
}

fn read_units(mem: &dyn GuestMemory, addr: u64, len: u32, max: u32) -> Result<Vec<u16>, NtStatus> {
    if len > max {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    if len == 0 {
        return Ok(Vec::new());
    }
    if addr == 0 {
        return Err(NtStatus::ACCESS_VIOLATION);
    }
    let bytes = mem.read_vec(addr, len as usize * 2)?;
    Ok(bytes.as_chunks::<2>().0.iter().map(|&c| u16::from_le_bytes(c)).collect())
}

fn decode_create_process(mem: &dyn GuestMemory, block: u64) -> Result<CreateProcess, NtStatus> {
    use nt_types::create_process::{self as cp, CreateProcessRequest};
    let ptr = out_ptr::<CreateProcessRequest>(block, 8)?;
    // Copied in once: everything below checks and follows this copy only.
    let r = mem.read_pod(ptr)?;
    let flags = r.flags;
    if flags & !cp::FLAGS_VALID != 0 {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    let image = read_units(mem, r.image, r.image_len, cp::MAX_STRING)?;
    let command_line = read_units(mem, r.command_line, r.command_line_len, cp::MAX_STRING)?;
    let environment = read_units(mem, r.environment, r.environment_len, cp::MAX_ENVIRONMENT)?;
    let current_directory = read_units(mem, r.current_directory, r.current_directory_len, cp::MAX_STRING)?;
    // The environment block ends with its double NUL (an empty one is two
    // NULs); a path is never empty.
    if image.is_empty() || current_directory.is_empty() || !environment.ends_with(&[0, 0]) {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    let count = r.handle_count;
    let handle_list = if flags & cp::FLAG_HANDLE_LIST != 0 {
        if count > cp::MAX_HANDLES {
            return Err(NtStatus::INVALID_PARAMETER);
        }
        let list = r.handle_list;
        if count != 0 && list == 0 {
            return Err(NtStatus::ACCESS_VIOLATION);
        }
        let bytes = if count == 0 { Vec::new() } else { mem.read_vec(list, count as usize * 8)? };
        Some(bytes.as_chunks::<8>().0.iter().map(|&c| Handle(u64::from_le_bytes(c))).collect())
    } else {
        None
    };
    // wShowWindow is a WORD (D1138).
    let show = u16::try_from(r.show_window).map_err(|_| NtStatus::INVALID_PARAMETER)?;
    // The debug object (D1326), given with its flag only.
    let debug_object = (flags & cp::FLAG_DEBUG_OBJECT != 0).then_some(Handle(u64::from(r.debug_object)));
    if debug_object.is_none() && r.debug_object != 0 {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    // The runtime data (D674 item 7): 1 to 65,535 bytes.
    let runtime_data = if flags & cp::FLAG_RUNTIME_DATA != 0 {
        let len = r.runtime_data_len;
        if len == 0 || len > cp::MAX_RUNTIME_DATA {
            return Err(NtStatus::INVALID_PARAMETER);
        }
        if r.runtime_data == 0 {
            return Err(NtStatus::ACCESS_VIOLATION);
        }
        Some(mem.read_vec(r.runtime_data, len as usize)?)
    } else {
        None
    };
    // The job list (D1110): 1 to MAX_JOBS handles.
    let job_list = if flags & cp::FLAG_JOB_LIST != 0 {
        let count = r.job_count;
        if count == 0 || count > cp::MAX_JOBS {
            return Err(NtStatus::INVALID_PARAMETER);
        }
        if r.job_list == 0 {
            return Err(NtStatus::ACCESS_VIOLATION);
        }
        let bytes = mem.read_vec(r.job_list, count as usize * 8)?;
        bytes.as_chunks::<8>().0.iter().map(|&c| Handle(u64::from_le_bytes(c))).collect()
    } else {
        Vec::new()
    };
    Ok(CreateProcess {
        block: ptr,
        image,
        command_line,
        environment,
        current_directory,
        creation_flags: r.creation_flags,
        startup_flags: r.startup_flags,
        show_window: (r.startup_flags & cp::STARTF_USESHOWWINDOW != 0).then_some(show),
        flags,
        handle_list,
        std_handles: r.std_handles.map(Handle),
        pseudoconsole: (flags & cp::FLAG_PSEUDOCONSOLE != 0).then_some(r.pseudoconsole),
        runtime_data,
        parent_process: (flags & cp::FLAG_PARENT_PROCESS != 0).then_some(Handle(r.parent_process)),
        job_list,
        debug_object,
    })
}

/// `NtSetInformationVirtualMemory(ProcessHandle, VmInformationClass,
/// NumberOfEntries, VirtualAddresses, VmInformation, VmInformationLength)`
/// (D1111). Only `VmPrefetchInformation` is served: a `ULONG` of flags that
/// must be 0 (documented for `PrefetchVirtualMemory`). The statuses for the
/// classes Windows has and minwine has not, and the order of the checks, are
/// inferred.
fn decode_prefetch(mem: &dyn GuestMemory, a: &[u64]) -> Result<LocalRequest, NtStatus> {
    use nt_types::procinfo::{self, MemoryRange};
    let class = a[1] as u32;
    if class > procinfo::VM_MAX_CLASS {
        return Err(NtStatus::INVALID_PARAMETER_2);
    }
    if class != procinfo::VM_PREFETCH_INFORMATION {
        return Err(NtStatus::NOT_SUPPORTED);
    }
    if a[2] == 0 || a[2] > procinfo::VM_MAX_RANGES {
        return Err(NtStatus::INVALID_PARAMETER_3);
    }
    if a[5] as u32 != 4 {
        return Err(NtStatus::INVALID_PARAMETER_6);
    }
    let list = out_ptr::<MemoryRange>(a[3], 8)?;
    if mem.read_u32(out_ptr::<u32>(a[4], 4)?.addr())? != 0 {
        return Err(NtStatus::INVALID_PARAMETER_5);
    }
    let ranges = (0..a[2] as usize).map(|i| mem.read_pod(list.add(i))).collect::<Result<Vec<_>, _>>()?;
    Ok(LocalRequest::PrefetchVirtualMemory { process: Handle(a[0]), ranges })
}

/// The most `PS_ATTRIBUTE`s read from one list.
const MAX_PS_ATTRIBUTES: u64 = 64;

/// An environment block at `addr`: `size` bytes when the parameters give
/// its size, else read up to its double NUL; cut after that double NUL,
/// which it must have.
fn read_environment(mem: &dyn GuestMemory, addr: u64, size: u64) -> Result<Vec<u16>, NtStatus> {
    use nt_types::create_process::MAX_ENVIRONMENT;
    if addr == 0 {
        // No block: an empty one.
        return Ok(vec![0, 0]);
    }
    let max = u64::from(MAX_ENVIRONMENT) * 2;
    let mut units: Vec<u16> = Vec::new();
    let end = |u: &[u16]| u.windows(2).position(|w| w == [0, 0]).map(|i| i + 2);
    if size != 0 {
        let n = size.min(max) as usize & !1;
        let bytes = mem.read_vec(addr, n)?;
        units = bytes.as_chunks::<2>().0.iter().map(|&c| u16::from_le_bytes(c)).collect();
    } else {
        // Page by page, nothing past the double NUL's page touched.
        let mut at = addr;
        while (units.len() as u64) * 2 < max {
            let chunk = (0x1000 - at % 0x1000).max(2) & !1;
            let bytes = mem.read_vec(at, chunk as usize)?;
            units.extend(bytes.as_chunks::<2>().0.iter().map(|&c| u16::from_le_bytes(c)));
            at += chunk;
            if end(&units).is_some() {
                break;
            }
        }
    }
    let n = end(&units).ok_or(NtStatus::INVALID_PARAMETER)?;
    units.truncate(n);
    Ok(units)
}

/// The UTF-16 units of a `UNICODE_STRING` read from the guest, at most
/// `max`.
fn unicode_units(mem: &dyn GuestMemory, s: nt_types::abi::UnicodeString, max: u32) -> Result<Vec<u16>, NtStatus> {
    read_units(mem, s.buffer.addr(), u32::from(s.length / 2), max)
}

/// `NtCreateUserProcess` (D991), in the order native run 50495258775 shows
/// on Windows 26100: the `PS_CREATE_INFO` (NULL is an access violation, a
/// size other than its own `STATUS_INVALID_PARAMETER`), then the attribute
/// list (no image name: `STATUS_INVALID_PARAMETER`), then the parameters
/// (not normalized: `STATUS_INVALID_PARAMETER`). The image name is an NT
/// path; only a `\??\` DOS path is served. The parameters give the command
/// line, the current directory, the environment, the standard handles and
/// `STARTUPINFO`'s flags, and the runtime data, as `CreateProcess`'s
/// request does; their console marker gives the console flags.
pub fn decode_create_user_process(mem: &dyn GuestMemory, a: &[u64]) -> Result<CreateUserProcess, NtStatus> {
    use nt_types::abi::RtlUserProcessParameters;
    use nt_types::create_process::{self as cp, user};
    let process_out = out_ptr::<u64>(a[0], 8)?;
    let thread_out = out_ptr::<u64>(a[1], 8)?;
    let (process_flags, thread_flags) = (a[6] as u32, a[7] as u32);
    let create_info = a[9];
    if create_info == 0 {
        return Err(NtStatus::ACCESS_VIOLATION);
    }
    if mem.read_u64(create_info)? != user::CREATE_INFO_SIZE {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    // The attribute list: TotalLength, then whole PS_ATTRIBUTEs.
    let list = a[10];
    let total = if list == 0 { 0 } else { mem.read_u64(list)? };
    let count = total.saturating_sub(user::ATTRIBUTE_LIST_HEADER) / user::ATTRIBUTE_SIZE;
    if count > MAX_PS_ATTRIBUTES {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    let (mut image, mut client_id, mut handle_list, mut debug_object) = (None, None, None, None);
    let entries = GuestPtr::<user::PsAttribute>::new(list.wrapping_add(user::ATTRIBUTE_LIST_HEADER));
    for i in 0..count as usize {
        let user::PsAttribute { attribute, size, value, .. } = mem.read_pod(entries.add(i))?;
        match attribute {
            user::ATTRIBUTE_IMAGE_NAME => {
                let len = u32::try_from(size / 2).map_err(|_| NtStatus::INVALID_PARAMETER)?;
                image = Some(read_units(mem, value, len, cp::MAX_STRING)?);
            }
            user::ATTRIBUTE_CLIENT_ID => {
                if size < 16 {
                    return Err(NtStatus::INVALID_PARAMETER);
                }
                client_id = Some(out_ptr::<u64>(value, 8)?.addr());
            }
            user::ATTRIBUTE_HANDLE_LIST => {
                let n = size / 8;
                if n > u64::from(cp::MAX_HANDLES) {
                    return Err(NtStatus::INVALID_PARAMETER);
                }
                let bytes = if n == 0 { Vec::new() } else { mem.read_vec(value, n as usize * 8)? };
                handle_list = Some(bytes.as_chunks::<8>().0.iter().map(|&c| Handle(u64::from_le_bytes(c))).collect());
            }
            // The debug object the process reports to (D1326).
            user::ATTRIBUTE_DEBUG_OBJECT => debug_object = Some(Handle(value)),
            // The creator as the parent is what every launch does.
            user::ATTRIBUTE_PARENT_PROCESS if value == Handle::CURRENT_PROCESS.0 => {}
            // No effect here: a priority class, an error mode.
            user::ATTRIBUTE_PRIORITY_CLASS | user::ATTRIBUTE_ERROR_MODE => {}
            _ => return Err(NtStatus::NOT_SUPPORTED),
        }
    }
    let image = image.ok_or(NtStatus::INVALID_PARAMETER)?;
    // `\??\C:\...`: the DOS path after the prefix.
    let prefix: Vec<u16> = r"\??\".encode_utf16().collect();
    let Some(dos) = image.strip_prefix(prefix.as_slice()) else { return Err(NtStatus::NOT_SUPPORTED) };
    if dos.is_empty() {
        return Err(NtStatus::OBJECT_NAME_INVALID);
    }
    // The parameters, copied in once.
    if a[8] == 0 {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    let p: RtlUserProcessParameters = mem.read_pod(GuestPtr::new(a[8]))?;
    if p.flags & RtlUserProcessParameters::FLAG_NORMALIZED == 0 {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    // The flags (phnt's names; D991's table).
    if process_flags & !user::PROCESS_DEFINED != 0 || thread_flags & !user::THREAD_DEFINED != 0 {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    if process_flags & !user::PROCESS_ACCEPTED != 0 || thread_flags & !user::THREAD_ACCEPTED != 0 {
        return Err(NtStatus::NOT_SUPPORTED);
    }
    let inherit_attr = |oa: u64| -> Result<bool, NtStatus> {
        if oa == 0 {
            return Ok(false);
        }
        let o = crate::read_object_attributes(mem, oa)?;
        if o.name.is_some() {
            return Err(NtStatus::OBJECT_NAME_INVALID);
        }
        Ok(o.attributes & nt_types::file::OBJ_INHERIT != 0)
    };
    let mut flags = 0;
    if inherit_attr(a[4])? {
        flags |= cp::FLAG_INHERIT_PROCESS_HANDLE;
    }
    if inherit_attr(a[5])? {
        flags |= cp::FLAG_INHERIT_THREAD_HANDLE;
    }
    if process_flags & user::PROCESS_INHERIT_HANDLES != 0 {
        flags |= cp::FLAG_INHERIT_HANDLES;
    }
    if handle_list.is_some() {
        flags |= cp::FLAG_HANDLE_LIST;
    }
    if debug_object.is_some() {
        flags |= cp::FLAG_DEBUG_OBJECT;
    }
    let mut creation_flags = cp::CREATE_UNICODE_ENVIRONMENT;
    if process_flags & user::PROCESS_NO_DEBUG_INHERIT != 0 {
        creation_flags |= cp::DEBUG_ONLY_THIS_PROCESS;
    }
    if thread_flags & user::THREAD_SUSPENDED != 0 {
        creation_flags |= cp::CREATE_SUSPENDED;
    }
    creation_flags |= match p.console_handle {
        user::CONSOLE_DETACHED => cp::DETACHED_PROCESS,
        user::CONSOLE_NEW => cp::CREATE_NEW_CONSOLE,
        user::CONSOLE_NO_WINDOW => cp::CREATE_NO_WINDOW,
        _ => 0,
    };
    let command_line = unicode_units(mem, p.command_line, cp::MAX_STRING)?;
    let current_directory = unicode_units(mem, p.current_directory.dos_path, cp::MAX_STRING)?;
    if current_directory.is_empty() {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    let environment = read_environment(mem, p.environment, p.environment_size)?;
    let runtime_data = match p.runtime_data.length {
        0 => None,
        n => {
            flags |= cp::FLAG_RUNTIME_DATA;
            Some(mem.read_vec(p.runtime_data.buffer.addr(), usize::from(n))?)
        }
    };
    let request = CreateProcess {
        block: GuestPtr::null(),
        image: dos.to_vec(),
        command_line,
        environment,
        current_directory,
        creation_flags,
        startup_flags: p.window_flags,
        show_window: (p.window_flags & cp::STARTF_USESHOWWINDOW != 0).then_some(p.show_window_flags as u16),
        flags,
        handle_list,
        std_handles: [Handle(p.standard_input), Handle(p.standard_output), Handle(p.standard_error)],
        pseudoconsole: None,
        runtime_data,
        parent_process: None,
        job_list: Vec::new(),
        debug_object,
    };
    Ok(CreateUserProcess { request, process_out, thread_out, create_info, client_id })
}

/// `NtMapViewOfSection`, decoded.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MapView {
    pub section: Handle,
    pub process: Handle,
    pub base_ptr: GuestPtr<u64>,
    pub base: u64,
    pub zero_bits: u64,
    pub commit_size: u64,
    pub offset_ptr: Option<GuestPtr<u64>>,
    pub offset: u64,
    pub size_ptr: GuestPtr<u64>,
    pub size: u64,
    pub inherit: u32,
    pub allocation_type: u32,
    pub protect: u32,
}

/// `NtCreateThreadEx`, decoded.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CreateThread {
    pub handle_out: GuestPtr<u64>,
    pub access: u32,
    pub attributes: u32,
    pub process: Handle,
    pub start: u64,
    pub argument: u64,
    pub flags: u32,
    pub zero_bits: u64,
    pub stack_size: u64,
    pub max_stack_size: u64,
    /// Where the new thread's `CLIENT_ID` goes (`PsAttributeClientId`).
    pub client_id_out: Option<GuestPtr<ClientId>>,
    /// Where its TEB address goes (`PsAttributeTebAddress`).
    pub teb_out: Option<GuestPtr<u64>>,
}

impl CreateThread {
    /// A thread of this process at `start` with `argument`, whose handle has
    /// every right, and the defaults for the rest.
    pub fn of(start: u64, argument: u64) -> CreateThread {
        CreateThread {
            handle_out: GuestPtr::null(),
            access: nt_types::sync::thread::ALL_ACCESS,
            attributes: 0,
            process: Handle::CURRENT_PROCESS,
            start,
            argument,
            flags: 0,
            zero_bits: 0,
            stack_size: 0,
            max_stack_size: 0,
            client_id_out: None,
            teb_out: None,
        }
    }
}

/// `LDR_LOCK_LOADER_LOCK_FLAG_RAISE_ON_ERRORS`, `_TRY_ONLY`.
pub const LOCK_RAISE_ON_ERRORS: u32 = 1;
pub const LOCK_TRY_ONLY: u32 = 2;

/// The outputs a `PS_ATTRIBUTE_LIST` asks for: the client id and the TEB.
type ThreadAttributes = (Option<GuestPtr<ClientId>>, Option<GuestPtr<u64>>);

/// Read a `PS_ATTRIBUTE_LIST`: its client-id and TEB outputs. Any other
/// attribute is refused (fail closed).
fn thread_attributes(mem: &dyn GuestMemory, list: u64) -> Result<ThreadAttributes, NtStatus> {
    use nt_types::abi::{Plain, PsAttribute, PsAttributeList};
    use nt_types::sync::thread::{ATTRIBUTE_CLIENT_ID, ATTRIBUTE_TEB_ADDRESS, MAX_ATTRIBUTES};
    if list == 0 {
        return Ok((None, None));
    }
    // `TotalLength`, then the attributes (`PS_ATTRIBUTE_LIST`, D689).
    let head = core::mem::offset_of!(PsAttributeList<1>, attributes);
    let total = mem.read_u64(list)? as usize;
    if total < head
        || !(total - head).is_multiple_of(PsAttribute::SIZE)
        || (total - head) / PsAttribute::SIZE > MAX_ATTRIBUTES
    {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    let raw = mem.read_vec(list.checked_add(head as u64).ok_or(NtStatus::ACCESS_VIOLATION)?, total - head)?;
    let (mut client_id, mut teb) = (None, None);
    for a in raw.as_chunks::<{ PsAttribute::SIZE }>().0.iter().filter_map(|a| PsAttribute::read_from(a)) {
        match (a.attribute, a.size) {
            (ATTRIBUTE_CLIENT_ID, 16) => client_id = Some(out_ptr(a.value, 8)?),
            (ATTRIBUTE_TEB_ADDRESS, 8) => teb = Some(out_ptr(a.value, 8)?),
            _ => return Err(NtStatus::INVALID_PARAMETER),
        }
    }
    Ok((client_id, teb))
}

/// `MEM_ADDRESS_REQUIREMENTS`, copied in (D838).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AddressRequirements {
    pub lowest: u64,
    pub highest: u64,
    pub alignment: u64,
}

/// What `NtAllocateVirtualMemoryEx`'s extended parameters ask (D838).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ExtendedAllocation {
    pub requirements: Option<AddressRequirements>,
    pub numa_node: Option<u32>,
}

/// The most extended parameters taken (an inferred bound: there are six
/// types, each at most once).
const MAX_EXTENDED_PARAMETERS: u64 = 16;

/// Copy in and check `NtAllocateVirtualMemoryEx`'s `MEM_EXTENDED_PARAMETER`
/// array (D838; native run 48995863837 of m11_filemem_probe): a count with
/// a NULL array, a type 0 or past the last, reserved bits, a type given
/// twice, or a NUMA node past a `ULONG` are `STATUS_INVALID_PARAMETER`; a
/// NULL `MEM_ADDRESS_REQUIREMENTS` is an access violation. AttributeFlags
/// 0 means nothing; other flags and the partition, user-physical and
/// image-machine parameters are `STATUS_NOT_SUPPORTED` (inferred, D838).
fn extended_allocation(mem: &dyn GuestMemory, array: u64, count: u64) -> Result<ExtendedAllocation, NtStatus> {
    use nt_types::memory::*;
    let mut out = ExtendedAllocation::default();
    if count == 0 {
        return Ok(out);
    }
    if array == 0 || count > MAX_EXTENDED_PARAMETERS {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    let raw = mem.read_vec(array, (count * MEM_EXTENDED_PARAMETER_SIZE) as usize)?;
    let mut seen = 0u32;
    for p in
        raw.as_chunks::<{ MemExtendedParameter::SIZE }>().0.iter().filter_map(|p| MemExtendedParameter::read_from(p))
    {
        let (word, value) = (p.type_and_reserved, p.value);
        let kind = word as u8;
        if word >> 8 != 0 || kind == 0 || kind >= MEM_EXTENDED_PARAMETER_MAX || seen & (1 << kind) != 0 {
            return Err(NtStatus::INVALID_PARAMETER);
        }
        seen |= 1 << kind;
        match kind {
            MEM_EXTENDED_PARAMETER_ADDRESS_REQUIREMENTS => {
                let r = mem.read_vec(value, MemAddressRequirements::SIZE)?;
                let r = MemAddressRequirements::read_from(&r).ok_or(NtStatus::ACCESS_VIOLATION)?;
                out.requirements = Some(AddressRequirements {
                    lowest: r.lowest_starting_address,
                    highest: r.highest_ending_address,
                    alignment: r.alignment,
                });
            }
            MEM_EXTENDED_PARAMETER_NUMA_NODE => {
                out.numa_node = Some(u32::try_from(value).map_err(|_| NtStatus::INVALID_PARAMETER)?);
            }
            MEM_EXTENDED_PARAMETER_ATTRIBUTE_FLAGS if value == 0 => {}
            _ => return Err(NtStatus::NOT_SUPPORTED),
        }
    }
    Ok(out)
}

/// Read an in/out `PVOID`/`SIZE_T` pointer: not NULL, 8-byte aligned,
/// readable.
fn in_out(mem: &dyn GuestMemory, addr: u64) -> Result<(GuestPtr<u64>, u64), NtStatus> {
    let p = out_ptr(addr, 8)?;
    Ok((p, mem.read_u64(addr)?))
}

/// An optional `PBOOLEAN` output (a timer's state): NULL for none, else it
/// must be readable now; the runtime probes it for writing before the call
/// changes anything.
fn state_out(mem: &dyn GuestMemory, addr: u64) -> Result<Option<GuestPtr<u8>>, NtStatus> {
    if addr == 0 {
        return Ok(None);
    }
    mem.read_vec(addr, 1)?;
    Ok(Some(GuestPtr::new(addr)))
}

/// `NtQueryTimer` (D345, timer probe run r1 query-*): the class, then the
/// exact length, then the buffer's `ULONG` alignment and presence; the
/// return length is optional.
fn decode_query_timer(mem: &dyn GuestMemory, a: &[u64]) -> Result<LocalRequest, NtStatus> {
    let _ = mem;
    if a[1] as u32 != 0 {
        return Err(NtStatus::INVALID_INFO_CLASS);
    }
    if a[3] as u32 != TimerBasicInformation::SIZE as u32 {
        return Err(NtStatus::INFO_LENGTH_MISMATCH);
    }
    let buffer = crate::out_ptr(a[2], 4)?;
    let return_length = crate::opt_out_ptr(a[4], 4)?;
    Ok(LocalRequest::QueryTimer { timer: Handle(a[0]), buffer, return_length })
}

/// `NtSetTimerEx` (D345, timer probe run r1 setex-*): only
/// `TimerSetCoalescableTimer` (0), of exactly its size, `ULONG`-aligned; a
/// negative period is `STATUS_INVALID_PARAMETER_3`; a `WakeContext` must be
/// a version 0 `COUNTED_REASON_CONTEXT` with a simple or detailed string.
fn decode_set_timer_ex(mem: &dyn GuestMemory, a: &[u64]) -> Result<LocalRequest, NtStatus> {
    if a[1] as u32 != 0 {
        return Err(NtStatus::INVALID_INFO_CLASS);
    }
    if a[3] as u32 != TimerSetCoalescableTimerInfo::SIZE as u32 {
        return Err(NtStatus::INFO_LENGTH_MISMATCH);
    }
    let info = mem.read_pod(crate::out_ptr::<TimerSetCoalescableTimerInfo>(a[2], 4)?)?;
    let period = u32::try_from(info.period as i32).map_err(|_| NtStatus::INVALID_PARAMETER_3)?;
    let wake = match info.wake_context {
        0 => false,
        p => {
            let w = mem.read_pod(GuestPtr::<CountedReasonContextHead>::new(p))?;
            // POWER_REQUEST_CONTEXT_VERSION, _SIMPLE_STRING or _DETAILED_STRING.
            if w.version != 0 || !matches!(w.flags, 1 | 2) {
                return Err(NtStatus::INVALID_PARAMETER);
            }
            true
        }
    };
    Ok(LocalRequest::SetTimerEx {
        timer: Handle(a[0]),
        due: info.due_time,
        routine: info.timer_apc_routine,
        context: info.timer_context,
        wake,
        period,
        previous: state_out(mem, info.previous_state)?,
    })
}

/// `NtSetTimer2` (D345, timer probe run r1 t2-*): the due time is
/// required (`STATUS_INVALID_PARAMETER_2`); `T2_SET_PARAMETERS` must be
/// version 0 (`STATUS_INVALID_PARAMETER_3`, as Windows reports it); a
/// period that is not positive is none.
fn decode_set_timer2(mem: &dyn GuestMemory, a: &[u64]) -> Result<LocalRequest, NtStatus> {
    let due = match crate::read_timeout(mem, a[1])? {
        Some(d) => d,
        None => return Err(NtStatus::INVALID_PARAMETER_2),
    };
    let period = crate::read_timeout(mem, a[2])?.map_or(0, |p| u64::try_from(p).unwrap_or(0));
    if a[3] != 0 && mem.read_u32(a[3])? != 0 {
        return Err(NtStatus::INVALID_PARAMETER_3);
    }
    Ok(LocalRequest::SetTimer2 { timer: Handle(a[0]), due, period })
}

/// The longest `LdrLoadDll` search path string read, in units without its
/// NUL: a `UNICODE_STRING`'s limit.
pub const MAX_DLL_PATH: usize = 0x7FFF;

/// The NUL-terminated UTF-16 string at `addr`, without its NUL, read up to
/// each page end at a time so that nothing past the terminator's page is
/// touched. No alignment is required. Longer than `max` units:
/// `STATUS_NAME_TOO_LONG`.
pub fn read_wide_terminated(mem: &dyn GuestMemory, addr: u64, max: usize) -> Result<Vec<u16>, NtStatus> {
    const PAGE: u64 = 0x1000;
    let mut bytes = Vec::new();
    let mut at = addr;
    loop {
        let chunk = (PAGE - at % PAGE).max(2) as usize;
        let mut buf = vec![0u8; chunk];
        mem.read(at, &mut buf)?;
        bytes.extend_from_slice(&buf);
        at += chunk as u64;
        let units = bytes.len() / 2;
        if let Some(end) = (0..units).position(|i| bytes[2 * i] == 0 && bytes[2 * i + 1] == 0) {
            if end > max {
                return Err(NtStatus::NAME_TOO_LONG);
            }
            return Ok((0..end).map(|i| u16::from_le_bytes([bytes[2 * i], bytes[2 * i + 1]])).collect());
        }
        if units > max {
            return Err(NtStatus::NAME_TOO_LONG);
        }
    }
}

/// Decode a local call. Errors are the status the guest will see, as for
/// [`crate::decode`].
pub fn decode(call: &RawCall, mem: &dyn GuestMemory) -> Result<LocalRequest, NtStatus> {
    let nr = crate::shape(call, Class::Local)?;
    let a = &call.args;
    match nr {
        Sysno::MinwinePlatformRequest => crate::platform::decode(mem, a).map(LocalRequest::Platform),
        Sysno::MinwineWindow => crate::window::decode(mem, a).map(LocalRequest::Window),
        Sysno::MinwineCallback => crate::platform::decode_callback(mem, a).map(LocalRequest::Callback),
        Sysno::NtAllocateVirtualMemory => {
            let (base_ptr, base) = in_out(mem, a[1])?;
            let (size_ptr, size) = in_out(mem, a[3])?;
            Ok(LocalRequest::AllocateVirtualMemory {
                process: Handle(a[0]),
                base_ptr,
                base,
                zero_bits: a[2],
                size_ptr,
                size,
                allocation_type: a[4] as u32,
                protect: a[5] as u32,
            })
        }
        Sysno::NtAllocateVirtualMemoryEx => {
            let (base_ptr, base) = in_out(mem, a[1])?;
            let (size_ptr, size) = in_out(mem, a[2])?;
            // ULONG ParameterCount: the upper half of the register is undefined.
            let extended = extended_allocation(mem, a[5], u64::from(a[6] as u32))?;
            Ok(LocalRequest::AllocateVirtualMemoryEx {
                process: Handle(a[0]),
                base_ptr,
                base,
                size_ptr,
                size,
                allocation_type: a[3] as u32,
                protect: a[4] as u32,
                extended,
            })
        }
        Sysno::NtFreeVirtualMemory => {
            let (base_ptr, base) = in_out(mem, a[1])?;
            let (size_ptr, size) = in_out(mem, a[2])?;
            Ok(LocalRequest::FreeVirtualMemory {
                process: Handle(a[0]),
                base_ptr,
                base,
                size_ptr,
                size,
                free_type: a[3] as u32,
            })
        }
        Sysno::NtProtectVirtualMemory => {
            let (base_ptr, base) = in_out(mem, a[1])?;
            let (size_ptr, size) = in_out(mem, a[2])?;
            Ok(LocalRequest::ProtectVirtualMemory {
                process: Handle(a[0]),
                base_ptr,
                base,
                size_ptr,
                size,
                new_protect: a[3] as u32,
                old_protect: out_ptr(a[4], 4)?,
            })
        }
        Sysno::NtQueryVirtualMemory => Ok(LocalRequest::QueryVirtualMemory {
            process: Handle(a[0]),
            address: a[1],
            class: a[2] as u32,
            buffer: GuestPtr::new(a[3]),
            length: a[4],
            return_length: crate::opt_out_ptr(a[5], 8)?,
        }),
        Sysno::LdrLoadDll | Sysno::LdrGetDllHandle => {
            if a[2] == 0 {
                return Err(NtStatus::INVALID_PARAMETER);
            }
            let name = read_unicode_string(mem, a[2])?;
            let handle_out = out_ptr(a[3], 8)?;
            Ok(if nr == Sysno::LdrLoadDll {
                // Bit 0 of DllPath marks LOAD_LIBRARY_SEARCH_* flags, not a
                // pointer to a search path (D445); any other non-NULL value
                // is the search path string (D908).
                let search_flags = (a[0] & 1 == 1).then_some((a[0] & !1) as u32);
                let dll_path = match a[0] {
                    0 => None,
                    p if p & 1 == 1 => None,
                    p => Some(read_wide_terminated(mem, p, MAX_DLL_PATH)?),
                };
                let characteristics = match a[1] {
                    0 => 0,
                    p => mem.read_u32(p)?,
                };
                LocalRequest::LoadDll { search_flags, dll_path, characteristics, name, handle_out }
            } else {
                LocalRequest::GetDllHandle { name, handle_out }
            })
        }
        Sysno::LdrUnloadDll => Ok(LocalRequest::UnloadDll { base: a[0] }),
        Sysno::LdrShutdownProcess => Ok(LocalRequest::ShutdownProcess),
        Sysno::LdrAddRefDll => Ok(LocalRequest::AddRefDll { flags: a[0] as u32, base: a[1] }),
        Sysno::LdrDisableThreadCalloutsForDll => Ok(LocalRequest::DisableThreadCallouts { base: a[0] }),
        Sysno::MinwineFailClosedThunk => Ok(LocalRequest::FailClosedThunk { id: a[0] as u32 }),
        // LARGE_INTEGER outputs are probed for ULONG alignment, as Windows
        // does.
        Sysno::NtQuerySystemTime => Ok(LocalRequest::QuerySystemTime { time_out: out_ptr(a[0], 4)? }),
        Sysno::NtQueryPerformanceCounter => Ok(LocalRequest::QueryPerformanceCounter {
            counter_out: out_ptr(a[0], 4)?,
            frequency_out: crate::opt_out_ptr(a[1], 4)?,
        }),
        Sysno::NtFlushInstructionCache => Ok(LocalRequest::FlushInstructionCache { process: Handle(a[0]) }),
        Sysno::LdrGetProcedureAddress => {
            let name = match a[1] {
                0 => None,
                p => Some(read_ansi_string(mem, p)?),
            };
            Ok(LocalRequest::GetProcedureAddress {
                module: a[0],
                name,
                ordinal: a[2] as u32,
                address_out: out_ptr(a[3], 8)?,
            })
        }
        Sysno::NtCreateThreadEx => {
            let handle_out = out_ptr(a[0], 8)?;
            let attributes = match a[2] {
                0 => 0,
                p => {
                    let oa = crate::read_object_attributes(mem, p)?;
                    // Thread objects have no names.
                    if oa.name.is_some() {
                        return Err(NtStatus::OBJECT_NAME_INVALID);
                    }
                    oa.attributes
                }
            };
            let (client_id_out, teb_out) = thread_attributes(mem, a[10])?;
            Ok(LocalRequest::CreateThread(CreateThread {
                handle_out,
                access: a[1] as u32,
                attributes,
                process: Handle(a[3]),
                start: a[4],
                argument: a[5],
                flags: a[6] as u32,
                zero_bits: a[7],
                stack_size: a[8],
                max_stack_size: a[9],
                client_id_out,
                teb_out,
            }))
        }
        Sysno::NtDelayExecution => match crate::read_timeout(mem, a[1])? {
            Some(interval) => Ok(LocalRequest::Delay { alertable: crate::boolean(a[0]), interval }),
            None => Err(NtStatus::ACCESS_VIOLATION),
        },
        Sysno::NtYieldExecution => Ok(LocalRequest::Yield),
        Sysno::NtFlushProcessWriteBuffers => Ok(LocalRequest::FlushProcessWriteBuffers),
        Sysno::NtTestAlert => Ok(LocalRequest::TestAlert),
        Sysno::MinwineNextUserApc => Ok(LocalRequest::NextUserApc { apc: out_ptr(a[0], 8)? }),
        Sysno::MinwineUserApcFrame => match a[0] {
            0 => Ok(LocalRequest::UserApcFrame { action: ApcFrame::Leave }),
            1 => Ok(LocalRequest::UserApcFrame { action: ApcFrame::Enter }),
            2 => Ok(LocalRequest::UserApcFrame { action: ApcFrame::Query }),
            _ => Err(NtStatus::INVALID_PARAMETER),
        },
        Sysno::NtWaitForAlertByThreadId => {
            Ok(LocalRequest::WaitForAlert { address: a[0], timeout: crate::read_timeout(mem, a[1])? })
        }
        Sysno::NtAlertThreadByThreadId => Ok(LocalRequest::AlertThread { thread_id: a[0] }),
        Sysno::NtQueueApcThreadEx => Ok(LocalRequest::QueueApcEx {
            thread: Handle(a[0]),
            reserve: a[1],
            routine: a[2],
            arguments: [a[3], a[4], a[5]],
        }),
        Sysno::NtQueueApcThread => {
            Ok(LocalRequest::QueueApc { thread: Handle(a[0]), routine: a[1], arguments: [a[2], a[3], a[4]] })
        }
        Sysno::NtSetTimer => {
            // A negative period is refused before any pointer is probed:
            // STATUS_INVALID_PARAMETER_6 (Task 08 follow-up timer probe run
            // r1, settimer-negative-period; D345).
            let period = u32::try_from(a[5] as u32 as i32).map_err(|_| NtStatus::INVALID_PARAMETER_6)?;
            let due = crate::read_timeout(mem, a[1])?.ok_or(NtStatus::ACCESS_VIOLATION)?;
            Ok(LocalRequest::SetTimer {
                timer: Handle(a[0]),
                due,
                routine: a[2],
                context: a[3],
                resume: crate::boolean(a[4]),
                period,
                previous: state_out(mem, a[6])?,
            })
        }
        Sysno::MinwineCreateProcess => decode_create_process(mem, a[0]).map(LocalRequest::CreateProcess),
        Sysno::NtCancelTimer => Ok(LocalRequest::CancelTimer { timer: Handle(a[0]), current: state_out(mem, a[1])? }),
        Sysno::NtQueryTimer => decode_query_timer(mem, a),
        Sysno::NtSetTimerEx => decode_set_timer_ex(mem, a),
        Sysno::NtSetTimer2 => decode_set_timer2(mem, a),
        Sysno::NtCancelTimer2 => Ok(LocalRequest::CancelTimer2 { timer: Handle(a[0]) }),
        Sysno::NtSetTimerResolution => Ok(LocalRequest::SetTimerResolution {
            desired: a[0] as u32,
            set: crate::boolean(a[1]),
            current: out_ptr(a[2], 4)?,
        }),
        Sysno::LdrShutdownThread => Ok(LocalRequest::ShutdownThread),
        Sysno::LdrLockLoaderLock => {
            let flags = a[0] as u32;
            if flags & !(LOCK_RAISE_ON_ERRORS | LOCK_TRY_ONLY) != 0 {
                return Err(NtStatus::INVALID_PARAMETER_1);
            }
            let disposition = crate::opt_out_ptr(a[1], 4)?;
            if flags & LOCK_TRY_ONLY != 0 && disposition.is_none() {
                return Err(NtStatus::INVALID_PARAMETER_2);
            }
            let cookie = crate::opt_out_ptr(a[2], 8)?.ok_or(NtStatus::INVALID_PARAMETER_3)?;
            Ok(LocalRequest::LockLoaderLock { flags, disposition, cookie })
        }
        Sysno::LdrUnlockLoaderLock => {
            let flags = a[0] as u32;
            if flags & !LOCK_RAISE_ON_ERRORS != 0 {
                return Err(NtStatus::INVALID_PARAMETER_1);
            }
            Ok(LocalRequest::UnlockLoaderLock { flags, cookie: a[1] })
        }
        Sysno::NtMapViewOfSection => {
            let (base_ptr, base) = in_out(mem, a[2])?;
            // A NULL SectionOffset means offset 0; a LARGE_INTEGER pointer is
            // probed for 8-byte alignment (D170).
            let (offset_ptr, offset) = match a[5] {
                0 => (None, 0),
                p => {
                    let (p, v) = in_out(mem, p)?;
                    (Some(p), v)
                }
            };
            let (size_ptr, size) = in_out(mem, a[6])?;
            Ok(LocalRequest::MapViewOfSection(MapView {
                section: Handle(a[0]),
                process: Handle(a[1]),
                base_ptr,
                base,
                zero_bits: a[3],
                commit_size: a[4],
                offset_ptr,
                offset,
                size_ptr,
                size,
                inherit: a[7] as u32,
                allocation_type: a[8] as u32,
                protect: a[9] as u32,
            }))
        }
        Sysno::NtUnmapViewOfSection => Ok(LocalRequest::UnmapViewOfSection { process: Handle(a[0]), base: a[1] }),
        Sysno::NtFlushVirtualMemory => {
            let (base_ptr, base) = in_out(mem, a[1])?;
            let (size_ptr, size) = in_out(mem, a[2])?;
            Ok(LocalRequest::FlushVirtualMemory {
                process: Handle(a[0]),
                base_ptr,
                base,
                size_ptr,
                size,
                io_status: io_status_ptr(a[3])?,
            })
        }
        // D730: nothing is read here; the order of the checks is the
        // runtime's (`runtime::local::get_write_watch`).
        Sysno::NtGetWriteWatch => Ok(LocalRequest::GetWriteWatch {
            process: Handle(a[0]),
            flags: a[1] as u32,
            base: a[2],
            size: a[3],
            addresses: a[4],
            count: a[5],
            granularity: a[6],
        }),
        Sysno::NtResetWriteWatch => Ok(LocalRequest::ResetWriteWatch { process: Handle(a[0]), base: a[1], size: a[2] }),
        Sysno::MinwineDebugReport => {
            Ok(LocalRequest::DebugReport { record: a[0], context: a[1], how: a[2] as u32 })
        }
        // D988: nothing is read here; the checks are the runtime's
        // (`runtime::local::read_virtual_memory`).
        Sysno::NtReadVirtualMemory => Ok(LocalRequest::ReadVirtualMemory {
            process: Handle(a[0]),
            address: a[1],
            buffer: a[2],
            length: a[3],
            bytes_read: a[4],
        }),
        // D1111: as NtReadVirtualMemory, the checks are the runtime's.
        Sysno::NtWriteVirtualMemory => Ok(LocalRequest::WriteVirtualMemory {
            process: Handle(a[0]),
            address: a[1],
            buffer: a[2],
            length: a[3],
            bytes_written: a[4],
        }),
        Sysno::NtLockVirtualMemory | Sysno::NtUnlockVirtualMemory => {
            let (base_ptr, base) = in_out(mem, a[1])?;
            let (size_ptr, size) = in_out(mem, a[2])?;
            Ok(LocalRequest::LockVirtualMemory {
                lock: nr == Sysno::NtLockVirtualMemory,
                process: Handle(a[0]),
                base_ptr,
                base,
                size_ptr,
                size,
                map_type: a[3] as u32,
            })
        }
        Sysno::NtSetInformationVirtualMemory => decode_prefetch(mem, a),
        Sysno::MinwineAdviseVirtualMemory => {
            Ok(LocalRequest::AdviseVirtualMemory { operation: a[0] as u32, base: a[1], size: a[2] })
        }
        Sysno::NtCreateUserProcess => decode_create_user_process(mem, a).map(LocalRequest::CreateUserProcess),
        // D754: an unknown command is refused before anything is read; the
        // block is copied in once, here. D827's FAST_DEVICES query takes the
        // same shape.
        Sysno::MinwineVulkan => {
            let command = u16::try_from(a[0])
                .ok()
                .filter(|&c| usize::from(c) < nt_types::vulkan::COMMANDS.len() || c == nt_types::vulkan::FAST_DEVICES)
                .ok_or(NtStatus::INVALID_PARAMETER_1)?;
            let result = out_ptr(a[2], 8)?;
            if a[1] == 0 {
                return Err(NtStatus::ACCESS_VIOLATION);
            }
            let mut bytes = [0u8; 8 * nt_types::vulkan::BLOCK_SLOTS];
            mem.read(a[1], &mut bytes)?;
            let block = core::array::from_fn(|i| u64::from_le_bytes(bytes[8 * i..8 * i + 8].try_into().unwrap()));
            Ok(LocalRequest::Vulkan { command, block, result })
        }
        // D837: the id is a ULONG (its upper half undefined); the block is
        // copied in once, here. Whether anything is registered under the id
        // is the runtime's to say.
        Sysno::MinwineExtension => {
            let size = usize::try_from(a[3])
                .ok()
                .filter(|&n| n <= nt_types::extension::MAX_BLOCK)
                .ok_or(NtStatus::INVALID_PARAMETER_4)?;
            let result = out_ptr(a[4], 8)?;
            let mut block = vec![0u8; size];
            if size != 0 {
                if a[2] == 0 {
                    return Err(NtStatus::ACCESS_VIOLATION);
                }
                mem.read(a[2], &mut block)?;
            }
            Ok(LocalRequest::Extension { extension: a[0] as u32, operation: a[1], block, result })
        }
        _ => Err(NtStatus::NOT_IMPLEMENTED),
    }
}
