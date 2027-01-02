//! Syscall stubs (plan §4.1). Each builds a [`RawCall`] with its arguments
//! and calls through the gate page; none issues a `syscall` instruction.
//! The `Zw*` names are aliases of the `Nt*` ones (`exports.def`).
//!
//! Argument types follow the SDK's declarations (D1127, D1432): each says what
//! the argument is, and [`Slot`] widens it to the 64 bits that a gate call
//! takes (guest pointers are numbers there, plan §4.3). The decoder truncates
//! `ULONG`s again, since the upper halves of their registers are undefined.

use core::ffi::c_void;

use guest_common::handle::{HModule, Handle};
use guest_common::ptr::gate_call;
#[cfg(not(target_arch = "x86"))]
use nt_types::abi::FileIoCompletionInformation;
#[cfg(target_arch = "x86")]
use nt_types::abi::FileIoCompletionInformation32 as FileIoCompletionInformation;
use nt_types::abi::{
    AnsiString, ClientId, FileBasicInformation, FileNetworkOpenInformation, IoStatusBlock, KeyValueEntry,
    ObjectAttributes, PsAttributeList, RtlUserProcessParameters, SecurityDescriptor, UnicodeString, UserApcRecord,
};
#[cfg(not(target_arch = "x86"))]
use nt_types::abi::{ExceptionRecord, disposition as disp};
use nt_types::procinfo::InstrumentationCallback;
use nt_types::{NtStatus, RawCall, Sysno};

use crate::except::Code;
use crate::except::ThreadContext;
use crate::keynotify::Watch;
use crate::ntbase::{checked, code, put};
use crate::ptr::{self, FnPtr, GuestPtr, call_user_apc};
use crate::secabi::{GenericMapping, PrivilegeSet, TokenPrivileges};
use crate::thread::ThreadStart;

/// An argument of a system call as its 64-bit slot holds it (D1127): a handle
/// widens with its sign, an address and a number without, but for a signed
/// number, of whose slot the decoder reads the low half.
pub(crate) trait Slot {
    fn slot(self) -> u64;
}

impl Slot for Handle {
    #[inline(always)]
    fn slot(self) -> u64 {
        self.wide() // raw-address: a slot of the gate is a number (docs/abi.md)
    }
}

impl Slot for HModule {
    #[inline(always)]
    fn slot(self) -> u64 {
        self.wide() // raw-address: a slot of the gate is a number (docs/abi.md)
    }
}

impl<T> Slot for GuestPtr<T> {
    #[inline(always)]
    fn slot(self) -> u64 {
        self.addr() // raw-address: the gate takes numbers.
    }
}

impl<F> Slot for FnPtr<F> {
    #[inline(always)]
    fn slot(self) -> u64 {
        self.addr() // raw-address: the gate takes numbers.
    }
}

impl Slot for NtStatus {
    #[inline(always)]
    fn slot(self) -> u64 {
        self.to_raw().into()
    }
}

macro_rules! slots {
    ($($number:ty)*) => { $(
        impl Slot for $number {
            #[inline(always)]
            fn slot(self) -> u64 {
                self as u64
            }
        }
    )* };
}
slots!(u8 u16 u32 usize);

impl Slot for i32 {
    #[inline(always)]
    fn slot(self) -> u64 {
        (self as u32).into()
    }
}

/// `PIO_APC_ROUTINE(PVOID ApcContext, PIO_STATUS_BLOCK IoStatusBlock, ULONG
/// Reserved)`.
pub(crate) type IoApc = extern "system" fn(GuestPtr<c_void>, GuestPtr<IoStatusBlock>, u32);
/// `PPS_APC_ROUTINE(PVOID ApcArgument1, PVOID ApcArgument2, PVOID ApcArgument3)`.
pub(crate) type UserApc = extern "system" fn(GuestPtr<c_void>, GuestPtr<c_void>, GuestPtr<c_void>);
/// `PTIMER_APC_ROUTINE(PVOID TimerContext, ULONG TimerLowValue, LONG
/// TimerHighValue)`.
pub(crate) type TimerApc = extern "system" fn(GuestPtr<c_void>, u32, i32);

/// `MEM_EXTENDED_PARAMETER`: a type in the first byte, and the value.
pub type MemExtendedParameter = [u64; 2];

/// Structures that only the kernel looks into, so ntdll has their names alone:
/// where one lies is all that a stub passes on.
macro_rules! opaque {
    ($($(#[$doc:meta])* $name:ident)*) => { $(
        $(#[$doc])*
        pub enum $name {}
    )* };
}
opaque! {
    /// `MEMORY_RANGE_ENTRY`.
    MemoryRangeEntry
    /// `SECURITY_QUALITY_OF_SERVICE`.
    SecurityQualityOfService
    /// `T2_SET_PARAMETERS`.
    T2SetParameters
    /// `T2_CANCEL_PARAMETERS`.
    T2CancelParameters
    /// `PS_CREATE_INFO`.
    PsCreateInfo
}

pub(crate) fn call(nr: Sysno, args: &[u64]) -> NtStatus {
    let status = gate_call(&RawCall::new(nr, args));
    // Through the instrumentation callback, when one is set (D990).
    crate::icb::after_call(nr, status)
}

// `minwine_call_user_apc(ApcRoutine, ApcArgument1, ApcArgument2,
// ApcArgument3)`: the APC dispatch frame (D249, D251). It calls the routine
// with its three arguments. Its unwind information names an unwind handler
// only, `user_apc_unwind_handler`, so the search phase passes it by and an
// unwind that leaves an APC through it delivers the APCs still queued.
#[cfg(all(windows, target_arch = "x86_64"))]
core::arch::global_asm!(
    r#"
    .text
    .globl minwine_call_user_apc
    .def minwine_call_user_apc; .scl 2; .type 32; .endef
    .p2align 4
minwine_call_user_apc:
    .seh_proc minwine_call_user_apc
    .seh_handler {unwound}, @unwind
    sub rsp, 0x28
    .seh_stackalloc 0x28
    .seh_endprologue
    mov rax, rcx
    mov rcx, rdx
    mov rdx, r8
    mov r8, r9
    call rax
    nop
    add rsp, 0x28
    ret
    .seh_endproc
"#,
    unwound = sym user_apc_unwind_handler,
);

/// The user APCs of an alertable call (D249): the gate call has ended with
/// them still queued; take each, oldest first, with `MinwineNextUserApc` and
/// call `ApcRoutine(ApcArgument1, ApcArgument2, ApcArgument3)` here, on this
/// thread's stack, until none is left, including those queued meanwhile.
/// Only guest frames lie between an APC and the caller of the wait, so an
/// exception the APC does not handle unwinds this loop to a handler around
/// the wait, as on Windows. Each routine runs in `minwine_call_user_apc`'s
/// frame, whose unwind handler delivers the APCs still queued during that
/// unwind, before the handler around the wait runs (D251).
fn deliver_user_apcs() {
    call(Sysno::MinwineUserApcFrame, &[APC_FRAME_ENTER]);
    run_user_apcs();
    call(Sysno::MinwineUserApcFrame, &[APC_FRAME_LEAVE]);
}

/// `MinwineUserApcFrame(Action)` (D252): the number of APC dispatch frames on
/// this thread's stack. `ENTER` when a frame starts, `LEAVE` when it ends (in
/// its unwind handler, if an unwind ends it), and `QUERY`, which returns
/// `STATUS_SUCCESS` while a frame is on the stack.
const APC_FRAME_LEAVE: u64 = 0;
const APC_FRAME_ENTER: u64 = 1;
const APC_FRAME_QUERY: u64 = 2;

/// Take each queued user APC, oldest first, and call it in its own dispatch
/// frame, until none is left (D249, D251, D252).
pub(crate) fn run_user_apcs() {
    let mut apc = UserApcRecord::default();
    while call(Sysno::MinwineNextUserApc, &[GuestPtr::of(&mut apc).slot()]) == NtStatus::SUCCESS {
        // A call into user code (D81): nothing here is held across it.
        call_user_apc(FnPtr::new(apc.routine), [apc.context, apc.argument1, apc.argument2]); // raw-address: the runtime's record has numbers
    }
}

/// Is an APC dispatch frame on this thread's stack (D252)? True when an
/// exception an APC did not handle is passing the search phase: the frame has
/// not been unwound, so its queued APCs have not run.
#[cfg_attr(not(windows), allow(dead_code))] // called from the exception dispatcher, which is Windows-only
pub(crate) fn user_apc_frame_active() -> bool {
    call(Sysno::MinwineUserApcFrame, &[APC_FRAME_QUERY]) == NtStatus::SUCCESS
}

/// The handler of `minwine_call_user_apc`'s frame (D251): an unwind passes
/// the frame, so an exception or a `longjmp` leaves an APC for a frame
/// outside the delivery loop. The APCs still queued run now, after the
/// raising APC's own termination handlers and before the target frame's
/// handler, as the native Windows run r5 showed; then the frame is left and
/// the unwind goes on. The search phase does not call it (the frame's handler
/// is `@unwind` only). With no handler anywhere nothing is unwound (D84), and
/// the queued APCs run from the thread-start handler instead (D252).
#[cfg(not(target_arch = "x86"))]
#[cfg_attr(not(windows), allow(dead_code))] // called from the assembly, which is Windows-only
extern "system" fn user_apc_unwind_handler(
    record: GuestPtr<ExceptionRecord>,
    _frame: GuestPtr<crate::except::StackFrame>,
    _context: GuestPtr<ThreadContext>,
    _dc: GuestPtr<rtl::except::DispatcherContext>,
) -> u32 {
    if crate::except::unwinding(record) {
        leave_user_apc_frame();
    }
    disp::CONTINUE_SEARCH
}

/// An unwind passes the APC dispatch frame: the APCs still queued run, then
/// the frame is left.
#[cfg_attr(not(windows), allow(dead_code))] // called from the frame's handlers, which are Windows-only
pub(crate) fn leave_user_apc_frame() {
    run_user_apcs();
    call(Sysno::MinwineUserApcFrame, &[APC_FRAME_LEAVE]);
}

/// An alertable wait or delay that returned `STATUS_USER_APC` calls the
/// APCs before it returns (D245, D249).
pub(crate) fn after_wait(status: NtStatus) -> NtStatus {
    if status == NtStatus::USER_APC {
        deliver_user_apcs();
    }
    status
}

/// `NtGetContextThread`/`NtSetContextThread` on another thread (D792,
/// D1106), and in 32-bit code on any (D1190): the broker answers.
pub(crate) fn context_thread(nr: Sysno, thread: Handle, context: GuestPtr<ThreadContext>) -> NtStatus {
    call(nr, &[thread.slot(), context.slot()])
}

/// The same for the calling thread's debug registers (D1656). The call is none of
/// the program's, whose instrumentation callback does not hear of it.
pub(crate) fn own_context(nr: Sysno, context: GuestPtr<ThreadContext>) -> NtStatus {
    gate_call(&RawCall::new(nr, &[Handle::CURRENT_THREAD.slot(), context.slot()]))
}

/// `MinwineLog(Message, Length)`: one diagnostic line, which the broker
/// prints as `minwine[guest]: ...` (D66).
pub(crate) fn minwine_log(msg: &[u8]) {
    call(Sysno::MinwineLog, &[msg.as_ptr() as u64, msg.len() as u64]);
}

/// `NTSTATUS NtRaiseHardError(NTSTATUS ErrorStatus, ULONG NumberOfParameters,
/// ULONG UnicodeStringParameterMask, PULONG_PTR Parameters, ULONG
/// ValidResponseOptions, PULONG Response)` (D998): minwine has no hard-error
/// handler, the process that shows these errors on Windows, so the call
/// fails visibly. It logs the error status and returns
/// `STATUS_NOT_IMPLEMENTED`, and `Response` is not written. The export exists
/// because God of War Ragnarok's PS PC SDK packer looks it up among ntdll's
/// exports and reads its code.
#[unsafe(no_mangle)]
pub extern "system" fn NtRaiseHardError(
    status: NtStatus,
    _count: u32,
    _mask: u32,
    _params: GuestPtr<usize>,
    _options: u32,
    _response: GuestPtr<u32>,
) -> NtStatus {
    body_NtRaiseHardError(status, _count, _mask, _params, _options, _response)
}

/// `NtRaiseHardError` itself, which a raw `syscall` reaches whatever the export's
/// bytes hold (D1011).
#[cfg(not(target_arch = "x86"))]
#[allow(non_snake_case)]
#[inline(never)]
pub(crate) extern "system" fn raw_NtRaiseHardError(
    status: NtStatus,
    _count: u32,
    _mask: u32,
    _params: GuestPtr<usize>,
    _options: u32,
    _response: GuestPtr<u32>,
) -> NtStatus {
    // A barrier, so this copy is not merged with the export (D1011).
    core::hint::black_box(());
    body_NtRaiseHardError(status, _count, _mask, _params, _options, _response)
}

/// The body `NtRaiseHardError` and its raw entry share.
#[allow(non_snake_case)]
#[inline(always)]
extern "system" fn body_NtRaiseHardError(
    status: NtStatus,
    _count: u32,
    _mask: u32,
    _params: GuestPtr<usize>,
    _options: u32,
    _response: GuestPtr<u32>,
) -> NtStatus {
    let mut line = *b"NtRaiseHardError(0x00000000): no hard-error handler (D998); STATUS_NOT_IMPLEMENTED";
    for (i, d) in line[19..27].iter_mut().enumerate() {
        *d = b"0123456789ABCDEF"[(status.to_raw() >> (28 - 4 * i) & 0xF) as usize];
    }
    minwine_log(&line);
    NtStatus::NOT_IMPLEMENTED
}

/// `NTSTATUS NtTerminateProcess(HANDLE ProcessHandle, NTSTATUS ExitStatus)`.
/// Ending this process with a non-zero status under `MINWINE_EXIT_STACK=1`
/// logs the caller's stack first (D853); another process's end does not.
#[unsafe(no_mangle)]
pub extern "system" fn NtTerminateProcess(process: Handle, exit_status: NtStatus) -> NtStatus {
    body_NtTerminateProcess(process, exit_status)
}

/// `NtTerminateProcess` itself, which a raw `syscall` reaches whatever the export's
/// bytes hold (D1011).
#[cfg(not(target_arch = "x86"))]
#[allow(non_snake_case)]
#[inline(never)]
pub(crate) extern "system" fn raw_NtTerminateProcess(process: Handle, exit_status: NtStatus) -> NtStatus {
    // A barrier, so this copy is not merged with the export (D1011).
    core::hint::black_box(());
    body_NtTerminateProcess(process, exit_status)
}

/// The body `NtTerminateProcess` and its raw entry share.
#[allow(non_snake_case)]
#[inline(always)]
extern "system" fn body_NtTerminateProcess(process: Handle, exit_status: NtStatus) -> NtStatus {
    if crate::except::exit_stack_wanted(exit_status.to_raw()) && crate::except::is_this_process(process) {
        crate::except::log_exit_stack(exit_status.to_raw());
    }
    call(Sysno::NtTerminateProcess, &[process.slot(), exit_status.slot()])
}

/// `NTSTATUS NtWriteFile(HANDLE FileHandle, HANDLE Event, PIO_APC_ROUTINE ApcRoutine,
/// PVOID ApcContext, PIO_STATUS_BLOCK IoStatusBlock, PVOID Buffer, ULONG Length,
/// PLARGE_INTEGER ByteOffset, PULONG Key)`
#[unsafe(no_mangle)]
pub extern "system" fn NtWriteFile(
    file: Handle,
    event: Handle,
    apc_routine: FnPtr<IoApc>,
    apc_context: GuestPtr<c_void>,
    io_status: GuestPtr<IoStatusBlock>,
    buffer: GuestPtr<u8>,
    length: u32,
    byte_offset: GuestPtr<i64>,
    key: GuestPtr<u32>,
) -> NtStatus {
    let args = [
        file.slot(),
        event.slot(),
        apc_routine.slot(),
        apc_context.slot(),
        io_status.slot(),
        buffer.slot(),
        length.slot(),
        byte_offset.slot(),
        key.slot(),
    ];
    call(Sysno::NtWriteFile, &args)
}

/// `NTSTATUS NtReadFile(HANDLE FileHandle, HANDLE Event, PIO_APC_ROUTINE ApcRoutine,
/// PVOID ApcContext, PIO_STATUS_BLOCK IoStatusBlock, PVOID Buffer, ULONG Length,
/// PLARGE_INTEGER ByteOffset, PULONG Key)`
#[unsafe(no_mangle)]
pub extern "system" fn NtReadFile(
    file: Handle,
    event: Handle,
    apc_routine: FnPtr<IoApc>,
    apc_context: GuestPtr<c_void>,
    io_status: GuestPtr<IoStatusBlock>,
    buffer: GuestPtr<u8>,
    length: u32,
    byte_offset: GuestPtr<i64>,
    key: GuestPtr<u32>,
) -> NtStatus {
    let args = [
        file.slot(),
        event.slot(),
        apc_routine.slot(),
        apc_context.slot(),
        io_status.slot(),
        buffer.slot(),
        length.slot(),
        byte_offset.slot(),
        key.slot(),
    ];
    call(Sysno::NtReadFile, &args)
}

/// `NTSTATUS NtCreateFile(PHANDLE FileHandle, ACCESS_MASK DesiredAccess,
/// POBJECT_ATTRIBUTES ObjectAttributes, PIO_STATUS_BLOCK IoStatusBlock,
/// PLARGE_INTEGER AllocationSize, ULONG FileAttributes, ULONG ShareAccess,
/// ULONG CreateDisposition, ULONG CreateOptions, PVOID EaBuffer, ULONG EaLength)`
#[unsafe(no_mangle)]
pub extern "system" fn NtCreateFile(
    handle: GuestPtr<Handle>,
    access: u32,
    object_attributes: GuestPtr<ObjectAttributes>,
    io_status: GuestPtr<IoStatusBlock>,
    allocation_size: GuestPtr<i64>,
    file_attributes: u32,
    share_access: u32,
    disposition: u32,
    options: u32,
    ea_buffer: GuestPtr<u8>,
    ea_length: u32,
) -> NtStatus {
    let args = [
        handle.slot(),
        access.slot(),
        object_attributes.slot(),
        io_status.slot(),
        allocation_size.slot(),
        file_attributes.slot(),
        share_access.slot(),
        disposition.slot(),
        options.slot(),
        ea_buffer.slot(),
        ea_length.slot(),
    ];
    call(Sysno::NtCreateFile, &args)
}

/// `NTSTATUS NtOpenFile(PHANDLE FileHandle, ACCESS_MASK DesiredAccess,
/// POBJECT_ATTRIBUTES ObjectAttributes, PIO_STATUS_BLOCK IoStatusBlock,
/// ULONG ShareAccess, ULONG OpenOptions)`
#[unsafe(no_mangle)]
pub extern "system" fn NtOpenFile(
    handle: GuestPtr<Handle>,
    access: u32,
    object_attributes: GuestPtr<ObjectAttributes>,
    io_status: GuestPtr<IoStatusBlock>,
    share_access: u32,
    options: u32,
) -> NtStatus {
    call(
        Sysno::NtOpenFile,
        &[
            handle.slot(),
            access.slot(),
            object_attributes.slot(),
            io_status.slot(),
            share_access.slot(),
            options.slot(),
        ],
    )
}

/// `NTSTATUS NtClose(HANDLE Handle)`
#[unsafe(no_mangle)]
pub extern "system" fn NtClose(handle: Handle) -> NtStatus {
    call(Sysno::NtClose, &[handle.slot()])
}

/// `NTSTATUS NtQueryInformationFile(HANDLE FileHandle, PIO_STATUS_BLOCK IoStatusBlock,
/// PVOID FileInformation, ULONG Length, FILE_INFORMATION_CLASS FileInformationClass)`
#[unsafe(no_mangle)]
pub extern "system" fn NtQueryInformationFile(
    file: Handle,
    io_status: GuestPtr<IoStatusBlock>,
    info: GuestPtr<u8>,
    length: u32,
    class: u32,
) -> NtStatus {
    call(Sysno::NtQueryInformationFile, &[file.slot(), io_status.slot(), info.slot(), length.slot(), class.slot()])
}

/// `NTSTATUS NtSetInformationFile(HANDLE FileHandle, PIO_STATUS_BLOCK IoStatusBlock,
/// PVOID FileInformation, ULONG Length, FILE_INFORMATION_CLASS FileInformationClass)`
#[unsafe(no_mangle)]
pub extern "system" fn NtSetInformationFile(
    file: Handle,
    io_status: GuestPtr<IoStatusBlock>,
    info: GuestPtr<u8>,
    length: u32,
    class: u32,
) -> NtStatus {
    call(Sysno::NtSetInformationFile, &[file.slot(), io_status.slot(), info.slot(), length.slot(), class.slot()])
}

/// `NTSTATUS NtQueryInformationProcess(HANDLE ProcessHandle, PROCESSINFOCLASS
/// ProcessInformationClass, PVOID ProcessInformation, ULONG ProcessInformationLength,
/// PULONG ReturnLength)`
#[unsafe(no_mangle)]
pub extern "system" fn NtQueryInformationProcess(
    process: Handle,
    class: u32,
    info: GuestPtr<u8>,
    length: u32,
    ret: GuestPtr<u32>,
) -> NtStatus {
    call(Sysno::NtQueryInformationProcess, &[process.slot(), class.slot(), info.slot(), length.slot(), ret.slot()])
}

/// `NTSTATUS NtQuerySystemInformation(SYSTEM_INFORMATION_CLASS SystemInformationClass,
/// PVOID SystemInformation, ULONG SystemInformationLength, PULONG ReturnLength)`
#[unsafe(no_mangle)]
pub extern "system" fn NtQuerySystemInformation(
    class: u32,
    info: GuestPtr<u8>,
    length: u32,
    ret: GuestPtr<u32>,
) -> NtStatus {
    call(Sysno::NtQuerySystemInformation, &[class.slot(), info.slot(), length.slot(), ret.slot()])
}

/// `NTSTATUS NtQuerySystemInformationEx(SYSTEM_INFORMATION_CLASS SystemInformationClass,
/// PVOID InputBuffer, ULONG InputBufferLength, PVOID SystemInformation, ULONG
/// SystemInformationLength, PULONG ReturnLength)` (D777)
#[unsafe(no_mangle)]
pub extern "system" fn NtQuerySystemInformationEx(
    class: u32,
    input: GuestPtr<u8>,
    input_length: u32,
    info: GuestPtr<u8>,
    length: u32,
    ret: GuestPtr<u32>,
) -> NtStatus {
    call(
        Sysno::NtQuerySystemInformationEx,
        &[class.slot(), input.slot(), input_length.slot(), info.slot(), length.slot(), ret.slot()],
    )
}

/// `NTSTATUS NtAllocateVirtualMemory(HANDLE ProcessHandle, PVOID *BaseAddress,
/// ULONG_PTR ZeroBits, PSIZE_T RegionSize, ULONG AllocationType, ULONG Protect)`
#[unsafe(no_mangle)]
pub extern "system" fn NtAllocateVirtualMemory(
    process: Handle,
    base: GuestPtr<GuestPtr<c_void>>,
    zero_bits: usize,
    size: GuestPtr<usize>,
    allocation_type: u32,
    protect: u32,
) -> NtStatus {
    call(
        Sysno::NtAllocateVirtualMemory,
        &[process.slot(), base.slot(), zero_bits.slot(), size.slot(), allocation_type.slot(), protect.slot()],
    )
}

/// `NTSTATUS NtAllocateVirtualMemoryEx(HANDLE ProcessHandle, PVOID
/// *BaseAddress, PSIZE_T RegionSize, ULONG AllocationType, ULONG
/// PageProtection, PMEM_EXTENDED_PARAMETER ExtendedParameters, ULONG
/// ExtendedParameterCount)` (D838)
#[unsafe(no_mangle)]
pub extern "system" fn NtAllocateVirtualMemoryEx(
    process: Handle,
    base: GuestPtr<GuestPtr<c_void>>,
    size: GuestPtr<usize>,
    allocation_type: u32,
    protect: u32,
    parameters: GuestPtr<MemExtendedParameter>,
    count: u32,
) -> NtStatus {
    body_NtAllocateVirtualMemoryEx(process, base, size, allocation_type, protect, parameters, count)
}

/// `NtAllocateVirtualMemoryEx` itself, which a raw `syscall` reaches whatever the export's
/// bytes hold (D1011).
#[cfg(not(target_arch = "x86"))]
#[allow(non_snake_case)]
#[inline(never)]
pub(crate) extern "system" fn raw_NtAllocateVirtualMemoryEx(
    process: Handle,
    base: GuestPtr<GuestPtr<c_void>>,
    size: GuestPtr<usize>,
    allocation_type: u32,
    protect: u32,
    parameters: GuestPtr<MemExtendedParameter>,
    count: u32,
) -> NtStatus {
    // A barrier, so this copy is not merged with the export (D1011).
    core::hint::black_box(());
    body_NtAllocateVirtualMemoryEx(process, base, size, allocation_type, protect, parameters, count)
}

/// The body `NtAllocateVirtualMemoryEx` and its raw entry share.
#[allow(non_snake_case)]
#[inline(always)]
extern "system" fn body_NtAllocateVirtualMemoryEx(
    process: Handle,
    base: GuestPtr<GuestPtr<c_void>>,
    size: GuestPtr<usize>,
    allocation_type: u32,
    protect: u32,
    parameters: GuestPtr<MemExtendedParameter>,
    count: u32,
) -> NtStatus {
    call(
        Sysno::NtAllocateVirtualMemoryEx,
        &[
            process.slot(),
            base.slot(),
            size.slot(),
            allocation_type.slot(),
            protect.slot(),
            parameters.slot(),
            count.slot(),
        ],
    )
}

/// `NTSTATUS NtFreeVirtualMemory(HANDLE ProcessHandle, PVOID *BaseAddress,
/// PSIZE_T RegionSize, ULONG FreeType)`
#[unsafe(no_mangle)]
pub extern "system" fn NtFreeVirtualMemory(
    process: Handle,
    base: GuestPtr<GuestPtr<c_void>>,
    size: GuestPtr<usize>,
    free_type: u32,
) -> NtStatus {
    call(Sysno::NtFreeVirtualMemory, &[process.slot(), base.slot(), size.slot(), free_type.slot()])
}

/// `NTSTATUS NtProtectVirtualMemory(HANDLE ProcessHandle, PVOID *BaseAddress,
/// PSIZE_T RegionSize, ULONG NewProtect, PULONG OldProtect)`
#[unsafe(no_mangle)]
pub extern "system" fn NtProtectVirtualMemory(
    process: Handle,
    base: GuestPtr<GuestPtr<c_void>>,
    size: GuestPtr<usize>,
    new: u32,
    old: GuestPtr<u32>,
) -> NtStatus {
    call(Sysno::NtProtectVirtualMemory, &[process.slot(), base.slot(), size.slot(), new.slot(), old.slot()])
}

/// `NTSTATUS NtGetWriteWatch(HANDLE ProcessHandle, ULONG Flags, PVOID
/// BaseAddress, SIZE_T RegionSize, PVOID *UserAddressArray, PULONG_PTR
/// EntriesInUserAddressArray, PULONG Granularity)` (D730)
#[unsafe(no_mangle)]
pub extern "system" fn NtGetWriteWatch(
    process: Handle,
    flags: u32,
    base: GuestPtr<c_void>,
    size: usize,
    addresses: GuestPtr<GuestPtr<c_void>>,
    count: GuestPtr<usize>,
    granularity: GuestPtr<u32>,
) -> NtStatus {
    call(
        Sysno::NtGetWriteWatch,
        &[process.slot(), flags.slot(), base.slot(), size.slot(), addresses.slot(), count.slot(), granularity.slot()],
    )
}

/// `NTSTATUS NtResetWriteWatch(HANDLE ProcessHandle, PVOID BaseAddress,
/// SIZE_T RegionSize)` (D730)
#[unsafe(no_mangle)]
pub extern "system" fn NtResetWriteWatch(process: Handle, base: GuestPtr<c_void>, size: usize) -> NtStatus {
    call(Sysno::NtResetWriteWatch, &[process.slot(), base.slot(), size.slot()])
}

/// `NTSTATUS NtQueryVirtualMemory(HANDLE ProcessHandle, PVOID BaseAddress,
/// MEMORY_INFORMATION_CLASS MemoryInformationClass, PVOID MemoryInformation,
/// SIZE_T MemoryInformationLength, PSIZE_T ReturnLength)`
#[unsafe(no_mangle)]
pub extern "system" fn NtQueryVirtualMemory(
    process: Handle,
    address: GuestPtr<c_void>,
    class: u32,
    info: GuestPtr<u8>,
    length: usize,
    ret: GuestPtr<usize>,
) -> NtStatus {
    call(
        Sysno::NtQueryVirtualMemory,
        &[process.slot(), address.slot(), class.slot(), info.slot(), length.slot(), ret.slot()],
    )
}

/// `NTSTATUS LdrLoadDll(PWSTR DllPath, PULONG DllCharacteristics,
/// PUNICODE_STRING DllName, PVOID *DllHandle)`: a `Local` call into the
/// runtime's loader (D46), with the search directories of
/// [`crate::dlldir`] (D908, D1277).
#[unsafe(no_mangle)]
pub extern "system" fn LdrLoadDll(
    path: GuestPtr<u16>,
    characteristics: GuestPtr<u32>,
    name: GuestPtr<UnicodeString>,
    handle: GuestPtr<HModule>,
) -> NtStatus {
    crate::dlldir::load(path, characteristics, name, handle)
}

/// `NTSTATUS LdrGetDllHandle(PWSTR DllPath, PULONG DllCharacteristics,
/// PUNICODE_STRING DllName, PVOID *DllHandle)`
#[unsafe(no_mangle)]
pub extern "system" fn LdrGetDllHandle(
    path: GuestPtr<u16>,
    characteristics: GuestPtr<u32>,
    name: GuestPtr<UnicodeString>,
    handle: GuestPtr<HModule>,
) -> NtStatus {
    if handle.is_null() {
        return NtStatus::INVALID_PARAMETER;
    }
    let status = call(Sysno::LdrGetDllHandle, &[path.slot(), characteristics.slot(), name.slot(), handle.slot()]);
    if status == NtStatus::ACCESS_VIOLATION || status == NtStatus::INVALID_PARAMETER {
        use_text(name.read());
        handle.write(HModule::NULL);
    }
    status
}

/// Read the text of `s`. The runtime's loader answers a status for a bad address that it
/// is given, where Windows' is code of ntdll and raises (native run A51); this raises.
#[cold]
fn use_text(s: UnicodeString) {
    use_bytes(GuestPtr::<u16>::from(s.buffer).cast(), s.length);
}

#[cold]
#[inline(never)]
fn use_bytes(at: GuestPtr<u8>, length: u16) {
    for i in 0..usize::from(length) {
        core::hint::black_box(at.add(i).read());
    }
}

/// `NTSTATUS LdrGetProcedureAddress(PVOID DllHandle, PANSI_STRING ProcedureName,
/// ULONG ProcedureNumber, PVOID *ProcedureAddress)`
#[unsafe(no_mangle)]
pub extern "system" fn LdrGetProcedureAddress(
    module: HModule,
    name: GuestPtr<AnsiString>,
    ordinal: u32,
    address: GuestPtr<GuestPtr<c_void>>,
) -> NtStatus {
    let args = [module.slot(), name.slot(), ordinal.slot(), address.slot()];
    let status = call(Sysno::LdrGetProcedureAddress, &args);
    if status.is_error() { no_address(name, ordinal, address, status) } else { status }
}

/// No address was found: it is NULL then. What is bad raises (native run A51).
#[cold]
fn no_address(
    name: GuestPtr<AnsiString>,
    ordinal: u32,
    address: GuestPtr<GuestPtr<c_void>>,
    status: NtStatus,
) -> NtStatus {
    if status == NtStatus::ACCESS_VIOLATION && !name.is_null() {
        let s = name.read();
        use_bytes(s.buffer.into(), s.length);
    }
    address.write(GuestPtr::null());
    if name.is_null() && ordinal == 0 { NtStatus::INVALID_PARAMETER } else { status }
}

// ------------------------------------------------------------ M4

/// `NTSTATUS LdrUnloadDll(PVOID DllHandle)`
#[unsafe(no_mangle)]
pub extern "system" fn LdrUnloadDll(handle: HModule) -> NtStatus {
    call(Sysno::LdrUnloadDll, &[handle.slot()])
}

/// `NTSTATUS LdrShutdownProcess(VOID)`: the `DLL_PROCESS_DETACH`
/// notifications of process exit (`RtlExitUserProcess`).
#[unsafe(no_mangle)]
pub extern "system" fn LdrShutdownProcess() -> NtStatus {
    call(Sysno::LdrShutdownProcess, &[])
}

/// `NTSTATUS LdrAddRefDll(ULONG Flags, PVOID DllHandle)`
#[unsafe(no_mangle)]
pub extern "system" fn LdrAddRefDll(flags: u32, handle: HModule) -> NtStatus {
    call(Sysno::LdrAddRefDll, &[flags.slot(), handle.slot()])
}

/// `NTSTATUS LdrDisableThreadCalloutsForDll(PVOID DllHandle)`
#[unsafe(no_mangle)]
pub extern "system" fn LdrDisableThreadCalloutsForDll(handle: HModule) -> NtStatus {
    call(Sysno::LdrDisableThreadCalloutsForDll, &[handle.slot()])
}

/// `NTSTATUS NtQuerySystemTime(PLARGE_INTEGER SystemTime)`
#[unsafe(no_mangle)]
pub extern "system" fn NtQuerySystemTime(time: GuestPtr<i64>) -> NtStatus {
    // Any place will do for Windows (native run A51), not for the gate.
    if !time.slot().is_multiple_of(4) {
        return system_time_anywhere(time);
    }
    call(Sysno::NtQuerySystemTime, &[time.slot()])
}

#[cold]
fn system_time_anywhere(time: GuestPtr<i64>) -> NtStatus {
    let mut now = 0;
    let status = call(Sysno::NtQuerySystemTime, &[GuestPtr::of(&mut now).slot()]);
    code(checked(status).and_then(|()| put(time, now)))
}

/// `NTSTATUS NtQueryPerformanceCounter(PLARGE_INTEGER PerformanceCounter,
/// PLARGE_INTEGER PerformanceFrequency)`
#[unsafe(no_mangle)]
pub extern "system" fn NtQueryPerformanceCounter(counter: GuestPtr<i64>, frequency: GuestPtr<i64>) -> NtStatus {
    call(Sysno::NtQueryPerformanceCounter, &[counter.slot(), frequency.slot()])
}

/// `NTSTATUS NtFlushInstructionCache(HANDLE ProcessHandle, PVOID BaseAddress, SIZE_T Length)`
#[unsafe(no_mangle)]
pub extern "system" fn NtFlushInstructionCache(process: Handle, base: GuestPtr<c_void>, length: usize) -> NtStatus {
    call(Sysno::NtFlushInstructionCache, &[process.slot(), base.slot(), length.slot()])
}

/// `NTSTATUS NtQueryAttributesFile(POBJECT_ATTRIBUTES ObjectAttributes,
/// PFILE_BASIC_INFORMATION FileInformation)`
#[unsafe(no_mangle)]
pub extern "system" fn NtQueryAttributesFile(
    object_attributes: GuestPtr<ObjectAttributes>,
    info: GuestPtr<FileBasicInformation>,
) -> NtStatus {
    call(Sysno::NtQueryAttributesFile, &[object_attributes.slot(), info.slot()])
}

/// `NTSTATUS NtQueryFullAttributesFile(POBJECT_ATTRIBUTES ObjectAttributes,
/// PFILE_NETWORK_OPEN_INFORMATION FileInformation)`
#[unsafe(no_mangle)]
pub extern "system" fn NtQueryFullAttributesFile(
    object_attributes: GuestPtr<ObjectAttributes>,
    info: GuestPtr<FileNetworkOpenInformation>,
) -> NtStatus {
    call(Sysno::NtQueryFullAttributesFile, &[object_attributes.slot(), info.slot()])
}

/// `NTSTATUS NtQueryDirectoryFile(HANDLE FileHandle, HANDLE Event, PIO_APC_ROUTINE ApcRoutine,
/// PVOID ApcContext, PIO_STATUS_BLOCK IoStatusBlock, PVOID FileInformation, ULONG Length,
/// FILE_INFORMATION_CLASS FileInformationClass, BOOLEAN ReturnSingleEntry,
/// PUNICODE_STRING FileName, BOOLEAN RestartScan)`
#[unsafe(no_mangle)]
pub extern "system" fn NtQueryDirectoryFile(
    file: Handle,
    event: Handle,
    apc_routine: FnPtr<IoApc>,
    apc_context: GuestPtr<c_void>,
    io_status: GuestPtr<IoStatusBlock>,
    info: GuestPtr<u8>,
    length: u32,
    class: u32,
    single_entry: u8,
    file_name: GuestPtr<UnicodeString>,
    restart_scan: u8,
) -> NtStatus {
    let args = [
        file.slot(),
        event.slot(),
        apc_routine.slot(),
        apc_context.slot(),
        io_status.slot(),
        info.slot(),
        length.slot(),
        class.slot(),
        single_entry.slot(),
        file_name.slot(),
        restart_scan.slot(),
    ];
    call(Sysno::NtQueryDirectoryFile, &args)
}

/// `NTSTATUS NtQueryDirectoryFileEx(HANDLE FileHandle, HANDLE Event, PIO_APC_ROUTINE ApcRoutine,
/// PVOID ApcContext, PIO_STATUS_BLOCK IoStatusBlock, PVOID FileInformation, ULONG Length,
/// FILE_INFORMATION_CLASS FileInformationClass, ULONG QueryFlags, PUNICODE_STRING FileName)`
#[unsafe(no_mangle)]
pub extern "system" fn NtQueryDirectoryFileEx(
    file: Handle,
    event: Handle,
    apc_routine: FnPtr<IoApc>,
    apc_context: GuestPtr<c_void>,
    io_status: GuestPtr<IoStatusBlock>,
    info: GuestPtr<u8>,
    length: u32,
    class: u32,
    flags: u32,
    file_name: GuestPtr<UnicodeString>,
) -> NtStatus {
    body_NtQueryDirectoryFileEx(file, event, apc_routine, apc_context, io_status, info, length, class, flags, file_name)
}

/// `NtQueryDirectoryFileEx` itself, which a raw `syscall` reaches whatever the export's
/// bytes hold (D1011).
#[cfg(not(target_arch = "x86"))]
#[allow(non_snake_case)]
#[inline(never)]
pub(crate) extern "system" fn raw_NtQueryDirectoryFileEx(
    file: Handle,
    event: Handle,
    apc_routine: FnPtr<IoApc>,
    apc_context: GuestPtr<c_void>,
    io_status: GuestPtr<IoStatusBlock>,
    info: GuestPtr<u8>,
    length: u32,
    class: u32,
    flags: u32,
    file_name: GuestPtr<UnicodeString>,
) -> NtStatus {
    // A barrier, so this copy is not merged with the export (D1011).
    core::hint::black_box(());
    body_NtQueryDirectoryFileEx(file, event, apc_routine, apc_context, io_status, info, length, class, flags, file_name)
}

/// The body `NtQueryDirectoryFileEx` and its raw entry share.
#[allow(non_snake_case)]
#[inline(always)]
extern "system" fn body_NtQueryDirectoryFileEx(
    file: Handle,
    event: Handle,
    apc_routine: FnPtr<IoApc>,
    apc_context: GuestPtr<c_void>,
    io_status: GuestPtr<IoStatusBlock>,
    info: GuestPtr<u8>,
    length: u32,
    class: u32,
    flags: u32,
    file_name: GuestPtr<UnicodeString>,
) -> NtStatus {
    let args = [
        file.slot(),
        event.slot(),
        apc_routine.slot(),
        apc_context.slot(),
        io_status.slot(),
        info.slot(),
        length.slot(),
        class.slot(),
        flags.slot(),
        file_name.slot(),
    ];
    call(Sysno::NtQueryDirectoryFileEx, &args)
}

/// `NTSTATUS NtDeleteFile(POBJECT_ATTRIBUTES ObjectAttributes)`
#[unsafe(no_mangle)]
pub extern "system" fn NtDeleteFile(object_attributes: GuestPtr<ObjectAttributes>) -> NtStatus {
    call(Sysno::NtDeleteFile, &[object_attributes.slot()])
}

/// `NTSTATUS NtFlushBuffersFile(HANDLE FileHandle, PIO_STATUS_BLOCK IoStatusBlock)`
#[unsafe(no_mangle)]
pub extern "system" fn NtFlushBuffersFile(file: Handle, io_status: GuestPtr<IoStatusBlock>) -> NtStatus {
    call(Sysno::NtFlushBuffersFile, &[file.slot(), io_status.slot()])
}

/// `NTSTATUS NtCancelIoFileEx(HANDLE FileHandle, PIO_STATUS_BLOCK IoRequestToCancel,
/// PIO_STATUS_BLOCK IoStatusBlock)`
#[unsafe(no_mangle)]
pub extern "system" fn NtCancelIoFileEx(
    file: Handle,
    request: GuestPtr<IoStatusBlock>,
    io_status: GuestPtr<IoStatusBlock>,
) -> NtStatus {
    call(Sysno::NtCancelIoFileEx, &[file.slot(), request.slot(), io_status.slot()])
}

/// `NTSTATUS NtCancelIoFile(HANDLE FileHandle, PIO_STATUS_BLOCK IoStatusBlock)`
/// (D261): the calling thread's requests on the file.
#[unsafe(no_mangle)]
pub extern "system" fn NtCancelIoFile(file: Handle, io_status: GuestPtr<IoStatusBlock>) -> NtStatus {
    call(Sysno::NtCancelIoFile, &[file.slot(), io_status.slot()])
}

/// `NTSTATUS NtCancelSynchronousIoFile(HANDLE ThreadHandle,
/// PIO_STATUS_BLOCK IoRequestToCancel, PIO_STATUS_BLOCK IoStatusBlock)`
/// (D362): the synchronous request the thread waits in.
#[unsafe(no_mangle)]
pub extern "system" fn NtCancelSynchronousIoFile(
    thread: Handle,
    request: GuestPtr<IoStatusBlock>,
    io_status: GuestPtr<IoStatusBlock>,
) -> NtStatus {
    call(Sysno::NtCancelSynchronousIoFile, &[thread.slot(), request.slot(), io_status.slot()])
}

/// `NTSTATUS NtOpenProcessToken(HANDLE ProcessHandle, ACCESS_MASK
/// DesiredAccess, PHANDLE TokenHandle)` (D543): a read-only token.
#[unsafe(no_mangle)]
pub extern "system" fn NtOpenProcessToken(process: Handle, access: u32, token: GuestPtr<Handle>) -> NtStatus {
    call(Sysno::NtOpenProcessToken, &[process.slot(), access.slot(), token.slot()])
}

/// `NTSTATUS NtOpenProcessTokenEx(HANDLE ProcessHandle, ACCESS_MASK
/// DesiredAccess, ULONG HandleAttributes, PHANDLE TokenHandle)` (D543).
#[unsafe(no_mangle)]
pub extern "system" fn NtOpenProcessTokenEx(
    process: Handle,
    access: u32,
    attributes: u32,
    token: GuestPtr<Handle>,
) -> NtStatus {
    call(Sysno::NtOpenProcessTokenEx, &[process.slot(), access.slot(), attributes.slot(), token.slot()])
}

/// `NTSTATUS NtQueryInformationToken(HANDLE TokenHandle,
/// TOKEN_INFORMATION_CLASS TokenInformationClass, PVOID TokenInformation,
/// ULONG TokenInformationLength, PULONG ReturnLength)` (D543):
/// `TokenIntegrityLevel` only.
#[unsafe(no_mangle)]
pub extern "system" fn NtQueryInformationToken(
    token: Handle,
    class: u32,
    info: GuestPtr<u8>,
    length: u32,
    ret: GuestPtr<u32>,
) -> NtStatus {
    call(Sysno::NtQueryInformationToken, &[token.slot(), class.slot(), info.slot(), length.slot(), ret.slot()])
}

/// `NTSTATUS NtAdjustPrivilegesToken(HANDLE TokenHandle, BOOLEAN
/// DisableAllPrivileges, PTOKEN_PRIVILEGES NewState, ULONG BufferLength,
/// PTOKEN_PRIVILEGES PreviousState, PULONG ReturnLength)` (D798): the
/// process's own token's privileges.
#[unsafe(no_mangle)]
pub extern "system" fn NtAdjustPrivilegesToken(
    token: Handle,
    disable_all: u8,
    new_state: GuestPtr<TokenPrivileges>,
    length: u32,
    previous: GuestPtr<TokenPrivileges>,
    ret: GuestPtr<u32>,
) -> NtStatus {
    call(
        Sysno::NtAdjustPrivilegesToken,
        &[token.slot(), disable_all.slot(), new_state.slot(), length.slot(), previous.slot(), ret.slot()],
    )
}

/// `NTSTATUS NtQuerySecurityObject(HANDLE Handle, SECURITY_INFORMATION
/// SecurityInformation, PSECURITY_DESCRIPTOR SecurityDescriptor, ULONG
/// Length, PULONG LengthNeeded)` (D844): a key's, a file's or a
/// directory's descriptor, self-relative.
#[unsafe(no_mangle)]
pub extern "system" fn NtQuerySecurityObject(
    handle: Handle,
    info: u32,
    sd: GuestPtr<SecurityDescriptor>,
    length: u32,
    needed: GuestPtr<u32>,
) -> NtStatus {
    call(Sysno::NtQuerySecurityObject, &[handle.slot(), info.slot(), sd.slot(), length.slot(), needed.slot()])
}

/// `NTSTATUS NtSetSecurityObject(HANDLE Handle, SECURITY_INFORMATION
/// SecurityInformation, PSECURITY_DESCRIPTOR SecurityDescriptor)` (D844).
#[unsafe(no_mangle)]
pub extern "system" fn NtSetSecurityObject(handle: Handle, info: u32, sd: GuestPtr<SecurityDescriptor>) -> NtStatus {
    call(Sysno::NtSetSecurityObject, &[handle.slot(), info.slot(), sd.slot()])
}

/// `NTSTATUS NtCreateJobObject(PHANDLE JobHandle, ACCESS_MASK
/// DesiredAccess, POBJECT_ATTRIBUTES ObjectAttributes)` (D798).
#[unsafe(no_mangle)]
pub extern "system" fn NtCreateJobObject(
    job: GuestPtr<Handle>,
    access: u32,
    attributes: GuestPtr<ObjectAttributes>,
) -> NtStatus {
    call(Sysno::NtCreateJobObject, &[job.slot(), access.slot(), attributes.slot()])
}

/// `NTSTATUS NtOpenJobObject(PHANDLE JobHandle, ACCESS_MASK DesiredAccess,
/// POBJECT_ATTRIBUTES ObjectAttributes)` (D798).
#[unsafe(no_mangle)]
pub extern "system" fn NtOpenJobObject(
    job: GuestPtr<Handle>,
    access: u32,
    attributes: GuestPtr<ObjectAttributes>,
) -> NtStatus {
    call(Sysno::NtOpenJobObject, &[job.slot(), access.slot(), attributes.slot()])
}

/// `NTSTATUS NtAssignProcessToJobObject(HANDLE JobHandle, HANDLE
/// ProcessHandle)` (D798).
#[unsafe(no_mangle)]
pub extern "system" fn NtAssignProcessToJobObject(job: Handle, process: Handle) -> NtStatus {
    call(Sysno::NtAssignProcessToJobObject, &[job.slot(), process.slot()])
}

/// `NTSTATUS NtIsProcessInJob(HANDLE ProcessHandle, HANDLE JobHandle)`
/// (D907): `STATUS_PROCESS_IN_JOB` or `STATUS_PROCESS_NOT_IN_JOB`.
#[unsafe(no_mangle)]
pub extern "system" fn NtIsProcessInJob(process: Handle, job: Handle) -> NtStatus {
    call(Sysno::NtIsProcessInJob, &[process.slot(), job.slot()])
}

/// `NTSTATUS NtOpenThreadToken(HANDLE ThreadHandle, ACCESS_MASK
/// DesiredAccess, BOOLEAN OpenAsSelf, PHANDLE TokenHandle)` (D909).
#[unsafe(no_mangle)]
pub extern "system" fn NtOpenThreadToken(
    thread: Handle,
    access: u32,
    as_self: u8,
    token: GuestPtr<Handle>,
) -> NtStatus {
    call(Sysno::NtOpenThreadToken, &[thread.slot(), access.slot(), as_self.slot(), token.slot()])
}

/// `NTSTATUS NtOpenThreadTokenEx(HANDLE ThreadHandle, ACCESS_MASK
/// DesiredAccess, BOOLEAN OpenAsSelf, ULONG HandleAttributes, PHANDLE
/// TokenHandle)` (D909).
#[unsafe(no_mangle)]
pub extern "system" fn NtOpenThreadTokenEx(
    thread: Handle,
    access: u32,
    as_self: u8,
    attributes: u32,
    token: GuestPtr<Handle>,
) -> NtStatus {
    call(Sysno::NtOpenThreadTokenEx, &[thread.slot(), access.slot(), as_self.slot(), attributes.slot(), token.slot()])
}

/// `NTSTATUS NtImpersonateThread(HANDLE ServerThreadHandle, HANDLE
/// ClientThreadHandle, PSECURITY_QUALITY_OF_SERVICE SecurityQos)` (D909).
#[unsafe(no_mangle)]
pub extern "system" fn NtImpersonateThread(
    server: Handle,
    client: Handle,
    qos: GuestPtr<SecurityQualityOfService>,
) -> NtStatus {
    call(Sysno::NtImpersonateThread, &[server.slot(), client.slot(), qos.slot()])
}

/// `NTSTATUS NtAccessCheck(PSECURITY_DESCRIPTOR SecurityDescriptor, HANDLE
/// ClientToken, ACCESS_MASK DesiredAccess, PGENERIC_MAPPING GenericMapping,
/// PPRIVILEGE_SET PrivilegeSet, PULONG PrivilegeSetLength, PACCESS_MASK
/// GrantedAccess, PNTSTATUS AccessStatus)` (D909).
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn NtAccessCheck(
    sd: GuestPtr<SecurityDescriptor>,
    token: Handle,
    desired: u32,
    mapping: GuestPtr<GenericMapping>,
    privileges: GuestPtr<PrivilegeSet>,
    privileges_length: GuestPtr<u32>,
    granted: GuestPtr<u32>,
    status: GuestPtr<NtStatus>,
) -> NtStatus {
    let args = [
        sd.slot(),
        token.slot(),
        desired.slot(),
        mapping.slot(),
        privileges.slot(),
        privileges_length.slot(),
        granted.slot(),
        status.slot(),
    ];
    call(Sysno::NtAccessCheck, &args)
}

/// `NTSTATUS NtSetInformationJobObject(HANDLE JobHandle,
/// JOBOBJECTINFOCLASS JobObjectInformationClass, PVOID
/// JobObjectInformation, ULONG JobObjectInformationLength)` (D798).
#[unsafe(no_mangle)]
pub extern "system" fn NtSetInformationJobObject(job: Handle, class: u32, info: GuestPtr<u8>, length: u32) -> NtStatus {
    call(Sysno::NtSetInformationJobObject, &[job.slot(), class.slot(), info.slot(), length.slot()])
}

/// `NTSTATUS NtQueryInformationJobObject(HANDLE JobHandle,
/// JOBOBJECTINFOCLASS JobObjectInformationClass, PVOID
/// JobObjectInformation, ULONG JobObjectInformationLength, PULONG
/// ReturnLength)` (D798).
#[unsafe(no_mangle)]
pub extern "system" fn NtQueryInformationJobObject(
    job: Handle,
    class: u32,
    info: GuestPtr<u8>,
    length: u32,
    ret: GuestPtr<u32>,
) -> NtStatus {
    call(Sysno::NtQueryInformationJobObject, &[job.slot(), class.slot(), info.slot(), length.slot(), ret.slot()])
}

/// `NTSTATUS NtCreateNamedPipeFile(PHANDLE FileHandle, ULONG DesiredAccess,
/// POBJECT_ATTRIBUTES ObjectAttributes, PIO_STATUS_BLOCK IoStatusBlock, ULONG ShareAccess,
/// ULONG CreateDisposition, ULONG CreateOptions, ULONG NamedPipeType, ULONG ReadMode,
/// ULONG CompletionMode, ULONG MaximumInstances, ULONG InboundQuota, ULONG OutboundQuota,
/// PLARGE_INTEGER DefaultTimeout)` (D282: anonymous pipes)
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn NtCreateNamedPipeFile(
    handle: GuestPtr<Handle>,
    access: u32,
    object_attributes: GuestPtr<ObjectAttributes>,
    io_status: GuestPtr<IoStatusBlock>,
    share_access: u32,
    disposition: u32,
    options: u32,
    pipe_type: u32,
    read_mode: u32,
    completion_mode: u32,
    max_instances: u32,
    inbound_quota: u32,
    outbound_quota: u32,
    default_timeout: GuestPtr<i64>,
) -> NtStatus {
    let args = [
        handle.slot(),
        access.slot(),
        object_attributes.slot(),
        io_status.slot(),
        share_access.slot(),
        disposition.slot(),
        options.slot(),
        pipe_type.slot(),
        read_mode.slot(),
        completion_mode.slot(),
        max_instances.slot(),
        inbound_quota.slot(),
        outbound_quota.slot(),
        default_timeout.slot(),
    ];
    call(Sysno::NtCreateNamedPipeFile, &args)
}

/// `NTSTATUS NtFsControlFile(HANDLE FileHandle, HANDLE Event, PIO_APC_ROUTINE ApcRoutine,
/// PVOID ApcContext, PIO_STATUS_BLOCK IoStatusBlock, ULONG FsControlCode, PVOID InputBuffer,
/// ULONG InputBufferLength, PVOID OutputBuffer, ULONG OutputBufferLength)` (D282:
/// `FSCTL_PIPE_PEEK` only)
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn NtFsControlFile(
    file: Handle,
    event: Handle,
    apc_routine: FnPtr<IoApc>,
    apc_context: GuestPtr<c_void>,
    io_status: GuestPtr<IoStatusBlock>,
    code: u32,
    input: GuestPtr<u8>,
    input_length: u32,
    output: GuestPtr<u8>,
    output_length: u32,
) -> NtStatus {
    let args = [
        file.slot(),
        event.slot(),
        apc_routine.slot(),
        apc_context.slot(),
        io_status.slot(),
        code.slot(),
        input.slot(),
        input_length.slot(),
        output.slot(),
        output_length.slot(),
    ];
    call(Sysno::NtFsControlFile, &args)
}

/// `NTSTATUS NtDeviceIoControlFile(HANDLE FileHandle, HANDLE Event,
/// PIO_APC_ROUTINE ApcRoutine, PVOID ApcContext, PIO_STATUS_BLOCK IoStatusBlock,
/// ULONG IoControlCode, PVOID InputBuffer, ULONG InputBufferLength,
/// PVOID OutputBuffer, ULONG OutputBufferLength)` (M9 Task 35, D575):
/// `\Device\CNG`'s `IOCTL_KSEC_RNG` and `IOCTL_KSEC_RNG_REKEY`; the answers
/// of other objects and codes the native runs showed
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn NtDeviceIoControlFile(
    file: Handle,
    event: Handle,
    apc_routine: FnPtr<IoApc>,
    apc_context: GuestPtr<c_void>,
    io_status: GuestPtr<IoStatusBlock>,
    code: u32,
    input: GuestPtr<u8>,
    input_length: u32,
    output: GuestPtr<u8>,
    output_length: u32,
) -> NtStatus {
    let args = [
        file.slot(),
        event.slot(),
        apc_routine.slot(),
        apc_context.slot(),
        io_status.slot(),
        code.slot(),
        input.slot(),
        input_length.slot(),
        output.slot(),
        output_length.slot(),
    ];
    call(Sysno::NtDeviceIoControlFile, &args)
}

/// `NTSTATUS NtNotifyChangeDirectoryFile(HANDLE FileHandle, HANDLE Event,
/// PIO_APC_ROUTINE ApcRoutine, PVOID ApcContext, PIO_STATUS_BLOCK IoStatusBlock,
/// PVOID Buffer, ULONG Length, ULONG CompletionFilter, BOOLEAN WatchTree)` (D297)
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn NtNotifyChangeDirectoryFile(
    file: Handle,
    event: Handle,
    apc_routine: FnPtr<IoApc>,
    apc_context: GuestPtr<c_void>,
    io_status: GuestPtr<IoStatusBlock>,
    buffer: GuestPtr<u8>,
    length: u32,
    filter: u32,
    watch_tree: u8,
) -> NtStatus {
    body_NtNotifyChangeDirectoryFile(
        file,
        event,
        apc_routine,
        apc_context,
        io_status,
        buffer,
        length,
        filter,
        watch_tree,
    )
}

/// `NtNotifyChangeDirectoryFile` itself, which a raw `syscall` reaches whatever the export's
/// bytes hold (D1011).
#[cfg(not(target_arch = "x86"))]
#[allow(non_snake_case)]
#[inline(never)]
pub(crate) extern "system" fn raw_NtNotifyChangeDirectoryFile(
    file: Handle,
    event: Handle,
    apc_routine: FnPtr<IoApc>,
    apc_context: GuestPtr<c_void>,
    io_status: GuestPtr<IoStatusBlock>,
    buffer: GuestPtr<u8>,
    length: u32,
    filter: u32,
    watch_tree: u8,
) -> NtStatus {
    // A barrier, so this copy is not merged with the export (D1011).
    core::hint::black_box(());
    body_NtNotifyChangeDirectoryFile(
        file,
        event,
        apc_routine,
        apc_context,
        io_status,
        buffer,
        length,
        filter,
        watch_tree,
    )
}

/// The body `NtNotifyChangeDirectoryFile` and its raw entry share.
#[allow(non_snake_case)]
#[inline(always)]
extern "system" fn body_NtNotifyChangeDirectoryFile(
    file: Handle,
    event: Handle,
    apc_routine: FnPtr<IoApc>,
    apc_context: GuestPtr<c_void>,
    io_status: GuestPtr<IoStatusBlock>,
    buffer: GuestPtr<u8>,
    length: u32,
    filter: u32,
    watch_tree: u8,
) -> NtStatus {
    let args = [
        file.slot(),
        event.slot(),
        apc_routine.slot(),
        apc_context.slot(),
        io_status.slot(),
        buffer.slot(),
        length.slot(),
        filter.slot(),
        watch_tree.slot(),
    ];
    call(Sysno::NtNotifyChangeDirectoryFile, &args)
}

/// `NTSTATUS NtNotifyChangeDirectoryFileEx(..., BOOLEAN WatchTree,
/// DIRECTORY_NOTIFY_INFORMATION_CLASS DirectoryNotifyInformationClass)` (D297)
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn NtNotifyChangeDirectoryFileEx(
    file: Handle,
    event: Handle,
    apc_routine: FnPtr<IoApc>,
    apc_context: GuestPtr<c_void>,
    io_status: GuestPtr<IoStatusBlock>,
    buffer: GuestPtr<u8>,
    length: u32,
    filter: u32,
    watch_tree: u8,
    class: u32,
) -> NtStatus {
    let args = [
        file.slot(),
        event.slot(),
        apc_routine.slot(),
        apc_context.slot(),
        io_status.slot(),
        buffer.slot(),
        length.slot(),
        filter.slot(),
        watch_tree.slot(),
        class.slot(),
    ];
    call(Sysno::NtNotifyChangeDirectoryFileEx, &args)
}

/// `NTSTATUS NtCreateIoCompletion(PHANDLE IoCompletionHandle, ACCESS_MASK DesiredAccess,
/// POBJECT_ATTRIBUTES ObjectAttributes, ULONG NumberOfConcurrentThreads)` (D267)
#[unsafe(no_mangle)]
pub extern "system" fn NtCreateIoCompletion(
    handle: GuestPtr<Handle>,
    access: u32,
    oa: GuestPtr<ObjectAttributes>,
    count: u32,
) -> NtStatus {
    call(Sysno::NtCreateIoCompletion, &[handle.slot(), access.slot(), oa.slot(), count.slot()])
}

/// `NTSTATUS NtOpenIoCompletion(PHANDLE IoCompletionHandle, ACCESS_MASK DesiredAccess,
/// POBJECT_ATTRIBUTES ObjectAttributes)`
#[unsafe(no_mangle)]
pub extern "system" fn NtOpenIoCompletion(
    handle: GuestPtr<Handle>,
    access: u32,
    oa: GuestPtr<ObjectAttributes>,
) -> NtStatus {
    call(Sysno::NtOpenIoCompletion, &[handle.slot(), access.slot(), oa.slot()])
}

/// `NTSTATUS NtSetIoCompletion(HANDLE IoCompletionHandle, PVOID KeyContext, PVOID ApcContext,
/// NTSTATUS IoStatus, ULONG_PTR IoStatusInformation)`
#[unsafe(no_mangle)]
pub extern "system" fn NtSetIoCompletion(
    port: Handle,
    key: GuestPtr<c_void>,
    context: GuestPtr<c_void>,
    status: NtStatus,
    information: usize,
) -> NtStatus {
    call(Sysno::NtSetIoCompletion, &[port.slot(), key.slot(), context.slot(), status.slot(), information.slot()])
}

/// `NTSTATUS NtSetIoCompletionEx(HANDLE IoCompletionHandle, HANDLE IoCompletionPacketHandle,
/// PVOID KeyContext, PVOID ApcContext, NTSTATUS IoStatus, ULONG_PTR IoStatusInformation)`
#[unsafe(no_mangle)]
pub extern "system" fn NtSetIoCompletionEx(
    port: Handle,
    reserve: Handle,
    key: GuestPtr<c_void>,
    context: GuestPtr<c_void>,
    status: NtStatus,
    information: usize,
) -> NtStatus {
    call(
        Sysno::NtSetIoCompletionEx,
        &[port.slot(), reserve.slot(), key.slot(), context.slot(), status.slot(), information.slot()],
    )
}

/// `NTSTATUS NtRemoveIoCompletion(HANDLE IoCompletionHandle, PVOID *KeyContext,
/// PVOID *ApcContext, PIO_STATUS_BLOCK IoStatusBlock, PLARGE_INTEGER Timeout)`
#[unsafe(no_mangle)]
pub extern "system" fn NtRemoveIoCompletion(
    port: Handle,
    key: GuestPtr<GuestPtr<c_void>>,
    context: GuestPtr<GuestPtr<c_void>>,
    io_status: GuestPtr<IoStatusBlock>,
    timeout: GuestPtr<i64>,
) -> NtStatus {
    call(Sysno::NtRemoveIoCompletion, &[port.slot(), key.slot(), context.slot(), io_status.slot(), timeout.slot()])
}

/// `NTSTATUS NtRemoveIoCompletionEx(HANDLE IoCompletionHandle,
/// PFILE_IO_COMPLETION_INFORMATION IoCompletionInformation, ULONG Count,
/// PULONG NumEntriesRemoved, PLARGE_INTEGER Timeout, BOOLEAN Alertable)`: an
/// alertable removal that returns `STATUS_USER_APC` calls the APCs first.
#[unsafe(no_mangle)]
pub extern "system" fn NtRemoveIoCompletionEx(
    port: Handle,
    entries: GuestPtr<FileIoCompletionInformation>,
    count: u32,
    removed: GuestPtr<u32>,
    timeout: GuestPtr<i64>,
    alertable: u8,
) -> NtStatus {
    body_NtRemoveIoCompletionEx(port, entries, count, removed, timeout, alertable)
}

/// `NtRemoveIoCompletionEx` itself, which a raw `syscall` reaches whatever the export's
/// bytes hold (D1011).
#[cfg(not(target_arch = "x86"))]
#[allow(non_snake_case)]
#[inline(never)]
pub(crate) extern "system" fn raw_NtRemoveIoCompletionEx(
    port: Handle,
    entries: GuestPtr<FileIoCompletionInformation>,
    count: u32,
    removed: GuestPtr<u32>,
    timeout: GuestPtr<i64>,
    alertable: u8,
) -> NtStatus {
    // A barrier, so this copy is not merged with the export (D1011).
    core::hint::black_box(());
    body_NtRemoveIoCompletionEx(port, entries, count, removed, timeout, alertable)
}

/// The body `NtRemoveIoCompletionEx` and its raw entry share.
#[allow(non_snake_case)]
#[inline(always)]
extern "system" fn body_NtRemoveIoCompletionEx(
    port: Handle,
    entries: GuestPtr<FileIoCompletionInformation>,
    count: u32,
    removed: GuestPtr<u32>,
    timeout: GuestPtr<i64>,
    alertable: u8,
) -> NtStatus {
    after_wait(call(
        Sysno::NtRemoveIoCompletionEx,
        &[port.slot(), entries.slot(), count.slot(), removed.slot(), timeout.slot(), alertable.slot()],
    ))
}

/// `NTSTATUS NtQueryIoCompletion(HANDLE IoCompletionHandle,
/// IO_COMPLETION_INFORMATION_CLASS Class, PVOID Information, ULONG Length, PULONG ResultLength)`
#[unsafe(no_mangle)]
pub extern "system" fn NtQueryIoCompletion(
    port: Handle,
    class: u32,
    info: GuestPtr<u8>,
    length: u32,
    ret: GuestPtr<u32>,
) -> NtStatus {
    call(Sysno::NtQueryIoCompletion, &[port.slot(), class.slot(), info.slot(), length.slot(), ret.slot()])
}

/// `NTSTATUS NtQueryVolumeInformationFile(HANDLE FileHandle, PIO_STATUS_BLOCK IoStatusBlock,
/// PVOID FsInformation, ULONG Length, FS_INFORMATION_CLASS FsInformationClass)`
#[unsafe(no_mangle)]
pub extern "system" fn NtQueryVolumeInformationFile(
    file: Handle,
    io_status: GuestPtr<IoStatusBlock>,
    info: GuestPtr<u8>,
    length: u32,
    class: u32,
) -> NtStatus {
    call(
        Sysno::NtQueryVolumeInformationFile,
        &[file.slot(), io_status.slot(), info.slot(), length.slot(), class.slot()],
    )
}

/// `NTSTATUS NtDuplicateObject(HANDLE SourceProcessHandle, HANDLE SourceHandle,
/// HANDLE TargetProcessHandle, PHANDLE TargetHandle, ACCESS_MASK DesiredAccess,
/// ULONG HandleAttributes, ULONG Options)`
#[unsafe(no_mangle)]
pub extern "system" fn NtDuplicateObject(
    source_process: Handle,
    source: Handle,
    target_process: Handle,
    target: GuestPtr<Handle>,
    access: u32,
    attributes: u32,
    options: u32,
) -> NtStatus {
    let args = [
        source_process.slot(),
        source.slot(),
        target_process.slot(),
        target.slot(),
        access.slot(),
        attributes.slot(),
        options.slot(),
    ];
    call(Sysno::NtDuplicateObject, &args)
}

/// `NTSTATUS NtQueryObject(HANDLE Handle, OBJECT_INFORMATION_CLASS ObjectInformationClass,
/// PVOID ObjectInformation, ULONG ObjectInformationLength, PULONG ReturnLength)`
#[unsafe(no_mangle)]
pub extern "system" fn NtQueryObject(
    handle: Handle,
    class: u32,
    info: GuestPtr<u8>,
    length: u32,
    ret: GuestPtr<u32>,
) -> NtStatus {
    call(Sysno::NtQueryObject, &[handle.slot(), class.slot(), info.slot(), length.slot(), ret.slot()])
}

/// `NTSTATUS NtSetInformationObject(HANDLE Handle, OBJECT_INFORMATION_CLASS ObjectInformationClass,
/// PVOID ObjectInformation, ULONG ObjectInformationLength)`
#[unsafe(no_mangle)]
pub extern "system" fn NtSetInformationObject(handle: Handle, class: u32, info: GuestPtr<u8>, length: u32) -> NtStatus {
    call(Sysno::NtSetInformationObject, &[handle.slot(), class.slot(), info.slot(), length.slot()])
}

/// `NTSTATUS NtLockFile(HANDLE FileHandle, HANDLE Event, PIO_APC_ROUTINE ApcRoutine,
/// PVOID ApcContext, PIO_STATUS_BLOCK IoStatusBlock, PLARGE_INTEGER ByteOffset,
/// PLARGE_INTEGER Length, ULONG Key, BOOLEAN FailImmediately, BOOLEAN ExclusiveLock)`
#[unsafe(no_mangle)]
pub extern "system" fn NtLockFile(
    file: Handle,
    event: Handle,
    apc_routine: FnPtr<IoApc>,
    apc_context: GuestPtr<c_void>,
    io_status: GuestPtr<IoStatusBlock>,
    offset: GuestPtr<i64>,
    length: GuestPtr<i64>,
    key: u32,
    fail_immediately: u8,
    exclusive: u8,
) -> NtStatus {
    let args = [
        file.slot(),
        event.slot(),
        apc_routine.slot(),
        apc_context.slot(),
        io_status.slot(),
        offset.slot(),
        length.slot(),
        key.slot(),
        fail_immediately.slot(),
        exclusive.slot(),
    ];
    call(Sysno::NtLockFile, &args)
}

/// `NTSTATUS NtUnlockFile(HANDLE FileHandle, PIO_STATUS_BLOCK IoStatusBlock,
/// PLARGE_INTEGER ByteOffset, PLARGE_INTEGER Length, ULONG Key)`
#[unsafe(no_mangle)]
pub extern "system" fn NtUnlockFile(
    file: Handle,
    io_status: GuestPtr<IoStatusBlock>,
    offset: GuestPtr<i64>,
    length: GuestPtr<i64>,
    key: u32,
) -> NtStatus {
    call(Sysno::NtUnlockFile, &[file.slot(), io_status.slot(), offset.slot(), length.slot(), key.slot()])
}

// ------------------------------------------------------------ M6: sync objects

/// `NTSTATUS NtCreateEvent(PHANDLE EventHandle, ACCESS_MASK DesiredAccess,
/// POBJECT_ATTRIBUTES ObjectAttributes, EVENT_TYPE EventType, BOOLEAN InitialState)`
#[unsafe(no_mangle)]
pub extern "system" fn NtCreateEvent(
    handle: GuestPtr<Handle>,
    access: u32,
    oa: GuestPtr<ObjectAttributes>,
    event_type: u32,
    initial: u8,
) -> NtStatus {
    call(Sysno::NtCreateEvent, &[handle.slot(), access.slot(), oa.slot(), event_type.slot(), initial.slot()])
}

/// `NTSTATUS NtOpenEvent(PHANDLE EventHandle, ACCESS_MASK DesiredAccess,
/// POBJECT_ATTRIBUTES ObjectAttributes)`
#[unsafe(no_mangle)]
pub extern "system" fn NtOpenEvent(handle: GuestPtr<Handle>, access: u32, oa: GuestPtr<ObjectAttributes>) -> NtStatus {
    call(Sysno::NtOpenEvent, &[handle.slot(), access.slot(), oa.slot()])
}

/// `NTSTATUS NtSetEvent(HANDLE EventHandle, PLONG PreviousState)`
#[unsafe(no_mangle)]
pub extern "system" fn NtSetEvent(handle: Handle, previous: GuestPtr<i32>) -> NtStatus {
    call(Sysno::NtSetEvent, &[handle.slot(), previous.slot()])
}

/// `NTSTATUS NtResetEvent(HANDLE EventHandle, PLONG PreviousState)`
#[unsafe(no_mangle)]
pub extern "system" fn NtResetEvent(handle: Handle, previous: GuestPtr<i32>) -> NtStatus {
    call(Sysno::NtResetEvent, &[handle.slot(), previous.slot()])
}

/// `NTSTATUS NtClearEvent(HANDLE EventHandle)`
#[unsafe(no_mangle)]
pub extern "system" fn NtClearEvent(handle: Handle) -> NtStatus {
    call(Sysno::NtClearEvent, &[handle.slot()])
}

/// `NTSTATUS NtPulseEvent(HANDLE EventHandle, PLONG PreviousState)`
#[unsafe(no_mangle)]
pub extern "system" fn NtPulseEvent(handle: Handle, previous: GuestPtr<i32>) -> NtStatus {
    call(Sysno::NtPulseEvent, &[handle.slot(), previous.slot()])
}

/// `NTSTATUS NtQueryEvent(HANDLE EventHandle, EVENT_INFORMATION_CLASS EventInformationClass,
/// PVOID EventInformation, ULONG EventInformationLength, PULONG ReturnLength)`
#[unsafe(no_mangle)]
pub extern "system" fn NtQueryEvent(
    handle: Handle,
    class: u32,
    info: GuestPtr<u8>,
    length: u32,
    ret: GuestPtr<u32>,
) -> NtStatus {
    call(Sysno::NtQueryEvent, &[handle.slot(), class.slot(), info.slot(), length.slot(), ret.slot()])
}

/// `NTSTATUS NtSetEventBoostPriority(HANDLE EventHandle)`
#[unsafe(no_mangle)]
pub extern "system" fn NtSetEventBoostPriority(handle: Handle) -> NtStatus {
    call(Sysno::NtSetEventBoostPriority, &[handle.slot()])
}

/// `NTSTATUS NtCreateMutant(PHANDLE MutantHandle, ACCESS_MASK DesiredAccess,
/// POBJECT_ATTRIBUTES ObjectAttributes, BOOLEAN InitialOwner)`
#[unsafe(no_mangle)]
pub extern "system" fn NtCreateMutant(
    handle: GuestPtr<Handle>,
    access: u32,
    oa: GuestPtr<ObjectAttributes>,
    owner: u8,
) -> NtStatus {
    call(Sysno::NtCreateMutant, &[handle.slot(), access.slot(), oa.slot(), owner.slot()])
}

/// `NTSTATUS NtOpenMutant(PHANDLE MutantHandle, ACCESS_MASK DesiredAccess,
/// POBJECT_ATTRIBUTES ObjectAttributes)`
#[unsafe(no_mangle)]
pub extern "system" fn NtOpenMutant(handle: GuestPtr<Handle>, access: u32, oa: GuestPtr<ObjectAttributes>) -> NtStatus {
    call(Sysno::NtOpenMutant, &[handle.slot(), access.slot(), oa.slot()])
}

/// `NTSTATUS NtReleaseMutant(HANDLE MutantHandle, PLONG PreviousCount)`
#[unsafe(no_mangle)]
pub extern "system" fn NtReleaseMutant(handle: Handle, previous: GuestPtr<i32>) -> NtStatus {
    call(Sysno::NtReleaseMutant, &[handle.slot(), previous.slot()])
}

/// `NTSTATUS NtQueryMutant(HANDLE MutantHandle, MUTANT_INFORMATION_CLASS MutantInformationClass,
/// PVOID MutantInformation, ULONG MutantInformationLength, PULONG ReturnLength)`
#[unsafe(no_mangle)]
pub extern "system" fn NtQueryMutant(
    handle: Handle,
    class: u32,
    info: GuestPtr<u8>,
    length: u32,
    ret: GuestPtr<u32>,
) -> NtStatus {
    call(Sysno::NtQueryMutant, &[handle.slot(), class.slot(), info.slot(), length.slot(), ret.slot()])
}

/// `NTSTATUS NtCreateSemaphore(PHANDLE SemaphoreHandle, ACCESS_MASK DesiredAccess,
/// POBJECT_ATTRIBUTES ObjectAttributes, LONG InitialCount, LONG MaximumCount)`
#[unsafe(no_mangle)]
pub extern "system" fn NtCreateSemaphore(
    handle: GuestPtr<Handle>,
    access: u32,
    oa: GuestPtr<ObjectAttributes>,
    initial: i32,
    maximum: i32,
) -> NtStatus {
    call(Sysno::NtCreateSemaphore, &[handle.slot(), access.slot(), oa.slot(), initial.slot(), maximum.slot()])
}

/// `NTSTATUS NtOpenSemaphore(PHANDLE SemaphoreHandle, ACCESS_MASK DesiredAccess,
/// POBJECT_ATTRIBUTES ObjectAttributes)`
#[unsafe(no_mangle)]
pub extern "system" fn NtOpenSemaphore(
    handle: GuestPtr<Handle>,
    access: u32,
    oa: GuestPtr<ObjectAttributes>,
) -> NtStatus {
    call(Sysno::NtOpenSemaphore, &[handle.slot(), access.slot(), oa.slot()])
}

/// `NTSTATUS NtReleaseSemaphore(HANDLE SemaphoreHandle, LONG ReleaseCount, PLONG PreviousCount)`
#[unsafe(no_mangle)]
pub extern "system" fn NtReleaseSemaphore(handle: Handle, count: i32, previous: GuestPtr<i32>) -> NtStatus {
    call(Sysno::NtReleaseSemaphore, &[handle.slot(), count.slot(), previous.slot()])
}

/// `NTSTATUS NtQuerySemaphore(HANDLE SemaphoreHandle, SEMAPHORE_INFORMATION_CLASS
/// SemaphoreInformationClass, PVOID SemaphoreInformation, ULONG SemaphoreInformationLength,
/// PULONG ReturnLength)`
#[unsafe(no_mangle)]
pub extern "system" fn NtQuerySemaphore(
    handle: Handle,
    class: u32,
    info: GuestPtr<u8>,
    length: u32,
    ret: GuestPtr<u32>,
) -> NtStatus {
    call(Sysno::NtQuerySemaphore, &[handle.slot(), class.slot(), info.slot(), length.slot(), ret.slot()])
}

/// `NTSTATUS NtCreateTimer(PHANDLE TimerHandle, ACCESS_MASK DesiredAccess,
/// POBJECT_ATTRIBUTES ObjectAttributes, TIMER_TYPE TimerType)` (D253)
#[unsafe(no_mangle)]
pub extern "system" fn NtCreateTimer(
    handle: GuestPtr<Handle>,
    access: u32,
    oa: GuestPtr<ObjectAttributes>,
    timer_type: u32,
) -> NtStatus {
    call(Sysno::NtCreateTimer, &[handle.slot(), access.slot(), oa.slot(), timer_type.slot()])
}

/// `NTSTATUS NtOpenTimer(PHANDLE TimerHandle, ACCESS_MASK DesiredAccess,
/// POBJECT_ATTRIBUTES ObjectAttributes)` (D253)
#[unsafe(no_mangle)]
pub extern "system" fn NtOpenTimer(handle: GuestPtr<Handle>, access: u32, oa: GuestPtr<ObjectAttributes>) -> NtStatus {
    call(Sysno::NtOpenTimer, &[handle.slot(), access.slot(), oa.slot()])
}

/// `NTSTATUS NtSetTimer(HANDLE TimerHandle, PLARGE_INTEGER DueTime,
/// PTIMER_APC_ROUTINE TimerApcRoutine, PVOID TimerContext, BOOLEAN
/// ResumeTimer, LONG Period, PBOOLEAN PreviousState)` (D253): the runtime's
/// scheduler fires it; the routine runs as a user APC of this thread.
#[unsafe(no_mangle)]
pub extern "system" fn NtSetTimer(
    handle: Handle,
    due: GuestPtr<i64>,
    routine: FnPtr<TimerApc>,
    context: GuestPtr<c_void>,
    resume: u8,
    period: i32,
    previous: GuestPtr<u8>,
) -> NtStatus {
    call(
        Sysno::NtSetTimer,
        &[handle.slot(), due.slot(), routine.slot(), context.slot(), resume.slot(), period.slot(), previous.slot()],
    )
}

/// `NTSTATUS NtCancelTimer(HANDLE TimerHandle, PBOOLEAN CurrentState)` (D253)
#[unsafe(no_mangle)]
pub extern "system" fn NtCancelTimer(handle: Handle, current: GuestPtr<u8>) -> NtStatus {
    call(Sysno::NtCancelTimer, &[handle.slot(), current.slot()])
}

/// `NTSTATUS NtQueryTimer(HANDLE TimerHandle, TIMER_INFORMATION_CLASS
/// TimerInformationClass, PVOID TimerInformation, ULONG
/// TimerInformationLength, PULONG ReturnLength)` (D345)
#[unsafe(no_mangle)]
pub extern "system" fn NtQueryTimer(
    handle: Handle,
    class: u32,
    info: GuestPtr<u8>,
    length: u32,
    ret: GuestPtr<u32>,
) -> NtStatus {
    call(Sysno::NtQueryTimer, &[handle.slot(), class.slot(), info.slot(), length.slot(), ret.slot()])
}

/// `NTSTATUS NtSetTimerEx(HANDLE TimerHandle, TIMER_SET_INFORMATION_CLASS
/// TimerSetInformationClass, PVOID TimerSetInformation, ULONG
/// TimerSetInformationLength)` (D345)
#[unsafe(no_mangle)]
pub extern "system" fn NtSetTimerEx(handle: Handle, class: u32, info: GuestPtr<u8>, length: u32) -> NtStatus {
    call(Sysno::NtSetTimerEx, &[handle.slot(), class.slot(), info.slot(), length.slot()])
}

/// `NTSTATUS NtQueryTimerResolution(PULONG MaximumTime, PULONG MinimumTime,
/// PULONG CurrentTime)` (D345)
#[unsafe(no_mangle)]
pub extern "system" fn NtQueryTimerResolution(
    minimum: GuestPtr<u32>,
    maximum: GuestPtr<u32>,
    current: GuestPtr<u32>,
) -> NtStatus {
    call(Sysno::NtQueryTimerResolution, &[minimum.slot(), maximum.slot(), current.slot()])
}

/// `NTSTATUS NtSetTimerResolution(ULONG DesiredTime, BOOLEAN SetResolution,
/// PULONG ActualTime)` (D345)
#[unsafe(no_mangle)]
pub extern "system" fn NtSetTimerResolution(desired: u32, set: u8, current: GuestPtr<u32>) -> NtStatus {
    call(Sysno::NtSetTimerResolution, &[desired.slot(), set.slot(), current.slot()])
}

/// `NTSTATUS NtCreateTimer2(PHANDLE TimerHandle, PVOID Reserved1,
/// POBJECT_ATTRIBUTES ObjectAttributes, ULONG Attributes, ACCESS_MASK
/// DesiredAccess)` (D345; the order native timer probe run r1 confirmed)
#[unsafe(no_mangle)]
pub extern "system" fn NtCreateTimer2(
    handle: GuestPtr<Handle>,
    reserved: GuestPtr<c_void>,
    oa: GuestPtr<ObjectAttributes>,
    attributes: u32,
    access: u32,
) -> NtStatus {
    call(Sysno::NtCreateTimer2, &[handle.slot(), reserved.slot(), oa.slot(), attributes.slot(), access.slot()])
}

/// `NTSTATUS NtSetTimer2(HANDLE TimerHandle, PLARGE_INTEGER DueTime,
/// PLARGE_INTEGER Period, PT2_SET_PARAMETERS Parameters)` (D345)
#[unsafe(no_mangle)]
pub extern "system" fn NtSetTimer2(
    handle: Handle,
    due: GuestPtr<i64>,
    period: GuestPtr<i64>,
    params: GuestPtr<T2SetParameters>,
) -> NtStatus {
    call(Sysno::NtSetTimer2, &[handle.slot(), due.slot(), period.slot(), params.slot()])
}

/// `NTSTATUS NtCancelTimer2(HANDLE TimerHandle, PT2_CANCEL_PARAMETERS
/// Parameters)` (D345)
#[unsafe(no_mangle)]
pub extern "system" fn NtCancelTimer2(handle: Handle, params: GuestPtr<T2CancelParameters>) -> NtStatus {
    call(Sysno::NtCancelTimer2, &[handle.slot(), params.slot()])
}

/// `NTSTATUS NtQueueApcThreadEx(HANDLE ThreadHandle, HANDLE
/// UserApcReserveHandle, PPS_APC_ROUTINE ApcRoutine, PVOID ApcArgument1,
/// PVOID ApcArgument2, PVOID ApcArgument3)` (D349): a NULL reserve handle
/// queues as `NtQueueApcThread`; a special user APC is not supported.
#[unsafe(no_mangle)]
pub extern "system" fn NtQueueApcThreadEx(
    thread: Handle,
    reserve: Handle,
    routine: FnPtr<UserApc>,
    a1: GuestPtr<c_void>,
    a2: GuestPtr<c_void>,
    a3: GuestPtr<c_void>,
) -> NtStatus {
    call(Sysno::NtQueueApcThreadEx, &[thread.slot(), reserve.slot(), routine.slot(), a1.slot(), a2.slot(), a3.slot()])
}

/// `NTSTATUS NtAlertResumeThread(HANDLE ThreadHandle, PULONG
/// PreviousSuspendCount)` (D349)
#[unsafe(no_mangle)]
pub extern "system" fn NtAlertResumeThread(thread: Handle, previous: GuestPtr<u32>) -> NtStatus {
    call(Sysno::NtAlertResumeThread, &[thread.slot(), previous.slot()])
}

/// `NTSTATUS NtQueueApcThread(HANDLE ThreadHandle, PPS_APC_ROUTINE ApcRoutine,
/// PVOID ApcArgument1, PVOID ApcArgument2, PVOID ApcArgument3)` (D245)
#[unsafe(no_mangle)]
pub extern "system" fn NtQueueApcThread(
    thread: Handle,
    routine: FnPtr<UserApc>,
    a1: GuestPtr<c_void>,
    a2: GuestPtr<c_void>,
    a3: GuestPtr<c_void>,
) -> NtStatus {
    call(Sysno::NtQueueApcThread, &[thread.slot(), routine.slot(), a1.slot(), a2.slot(), a3.slot()])
}

/// `NTSTATUS NtWaitForSingleObject(HANDLE Handle, BOOLEAN Alertable, PLARGE_INTEGER Timeout)`
#[unsafe(no_mangle)]
pub extern "system" fn NtWaitForSingleObject(handle: Handle, alertable: u8, timeout: GuestPtr<i64>) -> NtStatus {
    body_NtWaitForSingleObject(handle, alertable, timeout)
}

/// `NtWaitForSingleObject` itself, which a raw `syscall` reaches whatever the export's
/// bytes hold (D1011).
#[cfg(not(target_arch = "x86"))]
#[allow(non_snake_case)]
#[inline(never)]
pub(crate) extern "system" fn raw_NtWaitForSingleObject(
    handle: Handle,
    alertable: u8,
    timeout: GuestPtr<i64>,
) -> NtStatus {
    // A barrier, so this copy is not merged with the export (D1011).
    core::hint::black_box(());
    body_NtWaitForSingleObject(handle, alertable, timeout)
}

/// The body `NtWaitForSingleObject` and its raw entry share.
#[allow(non_snake_case)]
#[inline(always)]
extern "system" fn body_NtWaitForSingleObject(handle: Handle, alertable: u8, timeout: GuestPtr<i64>) -> NtStatus {
    after_wait(call(Sysno::NtWaitForSingleObject, &[handle.slot(), alertable.slot(), timeout.slot()]))
}

/// `NTSTATUS NtWaitForMultipleObjects(ULONG Count, HANDLE Handles[], WAIT_TYPE WaitType,
/// BOOLEAN Alertable, PLARGE_INTEGER Timeout)`
#[unsafe(no_mangle)]
pub extern "system" fn NtWaitForMultipleObjects(
    count: u32,
    handles: GuestPtr<Handle>,
    wait_type: u32,
    alertable: u8,
    timeout: GuestPtr<i64>,
) -> NtStatus {
    body_NtWaitForMultipleObjects(count, handles, wait_type, alertable, timeout)
}

/// `NtWaitForMultipleObjects` itself, which a raw `syscall` reaches whatever the export's
/// bytes hold (D1011).
#[cfg(not(target_arch = "x86"))]
#[allow(non_snake_case)]
#[inline(never)]
pub(crate) extern "system" fn raw_NtWaitForMultipleObjects(
    count: u32,
    handles: GuestPtr<Handle>,
    wait_type: u32,
    alertable: u8,
    timeout: GuestPtr<i64>,
) -> NtStatus {
    // A barrier, so this copy is not merged with the export (D1011).
    core::hint::black_box(());
    body_NtWaitForMultipleObjects(count, handles, wait_type, alertable, timeout)
}

/// The body `NtWaitForMultipleObjects` and its raw entry share.
#[allow(non_snake_case)]
#[inline(always)]
extern "system" fn body_NtWaitForMultipleObjects(
    count: u32,
    handles: GuestPtr<Handle>,
    wait_type: u32,
    alertable: u8,
    timeout: GuestPtr<i64>,
) -> NtStatus {
    let args = [count.slot(), handles.slot(), wait_type.slot(), alertable.slot(), timeout.slot()];
    after_wait(call(Sysno::NtWaitForMultipleObjects, &args))
}

/// `NTSTATUS NtSignalAndWaitForSingleObject(HANDLE SignalHandle, HANDLE WaitHandle,
/// BOOLEAN Alertable, PLARGE_INTEGER Timeout)`
#[unsafe(no_mangle)]
pub extern "system" fn NtSignalAndWaitForSingleObject(
    signal: Handle,
    wait: Handle,
    alertable: u8,
    timeout: GuestPtr<i64>,
) -> NtStatus {
    body_NtSignalAndWaitForSingleObject(signal, wait, alertable, timeout)
}

/// `NtSignalAndWaitForSingleObject` itself, which a raw `syscall` reaches whatever the export's
/// bytes hold (D1011).
#[cfg(not(target_arch = "x86"))]
#[allow(non_snake_case)]
#[inline(never)]
pub(crate) extern "system" fn raw_NtSignalAndWaitForSingleObject(
    signal: Handle,
    wait: Handle,
    alertable: u8,
    timeout: GuestPtr<i64>,
) -> NtStatus {
    // A barrier, so this copy is not merged with the export (D1011).
    core::hint::black_box(());
    body_NtSignalAndWaitForSingleObject(signal, wait, alertable, timeout)
}

/// The body `NtSignalAndWaitForSingleObject` and its raw entry share.
#[allow(non_snake_case)]
#[inline(always)]
extern "system" fn body_NtSignalAndWaitForSingleObject(
    signal: Handle,
    wait: Handle,
    alertable: u8,
    timeout: GuestPtr<i64>,
) -> NtStatus {
    after_wait(call(
        Sysno::NtSignalAndWaitForSingleObject,
        &[signal.slot(), wait.slot(), alertable.slot(), timeout.slot()],
    ))
}

// ------------------------------------------------------------ M11: keyed events (D978)

/// `NTSTATUS NtCreateKeyedEvent(PHANDLE KeyedEventHandle, ACCESS_MASK
/// DesiredAccess, POBJECT_ATTRIBUTES ObjectAttributes, ULONG Flags)`
#[unsafe(no_mangle)]
pub extern "system" fn NtCreateKeyedEvent(
    handle: GuestPtr<Handle>,
    access: u32,
    oa: GuestPtr<ObjectAttributes>,
    flags: u32,
) -> NtStatus {
    call(Sysno::NtCreateKeyedEvent, &[handle.slot(), access.slot(), oa.slot(), flags.slot()])
}

/// `NTSTATUS NtOpenKeyedEvent(PHANDLE KeyedEventHandle, ACCESS_MASK
/// DesiredAccess, POBJECT_ATTRIBUTES ObjectAttributes)`
#[unsafe(no_mangle)]
pub extern "system" fn NtOpenKeyedEvent(
    handle: GuestPtr<Handle>,
    access: u32,
    oa: GuestPtr<ObjectAttributes>,
) -> NtStatus {
    call(Sysno::NtOpenKeyedEvent, &[handle.slot(), access.slot(), oa.slot()])
}

/// `NTSTATUS NtWaitForKeyedEvent(HANDLE KeyedEventHandle, PVOID Key,
/// BOOLEAN Alertable, PLARGE_INTEGER Timeout)`
#[unsafe(no_mangle)]
pub extern "system" fn NtWaitForKeyedEvent(
    handle: Handle,
    key: GuestPtr<c_void>,
    alertable: u8,
    timeout: GuestPtr<i64>,
) -> NtStatus {
    body_NtWaitForKeyedEvent(handle, key, alertable, timeout)
}

/// `NtWaitForKeyedEvent` itself, which a raw `syscall` reaches whatever the export's
/// bytes hold (D1011).
#[cfg(not(target_arch = "x86"))]
#[allow(non_snake_case)]
#[inline(never)]
pub(crate) extern "system" fn raw_NtWaitForKeyedEvent(
    handle: Handle,
    key: GuestPtr<c_void>,
    alertable: u8,
    timeout: GuestPtr<i64>,
) -> NtStatus {
    // A barrier, so this copy is not merged with the export (D1011).
    core::hint::black_box(());
    body_NtWaitForKeyedEvent(handle, key, alertable, timeout)
}

/// The body `NtWaitForKeyedEvent` and its raw entry share.
#[allow(non_snake_case)]
#[inline(always)]
extern "system" fn body_NtWaitForKeyedEvent(
    handle: Handle,
    key: GuestPtr<c_void>,
    alertable: u8,
    timeout: GuestPtr<i64>,
) -> NtStatus {
    after_wait(call(Sysno::NtWaitForKeyedEvent, &[handle.slot(), key.slot(), alertable.slot(), timeout.slot()]))
}

/// `NTSTATUS NtReleaseKeyedEvent(HANDLE KeyedEventHandle, PVOID Key,
/// BOOLEAN Alertable, PLARGE_INTEGER Timeout)`
#[unsafe(no_mangle)]
pub extern "system" fn NtReleaseKeyedEvent(
    handle: Handle,
    key: GuestPtr<c_void>,
    alertable: u8,
    timeout: GuestPtr<i64>,
) -> NtStatus {
    body_NtReleaseKeyedEvent(handle, key, alertable, timeout)
}

/// `NtReleaseKeyedEvent` itself, which a raw `syscall` reaches whatever the export's
/// bytes hold (D1011).
#[cfg(not(target_arch = "x86"))]
#[allow(non_snake_case)]
#[inline(never)]
pub(crate) extern "system" fn raw_NtReleaseKeyedEvent(
    handle: Handle,
    key: GuestPtr<c_void>,
    alertable: u8,
    timeout: GuestPtr<i64>,
) -> NtStatus {
    // A barrier, so this copy is not merged with the export (D1011).
    core::hint::black_box(());
    body_NtReleaseKeyedEvent(handle, key, alertable, timeout)
}

/// The body `NtReleaseKeyedEvent` and its raw entry share.
#[allow(non_snake_case)]
#[inline(always)]
extern "system" fn body_NtReleaseKeyedEvent(
    handle: Handle,
    key: GuestPtr<c_void>,
    alertable: u8,
    timeout: GuestPtr<i64>,
) -> NtStatus {
    after_wait(call(Sysno::NtReleaseKeyedEvent, &[handle.slot(), key.slot(), alertable.slot(), timeout.slot()]))
}

// ------------------------------------------- M11: \KnownDlls (D984)

/// `NTSTATUS NtOpenDirectoryObject(PHANDLE DirectoryHandle, ACCESS_MASK
/// DesiredAccess, POBJECT_ATTRIBUTES ObjectAttributes)`
#[unsafe(no_mangle)]
pub extern "system" fn NtOpenDirectoryObject(
    handle: GuestPtr<Handle>,
    access: u32,
    oa: GuestPtr<ObjectAttributes>,
) -> NtStatus {
    call(Sysno::NtOpenDirectoryObject, &[handle.slot(), access.slot(), oa.slot()])
}

/// `NTSTATUS NtQueryDirectoryObject(HANDLE DirectoryHandle, PVOID Buffer,
/// ULONG Length, BOOLEAN ReturnSingleEntry, BOOLEAN RestartScan, PULONG
/// Context, PULONG ReturnLength)`
#[unsafe(no_mangle)]
pub extern "system" fn NtQueryDirectoryObject(
    handle: Handle,
    buffer: GuestPtr<u8>,
    length: u32,
    single: u8,
    restart: u8,
    context: GuestPtr<u32>,
    return_length: GuestPtr<u32>,
) -> NtStatus {
    body_NtQueryDirectoryObject(handle, buffer, length, single, restart, context, return_length)
}

/// `NtQueryDirectoryObject` itself, which a raw `syscall` reaches whatever the export's
/// bytes hold (D1011).
#[cfg(not(target_arch = "x86"))]
#[allow(non_snake_case)]
#[inline(never)]
pub(crate) extern "system" fn raw_NtQueryDirectoryObject(
    handle: Handle,
    buffer: GuestPtr<u8>,
    length: u32,
    single: u8,
    restart: u8,
    context: GuestPtr<u32>,
    return_length: GuestPtr<u32>,
) -> NtStatus {
    // A barrier, so this copy is not merged with the export (D1011).
    core::hint::black_box(());
    body_NtQueryDirectoryObject(handle, buffer, length, single, restart, context, return_length)
}

/// The body `NtQueryDirectoryObject` and its raw entry share.
#[allow(non_snake_case)]
#[inline(always)]
extern "system" fn body_NtQueryDirectoryObject(
    handle: Handle,
    buffer: GuestPtr<u8>,
    length: u32,
    single: u8,
    restart: u8,
    context: GuestPtr<u32>,
    return_length: GuestPtr<u32>,
) -> NtStatus {
    call(
        Sysno::NtQueryDirectoryObject,
        &[
            handle.slot(),
            buffer.slot(),
            length.slot(),
            single.slot(),
            restart.slot(),
            context.slot(),
            return_length.slot(),
        ],
    )
}

/// `NTSTATUS NtOpenSymbolicLinkObject(PHANDLE LinkHandle, ACCESS_MASK
/// DesiredAccess, POBJECT_ATTRIBUTES ObjectAttributes)`
#[unsafe(no_mangle)]
pub extern "system" fn NtOpenSymbolicLinkObject(
    handle: GuestPtr<Handle>,
    access: u32,
    oa: GuestPtr<ObjectAttributes>,
) -> NtStatus {
    call(Sysno::NtOpenSymbolicLinkObject, &[handle.slot(), access.slot(), oa.slot()])
}

/// `NTSTATUS NtQuerySymbolicLinkObject(HANDLE LinkHandle, PUNICODE_STRING
/// LinkTarget, PULONG ReturnedLength)`
#[unsafe(no_mangle)]
pub extern "system" fn NtQuerySymbolicLinkObject(
    handle: Handle,
    target: GuestPtr<UnicodeString>,
    return_length: GuestPtr<u32>,
) -> NtStatus {
    call(Sysno::NtQuerySymbolicLinkObject, &[handle.slot(), target.slot(), return_length.slot()])
}

// ------------------------------------------------------------ M6: threads

/// `NTSTATUS NtCreateThreadEx(PHANDLE ThreadHandle, ACCESS_MASK DesiredAccess,
/// POBJECT_ATTRIBUTES ObjectAttributes, HANDLE ProcessHandle, PVOID StartRoutine,
/// PVOID Argument, ULONG CreateFlags, SIZE_T ZeroBits, SIZE_T StackSize,
/// SIZE_T MaximumStackSize, PPS_ATTRIBUTE_LIST AttributeList)`
#[unsafe(no_mangle)]
pub extern "system" fn NtCreateThreadEx(
    handle: GuestPtr<Handle>,
    access: u32,
    oa: GuestPtr<ObjectAttributes>,
    process: Handle,
    start: FnPtr<ThreadStart>,
    argument: GuestPtr<c_void>,
    flags: u32,
    zero_bits: usize,
    stack_size: usize,
    max_stack_size: usize,
    attributes: GuestPtr<PsAttributeList<1>>,
) -> NtStatus {
    let args = [
        handle.slot(),
        access.slot(),
        oa.slot(),
        process.slot(),
        start.slot(),
        argument.slot(),
        flags.slot(),
        zero_bits.slot(),
        stack_size.slot(),
        max_stack_size.slot(),
        attributes.slot(),
    ];
    call(Sysno::NtCreateThreadEx, &args)
}

/// `NTSTATUS NtTerminateThread(HANDLE ThreadHandle, NTSTATUS ExitStatus)`
#[unsafe(no_mangle)]
pub extern "system" fn NtTerminateThread(thread: Handle, exit_status: NtStatus) -> NtStatus {
    call(Sysno::NtTerminateThread, &[thread.slot(), exit_status.slot()])
}

/// `NTSTATUS NtResumeThread(HANDLE ThreadHandle, PULONG PreviousSuspendCount)`
#[unsafe(no_mangle)]
pub extern "system" fn NtResumeThread(thread: Handle, previous: GuestPtr<u32>) -> NtStatus {
    call(Sysno::NtResumeThread, &[thread.slot(), previous.slot()])
}

/// `NTSTATUS NtSuspendThread(HANDLE ThreadHandle, PULONG PreviousSuspendCount)`
#[unsafe(no_mangle)]
pub extern "system" fn NtSuspendThread(thread: Handle, previous: GuestPtr<u32>) -> NtStatus {
    call(Sysno::NtSuspendThread, &[thread.slot(), previous.slot()])
}

/// `NTSTATUS NtOpenThread(PHANDLE ThreadHandle, ACCESS_MASK DesiredAccess,
/// POBJECT_ATTRIBUTES ObjectAttributes, PCLIENT_ID ClientId)`
#[unsafe(no_mangle)]
pub extern "system" fn NtOpenThread(
    handle: GuestPtr<Handle>,
    access: u32,
    oa: GuestPtr<ObjectAttributes>,
    client_id: GuestPtr<ClientId>,
) -> NtStatus {
    call(Sysno::NtOpenThread, &[handle.slot(), access.slot(), oa.slot(), client_id.slot()])
}

/// `NTSTATUS NtOpenProcess(PHANDLE ProcessHandle, ACCESS_MASK DesiredAccess,
/// POBJECT_ATTRIBUTES ObjectAttributes, PCLIENT_ID ClientId)` (D278)
#[unsafe(no_mangle)]
pub extern "system" fn NtOpenProcess(
    handle: GuestPtr<Handle>,
    access: u32,
    oa: GuestPtr<ObjectAttributes>,
    client_id: GuestPtr<ClientId>,
) -> NtStatus {
    call(Sysno::NtOpenProcess, &[handle.slot(), access.slot(), oa.slot(), client_id.slot()])
}

/// `NTSTATUS NtGetNextProcess(HANDLE ProcessHandle, ACCESS_MASK DesiredAccess,
/// ULONG HandleAttributes, ULONG Flags, PHANDLE NewProcessHandle)` (D278)
#[unsafe(no_mangle)]
pub extern "system" fn NtGetNextProcess(
    process: Handle,
    access: u32,
    attributes: u32,
    flags: u32,
    out: GuestPtr<Handle>,
) -> NtStatus {
    call(Sysno::NtGetNextProcess, &[process.slot(), access.slot(), attributes.slot(), flags.slot(), out.slot()])
}

/// `NTSTATUS NtGetNextThread(HANDLE ProcessHandle, HANDLE ThreadHandle,
/// ACCESS_MASK DesiredAccess, ULONG HandleAttributes, ULONG Flags, PHANDLE
/// NewThreadHandle)` (D989)
#[unsafe(no_mangle)]
pub extern "system" fn NtGetNextThread(
    process: Handle,
    thread: Handle,
    access: u32,
    attributes: u32,
    flags: u32,
    out: GuestPtr<Handle>,
) -> NtStatus {
    call(
        Sysno::NtGetNextThread,
        &[process.slot(), thread.slot(), access.slot(), attributes.slot(), flags.slot(), out.slot()],
    )
}

/// `NTSTATUS NtSetInformationProcess(HANDLE ProcessHandle, PROCESSINFOCLASS
/// ProcessInformationClass, PVOID ProcessInformation, ULONG
/// ProcessInformationLength)` (D990): `ProcessInstrumentationCallback`
/// only. The NT layer checks the call; the callback, once accepted, is
/// installed here (icb.rs): the address alone, or the third member of the
/// 16-byte form (4 and 12 bytes in 32-bit code, D1192).
#[unsafe(no_mangle)]
pub extern "system" fn NtSetInformationProcess(
    process: Handle,
    class: u32,
    info: GuestPtr<u8>,
    length: u32,
) -> NtStatus {
    body_NtSetInformationProcess(process, class, info, length)
}

/// `NtSetInformationProcess` itself, which a raw `syscall` reaches whatever the export's
/// bytes hold (D1011).
#[cfg(not(target_arch = "x86"))]
#[allow(non_snake_case)]
#[inline(never)]
pub(crate) extern "system" fn raw_NtSetInformationProcess(
    process: Handle,
    class: u32,
    info: GuestPtr<u8>,
    length: u32,
) -> NtStatus {
    // A barrier, so this copy is not merged with the export (D1011).
    core::hint::black_box(());
    body_NtSetInformationProcess(process, class, info, length)
}

/// The body `NtSetInformationProcess` and its raw entry share.
#[allow(non_snake_case)]
#[inline(always)]
extern "system" fn body_NtSetInformationProcess(
    process: Handle,
    class: u32,
    info: GuestPtr<u8>,
    length: u32,
) -> NtStatus {
    let set = |info: GuestPtr<u8>| {
        call(Sysno::NtSetInformationProcess, &[process.slot(), class.slot(), info.slot(), length.slot()])
    };
    if class != nt_types::memory::PROCESS_INSTRUMENTATION_CALLBACK {
        return set(info);
    }
    // It is read once: what the NT layer checks is what is installed.
    let Some((mut own, callback)) = instrumentation_callback(info, length) else { return set(info) };
    let status = set(GuestPtr::of(&mut own).cast());
    if status == NtStatus::SUCCESS && crate::except::is_this_process(process) {
        crate::icb::set(callback);
    }
    status
}

/// The information for `ProcessInstrumentationCallback`: the callback alone, or after the
/// version and a word that is 0.
type CallbackWords = [GuestPtr<Code>; 2];

/// A copy of the information for the class, and the callback in it. None if the NT layer
/// refuses such information.
fn instrumentation_callback(info: GuestPtr<u8>, length: u32) -> Option<(CallbackWords, GuestPtr<Code>)> {
    let aligned = cfg!(target_arch = "x86") || info.slot().is_multiple_of(8);
    // 32-bit code gives the address alone, whatever the length (D1253).
    if cfg!(target_arch = "x86") || length as usize == size_of::<GuestPtr<Code>>() {
        let callback = aligned.then(|| ptr::try_read(info.cast::<GuestPtr<Code>>()))??;
        return Some(([callback, GuestPtr::null()], callback));
    }
    let long = aligned && length as usize == size_of::<InstrumentationCallback>();
    let own = long.then(|| ptr::try_read(info.cast::<CallbackWords>()))??;
    Some((own, own[1]))
}

/// `NTSTATUS NtReadVirtualMemory(HANDLE ProcessHandle, PVOID BaseAddress,
/// PVOID Buffer, SIZE_T NumberOfBytesToRead, PSIZE_T NumberOfBytesRead)`
/// (D988)
#[unsafe(no_mangle)]
pub extern "system" fn NtReadVirtualMemory(
    process: Handle,
    base: GuestPtr<c_void>,
    buffer: GuestPtr<u8>,
    size: usize,
    read: GuestPtr<usize>,
) -> NtStatus {
    call(Sysno::NtReadVirtualMemory, &[process.slot(), base.slot(), buffer.slot(), size.slot(), read.slot()])
}

/// `NTSTATUS NtCreateUserProcess(PHANDLE ProcessHandle, PHANDLE
/// ThreadHandle, ACCESS_MASK ProcessDesiredAccess, ACCESS_MASK
/// ThreadDesiredAccess, POBJECT_ATTRIBUTES ProcessObjectAttributes,
/// POBJECT_ATTRIBUTES ThreadObjectAttributes, ULONG ProcessFlags, ULONG
/// ThreadFlags, PRTL_USER_PROCESS_PARAMETERS ProcessParameters,
/// PPS_CREATE_INFO CreateInfo, PPS_ATTRIBUTE_LIST AttributeList)` (D991)
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn NtCreateUserProcess(
    process: GuestPtr<Handle>,
    thread: GuestPtr<Handle>,
    process_access: u32,
    thread_access: u32,
    process_oa: GuestPtr<ObjectAttributes>,
    thread_oa: GuestPtr<ObjectAttributes>,
    process_flags: u32,
    thread_flags: u32,
    parameters: GuestPtr<RtlUserProcessParameters>,
    create_info: GuestPtr<PsCreateInfo>,
    attributes: GuestPtr<PsAttributeList<1>>,
) -> NtStatus {
    body_NtCreateUserProcess(
        process,
        thread,
        process_access,
        thread_access,
        process_oa,
        thread_oa,
        process_flags,
        thread_flags,
        parameters,
        create_info,
        attributes,
    )
}

/// `NtCreateUserProcess` itself, which a raw `syscall` reaches whatever the export's
/// bytes hold (D1011).
#[cfg(not(target_arch = "x86"))]
#[allow(non_snake_case)]
#[inline(never)]
pub(crate) extern "system" fn raw_NtCreateUserProcess(
    process: GuestPtr<Handle>,
    thread: GuestPtr<Handle>,
    process_access: u32,
    thread_access: u32,
    process_oa: GuestPtr<ObjectAttributes>,
    thread_oa: GuestPtr<ObjectAttributes>,
    process_flags: u32,
    thread_flags: u32,
    parameters: GuestPtr<RtlUserProcessParameters>,
    create_info: GuestPtr<PsCreateInfo>,
    attributes: GuestPtr<PsAttributeList<1>>,
) -> NtStatus {
    // A barrier, so this copy is not merged with the export (D1011).
    core::hint::black_box(());
    body_NtCreateUserProcess(
        process,
        thread,
        process_access,
        thread_access,
        process_oa,
        thread_oa,
        process_flags,
        thread_flags,
        parameters,
        create_info,
        attributes,
    )
}

/// The body `NtCreateUserProcess` and its raw entry share.
#[allow(non_snake_case)]
#[inline(always)]
extern "system" fn body_NtCreateUserProcess(
    process: GuestPtr<Handle>,
    thread: GuestPtr<Handle>,
    process_access: u32,
    thread_access: u32,
    process_oa: GuestPtr<ObjectAttributes>,
    thread_oa: GuestPtr<ObjectAttributes>,
    process_flags: u32,
    thread_flags: u32,
    parameters: GuestPtr<RtlUserProcessParameters>,
    create_info: GuestPtr<PsCreateInfo>,
    attributes: GuestPtr<PsAttributeList<1>>,
) -> NtStatus {
    call(
        Sysno::NtCreateUserProcess,
        &[
            process.slot(),
            thread.slot(),
            process_access.slot(),
            thread_access.slot(),
            process_oa.slot(),
            thread_oa.slot(),
            process_flags.slot(),
            thread_flags.slot(),
            parameters.slot(),
            create_info.slot(),
            attributes.slot(),
        ],
    )
}

/// `NTSTATUS NtQueryInformationThread(HANDLE ThreadHandle, THREADINFOCLASS
/// ThreadInformationClass, PVOID ThreadInformation, ULONG ThreadInformationLength,
/// PULONG ReturnLength)`
#[unsafe(no_mangle)]
pub extern "system" fn NtQueryInformationThread(
    thread: Handle,
    class: u32,
    info: GuestPtr<u8>,
    length: u32,
    ret: GuestPtr<u32>,
) -> NtStatus {
    call(Sysno::NtQueryInformationThread, &[thread.slot(), class.slot(), info.slot(), length.slot(), ret.slot()])
}

/// `NTSTATUS NtSetInformationThread(HANDLE ThreadHandle, THREADINFOCLASS
/// ThreadInformationClass, PVOID ThreadInformation, ULONG ThreadInformationLength)`
#[unsafe(no_mangle)]
pub extern "system" fn NtSetInformationThread(thread: Handle, class: u32, info: GuestPtr<u8>, length: u32) -> NtStatus {
    call(Sysno::NtSetInformationThread, &[thread.slot(), class.slot(), info.slot(), length.slot()])
}

/// `NTSTATUS NtDelayExecution(BOOLEAN Alertable, PLARGE_INTEGER DelayInterval)`
#[unsafe(no_mangle)]
pub extern "system" fn NtDelayExecution(alertable: u8, interval: GuestPtr<i64>) -> NtStatus {
    body_NtDelayExecution(alertable, interval)
}

/// `NtDelayExecution` itself, which a raw `syscall` reaches whatever the export's
/// bytes hold (D1011).
#[cfg(not(target_arch = "x86"))]
#[allow(non_snake_case)]
#[inline(never)]
pub(crate) extern "system" fn raw_NtDelayExecution(alertable: u8, interval: GuestPtr<i64>) -> NtStatus {
    // A barrier, so this copy is not merged with the export (D1011).
    core::hint::black_box(());
    body_NtDelayExecution(alertable, interval)
}

/// The body `NtDelayExecution` and its raw entry share.
#[allow(non_snake_case)]
#[inline(always)]
extern "system" fn body_NtDelayExecution(alertable: u8, interval: GuestPtr<i64>) -> NtStatus {
    after_wait(call(Sysno::NtDelayExecution, &[alertable.slot(), interval.slot()]))
}

/// `NTSTATUS NtTestAlert(VOID)` (D246): with no alert pending, the queued
/// APCs run here and the call returns `STATUS_SUCCESS` (D248, D249).
#[unsafe(no_mangle)]
pub extern "system" fn NtTestAlert() -> NtStatus {
    let status = call(Sysno::NtTestAlert, &[]);
    if status == NtStatus::SUCCESS {
        deliver_user_apcs();
    }
    status
}

/// `NTSTATUS NtAlertThread(HANDLE ThreadHandle)` (D246)
#[unsafe(no_mangle)]
pub extern "system" fn NtAlertThread(thread: Handle) -> NtStatus {
    call(Sysno::NtAlertThread, &[thread.slot()])
}

/// `NTSTATUS NtYieldExecution(VOID)`
#[unsafe(no_mangle)]
pub extern "system" fn NtYieldExecution() -> NtStatus {
    call(Sysno::NtYieldExecution, &[])
}

/// `NTSTATUS NtFlushProcessWriteBuffers(VOID)` (D832): a write barrier
/// across the process's threads.
#[unsafe(no_mangle)]
pub extern "system" fn NtFlushProcessWriteBuffers() -> NtStatus {
    call(Sysno::NtFlushProcessWriteBuffers, &[])
}

/// `NTSTATUS NtWaitForAlertByThreadId(PVOID Address, PLARGE_INTEGER Timeout)`
#[unsafe(no_mangle)]
pub extern "system" fn NtWaitForAlertByThreadId(address: GuestPtr<c_void>, timeout: GuestPtr<i64>) -> NtStatus {
    call(Sysno::NtWaitForAlertByThreadId, &[address.slot(), timeout.slot()])
}

/// `NTSTATUS NtAlertThreadByThreadId(HANDLE ThreadId)`
#[unsafe(no_mangle)]
pub extern "system" fn NtAlertThreadByThreadId(thread_id: Handle) -> NtStatus {
    call(Sysno::NtAlertThreadByThreadId, &[thread_id.slot()])
}

/// `NTSTATUS LdrShutdownThread(VOID)`
#[unsafe(no_mangle)]
pub extern "system" fn LdrShutdownThread() -> NtStatus {
    call(Sysno::LdrShutdownThread, &[])
}

/// `NTSTATUS LdrLockLoaderLock(ULONG Flags, PULONG Disposition, PULONG_PTR Cookie)`
#[unsafe(no_mangle)]
pub extern "system" fn LdrLockLoaderLock(flags: u32, disposition: GuestPtr<u32>, cookie: GuestPtr<usize>) -> NtStatus {
    const TRY_ONLY: u32 = 2;
    // Both places are 0 before anything is refused, and a bad one raises before the lock
    // is taken (native run A51).
    if !disposition.is_null() {
        disposition.write(0);
    }
    if !cookie.is_null() {
        cookie.write(0);
    }
    if flags & !(RAISE | TRY_ONLY) != 0 {
        return loader_lock_status(flags, NtStatus::INVALID_PARAMETER_1);
    }
    if cookie.is_null() {
        return loader_lock_status(flags, NtStatus::INVALID_PARAMETER_3);
    }
    if flags & TRY_ONLY != 0 && disposition.is_null() {
        return loader_lock_status(flags, NtStatus::INVALID_PARAMETER_2);
    }
    let status = call(Sysno::LdrLockLoaderLock, &[(flags & TRY_ONLY).slot(), disposition.slot(), cookie.slot()]);
    loader_lock_status(flags, status)
}

/// `LDR_LOCK_LOADER_LOCK_FLAG_RAISE_ON_ERRORS`, and the same of the unlock.
const RAISE: u32 = 1;

/// An error is raised if the caller's `flags` say so.
fn loader_lock_status(flags: u32, status: NtStatus) -> NtStatus {
    if flags & RAISE != 0 && status.is_error() {
        crate::except::RtlRaiseStatus(status);
    }
    status
}

/// `NTSTATUS LdrUnlockLoaderLock(ULONG Flags, ULONG_PTR Cookie)`
#[unsafe(no_mangle)]
pub extern "system" fn LdrUnlockLoaderLock(flags: u32, cookie: usize) -> NtStatus {
    loader_lock_status(flags, call(Sysno::LdrUnlockLoaderLock, &[(flags & !RAISE).slot(), cookie.slot()]))
}

// M8b: file sections and views (D170).

/// `NTSTATUS NtCreateSection(PHANDLE SectionHandle, ACCESS_MASK DesiredAccess,
/// POBJECT_ATTRIBUTES ObjectAttributes, PLARGE_INTEGER MaximumSize,
/// ULONG SectionPageProtection, ULONG AllocationAttributes, HANDLE FileHandle)`
#[unsafe(no_mangle)]
pub extern "system" fn NtCreateSection(
    handle: GuestPtr<Handle>,
    access: u32,
    attributes: GuestPtr<ObjectAttributes>,
    max_size: GuestPtr<i64>,
    protection: u32,
    allocation: u32,
    file: Handle,
) -> NtStatus {
    let args = [
        handle.slot(),
        access.slot(),
        attributes.slot(),
        max_size.slot(),
        protection.slot(),
        allocation.slot(),
        file.slot(),
    ];
    call(Sysno::NtCreateSection, &args)
}

/// `NTSTATUS NtCreateSectionEx(PHANDLE SectionHandle, ACCESS_MASK
/// DesiredAccess, POBJECT_ATTRIBUTES ObjectAttributes, PLARGE_INTEGER
/// MaximumSize, ULONG SectionPageProtection, ULONG AllocationAttributes,
/// HANDLE FileHandle, PMEM_EXTENDED_PARAMETER ExtendedParameters, ULONG
/// ExtendedParameterCount)` (D1010): without extended parameters it is
/// `NtCreateSection`; with any, `STATUS_NOT_SUPPORTED`.
#[unsafe(no_mangle)]
pub extern "system" fn NtCreateSectionEx(
    handle: GuestPtr<Handle>,
    access: u32,
    attributes: GuestPtr<ObjectAttributes>,
    max_size: GuestPtr<i64>,
    protection: u32,
    allocation: u32,
    file: Handle,
    _extended: GuestPtr<MemExtendedParameter>,
    count: u32,
) -> NtStatus {
    body_NtCreateSectionEx(handle, access, attributes, max_size, protection, allocation, file, _extended, count)
}

/// `NtCreateSectionEx` itself, which a raw `syscall` reaches whatever the export's
/// bytes hold (D1011).
#[cfg(not(target_arch = "x86"))]
#[allow(non_snake_case)]
#[inline(never)]
pub(crate) extern "system" fn raw_NtCreateSectionEx(
    handle: GuestPtr<Handle>,
    access: u32,
    attributes: GuestPtr<ObjectAttributes>,
    max_size: GuestPtr<i64>,
    protection: u32,
    allocation: u32,
    file: Handle,
    _extended: GuestPtr<MemExtendedParameter>,
    count: u32,
) -> NtStatus {
    // A barrier, so this copy is not merged with the export (D1011).
    core::hint::black_box(());
    body_NtCreateSectionEx(handle, access, attributes, max_size, protection, allocation, file, _extended, count)
}

/// The body `NtCreateSectionEx` and its raw entry share.
#[allow(non_snake_case)]
#[inline(always)]
extern "system" fn body_NtCreateSectionEx(
    handle: GuestPtr<Handle>,
    access: u32,
    attributes: GuestPtr<ObjectAttributes>,
    max_size: GuestPtr<i64>,
    protection: u32,
    allocation: u32,
    file: Handle,
    _extended: GuestPtr<MemExtendedParameter>,
    count: u32,
) -> NtStatus {
    if count != 0 {
        return NtStatus::NOT_SUPPORTED;
    }
    let args = [
        handle.slot(),
        access.slot(),
        attributes.slot(),
        max_size.slot(),
        protection.slot(),
        allocation.slot(),
        file.slot(),
    ];
    call(Sysno::NtCreateSection, &args)
}

/// `NTSTATUS NtOpenSection(PHANDLE SectionHandle, ACCESS_MASK DesiredAccess,
/// POBJECT_ATTRIBUTES ObjectAttributes)`
#[unsafe(no_mangle)]
pub extern "system" fn NtOpenSection(
    handle: GuestPtr<Handle>,
    access: u32,
    attributes: GuestPtr<ObjectAttributes>,
) -> NtStatus {
    call(Sysno::NtOpenSection, &[handle.slot(), access.slot(), attributes.slot()])
}

/// `NTSTATUS NtMapViewOfSection(HANDLE SectionHandle, HANDLE ProcessHandle,
/// PVOID *BaseAddress, ULONG_PTR ZeroBits, SIZE_T CommitSize,
/// PLARGE_INTEGER SectionOffset, PSIZE_T ViewSize, SECTION_INHERIT InheritDisposition,
/// ULONG AllocationType, ULONG Win32Protect)`
#[unsafe(no_mangle)]
pub extern "system" fn NtMapViewOfSection(
    section: Handle,
    process: Handle,
    base: GuestPtr<GuestPtr<c_void>>,
    zero_bits: usize,
    commit_size: usize,
    offset: GuestPtr<i64>,
    size: GuestPtr<usize>,
    inherit: u32,
    allocation_type: u32,
    protect: u32,
) -> NtStatus {
    let args = [
        section.slot(),
        process.slot(),
        base.slot(),
        zero_bits.slot(),
        commit_size.slot(),
        offset.slot(),
        size.slot(),
        inherit.slot(),
        allocation_type.slot(),
        protect.slot(),
    ];
    call(Sysno::NtMapViewOfSection, &args)
}

/// `NTSTATUS NtQuerySection(HANDLE SectionHandle, SECTION_INFORMATION_CLASS
/// SectionInformationClass, PVOID SectionInformation, SIZE_T
/// SectionInformationLength, PSIZE_T ReturnLength)` (D445)
#[unsafe(no_mangle)]
pub extern "system" fn NtQuerySection(
    section: Handle,
    class: u32,
    info: GuestPtr<u8>,
    length: usize,
    ret: GuestPtr<usize>,
) -> NtStatus {
    call(Sysno::NtQuerySection, &[section.slot(), class.slot(), info.slot(), length.slot(), ret.slot()])
}

/// `NTSTATUS NtUnmapViewOfSection(HANDLE ProcessHandle, PVOID BaseAddress)`
#[unsafe(no_mangle)]
pub extern "system" fn NtUnmapViewOfSection(process: Handle, base: GuestPtr<c_void>) -> NtStatus {
    call(Sysno::NtUnmapViewOfSection, &[process.slot(), base.slot()])
}

/// `NTSTATUS NtFlushVirtualMemory(HANDLE ProcessHandle, PVOID *BaseAddress,
/// PSIZE_T RegionSize, PIO_STATUS_BLOCK IoStatusBlock)`
#[unsafe(no_mangle)]
pub extern "system" fn NtFlushVirtualMemory(
    process: Handle,
    base: GuestPtr<GuestPtr<c_void>>,
    size: GuestPtr<usize>,
    io_status: GuestPtr<IoStatusBlock>,
) -> NtStatus {
    call(Sysno::NtFlushVirtualMemory, &[process.slot(), base.slot(), size.slot(), io_status.slot()])
}

// M9 Task 19: the registry calls (D305 to D308).

/// `NTSTATUS NtCreateKey(PHANDLE KeyHandle, ACCESS_MASK DesiredAccess,
/// POBJECT_ATTRIBUTES ObjectAttributes, ULONG TitleIndex, PUNICODE_STRING Class,
/// ULONG CreateOptions, PULONG Disposition)`
#[unsafe(no_mangle)]
pub extern "system" fn NtCreateKey(
    key: GuestPtr<Handle>,
    access: u32,
    attributes: GuestPtr<ObjectAttributes>,
    title_index: u32,
    class: GuestPtr<UnicodeString>,
    options: u32,
    disposition: GuestPtr<u32>,
) -> NtStatus {
    let args = [
        key.slot(),
        access.slot(),
        attributes.slot(),
        title_index.slot(),
        class.slot(),
        options.slot(),
        disposition.slot(),
    ];
    call(Sysno::NtCreateKey, &args)
}

/// `NTSTATUS NtCreateKeyTransacted(..., ULONG CreateOptions, HANDLE TransactionHandle,
/// PULONG Disposition)`
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn NtCreateKeyTransacted(
    key: GuestPtr<Handle>,
    access: u32,
    attributes: GuestPtr<ObjectAttributes>,
    title_index: u32,
    class: GuestPtr<UnicodeString>,
    options: u32,
    transaction: Handle,
    disposition: GuestPtr<u32>,
) -> NtStatus {
    let args = [
        key.slot(),
        access.slot(),
        attributes.slot(),
        title_index.slot(),
        class.slot(),
        options.slot(),
        transaction.slot(),
        disposition.slot(),
    ];
    call(Sysno::NtCreateKeyTransacted, &args)
}

/// `NTSTATUS NtOpenKey(PHANDLE KeyHandle, ACCESS_MASK DesiredAccess,
/// POBJECT_ATTRIBUTES ObjectAttributes)`
#[unsafe(no_mangle)]
pub extern "system" fn NtOpenKey(
    key: GuestPtr<Handle>,
    access: u32,
    attributes: GuestPtr<ObjectAttributes>,
) -> NtStatus {
    call(Sysno::NtOpenKey, &[key.slot(), access.slot(), attributes.slot()])
}

/// `NTSTATUS NtOpenKeyEx(PHANDLE KeyHandle, ACCESS_MASK DesiredAccess,
/// POBJECT_ATTRIBUTES ObjectAttributes, ULONG OpenOptions)`
#[unsafe(no_mangle)]
pub extern "system" fn NtOpenKeyEx(
    key: GuestPtr<Handle>,
    access: u32,
    attributes: GuestPtr<ObjectAttributes>,
    options: u32,
) -> NtStatus {
    call(Sysno::NtOpenKeyEx, &[key.slot(), access.slot(), attributes.slot(), options.slot()])
}

/// `NTSTATUS NtQueryKey(HANDLE KeyHandle, KEY_INFORMATION_CLASS KeyInformationClass,
/// PVOID KeyInformation, ULONG Length, PULONG ResultLength)`
#[unsafe(no_mangle)]
pub extern "system" fn NtQueryKey(
    key: Handle,
    class: u32,
    info: GuestPtr<u8>,
    length: u32,
    result: GuestPtr<u32>,
) -> NtStatus {
    call(Sysno::NtQueryKey, &[key.slot(), class.slot(), info.slot(), length.slot(), result.slot()])
}

/// `NTSTATUS NtEnumerateKey(HANDLE KeyHandle, ULONG Index,
/// KEY_INFORMATION_CLASS KeyInformationClass, PVOID KeyInformation, ULONG Length,
/// PULONG ResultLength)`
#[unsafe(no_mangle)]
pub extern "system" fn NtEnumerateKey(
    key: Handle,
    index: u32,
    class: u32,
    info: GuestPtr<u8>,
    length: u32,
    result: GuestPtr<u32>,
) -> NtStatus {
    call(Sysno::NtEnumerateKey, &[key.slot(), index.slot(), class.slot(), info.slot(), length.slot(), result.slot()])
}

/// `NTSTATUS NtQueryValueKey(HANDLE KeyHandle, PUNICODE_STRING ValueName,
/// KEY_VALUE_INFORMATION_CLASS KeyValueInformationClass, PVOID KeyValueInformation,
/// ULONG Length, PULONG ResultLength)`
#[unsafe(no_mangle)]
pub extern "system" fn NtQueryValueKey(
    key: Handle,
    name: GuestPtr<UnicodeString>,
    class: u32,
    info: GuestPtr<u8>,
    length: u32,
    result: GuestPtr<u32>,
) -> NtStatus {
    call(Sysno::NtQueryValueKey, &[key.slot(), name.slot(), class.slot(), info.slot(), length.slot(), result.slot()])
}

/// `NTSTATUS NtEnumerateValueKey(HANDLE KeyHandle, ULONG Index,
/// KEY_VALUE_INFORMATION_CLASS KeyValueInformationClass, PVOID KeyValueInformation,
/// ULONG Length, PULONG ResultLength)`
#[unsafe(no_mangle)]
pub extern "system" fn NtEnumerateValueKey(
    key: Handle,
    index: u32,
    class: u32,
    info: GuestPtr<u8>,
    length: u32,
    result: GuestPtr<u32>,
) -> NtStatus {
    call(
        Sysno::NtEnumerateValueKey,
        &[key.slot(), index.slot(), class.slot(), info.slot(), length.slot(), result.slot()],
    )
}

/// `NTSTATUS NtSetValueKey(HANDLE KeyHandle, PUNICODE_STRING ValueName,
/// ULONG TitleIndex, ULONG Type, PVOID Data, ULONG DataSize)`
#[unsafe(no_mangle)]
pub extern "system" fn NtSetValueKey(
    key: Handle,
    name: GuestPtr<UnicodeString>,
    title_index: u32,
    ty: u32,
    data: GuestPtr<u8>,
    size: u32,
) -> NtStatus {
    call(Sysno::NtSetValueKey, &[key.slot(), name.slot(), title_index.slot(), ty.slot(), data.slot(), size.slot()])
}

/// `NTSTATUS NtDeleteKey(HANDLE KeyHandle)`
#[unsafe(no_mangle)]
pub extern "system" fn NtDeleteKey(key: Handle) -> NtStatus {
    call(Sysno::NtDeleteKey, &[key.slot()])
}

/// `NTSTATUS NtDeleteValueKey(HANDLE KeyHandle, PUNICODE_STRING ValueName)`
#[unsafe(no_mangle)]
pub extern "system" fn NtDeleteValueKey(key: Handle, name: GuestPtr<UnicodeString>) -> NtStatus {
    call(Sysno::NtDeleteValueKey, &[key.slot(), name.slot()])
}

/// `NTSTATUS NtFlushKey(HANDLE KeyHandle)`
#[unsafe(no_mangle)]
pub extern "system" fn NtFlushKey(key: Handle) -> NtStatus {
    call(Sysno::NtFlushKey, &[key.slot()])
}

/// `NTSTATUS NtRenameKey(HANDLE KeyHandle, PUNICODE_STRING NewName)`
#[unsafe(no_mangle)]
pub extern "system" fn NtRenameKey(key: Handle, name: GuestPtr<UnicodeString>) -> NtStatus {
    call(Sysno::NtRenameKey, &[key.slot(), name.slot()])
}

/// `NTSTATUS NtSetInformationKey(HANDLE KeyHandle,
/// KEY_SET_INFORMATION_CLASS KeySetInformationClass, PVOID KeySetInformation,
/// ULONG KeySetInformationLength)`
#[unsafe(no_mangle)]
pub extern "system" fn NtSetInformationKey(key: Handle, class: u32, info: GuestPtr<u8>, length: u32) -> NtStatus {
    call(Sysno::NtSetInformationKey, &[key.slot(), class.slot(), info.slot(), length.slot()])
}

/// `NTSTATUS NtQueryMultipleValueKey(HANDLE KeyHandle, PKEY_VALUE_ENTRY ValueEntries,
/// ULONG EntryCount, PVOID ValueBuffer, PULONG BufferLength, PULONG RequiredBufferLength)`
#[unsafe(no_mangle)]
pub extern "system" fn NtQueryMultipleValueKey(
    key: Handle,
    entries: GuestPtr<KeyValueEntry>,
    count: u32,
    buffer: GuestPtr<u8>,
    length: GuestPtr<u32>,
    required: GuestPtr<u32>,
) -> NtStatus {
    call(
        Sysno::NtQueryMultipleValueKey,
        &[key.slot(), entries.slot(), count.slot(), buffer.slot(), length.slot(), required.slot()],
    )
}

/// `NtNotifyChangeKey` and `NtNotifyChangeMultipleKeys` (D306), whose arguments have the
/// event at `event_at` and end with `Asynchronous`. The gateway completes an asynchronous
/// one; for a synchronous one the caller waits here ([`crate::keynotify`]).
fn notify(nr: Sysno, args: &mut [u64], event_at: usize, watch: Watch, io_status: GuestPtr<IoStatusBlock>) -> NtStatus {
    let Some((asynchronous, _)) = args.split_last_mut() else { return NtStatus::INVALID_PARAMETER };
    if *asynchronous as u8 != 0 {
        return call(nr, args);
    }
    *asynchronous = 1;
    crate::keynotify::wait(watch, io_status, |own_event, own_status| {
        // The event, the APC, its context and the status block. The program's APC is not
        // called for a synchronous one (native run A52).
        let ours = [own_event.slot(), 0, 0, own_status.slot()];
        args[event_at..event_at + 4].copy_from_slice(&ours);
        call(nr, args)
    })
    .unwrap_or_else(|status| status)
}

/// `NTSTATUS NtNotifyChangeKey(HANDLE KeyHandle, HANDLE Event,
/// PIO_APC_ROUTINE ApcRoutine, PVOID ApcContext, PIO_STATUS_BLOCK IoStatusBlock,
/// ULONG CompletionFilter, BOOLEAN WatchTree, PVOID Buffer, ULONG BufferSize,
/// BOOLEAN Asynchronous)` (D306)
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn NtNotifyChangeKey(
    key: Handle,
    event: Handle,
    apc_routine: FnPtr<IoApc>,
    apc_context: GuestPtr<c_void>,
    io_status: GuestPtr<IoStatusBlock>,
    filter: u32,
    watch_tree: u8,
    buffer: GuestPtr<u8>,
    size: u32,
    asynchronous: u8,
) -> NtStatus {
    body_NtNotifyChangeKey(
        key,
        event,
        apc_routine,
        apc_context,
        io_status,
        filter,
        watch_tree,
        buffer,
        size,
        asynchronous,
    )
}

/// `NtNotifyChangeKey` itself, which a raw `syscall` reaches whatever the export's
/// bytes hold (D1011).
#[cfg(not(target_arch = "x86"))]
#[allow(non_snake_case)]
#[inline(never)]
pub(crate) extern "system" fn raw_NtNotifyChangeKey(
    key: Handle,
    event: Handle,
    apc_routine: FnPtr<IoApc>,
    apc_context: GuestPtr<c_void>,
    io_status: GuestPtr<IoStatusBlock>,
    filter: u32,
    watch_tree: u8,
    buffer: GuestPtr<u8>,
    size: u32,
    asynchronous: u8,
) -> NtStatus {
    // A barrier, so this copy is not merged with the export (D1011).
    core::hint::black_box(());
    body_NtNotifyChangeKey(
        key,
        event,
        apc_routine,
        apc_context,
        io_status,
        filter,
        watch_tree,
        buffer,
        size,
        asynchronous,
    )
}

/// The body `NtNotifyChangeKey` and its raw entry share.
#[allow(non_snake_case)]
#[inline(always)]
extern "system" fn body_NtNotifyChangeKey(
    key: Handle,
    event: Handle,
    apc_routine: FnPtr<IoApc>,
    apc_context: GuestPtr<c_void>,
    io_status: GuestPtr<IoStatusBlock>,
    filter: u32,
    watch_tree: u8,
    buffer: GuestPtr<u8>,
    size: u32,
    asynchronous: u8,
) -> NtStatus {
    let mut args = [
        key.slot(),
        event.slot(),
        apc_routine.slot(),
        apc_context.slot(),
        io_status.slot(),
        filter.slot(),
        watch_tree.slot(),
        buffer.slot(),
        size.slot(),
        asynchronous.slot(),
    ];
    let watch = Watch { key, second: false };
    notify(Sysno::NtNotifyChangeKey, &mut args, 1, watch, io_status)
}

/// `NTSTATUS NtNotifyChangeMultipleKeys(HANDLE MasterKeyHandle, ULONG Count,
/// OBJECT_ATTRIBUTES SubordinateObjects[], HANDLE Event, PIO_APC_ROUTINE ApcRoutine,
/// PVOID ApcContext, PIO_STATUS_BLOCK IoStatusBlock, ULONG CompletionFilter,
/// BOOLEAN WatchTree, PVOID Buffer, ULONG BufferSize, BOOLEAN Asynchronous)` (D306)
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn NtNotifyChangeMultipleKeys(
    key: Handle,
    count: u32,
    subordinate: GuestPtr<ObjectAttributes>,
    event: Handle,
    apc_routine: FnPtr<IoApc>,
    apc_context: GuestPtr<c_void>,
    io_status: GuestPtr<IoStatusBlock>,
    filter: u32,
    watch_tree: u8,
    buffer: GuestPtr<u8>,
    size: u32,
    asynchronous: u8,
) -> NtStatus {
    body_NtNotifyChangeMultipleKeys(
        key,
        count,
        subordinate,
        event,
        apc_routine,
        apc_context,
        io_status,
        filter,
        watch_tree,
        buffer,
        size,
        asynchronous,
    )
}

/// `NtNotifyChangeMultipleKeys` itself, which a raw `syscall` reaches whatever the export's
/// bytes hold (D1011).
#[cfg(not(target_arch = "x86"))]
#[allow(non_snake_case)]
#[inline(never)]
pub(crate) extern "system" fn raw_NtNotifyChangeMultipleKeys(
    key: Handle,
    count: u32,
    subordinate: GuestPtr<ObjectAttributes>,
    event: Handle,
    apc_routine: FnPtr<IoApc>,
    apc_context: GuestPtr<c_void>,
    io_status: GuestPtr<IoStatusBlock>,
    filter: u32,
    watch_tree: u8,
    buffer: GuestPtr<u8>,
    size: u32,
    asynchronous: u8,
) -> NtStatus {
    // A barrier, so this copy is not merged with the export (D1011).
    core::hint::black_box(());
    body_NtNotifyChangeMultipleKeys(
        key,
        count,
        subordinate,
        event,
        apc_routine,
        apc_context,
        io_status,
        filter,
        watch_tree,
        buffer,
        size,
        asynchronous,
    )
}

/// The body `NtNotifyChangeMultipleKeys` and its raw entry share.
#[allow(non_snake_case)]
#[inline(always)]
extern "system" fn body_NtNotifyChangeMultipleKeys(
    key: Handle,
    count: u32,
    subordinate: GuestPtr<ObjectAttributes>,
    event: Handle,
    apc_routine: FnPtr<IoApc>,
    apc_context: GuestPtr<c_void>,
    io_status: GuestPtr<IoStatusBlock>,
    filter: u32,
    watch_tree: u8,
    buffer: GuestPtr<u8>,
    size: u32,
    asynchronous: u8,
) -> NtStatus {
    let mut args = [
        key.slot(),
        count.slot(),
        subordinate.slot(),
        event.slot(),
        apc_routine.slot(),
        apc_context.slot(),
        io_status.slot(),
        filter.slot(),
        watch_tree.slot(),
        buffer.slot(),
        size.slot(),
        asynchronous.slot(),
    ];
    let watch = Watch { key, second: count != 0 };
    notify(Sysno::NtNotifyChangeMultipleKeys, &mut args, 3, watch, io_status)
}

/// `NTSTATUS NtLoadKey(POBJECT_ATTRIBUTES TargetKey, POBJECT_ATTRIBUTES SourceFile)`
#[unsafe(no_mangle)]
pub extern "system" fn NtLoadKey(target: GuestPtr<ObjectAttributes>, file: GuestPtr<ObjectAttributes>) -> NtStatus {
    call(Sysno::NtLoadKey, &[target.slot(), file.slot()])
}

/// `NTSTATUS NtLoadKeyEx(POBJECT_ATTRIBUTES TargetKey, POBJECT_ATTRIBUTES SourceFile,
/// ULONG Flags, HANDLE TrustClassKey, HANDLE Event, ACCESS_MASK DesiredAccess,
/// PHANDLE RootHandle, PIO_STATUS_BLOCK IoStatus)` (D308)
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "system" fn NtLoadKeyEx(
    target: GuestPtr<ObjectAttributes>,
    file: GuestPtr<ObjectAttributes>,
    flags: u32,
    trust_class: Handle,
    event: Handle,
    access: u32,
    root: GuestPtr<Handle>,
    io_status: GuestPtr<IoStatusBlock>,
) -> NtStatus {
    let args = [
        target.slot(),
        file.slot(),
        flags.slot(),
        trust_class.slot(),
        event.slot(),
        access.slot(),
        root.slot(),
        io_status.slot(),
    ];
    call(Sysno::NtLoadKeyEx, &args)
}

/// `NTSTATUS NtUnloadKey(POBJECT_ATTRIBUTES TargetKey)`
#[unsafe(no_mangle)]
pub extern "system" fn NtUnloadKey(target: GuestPtr<ObjectAttributes>) -> NtStatus {
    call(Sysno::NtUnloadKey, &[target.slot()])
}

/// `NTSTATUS NtUnloadKeyEx(POBJECT_ATTRIBUTES TargetKey, HANDLE Event)`
#[unsafe(no_mangle)]
pub extern "system" fn NtUnloadKeyEx(target: GuestPtr<ObjectAttributes>, event: Handle) -> NtStatus {
    call(Sysno::NtUnloadKeyEx, &[target.slot(), event.slot()])
}

/// `NTSTATUS NtSaveKey(HANDLE KeyHandle, HANDLE FileHandle)`
#[unsafe(no_mangle)]
pub extern "system" fn NtSaveKey(key: Handle, file: Handle) -> NtStatus {
    call(Sysno::NtSaveKey, &[key.slot(), file.slot()])
}

/// `NTSTATUS NtSaveKeyEx(HANDLE KeyHandle, HANDLE FileHandle, ULONG Format)`
#[unsafe(no_mangle)]
pub extern "system" fn NtSaveKeyEx(key: Handle, file: Handle, format: u32) -> NtStatus {
    call(Sysno::NtSaveKeyEx, &[key.slot(), file.slot(), format.slot()])
}

/// `NTSTATUS NtRestoreKey(HANDLE KeyHandle, HANDLE FileHandle, ULONG Flags)`
#[unsafe(no_mangle)]
pub extern "system" fn NtRestoreKey(key: Handle, file: Handle, flags: u32) -> NtStatus {
    call(Sysno::NtRestoreKey, &[key.slot(), file.slot(), flags.slot()])
}

/// `NTSTATUS NtReplaceKey(POBJECT_ATTRIBUTES NewFile, HANDLE TargetHandle,
/// POBJECT_ATTRIBUTES OldFile)`
#[unsafe(no_mangle)]
pub extern "system" fn NtReplaceKey(
    new_file: GuestPtr<ObjectAttributes>,
    key: Handle,
    old_file: GuestPtr<ObjectAttributes>,
) -> NtStatus {
    call(Sysno::NtReplaceKey, &[new_file.slot(), key.slot(), old_file.slot()])
}

/// `NTSTATUS NtCompactKeys(ULONG Count, HANDLE KeyArray[])`
#[unsafe(no_mangle)]
pub extern "system" fn NtCompactKeys(count: u32, keys: GuestPtr<Handle>) -> NtStatus {
    call(Sysno::NtCompactKeys, &[count.slot(), keys.slot()])
}

/// `NTSTATUS NtCompressKey(HANDLE Key)`
#[unsafe(no_mangle)]
pub extern "system" fn NtCompressKey(key: Handle) -> NtStatus {
    call(Sysno::NtCompressKey, &[key.slot()])
}

/// `NTSTATUS NtQueryOpenSubKeys(POBJECT_ATTRIBUTES TargetKey, PULONG HandleCount)`
#[unsafe(no_mangle)]
pub extern "system" fn NtQueryOpenSubKeys(target: GuestPtr<ObjectAttributes>, count: GuestPtr<u32>) -> NtStatus {
    call(Sysno::NtQueryOpenSubKeys, &[target.slot(), count.slot()])
}

/// `NTSTATUS NtQueryOpenSubKeysEx(POBJECT_ATTRIBUTES TargetKey, ULONG BufferLength,
/// PVOID Buffer, PULONG RequiredSize)`
#[unsafe(no_mangle)]
pub extern "system" fn NtQueryOpenSubKeysEx(
    target: GuestPtr<ObjectAttributes>,
    length: u32,
    buffer: GuestPtr<u8>,
    required: GuestPtr<u32>,
) -> NtStatus {
    call(Sysno::NtQueryOpenSubKeysEx, &[target.slot(), length.slot(), buffer.slot(), required.slot()])
}

// ------------------------------------------------------------ M11 (D1111, D1113)

/// `NTSTATUS NtWriteVirtualMemory(HANDLE ProcessHandle, PVOID BaseAddress,
/// PVOID Buffer, SIZE_T NumberOfBytesToWrite, PSIZE_T NumberOfBytesWritten)`
#[unsafe(no_mangle)]
pub extern "system" fn NtWriteVirtualMemory(
    process: Handle,
    base: GuestPtr<c_void>,
    buffer: GuestPtr<u8>,
    size: usize,
    written: GuestPtr<usize>,
) -> NtStatus {
    call(Sysno::NtWriteVirtualMemory, &[process.slot(), base.slot(), buffer.slot(), size.slot(), written.slot()])
}

/// `NTSTATUS NtLockVirtualMemory(HANDLE ProcessHandle, PVOID *BaseAddress,
/// PSIZE_T RegionSize, ULONG MapType)`
#[unsafe(no_mangle)]
pub extern "system" fn NtLockVirtualMemory(
    process: Handle,
    base: GuestPtr<GuestPtr<c_void>>,
    size: GuestPtr<usize>,
    map: u32,
) -> NtStatus {
    call(Sysno::NtLockVirtualMemory, &[process.slot(), base.slot(), size.slot(), map.slot()])
}

/// `NTSTATUS NtUnlockVirtualMemory(HANDLE ProcessHandle, PVOID *BaseAddress,
/// PSIZE_T RegionSize, ULONG MapType)`
#[unsafe(no_mangle)]
pub extern "system" fn NtUnlockVirtualMemory(
    process: Handle,
    base: GuestPtr<GuestPtr<c_void>>,
    size: GuestPtr<usize>,
    map: u32,
) -> NtStatus {
    call(Sysno::NtUnlockVirtualMemory, &[process.slot(), base.slot(), size.slot(), map.slot()])
}

/// `NTSTATUS NtSetInformationVirtualMemory(HANDLE ProcessHandle,
/// VIRTUAL_MEMORY_INFORMATION_CLASS VmInformationClass, ULONG_PTR
/// NumberOfEntries, PMEMORY_RANGE_ENTRY VirtualAddresses, PVOID
/// VmInformation, ULONG VmInformationLength)`
#[unsafe(no_mangle)]
pub extern "system" fn NtSetInformationVirtualMemory(
    process: Handle,
    class: u32,
    count: usize,
    ranges: GuestPtr<MemoryRangeEntry>,
    info: GuestPtr<u8>,
    length: u32,
) -> NtStatus {
    call(
        Sysno::NtSetInformationVirtualMemory,
        &[process.slot(), class.slot(), count.slot(), ranges.slot(), info.slot(), length.slot()],
    )
}

/// `NTSTATUS NtTerminateJobObject(HANDLE JobHandle, NTSTATUS ExitStatus)`
#[unsafe(no_mangle)]
pub extern "system" fn NtTerminateJobObject(job: Handle, status: NtStatus) -> NtStatus {
    call(Sysno::NtTerminateJobObject, &[job.slot(), status.slot()])
}
