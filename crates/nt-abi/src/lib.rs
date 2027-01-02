//! Decode and copy-out (plan §4.1).
//!
//! Pipeline on the broker side:
//!
//! ```text
//! RawCall --decode (copy-in)--> NtRequest --policy--> handler --> NtReply --complete (copy-out)--> NtStatus
//! ```
//!
//! [`decode`] is the only place that reads guest memory for a call. Every
//! guest buffer is copied into owned data exactly once, so handlers never see
//! guest pointers except as [`GuestPtr`] output addresses, and there is no
//! time-of-check/time-of-use window on guest memory (plan §8, invariant 2).
//! [`local::decode`] does the same for the `Local` calls the guest runtime
//! handles, so the runtime never reads guest arguments itself either.
//!
//! Output pointers are checked for null and alignment during decode, as
//! Windows probes them before acting. Whether they are writable is only
//! known at copy-out.
//!
//! `NtRequest`/`NtReply` never cross a process boundary; only `RawCall` does.

use guest_mem::{GuestMemory, GuestMemoryExt, GuestPtr, Plain};
use nt_types::abi::{self, AnsiString, ClientId, UnicodeString};
use nt_types::{Class, Handle, NtStatus, RawCall, Sysno};

pub mod base;
pub mod debug;
pub mod gpushare;
pub mod local;
pub mod registry;
pub mod token;

/// Marker type for `GuestPtr<IoStatusBlock>`.
#[derive(Debug)]
pub enum IoStatusBlock {}

/// Per-request bounds applied during decode (plan §8, invariant 5).
#[derive(Clone, Debug)]
pub struct Limits {
    /// The most one round of a read or write stages: a longer transfer
    /// runs in rounds of this size and moves the caller's whole length
    /// (D983, D985). Never a limit a program sees for a regular file.
    pub max_io_len: usize,
    /// Largest information buffer `NtSetInformationFile` copies in.
    pub max_info_len: usize,
}

impl Default for Limits {
    fn default() -> Self {
        // Large enough for ordinary console programs. Revisit with chunked
        // copy-in if a corpus program needs more.
        Self { max_io_len: 64 << 20, max_info_len: 64 << 10 }
    }
}

/// `OBJECT_ATTRIBUTES`, copied in: the root directory handle, the name and
/// the attribute flags. The security descriptor and quality of service are
/// not copied (they are ignored).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ObjectAttributes {
    /// `Handle::NULL` when there is none.
    pub root: Handle,
    /// UTF-16 units of `ObjectName`; `None` when the pointer is NULL.
    pub name: Option<Vec<u16>>,
    pub attributes: u32,
}

/// `NtCreateFile` and `NtOpenFile`, decoded.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CreateFile {
    pub handle_out: GuestPtr<Handle>,
    pub access: u32,
    pub object: ObjectAttributes,
    pub io_status: GuestPtr<IoStatusBlock>,
    pub allocation_size: Option<i64>,
    pub file_attributes: u32,
    pub share_access: u32,
    pub disposition: u32,
    pub options: u32,
    /// The `FILE_FULL_EA_INFORMATION` list a file it makes gets, not checked
    /// yet; empty for none.
    pub ea: Vec<u8>,
}

/// `NtCreateNamedPipeFile(FileHandle, DesiredAccess, ObjectAttributes,
/// IoStatusBlock, ShareAccess, CreateDisposition, CreateOptions,
/// NamedPipeType, ReadMode, CompletionMode, MaximumInstances, InboundQuota,
/// OutboundQuota, DefaultTimeout)`, decoded (D282). `default_timeout` is
/// `None` when the pointer is NULL.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CreateNamedPipe {
    pub handle_out: GuestPtr<Handle>,
    pub access: u32,
    pub object: ObjectAttributes,
    pub io_status: GuestPtr<IoStatusBlock>,
    pub share_access: u32,
    pub disposition: u32,
    pub options: u32,
    pub pipe_type: u32,
    pub read_mode: u32,
    pub completion_mode: u32,
    pub max_instances: u32,
    pub inbound_quota: u32,
    pub outbound_quota: u32,
    pub default_timeout: Option<i64>,
}

/// The completion arguments of `NtReadFile` and `NtWriteFile` (D255): the
/// `Event` handle (`Handle::NULL` for none), the `ApcRoutine` (0 for none)
/// and the `ApcContext`. Decoding takes them as given; the NT layer checks
/// the event and the runtime the routine.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IoNotify {
    pub event: Handle,
    pub apc_routine: u64,
    pub apc_context: u64,
}

impl IoNotify {
    /// No event, no APC.
    pub const NONE: IoNotify = IoNotify { event: Handle::NULL, apc_routine: 0, apc_context: 0 };
}

/// A decoded request. All guest data has been copied in.
#[derive(Debug, PartialEq, Eq)]
pub enum NtRequest {
    TerminateProcess {
        process: Handle,
        exit_status: u32,
    },
    WriteFile {
        file: Handle,
        notify: IoNotify,
        io_status: GuestPtr<IoStatusBlock>,
        /// The first round of the data, at most [`Limits::max_io_len`]
        /// bytes; a longer write's later rounds stay in guest memory at
        /// `buffer` until they run (D985).
        data: Vec<u8>,
        /// The caller's buffer and whole length.
        buffer: GuestPtr<u8>,
        length: usize,
        byte_offset: Option<i64>,
        key: Option<u32>,
    },
    ReadFile {
        file: Handle,
        notify: IoNotify,
        io_status: GuestPtr<IoStatusBlock>,
        buffer: GuestPtr<u8>,
        /// The caller's whole length (D985): the NT layer stages it in
        /// rounds.
        length: usize,
        byte_offset: Option<i64>,
        key: Option<u32>,
    },
    CreateFile(CreateFile),
    Close {
        handle: Handle,
    },
    QueryInformationFile {
        file: Handle,
        io_status: GuestPtr<IoStatusBlock>,
        buffer: GuestPtr<u8>,
        length: u32,
        class: u32,
    },
    SetInformationFile {
        file: Handle,
        io_status: GuestPtr<IoStatusBlock>,
        data: Vec<u8>,
        class: u32,
    },
    QueryInformationProcess {
        process: Handle,
        class: u32,
        buffer: GuestPtr<u8>,
        length: u32,
        return_length: Option<GuestPtr<u32>>,
    },
    /// `NtOpenProcessToken(ProcessHandle, DesiredAccess, TokenHandle)` and
    /// `NtOpenProcessTokenEx(ProcessHandle, DesiredAccess, HandleAttributes,
    /// TokenHandle)` (D543).
    OpenProcessToken {
        process: Handle,
        access: u32,
        attributes: u32,
        handle_out: GuestPtr<Handle>,
    },
    /// `NtQueryInformationToken(TokenHandle, TokenInformationClass,
    /// TokenInformation, TokenInformationLength, ReturnLength)` (D543).
    QueryInformationToken {
        token: Handle,
        class: u32,
        buffer: GuestPtr<u8>,
        length: u32,
        return_length: Option<GuestPtr<u32>>,
    },
    QuerySystemInformation {
        class: u32,
        buffer: GuestPtr<u8>,
        length: u32,
        return_length: Option<GuestPtr<u32>>,
    },
    /// `NtQuerySystemInformation(SystemFirmwareTableInformation, ...)`
    /// (D797): the class's buffer is in and out, so its
    /// `SYSTEM_FIRMWARE_TABLE_INFORMATION` head is copied in.
    QueryFirmwareTable {
        head: nt_types::abi::SystemFirmwareTableInformation,
        buffer: GuestPtr<u8>,
        length: u32,
        return_length: Option<GuestPtr<u32>>,
    },
    /// `NtQuerySystemInformationEx(SystemInformationClass, InputBuffer,
    /// InputBufferLength, SystemInformation, SystemInformationLength,
    /// ReturnLength)` (D777): the input copied in.
    QuerySystemInformationEx {
        class: u32,
        input: Vec<u8>,
        buffer: GuestPtr<u8>,
        length: u32,
        return_length: Option<GuestPtr<u32>>,
    },
    /// `MinwinePowerInformation(Level, OutputBuffer, OutputBufferLength)`
    /// (D778): powrprof's `CallNtPowerInformation` without its input,
    /// which no level minwine answers takes.
    PowerInformation {
        level: u32,
        output: GuestPtr<u8>,
        length: u32,
    },
    /// `MinwineHidDevice(Index, Record, Length)` (D942,
    /// `nt_types::hid`): the record of the host's HID collection `index`.
    HidDevice {
        index: u32,
        record: GuestPtr<u8>,
        length: u32,
    },
    /// `MinwineGpuShare(Operation, Block)` (D1661); `block` is where the
    /// results go.
    GpuShare {
        request: gpushare::Request,
        block: GuestPtr<u64>,
    },
    /// `NtQueryAttributesFile` (`full` false, `FILE_BASIC_INFORMATION`)
    /// and `NtQueryFullAttributesFile` (`full`,
    /// `FILE_NETWORK_OPEN_INFORMATION`).
    QueryAttributesFile {
        object: ObjectAttributes,
        info: GuestPtr<u8>,
        full: bool,
    },
    /// `NtQueryDirectoryFile` and `NtQueryDirectoryFileEx`. `length` is
    /// already bounded by [`Limits::max_io_len`].
    QueryDirectoryFile {
        file: Handle,
        io_status: GuestPtr<IoStatusBlock>,
        buffer: GuestPtr<u8>,
        length: u32,
        class: u32,
        single_entry: bool,
        /// The search expression; `None` when the pointer is NULL.
        file_name: Option<Vec<u16>>,
        restart_scan: bool,
    },
    DeleteFile {
        object: ObjectAttributes,
    },
    FlushBuffersFile {
        file: Handle,
        io_status: GuestPtr<IoStatusBlock>,
    },
    QueryVolumeInformationFile {
        file: Handle,
        io_status: GuestPtr<IoStatusBlock>,
        buffer: GuestPtr<u8>,
        length: u32,
        class: u32,
    },
    DuplicateObject {
        source_process: Handle,
        source: Handle,
        target_process: Handle,
        /// `None` when `TargetHandle` is NULL (only with
        /// `DUPLICATE_CLOSE_SOURCE`).
        target_out: Option<GuestPtr<Handle>>,
        access: u32,
        attributes: u32,
        options: u32,
    },
    QueryObject {
        handle: Handle,
        class: u32,
        buffer: GuestPtr<u8>,
        length: u32,
        return_length: Option<GuestPtr<u32>>,
    },
    SetInformationObject {
        handle: Handle,
        class: u32,
        data: Vec<u8>,
    },
    LockFile {
        file: Handle,
        io_status: GuestPtr<IoStatusBlock>,
        offset: i64,
        length: i64,
        key: u32,
        fail_immediately: bool,
        exclusive: bool,
    },
    UnlockFile {
        file: Handle,
        io_status: GuestPtr<IoStatusBlock>,
        offset: i64,
        length: i64,
        key: u32,
    },
    /// `NtCancelIoFileEx`. `request` is the `IoRequestToCancel` pointer,
    /// only ever compared by address (0: every request on the handle).
    CancelIoFileEx {
        file: Handle,
        request: u64,
        io_status: GuestPtr<IoStatusBlock>,
    },
    /// `NtCancelIoFile` (D261): the calling thread's requests on the
    /// handle's file object.
    CancelIoFile {
        file: Handle,
        io_status: GuestPtr<IoStatusBlock>,
    },
    /// `NtCancelSynchronousIoFile` (D362): the synchronous request the
    /// thread waits in. `request` is the `IoRequestToCancel` pointer, only
    /// ever compared by address (0: any).
    CancelSynchronousIoFile {
        thread: Handle,
        request: u64,
        io_status: GuestPtr<IoStatusBlock>,
    },
    // M9 Task 12: completion ports (D267).
    /// `NtCreateIoCompletion(Handle, DesiredAccess, ObjectAttributes,
    /// NumberOfConcurrentThreads)`; `object` is `None` when NULL.
    CreateIoCompletion {
        handle_out: GuestPtr<Handle>,
        access: u32,
        object: Option<ObjectAttributes>,
        concurrency: u32,
    },
    /// `NtOpenIoCompletion(Handle, DesiredAccess, ObjectAttributes)`.
    OpenIoCompletion {
        handle_out: GuestPtr<Handle>,
        access: u32,
        object: ObjectAttributes,
    },
    /// `NtSetIoCompletion` (`reserve` NULL) and `NtSetIoCompletionEx`.
    SetIoCompletion {
        port: Handle,
        reserve: Handle,
        key: u64,
        context: u64,
        status: NtStatus,
        information: u64,
    },
    /// `NtRemoveIoCompletion` and `NtRemoveIoCompletionEx`.
    RemoveIoCompletion {
        port: Handle,
        outputs: RemoveOutputs,
        /// Already bounded by `MAX_REMOVE`; 1 for `NtRemoveIoCompletion`.
        max: usize,
        timeout: Option<i64>,
        alertable: bool,
    },
    /// `NtQueryIoCompletion(Handle, Class, Buffer, Length, ReturnLength)`.
    QueryIoCompletion {
        port: Handle,
        class: u32,
        buffer: GuestPtr<u8>,
        length: u32,
        return_length: Option<GuestPtr<u32>>,
    },
    // M11: keyed events (D978).
    /// `NtCreateKeyedEvent(Handle, DesiredAccess, ObjectAttributes, Flags)`;
    /// `object` is `None` when NULL. `Flags` must be 0 (checked here).
    CreateKeyedEvent {
        handle_out: GuestPtr<Handle>,
        access: u32,
        object: Option<ObjectAttributes>,
    },
    /// `NtOpenKeyedEvent(Handle, DesiredAccess, ObjectAttributes)`.
    OpenKeyedEvent {
        handle_out: GuestPtr<Handle>,
        access: u32,
        object: ObjectAttributes,
    },
    /// `NtWaitForKeyedEvent` (`release` false) and `NtReleaseKeyedEvent`
    /// (`release` true): `(Handle, Key, Alertable, Timeout)`. The key's low
    /// bit and the timeout pointer are checked here, before the handle
    /// (observed, D978).
    KeyedEvent {
        release: bool,
        handle: Handle,
        key: u64,
        alertable: bool,
        timeout: Option<i64>,
    },
    /// `MinwineLog(Message, Length)`: a diagnostic line from the guest
    /// runtime, at most [`MAX_LOG_LEN`] bytes (D66). Guest-controlled text.
    Log {
        message: Vec<u8>,
    },
    // M6: synchronization objects, waits and threads.
    /// `NtCreateEvent`, `NtCreateMutant`, `NtCreateSemaphore`. `object` is
    /// `None` when `ObjectAttributes` is NULL (an unnamed object).
    CreateSync {
        kind: SyncKind,
        handle_out: GuestPtr<Handle>,
        access: u32,
        object: Option<ObjectAttributes>,
        params: SyncParams,
    },
    /// `NtOpenEvent`, `NtOpenMutant`, `NtOpenSemaphore`.
    OpenSync {
        kind: SyncKind,
        handle_out: GuestPtr<Handle>,
        access: u32,
        object: ObjectAttributes,
    },
    /// `NtSetEvent`, `NtResetEvent`, `NtPulseEvent`, `NtClearEvent`,
    /// `NtSetEventBoostPriority`; `previous` receives the previous state.
    EventOp {
        op: EventOp,
        handle: Handle,
        previous: Option<GuestPtr<u32>>,
    },
    ReleaseMutant {
        handle: Handle,
        previous: Option<GuestPtr<u32>>,
    },
    ReleaseSemaphore {
        handle: Handle,
        count: i32,
        previous: Option<GuestPtr<u32>>,
    },
    /// `NtQueryEvent`, `NtQueryMutant`, `NtQuerySemaphore`.
    QuerySync {
        kind: SyncKind,
        handle: Handle,
        class: u32,
        buffer: GuestPtr<u8>,
        length: u32,
        return_length: Option<GuestPtr<u32>>,
    },
    /// `NtWaitForSingleObject` (one handle) and `NtWaitForMultipleObjects`.
    /// `timeout` is the `LARGE_INTEGER`, `None` when the pointer is NULL
    /// (wait forever). `alertable` is the `BOOLEAN` (its low byte): a user
    /// APC can end the wait (D245).
    Wait {
        handles: Vec<Handle>,
        all: bool,
        alertable: bool,
        timeout: Option<i64>,
    },
    SignalAndWait {
        signal: Handle,
        wait: Handle,
        alertable: bool,
        timeout: Option<i64>,
    },
    /// Typed host setup: the calling thread is about to run guest
    /// code (D71, D75); it blocks while the thread is suspended.
    ThreadStart {
        teb: u64,
    },
    TerminateThread {
        thread: Handle,
        exit_status: u32,
    },
    /// `NtAlertThread(ThreadHandle)` (D246).
    AlertThread {
        thread: Handle,
    },
    /// `NtAlertResumeThread(ThreadHandle, PreviousSuspendCount)` (D349): the
    /// count output is optional and must be readable now (a bad one leaves
    /// the thread suspended, apc-ex probe run r1 ar-bad-count).
    AlertResumeThread {
        thread: Handle,
        previous: Option<GuestPtr<u32>>,
    },
    /// `NtQueryTimerResolution(MaximumTime, MinimumTime, CurrentTime)`
    /// (D345): three `ULONG` outputs, all required.
    QueryTimerResolution {
        minimum: GuestPtr<u32>,
        maximum: GuestPtr<u32>,
        current: GuestPtr<u32>,
    },

    /// `NtGetContextThread` on another thread (D792): the guest's
    /// `CONTEXT` as given (its `ContextFlags` say which parts to fill).
    GetContextThread {
        thread: Handle,
        context: GuestPtr<abi::Context>,
        given: Box<abi::Context>,
    },
    /// `NtSetContextThread` on another thread (D792).
    SetContextThread {
        thread: Handle,
        given: Box<abi::Context>,
    },
    /// `NtAdjustPrivilegesToken(TokenHandle, DisableAllPrivileges,
    /// NewState, BufferLength, PreviousState, ReturnLength)` (D798):
    /// `new_state` is the `TOKEN_PRIVILEGES` entries as (LUID, attributes),
    /// `None` when `DisableAllPrivileges` makes it unread.
    AdjustPrivilegesToken {
        token: Handle,
        disable_all: bool,
        new_state: Option<Vec<(u64, u32)>>,
        length: u32,
        previous: u64,
        return_length: Option<GuestPtr<u32>>,
    },
    /// `NtCreateJobObject(JobHandle, DesiredAccess, ObjectAttributes)`
    /// (D798); `object` is `None` when NULL.
    CreateJobObject {
        handle_out: GuestPtr<Handle>,
        access: u32,
        object: Option<ObjectAttributes>,
    },
    /// `NtOpenJobObject(JobHandle, DesiredAccess, ObjectAttributes)` (D798).
    OpenJobObject {
        handle_out: GuestPtr<Handle>,
        access: u32,
        object: ObjectAttributes,
    },
    /// `NtAssignProcessToJobObject(JobHandle, ProcessHandle)` (D798).
    AssignProcessToJobObject {
        job: Handle,
        process: Handle,
    },
    /// `NtTerminateJobObject(JobHandle, ExitStatus)` (D1113).
    TerminateJobObject {
        job: Handle,
        exit_status: u32,
    },
    /// `NtIsProcessInJob(ProcessHandle, JobHandle)` (D907).
    IsProcessInJob {
        process: Handle,
        job: Handle,
    },
    /// `NtOpenThreadToken(ThreadHandle, DesiredAccess, OpenAsSelf,
    /// TokenHandle)` and `NtOpenThreadTokenEx(ThreadHandle, DesiredAccess,
    /// OpenAsSelf, HandleAttributes, TokenHandle)` (D909).
    OpenThreadToken {
        thread: Handle,
        access: u32,
        open_as_self: bool,
        attributes: u32,
        handle_out: GuestPtr<Handle>,
    },
    /// `NtImpersonateThread(ServerThreadHandle, ClientThreadHandle,
    /// SecurityQos)` (D909): `level` is the `SECURITY_QUALITY_OF_SERVICE`'s
    /// `ImpersonationLevel`.
    ImpersonateThread {
        server: Handle,
        client: Handle,
        level: u32,
    },
    /// `NtAccessCheck(SecurityDescriptor, ClientToken, DesiredAccess,
    /// GenericMapping, PrivilegeSet, PrivilegeSetLength, GrantedAccess,
    /// AccessStatus)` (D909): the descriptor read self-relative, the
    /// mapping's four masks, `*PrivilegeSetLength` as given.
    AccessCheck {
        sd: Vec<u8>,
        token: Handle,
        desired: u32,
        mapping: [u32; 4],
        privileges: u64,
        privileges_length: GuestPtr<u32>,
        given_length: u32,
        granted: GuestPtr<u32>,
        status: GuestPtr<u32>,
    },
    /// `NtSetInformationJobObject(JobHandle, JobObjectInformationClass,
    /// JobObjectInformation, JobObjectInformationLength)` (D798).
    SetInformationJobObject {
        job: Handle,
        class: u32,
        data: Vec<u8>,
    },
    /// `NtQueryInformationJobObject(JobHandle, JobObjectInformationClass,
    /// JobObjectInformation, JobObjectInformationLength, ReturnLength)`
    /// (D798).
    QueryInformationJobObject {
        job: Handle,
        class: u32,
        buffer: GuestPtr<u8>,
        length: u32,
        return_length: Option<GuestPtr<u32>>,
    },
    /// `NtResumeThread` (`resume`) and `NtSuspendThread`.
    SuspendResume {
        thread: Handle,
        resume: bool,
        previous: Option<GuestPtr<u32>>,
    },
    /// `NtOpenThread`: by client id only (`client_id` is `None` when the
    /// pointer is NULL).
    OpenThread {
        handle_out: GuestPtr<Handle>,
        access: u32,
        object: ObjectAttributes,
        client_id: Option<(u64, u64)>,
    },
    /// `NtOpenProcess(ProcessHandle, DesiredAccess, ObjectAttributes,
    /// ClientId)` (D278): by client id only; `client_id` is `None` when the
    /// pointer is NULL.
    OpenProcess {
        handle_out: GuestPtr<Handle>,
        access: u32,
        object: ObjectAttributes,
        client_id: Option<(u64, u64)>,
    },
    /// `NtGetNextProcess(ProcessHandle, DesiredAccess, HandleAttributes,
    /// Flags, NewProcessHandle)` (D278).
    GetNextProcess {
        process: Handle,
        access: u32,
        attributes: u32,
        flags: u32,
        handle_out: GuestPtr<Handle>,
    },
    /// `NtGetNextThread(ProcessHandle, ThreadHandle, DesiredAccess,
    /// HandleAttributes, Flags, NewThreadHandle)` (D989).
    GetNextThread {
        process: Handle,
        thread: Handle,
        access: u32,
        attributes: u32,
        flags: u32,
        handle_out: GuestPtr<Handle>,
    },
    /// `NtSetInformationProcess(ProcessHandle, ProcessInformationClass,
    /// ProcessInformation, ProcessInformationLength)` (D990): the
    /// information copied in for the classes minwine serves
    /// (`ProcessInstrumentationCallback`), empty for the others.
    SetInformationProcess {
        process: Handle,
        class: u32,
        data: Vec<u8>,
    },
    /// A registry call (M9 Task 19, D305 to D308).
    Key(registry::KeyRequest),
    /// The token calls of D1300.
    Token(token::TokenRequest),
    /// The object calls of D1300.
    Base(base::BaseRequest),
    /// The debug object calls of D1326.
    Debug(debug::DebugRequest),
    // M9 Task 15: anonymous pipes (D282).
    /// `NtCreateNamedPipeFile`, decoded.
    CreateNamedPipeFile(CreateNamedPipe),
    /// `NtFsControlFile(FileHandle, Event, ApcRoutine, ApcContext,
    /// IoStatusBlock, FsControlCode, InputBuffer, InputBufferLength,
    /// OutputBuffer, OutputBufferLength)`: the input copied in, the output
    /// a guest range the reply writes.
    FsControlFile {
        file: Handle,
        notify: IoNotify,
        io_status: GuestPtr<IoStatusBlock>,
        code: u32,
        input: Vec<u8>,
        output: GuestPtr<u8>,
        output_length: u32,
    },
    /// `NtDeviceIoControlFile(FileHandle, Event, ApcRoutine, ApcContext,
    /// IoStatusBlock, IoControlCode, InputBuffer, InputBufferLength,
    /// OutputBuffer, OutputBufferLength)` (M9 Task 35, D575): the input
    /// copied in (none for a NULL pointer, whatever `input_length` says),
    /// the output a guest range the device answers, NULL included. D943:
    /// a HID code of a direct method (`nt_types::hid::ioctl::reads_output`)
    /// also copies the output buffer in, whose first byte names the report.
    DeviceIoControlFile {
        file: Handle,
        notify: IoNotify,
        io_status: GuestPtr<IoStatusBlock>,
        code: u32,
        input: Vec<u8>,
        input_length: u32,
        output: GuestPtr<u8>,
        output_length: u32,
        output_data: Vec<u8>,
    },
    /// `MinwineConsole(Handle, Operation, Input, InputLength, Output,
    /// OutputLength, ReturnLength)` (M9 Task 40, D651,
    /// `nt_types::console`): the input copied in, the output a guest range
    /// of at most `MAX_TRANSFER` bytes, the optional return length.
    Console {
        handle: Handle,
        op: u32,
        input: Vec<u8>,
        output: GuestPtr<u8>,
        output_length: u32,
        return_length: Option<GuestPtr<u32>>,
    },
    /// `MinwineSocket(Handle, Operation, Input, InputLength, Output,
    /// OutputLength, ReturnLength)` (M9 Task 46, D749,
    /// `nt_types::socket`): as [`NtRequest::Console`], with
    /// `nt_types::socket::MAX_TRANSFER`.
    Socket {
        handle: Handle,
        op: u32,
        input: Vec<u8>,
        output: GuestPtr<u8>,
        output_length: u32,
        return_length: Option<GuestPtr<u32>>,
    },
    /// `MinwineHttp(Handle, Operation, Input, InputLength, Output,
    /// OutputLength, ReturnLength)` (M9 Task 46, D750, `nt_types::http`):
    /// as [`NtRequest::Socket`], with `nt_types::http::MAX_TRANSFER`. The
    /// handle is a host object id, not an NT handle.
    Http {
        object: u64,
        op: u32,
        input: Vec<u8>,
        output: GuestPtr<u8>,
        output_length: u32,
        return_length: Option<GuestPtr<u32>>,
    },
    /// `MinwineMsi(Handle, Operation, Input, InputLength, Output,
    /// OutputLength, ReturnLength)` (M11, installer slice 3, D921,
    /// `nt_types::msi`): as [`NtRequest::Http`], with
    /// `nt_types::msi::MAX_TRANSFER`. The handle is a host package id, not
    /// an NT handle.
    Msi {
        package: u64,
        op: u32,
        input: Vec<u8>,
        output: GuestPtr<u8>,
        output_length: u32,
        return_length: Option<GuestPtr<u32>>,
    },
    // M9 Task 16: directory change notifications (D297).
    /// `NtNotifyChangeDirectoryFile(FileHandle, Event, ApcRoutine,
    /// ApcContext, IoStatusBlock, Buffer, Length, CompletionFilter,
    /// WatchTree)` and its `Ex` form (`..., DirectoryNotifyInformationClass`;
    /// `class` is 1 for the plain call). `buffer` is checked non-NULL for a
    /// nonzero length and 4-byte aligned; `length` is the caller's.
    NotifyChangeDirectoryFile {
        file: Handle,
        notify: IoNotify,
        io_status: GuestPtr<IoStatusBlock>,
        buffer: GuestPtr<u8>,
        length: u32,
        filter: u32,
        watch_tree: bool,
        class: u32,
    },
    QueryInformationThread {
        thread: Handle,
        class: u32,
        buffer: GuestPtr<u8>,
        length: u32,
        return_length: Option<GuestPtr<u32>>,
    },
    /// `NtSetInformationThread`. For `ThreadNameInformation` the
    /// `UNICODE_STRING` is followed and its text copied into `name`.
    SetInformationThread {
        thread: Handle,
        class: u32,
        data: Vec<u8>,
        name: Option<Vec<u16>>,
    },
    // M8b: file sections (D170).
    /// `NtCreateSection`. `object` is `None` when `ObjectAttributes` is
    /// NULL; `max_size` is `*MaximumSize` (`None` when NULL), a negative
    /// value read as `u64::MAX` (too big); `attributes` are the `SEC_*`
    /// allocation attributes.
    CreateSection {
        handle_out: GuestPtr<Handle>,
        access: u32,
        object: Option<ObjectAttributes>,
        max_size: Option<u64>,
        protection: u32,
        attributes: u32,
        file: Handle,
    },
    /// `NtOpenSection`.
    OpenSection {
        handle_out: GuestPtr<Handle>,
        access: u32,
        object: ObjectAttributes,
    },
    /// `NtQuerySection` (D445). `length` is the caller's `SIZE_T`;
    /// `return_length` a `PSIZE_T`.
    QuerySection {
        section: Handle,
        class: u32,
        buffer: GuestPtr<u8>,
        length: u64,
        return_length: Option<GuestPtr<u64>>,
    },
    // M11: object directories and symbolic links (D984).
    /// `NtOpenDirectoryObject(DirectoryHandle, DesiredAccess,
    /// ObjectAttributes)` (`link` false) and `NtOpenSymbolicLinkObject(
    /// LinkHandle, DesiredAccess, ObjectAttributes)` (`link` true).
    OpenNamespaceObject {
        link: bool,
        handle_out: GuestPtr<Handle>,
        access: u32,
        object: ObjectAttributes,
    },
    /// `NtQueryDirectoryObject(DirectoryHandle, Buffer, Length,
    /// ReturnSingleEntry, RestartScan, Context, ReturnLength)`: `context` is
    /// the value `Context` held, read here.
    QueryDirectoryObject {
        directory: Handle,
        buffer: GuestPtr<u8>,
        length: u32,
        single: bool,
        restart: bool,
        context_ptr: GuestPtr<u32>,
        context: u32,
        return_length: Option<GuestPtr<u32>>,
    },
    /// `NtQuerySymbolicLinkObject(LinkHandle, LinkTarget, ReturnedLength)`:
    /// the `UNICODE_STRING` at `target`, its `MaximumLength` and `Buffer`
    /// read here.
    QuerySymbolicLinkObject {
        link: Handle,
        target: GuestPtr<UnicodeString>,
        maximum_length: u16,
        buffer: u64,
        return_length: Option<GuestPtr<u32>>,
    },
}

/// Where a removal writes its packets (D267).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RemoveOutputs {
    /// `NtRemoveIoCompletion`: one packet's key, `ApcContext` and status
    /// block.
    One { key: GuestPtr<u64>, context: GuestPtr<u64>, io_status: GuestPtr<IoStatusBlock> },
    /// `NtRemoveIoCompletionEx`: an array of `FILE_IO_COMPLETION_INFORMATION`
    /// and the count removed.
    Many { entries: GuestPtr<u8>, removed: GuestPtr<u32> },
}

/// The synchronization object types: an event, a mutant, a semaphore, or a
/// timer (M9 Task 08, D253), which is an event a scheduler sets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SyncKind {
    Event,
    Mutant,
    Semaphore,
    Timer,
}

/// What a new synchronization object starts as.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SyncParams {
    /// `EVENT_TYPE` (`NotificationEvent` 0, `SynchronizationEvent` 1) and
    /// the initial state.
    Event {
        event_type: u32,
        signaled: bool,
    },
    Mutant {
        initial_owner: bool,
    },
    Semaphore {
        initial: i32,
        maximum: i32,
    },
    /// `TIMER_TYPE`, checked by the decoder: `NotificationTimer` (0, manual
    /// reset) or `SynchronizationTimer` (1, auto reset). A timer starts
    /// unsignalled and not set.
    Timer {
        notification: bool,
    },
    /// `NtCreateTimer2`'s timer (D345): an `IRTimer`, which `NtSetTimer2`
    /// and `NtCancelTimer2` take and `NtQueryTimer` refuses.
    Timer2 {
        notification: bool,
    },
}

/// The event calls.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EventOp {
    Set,
    Reset,
    Pulse,
    /// `NtClearEvent`: a reset without the previous state.
    Clear,
    /// `NtSetEventBoostPriority`: a set without the previous state.
    SetBoost,
}

/// The longest thread name `NtSetInformationThread` takes, in UTF-16
/// units (a `UNICODE_STRING`'s limit).
pub const MAX_THREAD_NAME: usize = 0x7FFF;

/// The longest `MinwineLog` message (D66).
pub const MAX_LOG_LEN: usize = 512;

/// Bytes to write to guest memory at copy-out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Output {
    pub addr: u64,
    pub data: Vec<u8>,
}

impl Output {
    pub fn new(addr: u64, data: Vec<u8>) -> Self {
        Output { addr, data }
    }

    pub fn u32(ptr: GuestPtr<u32>, v: u32) -> Self {
        Output::new(ptr.addr(), v.to_le_bytes().to_vec())
    }

    pub fn u64(ptr: GuestPtr<u64>, v: u64) -> Self {
        Output::new(ptr.addr(), v.to_le_bytes().to_vec())
    }

    /// `v` at `ptr`: its [`Plain::SIZE`] bytes, each field at its offset
    /// and padding zero (D688 rule 9).
    pub fn of<T: Plain>(ptr: GuestPtr<T>, v: &T) -> Self {
        Output::new(ptr.addr(), guest_mem::to_bytes(v))
    }

    /// An `IO_STATUS_BLOCK`: the status zero-extended into the
    /// `Status`/`Pointer` word (its upper half zero), then `Information`.
    pub fn io_status(ptr: GuestPtr<IoStatusBlock>, status: NtStatus, information: u64) -> Self {
        let b = IosbImage::new(ptr.addr(), status, information);
        Output::new(b.at, b.bytes[..2 * b.word].to_vec())
    }
}

/// The upper half of the address a handler is given for an
/// `IO_STATUS_BLOCK` with the x86 layout (D1135). No guest address has it,
/// and it faults where the layout is not looked at.
const IOSB32: u64 = 0xF032_0000_0000_0000;

/// The address a handler is given for 32-bit code's `IO_STATUS_BLOCK` at
/// `p`: whenever the request completes, [`IosbImage`] writes the x86 form
/// there.
pub fn iosb32(p: u32) -> u64 {
    IOSB32 | u64::from(p)
}

/// The guest address of the `IO_STATUS_BLOCK`, or of the array of pointers
/// (`NtGetWriteWatch`'s, D1152), that a handler knows as `addr`, and the size
/// of its words.
pub fn iosb_layout(addr: u64) -> (u64, usize) {
    if addr >> 32 == IOSB32 >> 32 { (addr & 0xFFFF_FFFF, 4) } else { (addr, 8) }
}

/// The bytes of an `IO_STATUS_BLOCK` in the layout its address asks for.
#[derive(Clone, Copy, Debug)]
pub struct IosbImage {
    at: u64,
    word: usize,
    bytes: [u8; 16],
}

impl IosbImage {
    pub fn new(addr: u64, status: NtStatus, information: u64) -> IosbImage {
        let (at, word) = iosb_layout(addr);
        let mut bytes = [0u8; 16];
        let status = u64::from(status.to_raw());
        if word == 4 {
            let b = nt_types::abi::IoStatusBlock32 { status: status as u32, information: information as u32 };
            b.write_to(&mut bytes);
        } else {
            nt_types::abi::IoStatusBlock { status, information }.write_to(&mut bytes);
        }
        IosbImage { at, word, bytes }
    }

    /// `Status`: its address and bytes, to be written last (D263).
    pub fn status(&self) -> (u64, &[u8]) {
        (self.at, &self.bytes[..self.word])
    }

    /// `Information`: its address and bytes.
    pub fn information(&self) -> (u64, &[u8]) {
        (self.at.wrapping_add(self.word as u64), &self.bytes[self.word..2 * self.word])
    }
}

/// A handler's result, before copy-out.
#[derive(Debug, PartialEq, Eq)]
pub enum NtReply {
    /// Return a status; nothing to write back.
    Status(NtStatus),
    /// Write `outputs` in order, then return `status`.
    Out { status: NtStatus, outputs: Vec<Output> },
    /// A new handle: write it to `handle_out` first, then the
    /// `IO_STATUS_BLOCK`. If the handle cannot be written, the caller must
    /// close it again (see [`Completion::orphan`]).
    Created { handle: Handle, handle_out: GuestPtr<Handle>, io_status: GuestPtr<IoStatusBlock>, information: u64 },
    /// The process must exit with this code. The guest runtime performs the
    /// exit; the broker has already recorded it.
    ExitProcess { exit_status: u32 },
    /// A new handle written to `handle_out` (`NtDuplicateObject`, the
    /// create and open calls of M6), after `extra`, then `status` (a
    /// success: `STATUS_OBJECT_NAME_EXISTS` for an existing named object).
    /// If anything cannot be written, the caller must close the handle
    /// again.
    Handle { status: NtStatus, handle: Handle, handle_out: GuestPtr<Handle>, extra: Vec<Output> },
    /// The calling thread ends with this code (`NtTerminateThread` of the
    /// current thread, D71). The guest runtime ends the thread; the broker
    /// has already recorded it.
    ExitThread { exit_status: u32 },
}

impl NtReply {
    /// Fill an `IO_STATUS_BLOCK`, then return `status`.
    pub fn io(status: NtStatus, information: u64, io_status: GuestPtr<IoStatusBlock>) -> Self {
        NtReply::Out { status, outputs: vec![Output::io_status(io_status, status, information)] }
    }

    /// Write `data` to `buffer`, then the `IO_STATUS_BLOCK` with
    /// `Information` = the data's length.
    pub fn io_data(status: NtStatus, buffer: GuestPtr<u8>, data: Vec<u8>, io_status: GuestPtr<IoStatusBlock>) -> Self {
        let n = data.len() as u64;
        let mut outputs = Vec::with_capacity(2);
        if !data.is_empty() {
            outputs.push(Output::new(buffer.addr(), data));
        }
        outputs.push(Output::io_status(io_status, status, n));
        NtReply::Out { status, outputs }
    }
}

/// The result of [`complete`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Completion {
    pub status: NtStatus,
    /// A handle the guest never received because writing it failed. The
    /// broker must close it.
    pub orphan: Option<Handle>,
}

pub(crate) fn misaligned(addr: u64, align: u64) -> bool {
    !addr.is_multiple_of(align)
}

/// The address `n` bytes after the caller's `addr`; one that does not exist
/// is as bad as any other.
pub(crate) fn past(addr: u64, n: u64) -> Result<u64, NtStatus> {
    addr.checked_add(n).ok_or(NtStatus::ACCESS_VIOLATION)
}

/// Check an output pointer the broker will write: not NULL, and aligned
/// for its type.
pub(crate) fn out_ptr<T>(addr: u64, align: u64) -> Result<GuestPtr<T>, NtStatus> {
    if addr == 0 {
        return Err(NtStatus::ACCESS_VIOLATION);
    }
    if misaligned(addr, align) {
        return Err(NtStatus::DATATYPE_MISALIGNMENT);
    }
    Ok(GuestPtr::new(addr))
}

/// Like [`out_ptr`], but NULL means "not requested".
pub(crate) fn opt_out_ptr<T>(addr: u64, align: u64) -> Result<Option<GuestPtr<T>>, NtStatus> {
    if addr == 0 { Ok(None) } else { out_ptr(addr, align).map(Some) }
}

/// The `IO_STATUS_BLOCK` pointer of an I/O call.
pub fn io_status_ptr(addr: u64) -> Result<GuestPtr<IoStatusBlock>, NtStatus> {
    let (at, word) = iosb_layout(addr);
    out_ptr::<IoStatusBlock>(at, word as u64)?;
    Ok(GuestPtr::new(addr))
}

/// Copy a `UNICODE_STRING` in. Its length must be even and at most its
/// maximum length, and its buffer 2-byte aligned (as Windows' object name
/// capture requires).
pub fn read_unicode_string(mem: &dyn GuestMemory, addr: u64) -> Result<Vec<u16>, NtStatus> {
    let s = mem.read_pod(GuestPtr::<UnicodeString>::new(addr))?;
    let (len, max, buffer) = (usize::from(s.length), usize::from(s.maximum_length), s.buffer.addr());
    if !len.is_multiple_of(2) || len > max {
        return Err(NtStatus::OBJECT_NAME_INVALID);
    }
    if len == 0 {
        return Ok(Vec::new());
    }
    if buffer == 0 {
        return Err(NtStatus::ACCESS_VIOLATION);
    }
    if misaligned(buffer, 2) {
        return Err(NtStatus::DATATYPE_MISALIGNMENT);
    }
    let bytes = mem.read_vec(buffer, len)?;
    Ok(bytes.as_chunks::<2>().0.iter().map(|&c| u16::from_le_bytes(c)).collect())
}

/// Copy an `ANSI_STRING` in (bytes; no alignment requirement).
pub fn read_ansi_string(mem: &dyn GuestMemory, addr: u64) -> Result<Vec<u8>, NtStatus> {
    let s = mem.read_pod(GuestPtr::<AnsiString>::new(addr))?;
    let (len, max, buffer) = (usize::from(s.length), usize::from(s.maximum_length), s.buffer.addr());
    if len > max {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    if len == 0 {
        return Ok(Vec::new());
    }
    if buffer == 0 {
        return Err(NtStatus::ACCESS_VIOLATION);
    }
    Ok(mem.read_vec(buffer, len)?)
}

/// Copy an `OBJECT_ATTRIBUTES` in. `Length` must be the structure's size.
pub fn read_object_attributes(mem: &dyn GuestMemory, addr: u64) -> Result<ObjectAttributes, NtStatus> {
    if addr == 0 {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    let oa = mem.read_pod(GuestPtr::<abi::ObjectAttributes>::new(addr))?;
    if oa.length as usize != abi::ObjectAttributes::SIZE {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    let name = match oa.object_name {
        0 => None,
        p => Some(read_unicode_string(mem, p)?),
    };
    Ok(ObjectAttributes { root: Handle(oa.root_directory), name, attributes: oa.attributes })
}

/// The `OBJECT_ATTRIBUTES` of `NtOpenProcess` and `NtOpenThread` (D992).
/// Without an `ObjectName` the open goes by client id, and only
/// `ObjectName` and `Attributes` are read: `Length` is not checked there,
/// so a zeroed structure serves (God of War Ragnarök's PS PC SDK packer
/// opens its creator so). With a name the structure is checked as
/// [`read_object_attributes`] checks it.
fn read_open_by_id_attributes(mem: &dyn GuestMemory, addr: u64) -> Result<ObjectAttributes, NtStatus> {
    if addr != 0 {
        let oa = mem.read_pod(GuestPtr::<abi::ObjectAttributes>::new(addr))?;
        if oa.object_name == 0 {
            return Ok(ObjectAttributes { root: Handle(oa.root_directory), name: None, attributes: oa.attributes });
        }
    }
    read_object_attributes(mem, addr)
}

/// Copy a `CLIENT_ID` in: the process and thread ids, `None` for a NULL
/// pointer.
fn read_client_id(mem: &dyn GuestMemory, addr: u64) -> Result<Option<(u64, u64)>, NtStatus> {
    if addr == 0 {
        return Ok(None);
    }
    let c = mem.read_pod(GuestPtr::<ClientId>::new(addr))?;
    Ok(Some((c.unique_process, c.unique_thread)))
}

/// Look a call up, check its class and argument count.
pub(crate) fn shape(call: &RawCall, class: Class) -> Result<Sysno, NtStatus> {
    let nr = Sysno::from_raw(call.nr).ok_or(NtStatus::NOT_IMPLEMENTED)?;
    let desc = nr.desc();
    if desc.class != class {
        // A call of the other class never reaches this decoder. Fail
        // closed if one does.
        return Err(NtStatus::NOT_IMPLEMENTED);
    }
    if call.argc != desc.argc {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    Ok(nr)
}

/// Decode a broker call into an owned request.
///
/// Errors are returned as the status the guest will see:
/// - unknown number, or a `Local` call: `STATUS_NOT_IMPLEMENTED`
/// - wrong `argc`: `STATUS_INVALID_PARAMETER`
/// - unreadable guest memory, or a NULL required pointer:
///   `STATUS_ACCESS_VIOLATION`
/// - a misaligned output pointer: `STATUS_DATATYPE_MISALIGNMENT`
pub fn decode(call: &RawCall, mem: &dyn GuestMemory, limits: &Limits) -> Result<NtRequest, NtStatus> {
    let nr = shape(call, Class::Broker)?;
    let a = &call.args;
    match nr {
        Sysno::NtTerminateProcess => Ok(NtRequest::TerminateProcess {
            process: Handle(a[0]),
            // NTSTATUS is 32 bits; the upper half of the register is undefined.
            exit_status: a[1] as u32,
        }),
        Sysno::NtWriteFile => decode_write_file(a, mem, limits),
        Sysno::NtReadFile => decode_read_file(a, mem),
        Sysno::NtCreateFile => decode_create_file(a, mem),
        Sysno::NtOpenFile => decode_open_file(a, mem),
        Sysno::NtClose => Ok(NtRequest::Close { handle: Handle(a[0]) }),
        Sysno::NtQueryInformationFile => Ok(NtRequest::QueryInformationFile {
            file: Handle(a[0]),
            io_status: io_status_ptr(a[1])?,
            buffer: GuestPtr::new(a[2]),
            length: a[3] as u32,
            class: a[4] as u32,
        }),
        Sysno::NtSetInformationFile => decode_set_information_file(a, mem, limits),
        Sysno::NtQueryInformationProcess => Ok(NtRequest::QueryInformationProcess {
            process: Handle(a[0]),
            class: a[1] as u32,
            buffer: GuestPtr::new(a[2]),
            length: a[3] as u32,
            return_length: opt_out_ptr(a[4], 4)?,
        }),
        Sysno::NtSetInformationProcess => decode_set_information_process(a, mem),
        Sysno::NtGetNextThread => Ok(NtRequest::GetNextThread {
            process: Handle(a[0]),
            thread: Handle(a[1]),
            access: a[2] as u32,
            attributes: a[3] as u32,
            flags: a[4] as u32,
            handle_out: out_ptr(a[5], 8)?,
        }),
        Sysno::NtOpenProcessToken => Ok(NtRequest::OpenProcessToken {
            process: Handle(a[0]),
            access: a[1] as u32,
            attributes: 0,
            handle_out: out_ptr(a[2], 8)?,
        }),
        Sysno::NtOpenProcessTokenEx => Ok(NtRequest::OpenProcessToken {
            process: Handle(a[0]),
            access: a[1] as u32,
            attributes: a[2] as u32,
            handle_out: out_ptr(a[3], 8)?,
        }),
        Sysno::NtQueryInformationToken => Ok(NtRequest::QueryInformationToken {
            token: Handle(a[0]),
            class: a[1] as u32,
            buffer: GuestPtr::new(a[2]),
            length: a[3] as u32,
            return_length: opt_out_ptr(a[4], 4)?,
        }),
        // A buffer short of the head, or at a bad address, is refused as any
        // class's is (D1645).
        Sysno::NtQuerySystemInformation
            if a[0] as u32 == nt_types::memory::SYSTEM_FIRMWARE_TABLE_INFORMATION
                && a[2] as u32 as usize >= nt_types::abi::SystemFirmwareTableInformation::SIZE
                && a[1].is_multiple_of(4) =>
        {
            Ok(NtRequest::QueryFirmwareTable {
                head: mem.read_pod(GuestPtr::new(a[1]))?,
                buffer: GuestPtr::new(a[1]),
                length: a[2] as u32,
                return_length: opt_out_ptr(a[3], 4)?,
            })
        }
        Sysno::NtQuerySystemInformation => Ok(NtRequest::QuerySystemInformation {
            class: a[0] as u32,
            buffer: GuestPtr::new(a[1]),
            length: a[2] as u32,
            return_length: opt_out_ptr(a[3], 4)?,
        }),
        Sysno::NtQuerySystemInformationEx => {
            let (input, input_length) = (a[1], a[2] as u32 as usize);
            if input_length > limits.max_info_len {
                return Err(NtStatus::INVALID_PARAMETER);
            }
            if input == 0 && input_length != 0 {
                return Err(NtStatus::ACCESS_VIOLATION);
            }
            Ok(NtRequest::QuerySystemInformationEx {
                class: a[0] as u32,
                input: mem.read_vec(input, input_length)?,
                buffer: GuestPtr::new(a[3]),
                length: a[4] as u32,
                return_length: opt_out_ptr(a[5], 4)?,
            })
        }
        Sysno::MinwinePowerInformation => {
            Ok(NtRequest::PowerInformation { level: a[0] as u32, output: GuestPtr::new(a[1]), length: a[2] as u32 })
        }
        Sysno::MinwineHidDevice => {
            Ok(NtRequest::HidDevice { index: a[0] as u32, record: GuestPtr::new(a[1]), length: a[2] as u32 })
        }
        Sysno::MinwineGpuShare => {
            let block = out_ptr(a[1], 8)?;
            Ok(NtRequest::GpuShare { request: gpushare::decode(a[0] as u32, block, mem)?, block })
        }
        Sysno::NtQueryAttributesFile | Sysno::NtQueryFullAttributesFile => {
            let object = read_object_attributes(mem, a[0])?;
            Ok(NtRequest::QueryAttributesFile {
                object,
                info: out_ptr(a[1], 4)?,
                full: nr == Sysno::NtQueryFullAttributesFile,
            })
        }
        Sysno::NtQueryDirectoryFile => {
            // (FileHandle, Event, ApcRoutine, ApcContext, IoStatusBlock,
            // FileInformation, Length, FileInformationClass,
            // ReturnSingleEntry, FileName, RestartScan)
            decode_query_directory(a, mem, limits, a[8] as u8 != 0, a[9], a[10] as u8 != 0)
        }
        Sysno::NtQueryDirectoryFileEx => {
            // (..., FileInformationClass, QueryFlags, FileName)
            use nt_types::file::query_flags as q;
            let flags = a[8] as u32;
            if flags & q::INDEX_SPECIFIED != 0 {
                return Err(NtStatus::NOT_SUPPORTED);
            }
            decode_query_directory(
                a,
                mem,
                limits,
                flags & q::RETURN_SINGLE_ENTRY != 0,
                a[9],
                flags & q::RESTART_SCAN != 0,
            )
        }
        Sysno::NtDeleteFile => Ok(NtRequest::DeleteFile { object: read_object_attributes(mem, a[0])? }),
        Sysno::NtFlushBuffersFile => {
            Ok(NtRequest::FlushBuffersFile { file: Handle(a[0]), io_status: io_status_ptr(a[1])? })
        }
        Sysno::NtQueryVolumeInformationFile => Ok(NtRequest::QueryVolumeInformationFile {
            file: Handle(a[0]),
            io_status: io_status_ptr(a[1])?,
            buffer: GuestPtr::new(a[2]),
            length: (a[3] as u32).min(limits.max_io_len as u32),
            class: a[4] as u32,
        }),
        Sysno::NtDuplicateObject => Ok(NtRequest::DuplicateObject {
            source_process: Handle(a[0]),
            source: Handle(a[1]),
            target_process: Handle(a[2]),
            target_out: opt_out_ptr(a[3], 8)?,
            access: a[4] as u32,
            attributes: a[5] as u32,
            options: a[6] as u32,
        }),
        Sysno::NtQueryObject => Ok(NtRequest::QueryObject {
            handle: Handle(a[0]),
            class: a[1] as u32,
            buffer: GuestPtr::new(a[2]),
            length: (a[3] as u32).min(limits.max_io_len as u32),
            return_length: opt_out_ptr(a[4], 4)?,
        }),
        Sysno::NtSetInformationObject => {
            let (buffer, length) = (a[2], a[3] as u32 as usize);
            if length > limits.max_info_len {
                return Err(NtStatus::INVALID_PARAMETER);
            }
            if buffer == 0 && length != 0 {
                return Err(NtStatus::ACCESS_VIOLATION);
            }
            Ok(NtRequest::SetInformationObject {
                handle: Handle(a[0]),
                class: a[1] as u32,
                data: mem.read_vec(buffer, length)?,
            })
        }
        Sysno::NtLockFile => {
            // (FileHandle, Event, ApcRoutine, ApcContext, IoStatusBlock,
            // ByteOffset, Length, Key, FailImmediately, ExclusiveLock)
            if a[1] != 0 || a[2] != 0 {
                return Err(NtStatus::NOT_SUPPORTED);
            }
            let io_status = io_status_ptr(a[4])?;
            let (offset, length) = lock_range(mem, a[5], a[6])?;
            Ok(NtRequest::LockFile {
                file: Handle(a[0]),
                io_status,
                offset,
                length,
                key: a[7] as u32,
                fail_immediately: a[8] as u8 != 0,
                exclusive: a[9] as u8 != 0,
            })
        }
        Sysno::NtUnlockFile => {
            // (FileHandle, IoStatusBlock, ByteOffset, Length, Key)
            let io_status = io_status_ptr(a[1])?;
            let (offset, length) = lock_range(mem, a[2], a[3])?;
            Ok(NtRequest::UnlockFile { file: Handle(a[0]), io_status, offset, length, key: a[4] as u32 })
        }
        Sysno::NtCancelIoFileEx => {
            // (FileHandle, IoRequestToCancel, IoStatusBlock)
            Ok(NtRequest::CancelIoFileEx { file: Handle(a[0]), request: a[1], io_status: io_status_ptr(a[2])? })
        }
        Sysno::NtCancelIoFile => {
            // (FileHandle, IoStatusBlock)
            Ok(NtRequest::CancelIoFile { file: Handle(a[0]), io_status: io_status_ptr(a[1])? })
        }
        Sysno::NtCancelSynchronousIoFile => {
            // (ThreadHandle, IoRequestToCancel, IoStatusBlock)
            Ok(NtRequest::CancelSynchronousIoFile {
                thread: Handle(a[0]),
                request: a[1],
                io_status: io_status_ptr(a[2])?,
            })
        }
        Sysno::NtCreateIoCompletion => {
            // (IoCompletionHandle, DesiredAccess, ObjectAttributes, Count)
            let handle_out = out_ptr(a[0], 8)?;
            let object = match a[2] {
                0 => None,
                p => Some(read_object_attributes(mem, p)?),
            };
            Ok(NtRequest::CreateIoCompletion { handle_out, access: a[1] as u32, object, concurrency: a[3] as u32 })
        }
        Sysno::NtOpenIoCompletion => {
            // (IoCompletionHandle, DesiredAccess, ObjectAttributes)
            let handle_out = out_ptr(a[0], 8)?;
            Ok(NtRequest::OpenIoCompletion {
                handle_out,
                access: a[1] as u32,
                object: read_object_attributes(mem, a[2])?,
            })
        }
        Sysno::NtSetIoCompletion => Ok(NtRequest::SetIoCompletion {
            // (IoCompletionHandle, KeyContext, ApcContext, IoStatus, IoStatusInformation)
            port: Handle(a[0]),
            reserve: Handle::NULL,
            key: a[1],
            context: a[2],
            status: NtStatus(a[3] as u32),
            information: a[4],
        }),
        Sysno::NtSetIoCompletionEx => Ok(NtRequest::SetIoCompletion {
            // (IoCompletionHandle, IoCompletionPacketHandle, KeyContext,
            // ApcContext, IoStatus, IoStatusInformation)
            port: Handle(a[0]),
            reserve: Handle(a[1]),
            key: a[2],
            context: a[3],
            status: NtStatus(a[4] as u32),
            information: a[5],
        }),
        Sysno::NtRemoveIoCompletion => {
            // (IoCompletionHandle, KeyContext, ApcContext, IoStatusBlock, Timeout)
            let outputs = RemoveOutputs::One {
                key: out_ptr(a[1], 8)?,
                context: out_ptr(a[2], 8)?,
                io_status: io_status_ptr(a[3])?,
            };
            Ok(NtRequest::RemoveIoCompletion {
                port: Handle(a[0]),
                outputs,
                max: 1,
                timeout: read_timeout(mem, a[4])?,
                alertable: false,
            })
        }
        Sysno::NtRemoveIoCompletionEx => {
            // (IoCompletionHandle, IoCompletionInformation, Count,
            // NumEntriesRemoved, Timeout, Alertable)
            let count = a[2] as u32 as usize;
            if count == 0 {
                return Err(NtStatus::INVALID_PARAMETER);
            }
            let outputs = RemoveOutputs::Many { entries: out_ptr(a[1], 8)?, removed: out_ptr(a[3], 4)? };
            Ok(NtRequest::RemoveIoCompletion {
                port: Handle(a[0]),
                outputs,
                max: count.min(nt_types::sync::io_completion::MAX_REMOVE),
                timeout: read_timeout(mem, a[4])?,
                alertable: boolean(a[5]),
            })
        }
        Sysno::NtQueryIoCompletion => Ok(NtRequest::QueryIoCompletion {
            // (IoCompletionHandle, IoCompletionInformationClass,
            // IoCompletionInformation, Length, ResultLength)
            port: Handle(a[0]),
            class: a[1] as u32,
            buffer: GuestPtr::new(a[2]),
            length: a[3] as u32,
            return_length: opt_out_ptr(a[4], 4)?,
        }),
        Sysno::NtCreateKeyedEvent => {
            // (KeyedEventHandle, DesiredAccess, ObjectAttributes, Flags):
            // flags other than 0 are STATUS_INVALID_PARAMETER_4 (observed,
            // D978); checked before the handle pointer (inferred).
            if a[3] as u32 != 0 {
                return Err(NtStatus::INVALID_PARAMETER_4);
            }
            let handle_out = out_ptr(a[0], 8)?;
            let object = match a[2] {
                0 => None,
                p => Some(read_object_attributes(mem, p)?),
            };
            Ok(NtRequest::CreateKeyedEvent { handle_out, access: a[1] as u32, object })
        }
        Sysno::NtOpenKeyedEvent => {
            // (KeyedEventHandle, DesiredAccess, ObjectAttributes): NULL
            // attributes are STATUS_INVALID_PARAMETER (observed, D978).
            let handle_out = out_ptr(a[0], 8)?;
            Ok(NtRequest::OpenKeyedEvent {
                handle_out,
                access: a[1] as u32,
                object: read_object_attributes(mem, a[2])?,
            })
        }
        Sysno::NtWaitForKeyedEvent | Sysno::NtReleaseKeyedEvent => {
            // (KeyedEventHandle, Key, Alertable, Timeout): the key's low bit
            // first (STATUS_INVALID_PARAMETER_1 even with a bad handle or
            // timeout pointer), then the timeout pointer, then (in the NT
            // layer) the handle; observed in run 50316184658 (D978).
            if a[1] & 1 != 0 {
                return Err(NtStatus::INVALID_PARAMETER_1);
            }
            Ok(NtRequest::KeyedEvent {
                release: nr == Sysno::NtReleaseKeyedEvent,
                handle: Handle(a[0]),
                key: a[1],
                alertable: boolean(a[2]),
                timeout: read_timeout(mem, a[3])?,
            })
        }
        Sysno::MinwineLog => {
            // (Message, Length: ULONG)
            let len = a[1] as u32 as usize;
            if len > MAX_LOG_LEN {
                return Err(NtStatus::INVALID_PARAMETER);
            }
            Ok(NtRequest::Log { message: mem.read_vec(a[0], len)? })
        }
        Sysno::NtCreateEvent => {
            // (EventHandle, DesiredAccess, ObjectAttributes, EventType, InitialState)
            let params = SyncParams::Event { event_type: a[3] as u32, signaled: a[4] as u8 != 0 };
            decode_create_sync(a, mem, SyncKind::Event, params)
        }
        Sysno::NtCreateMutant => {
            // (MutantHandle, DesiredAccess, ObjectAttributes, InitialOwner)
            decode_create_sync(a, mem, SyncKind::Mutant, SyncParams::Mutant { initial_owner: a[3] as u8 != 0 })
        }
        Sysno::NtCreateSemaphore => {
            // (SemaphoreHandle, DesiredAccess, ObjectAttributes, InitialCount, MaximumCount)
            let params = SyncParams::Semaphore { initial: a[3] as i32, maximum: a[4] as i32 };
            decode_create_sync(a, mem, SyncKind::Semaphore, params)
        }
        Sysno::NtCreateTimer => {
            // (TimerHandle, DesiredAccess, ObjectAttributes, TimerType): the
            // type is checked before any pointer (D253).
            let notification = match a[3] as u32 {
                nt_types::sync::timer::NOTIFICATION => true,
                nt_types::sync::timer::SYNCHRONIZATION => false,
                _ => return Err(NtStatus::INVALID_PARAMETER),
            };
            decode_create_sync(a, mem, SyncKind::Timer, SyncParams::Timer { notification })
        }
        Sysno::NtOpenEvent | Sysno::NtOpenMutant | Sysno::NtOpenSemaphore | Sysno::NtOpenTimer => {
            let kind = match nr {
                Sysno::NtOpenEvent => SyncKind::Event,
                Sysno::NtOpenMutant => SyncKind::Mutant,
                Sysno::NtOpenTimer => SyncKind::Timer,
                _ => SyncKind::Semaphore,
            };
            let handle_out = out_ptr(a[0], 8)?;
            Ok(NtRequest::OpenSync {
                kind,
                handle_out,
                access: a[1] as u32,
                object: read_object_attributes(mem, a[2])?,
            })
        }
        Sysno::NtSetEvent | Sysno::NtResetEvent | Sysno::NtPulseEvent => {
            let op = match nr {
                Sysno::NtSetEvent => EventOp::Set,
                Sysno::NtResetEvent => EventOp::Reset,
                _ => EventOp::Pulse,
            };
            Ok(NtRequest::EventOp { op, handle: Handle(a[0]), previous: opt_out_ptr(a[1], 4)? })
        }
        Sysno::NtClearEvent => Ok(NtRequest::EventOp { op: EventOp::Clear, handle: Handle(a[0]), previous: None }),
        Sysno::NtSetEventBoostPriority => {
            Ok(NtRequest::EventOp { op: EventOp::SetBoost, handle: Handle(a[0]), previous: None })
        }
        Sysno::NtReleaseMutant => {
            Ok(NtRequest::ReleaseMutant { handle: Handle(a[0]), previous: opt_out_ptr(a[1], 4)? })
        }
        Sysno::NtReleaseSemaphore => Ok(NtRequest::ReleaseSemaphore {
            handle: Handle(a[0]),
            count: a[1] as i32,
            previous: opt_out_ptr(a[2], 4)?,
        }),
        Sysno::NtQueryEvent | Sysno::NtQueryMutant | Sysno::NtQuerySemaphore => {
            let kind = match nr {
                Sysno::NtQueryEvent => SyncKind::Event,
                Sysno::NtQueryMutant => SyncKind::Mutant,
                _ => SyncKind::Semaphore,
            };
            Ok(NtRequest::QuerySync {
                kind,
                handle: Handle(a[0]),
                class: a[1] as u32,
                buffer: GuestPtr::new(a[2]),
                length: a[3] as u32,
                return_length: opt_out_ptr(a[4], 4)?,
            })
        }
        Sysno::NtWaitForSingleObject => {
            // (Handle, Alertable, Timeout)
            Ok(NtRequest::Wait {
                handles: vec![Handle(a[0])],
                all: false,
                alertable: boolean(a[1]),
                timeout: read_timeout(mem, a[2])?,
            })
        }
        Sysno::NtWaitForMultipleObjects => {
            // (Count, Handles, WaitType, Alertable, Timeout)
            use nt_types::sync::{MAXIMUM_WAIT_OBJECTS, wait_type};
            let count = a[0] as u32 as usize;
            if count == 0 || count > MAXIMUM_WAIT_OBJECTS {
                return Err(NtStatus::INVALID_PARAMETER_1);
            }
            let all = match a[2] as u32 {
                wait_type::WAIT_ALL => true,
                wait_type::WAIT_ANY => false,
                _ => return Err(NtStatus::INVALID_PARAMETER_3),
            };
            if a[1] == 0 {
                return Err(NtStatus::ACCESS_VIOLATION);
            }
            let raw = mem.read_vec(a[1], count * 8)?;
            let handles = raw.as_chunks::<8>().0.iter().map(|&c| Handle(u64::from_le_bytes(c))).collect();
            Ok(NtRequest::Wait { handles, all, alertable: boolean(a[3]), timeout: read_timeout(mem, a[4])? })
        }
        Sysno::NtSignalAndWaitForSingleObject => {
            // (SignalHandle, WaitHandle, Alertable, Timeout)
            Ok(NtRequest::SignalAndWait {
                signal: Handle(a[0]),
                wait: Handle(a[1]),
                alertable: boolean(a[2]),
                timeout: read_timeout(mem, a[3])?,
            })
        }
        Sysno::NtTerminateThread => Ok(NtRequest::TerminateThread { thread: Handle(a[0]), exit_status: a[1] as u32 }),
        Sysno::NtAlertThread => Ok(NtRequest::AlertThread { thread: Handle(a[0]) }),
        Sysno::NtAlertResumeThread => {
            let previous = opt_out_ptr(a[1], 4)?;
            if let Some(p) = previous {
                mem.read_vec(p.addr(), 4)?;
            }
            Ok(NtRequest::AlertResumeThread { thread: Handle(a[0]), previous })
        }
        Sysno::NtQueryTimerResolution => Ok(NtRequest::QueryTimerResolution {
            minimum: out_ptr(a[0], 4)?,
            maximum: out_ptr(a[1], 4)?,
            current: out_ptr(a[2], 4)?,
        }),
        Sysno::NtCreateTimer2 => {
            // (TimerHandle, Reserved1, ObjectAttributes, Attributes,
            // DesiredAccess), D345 (timer probe run r1 t2-create-*): bit 31
            // makes a notification timer, bits 2 and 3 (high resolution, no
            // wake) are taken and ignored; unnamed only.
            let handle_out = out_ptr(a[0], 8)?;
            if a[1] != 0 {
                return Err(NtStatus::INVALID_PARAMETER_2);
            }
            let object = match a[2] {
                0 => None,
                p => Some(read_object_attributes(mem, p)?),
            };
            if object.as_ref().is_some_and(|o| o.name.is_some()) {
                return Err(NtStatus::INVALID_PARAMETER_3);
            }
            let attributes = a[3] as u32;
            if attributes & 2 != 0 {
                return Err(NtStatus::INVALID_PARAMETER);
            }
            if attributes & !(0x8000_000C) != 0 {
                return Err(NtStatus::INVALID_PARAMETER_4);
            }
            let params = SyncParams::Timer2 { notification: attributes & 0x8000_0000 != 0 };
            Ok(NtRequest::CreateSync { kind: SyncKind::Timer, handle_out, access: a[4] as u32, object, params })
        }
        Sysno::NtGetContextThread | Sysno::NtSetContextThread => {
            // (ThreadHandle, ThreadContext): a CONTEXT is 16-byte aligned
            // (`winnt.h`); a misaligned one is refused as a probe would
            // (inferred, D792).
            let context = GuestPtr::<abi::Context>::new(a[1]);
            if a[1] == 0 {
                return Err(NtStatus::ACCESS_VIOLATION);
            }
            if misaligned(a[1], 16) {
                return Err(NtStatus::DATATYPE_MISALIGNMENT);
            }
            let given = Box::new(mem.read_pod(context)?);
            Ok(if nr == Sysno::NtGetContextThread {
                NtRequest::GetContextThread { thread: Handle(a[0]), context, given }
            } else {
                NtRequest::SetContextThread { thread: Handle(a[0]), given }
            })
        }
        Sysno::NtAdjustPrivilegesToken => {
            // (TokenHandle, DisableAllPrivileges, NewState, BufferLength,
            // PreviousState, ReturnLength). NewState is a TOKEN_PRIVILEGES:
            // a ULONG count, then 12-byte LUID_AND_ATTRIBUTES entries.
            let disable_all = a[1] as u8 != 0;
            let new_state = if disable_all {
                None
            } else {
                if a[2] == 0 {
                    return Err(NtStatus::INVALID_PARAMETER);
                }
                if misaligned(a[2], 4) {
                    return Err(NtStatus::DATATYPE_MISALIGNMENT);
                }
                let count = mem.read_pod(GuestPtr::<u32>::new(a[2]))? as usize;
                if 4 + 12 * count > limits.max_info_len {
                    return Err(NtStatus::INVALID_PARAMETER);
                }
                let bytes = mem.read_vec(past(a[2], 4)?, 12 * count)?;
                let entries = bytes
                    .as_chunks::<12>()
                    .0
                    .iter()
                    .map(|e| {
                        let w = |i: usize| u32::from_le_bytes([e[i], e[i + 1], e[i + 2], e[i + 3]]);
                        (u64::from(w(0)) | u64::from(w(4)) << 32, w(8))
                    })
                    .collect();
                Some(entries)
            };
            if a[4] != 0 && misaligned(a[4], 4) {
                return Err(NtStatus::DATATYPE_MISALIGNMENT);
            }
            Ok(NtRequest::AdjustPrivilegesToken {
                token: Handle(a[0]),
                disable_all,
                new_state,
                length: a[3] as u32,
                previous: a[4],
                return_length: opt_out_ptr(a[5], 4)?,
            })
        }
        Sysno::NtCreateJobObject => {
            // (JobHandle, DesiredAccess, ObjectAttributes)
            let handle_out = out_ptr(a[0], 8)?;
            let object = match a[2] {
                0 => None,
                p => Some(read_object_attributes(mem, p)?),
            };
            Ok(NtRequest::CreateJobObject { handle_out, access: a[1] as u32, object })
        }
        Sysno::NtOpenJobObject => {
            // (JobHandle, DesiredAccess, ObjectAttributes)
            let handle_out = out_ptr(a[0], 8)?;
            Ok(NtRequest::OpenJobObject { handle_out, access: a[1] as u32, object: read_object_attributes(mem, a[2])? })
        }
        Sysno::NtAssignProcessToJobObject => {
            Ok(NtRequest::AssignProcessToJobObject { job: Handle(a[0]), process: Handle(a[1]) })
        }
        Sysno::NtTerminateJobObject => {
            Ok(NtRequest::TerminateJobObject { job: Handle(a[0]), exit_status: a[1] as u32 })
        }
        Sysno::NtIsProcessInJob => Ok(NtRequest::IsProcessInJob { process: Handle(a[0]), job: Handle(a[1]) }),
        Sysno::NtOpenThreadToken => Ok(NtRequest::OpenThreadToken {
            thread: Handle(a[0]),
            access: a[1] as u32,
            open_as_self: a[2] as u8 != 0,
            attributes: 0,
            handle_out: out_ptr(a[3], 8)?,
        }),
        Sysno::NtOpenThreadTokenEx => Ok(NtRequest::OpenThreadToken {
            thread: Handle(a[0]),
            access: a[1] as u32,
            open_as_self: a[2] as u8 != 0,
            attributes: a[3] as u32,
            handle_out: out_ptr(a[4], 8)?,
        }),
        Sysno::NtImpersonateThread => {
            // SECURITY_QUALITY_OF_SERVICE: Length, ImpersonationLevel,
            // ContextTrackingMode, EffectiveOnly.
            if a[2] == 0 {
                return Err(NtStatus::ACCESS_VIOLATION);
            }
            if misaligned(a[2], 4) {
                return Err(NtStatus::DATATYPE_MISALIGNMENT);
            }
            let level = mem.read_pod(GuestPtr::<u32>::new(past(a[2], 4)?))?;
            Ok(NtRequest::ImpersonateThread { server: Handle(a[0]), client: Handle(a[1]), level })
        }
        Sysno::NtAccessCheck => {
            let sd = token::checked_descriptor(mem, a[0])?;
            if a[3] == 0 {
                return Err(NtStatus::ACCESS_VIOLATION);
            }
            let mapping = mem.read_pod(GuestPtr::<[u32; 4]>::new(a[3]))?;
            let privileges_length = out_ptr(a[5], 4)?;
            let given_length = mem.read_pod(privileges_length)?;
            Ok(NtRequest::AccessCheck {
                sd,
                token: Handle(a[1]),
                desired: a[2] as u32,
                mapping,
                privileges: a[4],
                privileges_length,
                given_length,
                granted: out_ptr(a[6], 4)?,
                status: out_ptr(a[7], 4)?,
            })
        }
        Sysno::NtSetInformationJobObject => {
            let (buffer, length) = (a[2], a[3] as u32 as usize);
            if length > limits.max_info_len {
                return Err(NtStatus::INVALID_PARAMETER);
            }
            if buffer == 0 && length != 0 {
                return Err(NtStatus::ACCESS_VIOLATION);
            }
            Ok(NtRequest::SetInformationJobObject {
                job: Handle(a[0]),
                class: a[1] as u32,
                data: mem.read_vec(buffer, length)?,
            })
        }
        Sysno::NtQueryInformationJobObject => Ok(NtRequest::QueryInformationJobObject {
            job: Handle(a[0]),
            class: a[1] as u32,
            buffer: GuestPtr::new(a[2]),
            length: a[3] as u32,
            return_length: opt_out_ptr(a[4], 4)?,
        }),
        Sysno::NtResumeThread | Sysno::NtSuspendThread => Ok(NtRequest::SuspendResume {
            thread: Handle(a[0]),
            resume: nr == Sysno::NtResumeThread,
            previous: opt_out_ptr(a[1], 4)?,
        }),
        Sysno::NtOpenThread => {
            // (ThreadHandle, DesiredAccess, ObjectAttributes, ClientId)
            let handle_out = out_ptr(a[0], 8)?;
            let object = read_open_by_id_attributes(mem, a[2])?;
            let client_id = read_client_id(mem, a[3])?;
            Ok(NtRequest::OpenThread { handle_out, access: a[1] as u32, object, client_id })
        }
        Sysno::NtOpenProcess => {
            // (ProcessHandle, DesiredAccess, ObjectAttributes, ClientId)
            let handle_out = out_ptr(a[0], 8)?;
            let object = read_open_by_id_attributes(mem, a[2])?;
            let client_id = read_client_id(mem, a[3])?;
            Ok(NtRequest::OpenProcess { handle_out, access: a[1] as u32, object, client_id })
        }
        Sysno::NtGetNextProcess => Ok(NtRequest::GetNextProcess {
            process: Handle(a[0]),
            access: a[1] as u32,
            attributes: a[2] as u32,
            flags: a[3] as u32,
            handle_out: out_ptr(a[4], 8)?,
        }),
        Sysno::NtCreateNamedPipeFile => {
            let handle_out = out_ptr(a[0], 8)?;
            let object = read_object_attributes(mem, a[2])?;
            let io_status = io_status_ptr(a[3])?;
            let default_timeout = match a[13] {
                0 => None,
                p => Some(mem.read_u64(p)? as i64),
            };
            Ok(NtRequest::CreateNamedPipeFile(CreateNamedPipe {
                handle_out,
                access: a[1] as u32,
                object,
                io_status,
                share_access: a[4] as u32,
                disposition: a[5] as u32,
                options: a[6] as u32,
                pipe_type: a[7] as u32,
                read_mode: a[8] as u32,
                completion_mode: a[9] as u32,
                max_instances: a[10] as u32,
                inbound_quota: a[11] as u32,
                outbound_quota: a[12] as u32,
                default_timeout,
            }))
        }
        Sysno::NtFsControlFile => {
            let (input, input_length) = (a[6], a[7] as u32 as usize);
            let (output, output_length) = (a[8], a[9] as u32);
            if input_length > limits.max_info_len {
                return Err(NtStatus::INVALID_PARAMETER);
            }
            if (input == 0 && input_length != 0) || (output == 0 && output_length != 0) {
                return Err(NtStatus::ACCESS_VIOLATION);
            }
            if output.checked_add(output_length as u64).is_none() {
                return Err(NtStatus::ACCESS_VIOLATION);
            }
            Ok(NtRequest::FsControlFile {
                file: Handle(a[0]),
                notify: io_notify(a),
                io_status: io_status_ptr(a[4])?,
                code: a[5] as u32,
                input: mem.read_vec(input, input_length)?,
                output: GuestPtr::new(output),
                output_length: output_length.min(limits.max_info_len as u32),
            })
        }
        // D575: the IO_STATUS_BLOCK first (NULL is an access violation
        // before the handle); a NULL input is no input; the output is left
        // to the device, a wrapping range excepted.
        Sysno::NtDeviceIoControlFile => {
            let io_status = io_status_ptr(a[4])?;
            let (input, input_length) = (a[6], a[7] as u32);
            let (output, output_length) = (a[8], a[9] as u32);
            if output.checked_add(output_length as u64).is_none() {
                return Err(NtStatus::ACCESS_VIOLATION);
            }
            let input = if input == 0 {
                Vec::new()
            } else {
                if input_length as usize > limits.max_info_len {
                    return Err(NtStatus::INVALID_PARAMETER);
                }
                mem.read_vec(input, input_length as usize)?
            };
            // D943: a HID report request's output buffer is read by the
            // device (its report ID first).
            let code = a[5] as u32;
            let output_data = if output != 0 && output_length != 0 && nt_types::hid::ioctl::reads_output(code) {
                if output_length as usize > limits.max_io_len {
                    return Err(NtStatus::INVALID_PARAMETER);
                }
                mem.read_vec(output, output_length as usize)?
            } else if code == nt_types::socket::TRANSFER {
                // D1657: what a socket's call sends.
                sent_parts(&input, mem, limits)?
            } else {
                Vec::new()
            };
            Ok(NtRequest::DeviceIoControlFile {
                file: Handle(a[0]),
                notify: io_notify(a),
                io_status,
                code,
                input,
                input_length,
                output: GuestPtr::new(output),
                output_length,
                output_data,
            })
        }
        // D651: NULL with a length, a wrapping range or more than
        // MAX_TRANSFER bytes are refused before the handle is looked at.
        Sysno::MinwineConsole => {
            let max = nt_types::console::MAX_TRANSFER;
            let (input, input_length) = (a[2], a[3] as u32);
            let (output, output_length) = (a[4], a[5] as u32);
            if input_length > max || output_length > max {
                return Err(NtStatus::INVALID_PARAMETER);
            }
            if (input == 0 && input_length != 0) || (output == 0 && output_length != 0) {
                return Err(NtStatus::ACCESS_VIOLATION);
            }
            if output.checked_add(output_length as u64).is_none() {
                return Err(NtStatus::ACCESS_VIOLATION);
            }
            Ok(NtRequest::Console {
                handle: Handle(a[0]),
                op: a[1] as u32,
                input: if input_length == 0 { Vec::new() } else { mem.read_vec(input, input_length as usize)? },
                output: GuestPtr::new(output),
                output_length,
                return_length: opt_out_ptr(a[6], 4)?,
            })
        }
        // D749: ws2_32's private call, the same checks as the console's.
        Sysno::MinwineSocket => {
            let max = nt_types::socket::MAX_TRANSFER;
            let (input, input_length) = (a[2], a[3] as u32);
            let (output, output_length) = (a[4], a[5] as u32);
            if input_length > max || output_length > max {
                return Err(NtStatus::INVALID_PARAMETER);
            }
            if (input == 0 && input_length != 0) || (output == 0 && output_length != 0) {
                return Err(NtStatus::ACCESS_VIOLATION);
            }
            if output.checked_add(output_length as u64).is_none() {
                return Err(NtStatus::ACCESS_VIOLATION);
            }
            Ok(NtRequest::Socket {
                handle: Handle(a[0]),
                op: a[1] as u32,
                input: if input_length == 0 { Vec::new() } else { mem.read_vec(input, input_length as usize)? },
                output: GuestPtr::new(output),
                output_length,
                return_length: opt_out_ptr(a[6], 4)?,
            })
        }
        // D750: winhttp's private call, the same checks as the socket's.
        Sysno::MinwineHttp => {
            let max = nt_types::http::MAX_TRANSFER;
            let (input, input_length) = (a[2], a[3] as u32);
            let (output, output_length) = (a[4], a[5] as u32);
            if input_length > max || output_length > max {
                return Err(NtStatus::INVALID_PARAMETER);
            }
            if (input == 0 && input_length != 0) || (output == 0 && output_length != 0) {
                return Err(NtStatus::ACCESS_VIOLATION);
            }
            if output.checked_add(output_length as u64).is_none() {
                return Err(NtStatus::ACCESS_VIOLATION);
            }
            Ok(NtRequest::Http {
                object: a[0],
                op: a[1] as u32,
                input: if input_length == 0 { Vec::new() } else { mem.read_vec(input, input_length as usize)? },
                output: GuestPtr::new(output),
                output_length,
                return_length: opt_out_ptr(a[6], 4)?,
            })
        }
        // D921: msi.dll's package reads, the same checks as winhttp's.
        Sysno::MinwineMsi => {
            let max = nt_types::msi::MAX_TRANSFER;
            let (input, input_length) = (a[2], a[3] as u32);
            let (output, output_length) = (a[4], a[5] as u32);
            if input_length > max || output_length > max {
                return Err(NtStatus::INVALID_PARAMETER);
            }
            if (input == 0 && input_length != 0) || (output == 0 && output_length != 0) {
                return Err(NtStatus::ACCESS_VIOLATION);
            }
            if output.checked_add(output_length as u64).is_none() {
                return Err(NtStatus::ACCESS_VIOLATION);
            }
            Ok(NtRequest::Msi {
                package: a[0],
                op: a[1] as u32,
                input: if input_length == 0 { Vec::new() } else { mem.read_vec(input, input_length as usize)? },
                output: GuestPtr::new(output),
                output_length,
                return_length: opt_out_ptr(a[6], 4)?,
            })
        }
        Sysno::NtCreateKey
        | Sysno::NtOpenKey
        | Sysno::NtOpenKeyEx
        | Sysno::NtQueryKey
        | Sysno::NtEnumerateKey
        | Sysno::NtQueryValueKey
        | Sysno::NtEnumerateValueKey
        | Sysno::NtSetValueKey
        | Sysno::NtDeleteKey
        | Sysno::NtDeleteValueKey
        | Sysno::NtFlushKey
        | Sysno::NtRenameKey
        | Sysno::NtSetInformationKey
        | Sysno::NtQueryMultipleValueKey
        | Sysno::NtNotifyChangeKey
        | Sysno::NtNotifyChangeMultipleKeys
        | Sysno::NtCreateKeyTransacted
        | Sysno::NtLoadKey
        | Sysno::NtLoadKeyEx
        | Sysno::NtUnloadKey
        | Sysno::NtUnloadKeyEx
        | Sysno::NtSaveKey
        | Sysno::NtSaveKeyEx
        | Sysno::NtRestoreKey
        | Sysno::NtReplaceKey
        | Sysno::NtCompactKeys
        | Sysno::NtCompressKey
        | Sysno::NtQueryOpenSubKeys
        | Sysno::NtQueryOpenSubKeysEx
        | Sysno::MinwineQueryKeySecurity
        | Sysno::MinwineSetKeySecurity
        | Sysno::NtQuerySecurityObject
        | Sysno::NtSetSecurityObject => registry::decode(nr, a, mem),
        Sysno::NtNotifyChangeDirectoryFile | Sysno::NtNotifyChangeDirectoryFileEx => {
            let io_status = io_status_ptr(a[4])?;
            let (buffer, length) = (a[5], a[6] as u32);
            if buffer == 0 && length != 0 {
                return Err(NtStatus::ACCESS_VIOLATION);
            }
            // A ULONG probe of the records (D297).
            if !buffer.is_multiple_of(4) {
                return Err(NtStatus::DATATYPE_MISALIGNMENT);
            }
            if buffer.checked_add(length as u64).is_none() {
                return Err(NtStatus::ACCESS_VIOLATION);
            }
            let class = if nr == Sysno::NtNotifyChangeDirectoryFileEx {
                a[9] as u32
            } else {
                nt_types::file::notify::CLASS_INFORMATION
            };
            Ok(NtRequest::NotifyChangeDirectoryFile {
                file: Handle(a[0]),
                notify: io_notify(a),
                io_status,
                buffer: GuestPtr::new(buffer),
                length,
                filter: a[7] as u32,
                watch_tree: boolean(a[8]),
                class,
            })
        }
        Sysno::NtQueryInformationThread | Sysno::NtSetInformationThread
            if a[1] as u32 == nt_types::sync::thread::WOW64_CONTEXT =>
        {
            debug::decode_context32(nr, a, mem).map(NtRequest::Debug)
        }
        Sysno::NtQueryInformationThread => Ok(NtRequest::QueryInformationThread {
            thread: Handle(a[0]),
            class: a[1] as u32,
            buffer: GuestPtr::new(a[2]),
            length: a[3] as u32,
            return_length: opt_out_ptr(a[4], 4)?,
        }),
        Sysno::NtSetInformationThread => {
            // (ThreadHandle, ThreadInformationClass, ThreadInformation, Length)
            let (class, buffer, length) = (a[1] as u32, a[2], a[3] as u32 as usize);
            if length > limits.max_info_len {
                return Err(NtStatus::INVALID_PARAMETER);
            }
            if buffer == 0 && length != 0 {
                return Err(NtStatus::ACCESS_VIOLATION);
            }
            let data = mem.read_vec(buffer, length)?;
            let name = if class == nt_types::sync::thread::NAME_INFORMATION && length == UnicodeString::SIZE {
                let units = read_unicode_string(mem, buffer)
                    .map_err(|e| if e == NtStatus::OBJECT_NAME_INVALID { NtStatus::INVALID_PARAMETER } else { e })?;
                if units.len() > MAX_THREAD_NAME {
                    return Err(NtStatus::INVALID_PARAMETER);
                }
                Some(units)
            } else {
                None
            };
            Ok(NtRequest::SetInformationThread { thread: Handle(a[0]), class, data, name })
        }
        Sysno::NtCreateSection => {
            // (SectionHandle, DesiredAccess, ObjectAttributes, MaximumSize,
            // SectionPageProtection, AllocationAttributes, FileHandle)
            let handle_out = out_ptr(a[0], 8)?;
            let object = match a[2] {
                0 => None,
                p => Some(read_object_attributes(mem, p)?),
            };
            let max_size = match a[3] {
                0 => None,
                p if misaligned(p, 8) => return Err(NtStatus::DATATYPE_MISALIGNMENT),
                p => Some(u64::try_from(mem.read_u64(p)? as i64).unwrap_or(u64::MAX)),
            };
            Ok(NtRequest::CreateSection {
                handle_out,
                access: a[1] as u32,
                object,
                max_size,
                protection: a[4] as u32,
                attributes: a[5] as u32,
                file: Handle(a[6]),
            })
        }
        Sysno::NtOpenSection => {
            // (SectionHandle, DesiredAccess, ObjectAttributes)
            let handle_out = out_ptr(a[0], 8)?;
            Ok(NtRequest::OpenSection { handle_out, access: a[1] as u32, object: read_object_attributes(mem, a[2])? })
        }
        Sysno::NtQuerySection => {
            // (SectionHandle, SectionInformationClass, SectionInformation,
            // SectionInformationLength, ReturnLength)
            Ok(NtRequest::QuerySection {
                section: Handle(a[0]),
                class: a[1] as u32,
                buffer: GuestPtr::new(a[2]),
                length: a[3],
                return_length: opt_out_ptr(a[4], 8)?,
            })
        }
        Sysno::NtOpenDirectoryObject | Sysno::NtOpenSymbolicLinkObject => {
            // (Handle, DesiredAccess, ObjectAttributes), D984.
            let handle_out = out_ptr(a[0], 8)?;
            Ok(NtRequest::OpenNamespaceObject {
                link: nr == Sysno::NtOpenSymbolicLinkObject,
                handle_out,
                access: a[1] as u32,
                object: read_object_attributes(mem, a[2])?,
            })
        }
        Sysno::NtQueryDirectoryObject => {
            // (DirectoryHandle, Buffer, Length, ReturnSingleEntry,
            // RestartScan, Context, ReturnLength), D984: `Context` is
            // required and read here; a buffer that holds anything is
            // `ULONG` aligned (inferred, as the other query buffers).
            let (buffer, length) = (a[1], a[2] as u32);
            if length != 0 && misaligned(buffer, 4) {
                return Err(NtStatus::DATATYPE_MISALIGNMENT);
            }
            let context_ptr = out_ptr::<u32>(a[5], 4)?;
            let context = mem.read_u32(context_ptr.addr())?;
            Ok(NtRequest::QueryDirectoryObject {
                directory: Handle(a[0]),
                buffer: GuestPtr::new(buffer),
                length,
                single: boolean(a[3]),
                restart: boolean(a[4]),
                context_ptr,
                context,
                return_length: opt_out_ptr(a[6], 4)?,
            })
        }
        Sysno::NtQuerySymbolicLinkObject => {
            // (LinkHandle, LinkTarget, ReturnedLength), D984: the target's
            // `UNICODE_STRING` is required and read here.
            let target = out_ptr::<UnicodeString>(a[1], 1)?;
            let s = mem.read_pod(target)?;
            Ok(NtRequest::QuerySymbolicLinkObject {
                link: Handle(a[0]),
                target,
                maximum_length: s.maximum_length,
                buffer: s.buffer.addr(),
                return_length: opt_out_ptr(a[2], 4)?,
            })
        }
        Sysno::NtDuplicateToken
        | Sysno::NtSetInformationToken
        | Sysno::NtFilterToken
        | Sysno::NtAdjustGroupsToken
        | Sysno::NtPrivilegeCheck
        | Sysno::NtAccessCheckByType
        | Sysno::NtAccessCheckByTypeResultList
        | Sysno::NtCompareTokens
        | Sysno::NtImpersonateAnonymousToken => token::decode(nr, a, mem),
        Sysno::NtCreateDirectoryObjectEx
        | Sysno::NtCreateSymbolicLinkObject
        | Sysno::NtMakeTemporaryObject
        | Sysno::NtMakePermanentObject
        | Sysno::NtSetInformationSymbolicLink
        | Sysno::NtCreatePrivateNamespace
        | Sysno::NtOpenPrivateNamespace
        | Sysno::NtDeletePrivateNamespace
        | Sysno::NtCompareObjects
        | Sysno::NtSuspendProcess
        | Sysno::NtResumeProcess
        | Sysno::NtCreateProcessStateChange
        | Sysno::NtCreateThreadStateChange
        | Sysno::NtChangeProcessState
        | Sysno::NtChangeThreadState
        | Sysno::NtQueryEaFile
        | Sysno::NtSetEaFile
        | Sysno::NtCreateMailslotFile
        | Sysno::NtAllocateReserveObject
        | Sysno::NtExtendSection
        | Sysno::NtOpenSession
        | Sysno::NtNotifyChangeSession
        | Sysno::NtAcquireProcessActivityReference
        | Sysno::NtSetVolumeInformationFile
        | Sysno::MinwineDosDevices => base::decode(nr, a, mem),
        Sysno::NtCreateDebugObject
        | Sysno::NtDebugActiveProcess
        | Sysno::NtDebugContinue
        | Sysno::NtRemoveProcessDebug
        | Sysno::NtSetInformationDebugObject
        | Sysno::NtWaitForDebugEvent => debug::decode(nr, a, mem).map(NtRequest::Debug),
        _ => Err(NtStatus::NOT_IMPLEMENTED),
    }
}

/// The create calls of the synchronization objects: `(Handle,
/// DesiredAccess, ObjectAttributes, ...)`, the attributes optional.
fn decode_create_sync(
    a: &[u64],
    mem: &dyn GuestMemory,
    kind: SyncKind,
    params: SyncParams,
) -> Result<NtRequest, NtStatus> {
    let handle_out = out_ptr(a[0], 8)?;
    let object = match a[2] {
        0 => None,
        p => Some(read_object_attributes(mem, p)?),
    };
    Ok(NtRequest::CreateSync { kind, handle_out, access: a[1] as u32, object, params })
}

/// A `BOOLEAN` argument: only its low byte is defined (Win64 ABI).
pub(crate) fn boolean(v: u64) -> bool {
    v as u8 != 0
}

/// A wait's `PLARGE_INTEGER Timeout`: NULL waits forever. Windows probes
/// it for `ULONG` alignment.
pub(crate) fn read_timeout(mem: &dyn GuestMemory, addr: u64) -> Result<Option<i64>, NtStatus> {
    if addr == 0 {
        return Ok(None);
    }
    if misaligned(addr, 4) {
        return Err(NtStatus::DATATYPE_MISALIGNMENT);
    }
    Ok(Some(mem.read_u64(addr)? as i64))
}

/// The `ByteOffset` and `Length` of a lock request: both required.
fn lock_range(mem: &dyn GuestMemory, offset: u64, length: u64) -> Result<(i64, i64), NtStatus> {
    if offset == 0 || length == 0 {
        return Err(NtStatus::ACCESS_VIOLATION);
    }
    Ok((mem.read_u64(offset)? as i64, mem.read_u64(length)? as i64))
}

fn decode_query_directory(
    a: &[u64],
    mem: &dyn GuestMemory,
    limits: &Limits,
    single_entry: bool,
    file_name: u64,
    restart_scan: bool,
) -> Result<NtRequest, NtStatus> {
    if a[1] != 0 || a[2] != 0 {
        return Err(NtStatus::NOT_SUPPORTED);
    }
    let io_status = io_status_ptr(a[4])?;
    let (buffer, length) = (a[5], a[6] as u32);
    if buffer == 0 {
        return Err(NtStatus::ACCESS_VIOLATION);
    }
    // Entries are 8-byte aligned, starting with the buffer (ULONG probe).
    if !buffer.is_multiple_of(4) {
        return Err(NtStatus::DATATYPE_MISALIGNMENT);
    }
    let file_name = match file_name {
        0 => None,
        p => Some(read_unicode_string(mem, p)?),
    };
    Ok(NtRequest::QueryDirectoryFile {
        file: Handle(a[0]),
        io_status,
        buffer: GuestPtr::new(buffer),
        length: length.min(limits.max_io_len as u32),
        class: a[7] as u32,
        single_entry,
        file_name,
        restart_scan,
    })
}

/// The optional `ByteOffset` and `Key` of a read or write.
fn offset_and_key(
    mem: &dyn GuestMemory,
    offset_ptr: u64,
    key_ptr: u64,
) -> Result<(Option<i64>, Option<u32>), NtStatus> {
    let byte_offset = match offset_ptr {
        0 => None,
        p => Some(mem.read_u64(p)? as i64),
    };
    let key = match key_ptr {
        0 => None,
        p => Some(mem.read_u32(p)?),
    };
    Ok((byte_offset, key))
}

/// A read's or write's arguments, without a write's data or the offset:
/// for the gateway's synchronous transfer (D312), which copies both in and
/// falls back to [`decode`] on any error.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Transfer {
    pub write: bool,
    pub file: Handle,
    pub notify: IoNotify,
    pub io_status: u64,
    pub buffer: u64,
    /// The caller's whole length (D983, D985): the transfer runs in rounds
    /// of at most [`Transfer::round`] bytes.
    pub length: usize,
    /// The `ByteOffset` pointer (0 for none); the caller reads it.
    pub byte_offset_ptr: u64,
    /// The most one round of a read or write stages (`Limits::max_io_len`).
    pub round: usize,
}

/// The arguments of `NtReadFile` or `NtWriteFile` with the checks of
/// [`decode`] that need no guest memory. `None` for another call, a `Key`
/// (a pointer [`decode`] reads) or any error: the caller then decodes the
/// call as usual.
pub fn decode_transfer(call: &RawCall, limits: &Limits) -> Option<Transfer> {
    let write = match shape(call, Class::Broker).ok()? {
        Sysno::NtWriteFile => true,
        Sysno::NtReadFile => false,
        _ => return None,
    };
    let a = &call.args;
    let (buffer, length) = (a[5], a[6] as u32 as usize);
    let io_status = io_status_ptr(a[4]).ok()?.addr();
    if (buffer == 0 && length != 0) || buffer.checked_add(length as u64).is_none() {
        return None;
    }
    if a[8] != 0 {
        return None;
    }
    Some(Transfer {
        write,
        file: Handle(a[0]),
        notify: io_notify(a),
        io_status,
        buffer,
        length,
        byte_offset_ptr: a[7],
        round: limits.max_io_len,
    })
}

fn decode_write_file(a: &[u64], mem: &dyn GuestMemory, limits: &Limits) -> Result<NtRequest, NtStatus> {
    let (file, notify) = (Handle(a[0]), io_notify(a));
    let (buffer, length) = (a[5], a[6] as u32 as usize);
    let io_status = io_status_ptr(a[4])?;
    if (buffer == 0 && length != 0) || buffer.checked_add(length as u64).is_none() {
        return Err(NtStatus::ACCESS_VIOLATION);
    }
    // Host staging: the data is owned from here on (D255), so the guest
    // buffer may change or go away while the request is pending. A write
    // longer than one round stages its first round here and each later one
    // when it runs (D985).
    let data = mem.read_vec(buffer, length.min(limits.max_io_len))?;
    let (byte_offset, key) = offset_and_key(mem, a[7], a[8])?;
    Ok(NtRequest::WriteFile { file, notify, io_status, data, buffer: GuestPtr::new(buffer), length, byte_offset, key })
}

/// `(FileHandle, Event, ApcRoutine, ApcContext, ...)`: the completion
/// arguments of a read or write (D255). An event or APC is no longer refused
/// here; the NT layer checks the event handle and the runtime the routine.
fn io_notify(a: &[u64]) -> IoNotify {
    IoNotify { event: Handle(a[1]), apc_routine: a[2], apc_context: a[3] }
}

/// The bytes that the parts of an overlapped socket call hold, one after another
/// (D1657); nothing for a call that sends none. A record that is no record is
/// left to the NT layer to refuse.
fn sent_parts(input: &[u8], mem: &dyn GuestMemory, limits: &Limits) -> Result<Vec<u8>, NtStatus> {
    use nt_types::socket::Transfer;
    let mut bytes = Vec::new();
    let Some(t) = Transfer::decode(input).filter(Transfer::sends) else { return Ok(bytes) };
    for p in t.parts(input).into_iter().flatten() {
        let len = usize::try_from(p.len).map_err(|_| NtStatus::INVALID_PARAMETER)?;
        if len > limits.max_io_len.saturating_sub(bytes.len()) {
            return Err(NtStatus::INSUFFICIENT_RESOURCES);
        }
        if len != 0 {
            bytes.extend_from_slice(&mem.read_vec(p.at, len)?);
        }
    }
    Ok(bytes)
}

fn decode_read_file(a: &[u64], mem: &dyn GuestMemory) -> Result<NtRequest, NtStatus> {
    let (file, notify) = (Handle(a[0]), io_notify(a));
    let (buffer, length) = (a[5], a[6] as u32 as usize);
    let io_status = io_status_ptr(a[4])?;
    if buffer == 0 && length != 0 {
        return Err(NtStatus::ACCESS_VIOLATION);
    }
    if buffer.checked_add(length as u64).is_none() {
        return Err(NtStatus::ACCESS_VIOLATION);
    }
    let (byte_offset, key) = offset_and_key(mem, a[7], a[8])?;
    // The whole length: the NT layer stages it in rounds (D985).
    Ok(NtRequest::ReadFile { file, notify, io_status, buffer: GuestPtr::new(buffer), length, byte_offset, key })
}

fn decode_create_file(a: &[u64], mem: &dyn GuestMemory) -> Result<NtRequest, NtStatus> {
    let handle_out = out_ptr(a[0], 8)?;
    let object = read_object_attributes(mem, a[2])?;
    let io_status = io_status_ptr(a[3])?;
    let allocation_size = match a[4] {
        0 => None,
        p => Some(mem.read_u64(p)? as i64),
    };
    // A list needs both its address and its length (inferred).
    let ea = if a[9] == 0 { Vec::new() } else { base::ea_list(mem, a[9], a[10] as u32)? };
    Ok(NtRequest::CreateFile(CreateFile {
        handle_out,
        access: a[1] as u32,
        object,
        io_status,
        allocation_size,
        file_attributes: a[5] as u32,
        share_access: a[6] as u32,
        disposition: a[7] as u32,
        options: a[8] as u32,
        ea,
    }))
}

/// `NtOpenFile(FileHandle, DesiredAccess, ObjectAttributes, IoStatusBlock,
/// ShareAccess, OpenOptions)` is `NtCreateFile` with `FILE_OPEN`.
fn decode_open_file(a: &[u64], mem: &dyn GuestMemory) -> Result<NtRequest, NtStatus> {
    let handle_out = out_ptr(a[0], 8)?;
    let object = read_object_attributes(mem, a[2])?;
    let io_status = io_status_ptr(a[3])?;
    Ok(NtRequest::CreateFile(CreateFile {
        handle_out,
        access: a[1] as u32,
        object,
        io_status,
        allocation_size: None,
        file_attributes: 0,
        share_access: a[4] as u32,
        disposition: nt_types::file::disposition::FILE_OPEN,
        options: a[5] as u32,
        ea: Vec::new(),
    }))
}

fn decode_set_information_file(a: &[u64], mem: &dyn GuestMemory, limits: &Limits) -> Result<NtRequest, NtStatus> {
    let file = Handle(a[0]);
    let io_status = io_status_ptr(a[1])?;
    let (buffer, length) = (a[2], a[3] as u32 as usize);
    if length > limits.max_info_len {
        return Err(NtStatus::INVALID_PARAMETER);
    }
    if buffer == 0 && length != 0 {
        return Err(NtStatus::ACCESS_VIOLATION);
    }
    let mut data = mem.read_vec(buffer, length)?;
    let class = a[4] as u32;
    // Its one member points at the time (D1301).
    if class == nt_types::file::info_class::FILE_MAILSLOT_SET_INFORMATION {
        let at = u64::read_from(&data).ok_or(NtStatus::INFO_LENGTH_MISMATCH)?;
        data = mem.read_vec(at, size_of::<i64>())?;
    }
    Ok(NtRequest::SetInformationFile { file, io_status, data, class })
}

/// `NtSetInformationProcess` (D990). `ProcessInstrumentationCallback`'s
/// buffer is probed as Windows 26100 answered in native run 50495258775:
/// alignment to 8 first (`STATUS_DATATYPE_MISALIGNMENT`, a 4-byte buffer
/// gave it), then the length (8 or 16, else `STATUS_INFO_LENGTH_MISMATCH`,
/// inferred), then the copy (`STATUS_ACCESS_VIOLATION` for NULL,
/// observed); the handle is the layer's, after that.
/// `ProcessAffinityUpdateMode` and `ProcessDefaultCpuSetsInformation` (D1107)
/// are probed in the same order, a `ULONG` and a `KAFFINITY` (inferred).
/// Other classes copy nothing: the layer refuses them.
fn decode_set_information_process(a: &[u64], mem: &dyn GuestMemory) -> Result<NtRequest, NtStatus> {
    let (process, class, buffer, length) = (Handle(a[0]), a[1] as u32, a[2], a[3] as u32 as usize);
    if let Some((fits, align)) = process_setting_shape(class, length) {
        if !fits {
            return Err(NtStatus::INFO_LENGTH_MISMATCH);
        }
        if !buffer.is_multiple_of(align) {
            return Err(NtStatus::DATATYPE_MISALIGNMENT);
        }
        let data = mem.read_vec(buffer, length)?;
        return Ok(NtRequest::SetInformationProcess { process, class, data });
    }
    use nt_types::memory as m;
    let (align, sizes): (u64, &[usize]) = match class {
        m::PROCESS_INSTRUMENTATION_CALLBACK => (8, &[8, 16]),
        m::PROCESS_AFFINITY_UPDATE_MODE => (4, &[4]),
        m::PROCESS_DEFAULT_CPU_SETS => (8, &[8]),
        _ => return Ok(NtRequest::SetInformationProcess { process, class, data: Vec::new() }),
    };
    if !buffer.is_multiple_of(align) {
        return Err(NtStatus::DATATYPE_MISALIGNMENT);
    }
    if !sizes.contains(&length) {
        return Err(NtStatus::INFO_LENGTH_MISMATCH);
    }
    let data = mem.read_vec(buffer, length)?;
    Ok(NtRequest::SetInformationProcess { process, class, data })
}

/// The settings of D1112: whether `length` is one the class takes, and its
/// buffer's alignment. `None` for every other class.
fn process_setting_shape(class: u32, length: usize) -> Option<(bool, u64)> {
    use nt_types::procinfo as p;
    Some(match class {
        p::PROCESS_QUOTA_LIMITS => (length == p::QUOTA_LIMITS_SIZE || length == p::QuotaLimitsEx::SIZE, 8),
        p::PROCESS_PRIORITY_BOOST | p::PROCESS_PAGE_PRIORITY => (length == 4, 4),
        p::PROCESS_POWER_THROTTLING => (length == p::PowerThrottling::SIZE, 4),
        _ => return None,
    })
}

/// Copy a reply back to the guest and produce the status it receives.
///
/// Outputs are written in order. If one faults, the guest receives
/// `STATUS_ACCESS_VIOLATION` (the operation itself has already happened, as
/// on Windows). A created handle that could not be written is returned as
/// [`Completion::orphan`] for the broker to close.
pub fn complete(reply: &NtReply, mem: &dyn GuestMemory) -> Completion {
    let done = |status| Completion { status, orphan: None };
    match reply {
        NtReply::Status(s) => done(*s),
        NtReply::Out { status, outputs } => {
            // One batch: the writes `write` would make one by one, in order,
            // stopping at the first fault with the earlier ones kept, under
            // one ownership lease for the reply (D312).
            const INLINE: usize = 4;
            let r = if outputs.len() <= INLINE {
                let mut parts: [(u64, &[u8]); INLINE] = [(0, &[]); INLINE];
                for (p, o) in parts.iter_mut().zip(outputs) {
                    *p = (o.addr, &o.data);
                }
                mem.write_parts(&parts[..outputs.len()])
            } else {
                mem.write_parts(&outputs.iter().map(|o| (o.addr, &o.data[..])).collect::<Vec<_>>())
            };
            match r {
                Ok(()) => done(*status),
                Err(e) => done(e.into()),
            }
        }
        NtReply::Created { handle, handle_out, io_status, information } => {
            if let Err(e) = mem.write_u64(handle_out.addr(), handle.0) {
                return Completion { status: e.into(), orphan: Some(*handle) };
            }
            let iosb = Output::io_status(*io_status, NtStatus::SUCCESS, *information);
            match mem.write(iosb.addr, &iosb.data) {
                Ok(()) => done(NtStatus::SUCCESS),
                Err(e) => done(e.into()),
            }
        }
        // Never returned to guest code; the runtime exits the process or
        // the thread.
        NtReply::ExitProcess { .. } | NtReply::ExitThread { .. } => done(NtStatus::SUCCESS),
        NtReply::Handle { status, handle, handle_out, extra } => {
            for o in extra {
                if let Err(e) = mem.write(o.addr, &o.data) {
                    return Completion { status: e.into(), orphan: Some(*handle) };
                }
            }
            match mem.write_u64(handle_out.addr(), handle.0) {
                Ok(()) => done(*status),
                Err(e) => Completion { status: e.into(), orphan: Some(*handle) },
            }
        }
    }
}

#[cfg(test)]
mod tests;

pub mod platform;

pub mod window;

pub mod wow64;
