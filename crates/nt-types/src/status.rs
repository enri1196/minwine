//! `NTSTATUS` values.
//!
//! Only codes the project actually returns are listed. Values are checked
//! against `ntstatus.h`; add new ones with their exact Windows value.

/// An NT status code.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
#[repr(transparent)]
pub struct NtStatus(pub u32);

impl NtStatus {
    pub const SUCCESS: Self = Self(0x0000_0000);
    pub const PENDING: Self = Self(0x0000_0103);
    /// `NtQueryDirectoryObject` returned some entries and more remain (a
    /// success status, D984).
    pub const MORE_ENTRIES: Self = Self(0x0000_0105);
    /// `NtAdjustPrivilegesToken` found a privilege the token does not hold
    /// (a success status, D798).
    pub const NOT_ALL_ASSIGNED: Self = Self(0x0000_0106);
    pub const SOME_NOT_MAPPED: Self = Self(0x0000_0107);
    /// A notify-change request ended because its handle closed (D297).
    pub const NOTIFY_CLEANUP: Self = Self(0x0000_010B);
    /// A notify-change request's changes did not fit: enumerate the
    /// directory (D297).
    pub const NOTIFY_ENUM_DIR: Self = Self(0x0000_010C);
    /// `NtIsProcessInJob`'s two answers (success statuses, D907).
    pub const PROCESS_NOT_IN_JOB: Self = Self(0x0000_0123);
    pub const PROCESS_IN_JOB: Self = Self(0x0000_0124);
    pub const OBJECT_NAME_EXISTS: Self = Self(0x4000_0000);
    /// An image view not at the image's preferred base: the caller applies
    /// the fixups (D445).
    pub const IMAGE_NOT_AT_BASE: Self = Self(0x4000_0003);
    pub const IMAGE_MACHINE_TYPE_MISMATCH: Self = Self(0x4000_000E);
    /// `NtLockVirtualMemory` of a range with pages already locked (a success
    /// status, D1111).
    pub const WAS_LOCKED: Self = Self(0x4000_0019);
    /// An image view mapped with `MEM_DIFFERENT_IMAGE_BASE_OK` away from
    /// the image's preferred base (native runs 50464881772 and 50465955894,
    /// D981).
    pub const IMAGE_AT_DIFFERENT_BASE: Self = Self(0x4000_0036);
    pub const DATATYPE_MISALIGNMENT: Self = Self(0x8000_0002);
    pub const BUFFER_OVERFLOW: Self = Self(0x8000_0005);
    pub const NO_MORE_FILES: Self = Self(0x8000_0006);
    /// Only part of a copy between processes' memory could be done
    /// (`NtReadVirtualMemory`, native run 50495258775).
    pub const PARTIAL_COPY: Self = Self(0x8000_000D);
    pub const NO_MORE_ENTRIES: Self = Self(0x8000_001A);
    pub const UNSUCCESSFUL: Self = Self(0xC000_0001);
    pub const NOT_IMPLEMENTED: Self = Self(0xC000_0002);
    pub const INVALID_INFO_CLASS: Self = Self(0xC000_0003);
    pub const INFO_LENGTH_MISMATCH: Self = Self(0xC000_0004);
    pub const ACCESS_VIOLATION: Self = Self(0xC000_0005);
    pub const INVALID_HANDLE: Self = Self(0xC000_0008);
    pub const INVALID_PARAMETER: Self = Self(0xC000_000D);
    pub const NO_SUCH_FILE: Self = Self(0xC000_000F);
    pub const INVALID_DEVICE_REQUEST: Self = Self(0xC000_0010);
    pub const END_OF_FILE: Self = Self(0xC000_0011);
    pub const NO_MEMORY: Self = Self(0xC000_0017);
    pub const CONFLICTING_ADDRESSES: Self = Self(0xC000_0018);
    pub const NOT_MAPPED_VIEW: Self = Self(0xC000_0019);
    pub const UNABLE_TO_FREE_VM: Self = Self(0xC000_001A);
    pub const UNABLE_TO_DELETE_SECTION: Self = Self(0xC000_001B);
    /// A system call number past the service table (a raw `syscall`, D953).
    pub const INVALID_SYSTEM_SERVICE: Self = Self(0xC000_001C);
    pub const ILLEGAL_INSTRUCTION: Self = Self(0xC000_001D);
    pub const ACCESS_DENIED: Self = Self(0xC000_0022);
    pub const BUFFER_TOO_SMALL: Self = Self(0xC000_0023);
    pub const OBJECT_TYPE_MISMATCH: Self = Self(0xC000_0024);
    /// `NtUnlockVirtualMemory` of a page that is not locked (D1111).
    pub const NOT_LOCKED: Self = Self(0xC000_002A);
    pub const NOT_COMMITTED: Self = Self(0xC000_002D);
    pub const INVALID_PARAMETER_MIX: Self = Self(0xC000_0030);
    pub const OBJECT_NAME_INVALID: Self = Self(0xC000_0033);
    pub const OBJECT_NAME_NOT_FOUND: Self = Self(0xC000_0034);
    pub const OBJECT_NAME_COLLISION: Self = Self(0xC000_0035);
    pub const OBJECT_PATH_INVALID: Self = Self(0xC000_0039);
    pub const OBJECT_PATH_NOT_FOUND: Self = Self(0xC000_003A);
    pub const OBJECT_PATH_SYNTAX_BAD: Self = Self(0xC000_003B);
    pub const SHARING_VIOLATION: Self = Self(0xC000_0043);
    pub const INVALID_PAGE_PROTECTION: Self = Self(0xC000_0045);
    pub const FILE_LOCK_CONFLICT: Self = Self(0xC000_0054);
    pub const LOCK_NOT_GRANTED: Self = Self(0xC000_0055);
    pub const DELETE_PENDING: Self = Self(0xC000_0056);
    pub const REVISION_MISMATCH: Self = Self(0xC000_0059);
    pub const PRIVILEGE_NOT_HELD: Self = Self(0xC000_0061);
    pub const PROCEDURE_NOT_FOUND: Self = Self(0xC000_007A);
    pub const INVALID_IMAGE_FORMAT: Self = Self(0xC000_007B);
    /// A file that is not an image at all (no PE signature at `e_lfanew`);
    /// `CreateProcess` reports 216 for it (D281).
    pub const INVALID_IMAGE_NOT_MZ: Self = Self(0xC000_012F);
    pub const RANGE_NOT_LOCKED: Self = Self(0xC000_007E);
    pub const DISK_FULL: Self = Self(0xC000_007F);
    pub const INTEGER_DIVIDE_BY_ZERO: Self = Self(0xC000_0094);
    pub const INSUFFICIENT_RESOURCES: Self = Self(0xC000_009A);
    pub const FREE_VM_NOT_AT_BASE: Self = Self(0xC000_009F);
    pub const MEMORY_NOT_ALLOCATED: Self = Self(0xC000_00A0);
    /// More pages locked than the minimum working set allows (D1111).
    pub const WORKING_SET_QUOTA: Self = Self(0xC000_00A1);
    /// The open of a file in a prefix whose share catalog cannot be used (D294).
    pub const DEVICE_NOT_READY: Self = Self(0xC000_00A3);
    pub const FILE_IS_A_DIRECTORY: Self = Self(0xC000_00BA);
    pub const NOT_SUPPORTED: Self = Self(0xC000_00BB);
    pub const NOT_SAME_DEVICE: Self = Self(0xC000_00D4);
    pub const INVALID_COMPUTER_NAME: Self = Self(0xC000_0122);
    /// A character without a form in the code page (D1277).
    pub const UNMAPPABLE_CHARACTER: Self = Self(0xC000_0162);
    pub const IMAGE_CHECKSUM_MISMATCH: Self = Self(0xC000_0221);
    pub const FILE_SYSTEM_LIMITATION: Self = Self(0xC000_0427);
    pub const INTERNAL_ERROR: Self = Self(0xC000_00E5);
    pub const INVALID_LOCK_RANGE: Self = Self(0xC000_01A1);
    /// The audio bridge (M9 Task 31, D475): no such active endpoint.
    pub const NO_SUCH_DEVICE: Self = Self(0xC000_000E);
    /// The audio bridge (D475): the audio part could not start.
    pub const DEVICE_NOT_CONNECTED: Self = Self(0xC000_009D);
    /// The audio bridge (D475): Reset of a running stream.
    pub const INVALID_DEVICE_STATE: Self = Self(0xC000_0184);
    /// The audio bridge (D475): a stream capacity out of its range.
    pub const INVALID_BUFFER_SIZE: Self = Self(0xC000_0206);
    /// The audio bridge (D475): the stream's fixed endpoint went.
    pub const DEVICE_REMOVED: Self = Self(0xC000_02B6);
    pub const INVALID_PARAMETER_1: Self = Self(0xC000_00EF);
    pub const INVALID_PARAMETER_2: Self = Self(0xC000_00F0);
    pub const INVALID_PARAMETER_3: Self = Self(0xC000_00F1);
    pub const STACK_OVERFLOW: Self = Self(0xC000_00FD);
    pub const VARIABLE_NOT_FOUND: Self = Self(0xC000_0100);
    pub const DIRECTORY_NOT_EMPTY: Self = Self(0xC000_0101);
    pub const NOT_A_DIRECTORY: Self = Self(0xC000_0103);
    pub const NAME_TOO_LONG: Self = Self(0xC000_0106);
    pub const CANNOT_DELETE: Self = Self(0xC000_0121);
    pub const DLL_NOT_FOUND: Self = Self(0xC000_0135);
    pub const ORDINAL_NOT_FOUND: Self = Self(0xC000_0138);
    pub const ENTRYPOINT_NOT_FOUND: Self = Self(0xC000_0139);
    pub const INVALID_ADDRESS: Self = Self(0xC000_0141);
    pub const FILE_INVALID: Self = Self(0xC000_0098);
    pub const DLL_INIT_FAILED: Self = Self(0xC000_0142);
    /// Fail-fast termination, including RaiseFailFastException without a record.
    pub const FAIL_FAST_EXCEPTION: Self = Self(0xC000_0602);
    pub const PIPE_BROKEN: Self = Self(0xC000_014B);
    // M9 Task 15: anonymous pipes (D282).
    /// A write whose reader has closed (`ERROR_NO_DATA`, observed).
    pub const PIPE_CLOSING: Self = Self(0xC000_00B1);
    /// A nonblocking read with nothing queued (`ERROR_NO_DATA`, observed).
    pub const PIPE_EMPTY: Self = Self(0xC000_00D9);
    /// A second client open of an anonymous instance (`ERROR_PIPE_BUSY`).
    pub const PIPE_NOT_AVAILABLE: Self = Self(0xC000_00AC);
    // M9 Task 15 step 2: named pipes (D284, observed).
    /// One instance too many (`ERROR_PIPE_BUSY`).
    pub const INSTANCE_NOT_AVAILABLE: Self = Self(0xC000_00AB);
    /// Peek of a listening instance; transact on a byte pipe (`ERROR_BAD_PIPE`).
    pub const INVALID_PIPE_STATE: Self = Self(0xC000_00AD);
    /// Transact with unread data (`ERROR_PIPE_BUSY`).
    pub const PIPE_BUSY: Self = Self(0xC000_00AE);
    /// Connect or disconnect of a client end (`ERROR_INVALID_FUNCTION`).
    pub const ILLEGAL_FUNCTION: Self = Self(0xC000_00AF);
    /// After `DisconnectNamedPipe` (`ERROR_PIPE_NOT_CONNECTED`).
    pub const PIPE_DISCONNECTED: Self = Self(0xC000_00B0);
    /// Connect with a client already there (`ERROR_PIPE_CONNECTED`).
    pub const PIPE_CONNECTED: Self = Self(0xC000_00B2);
    /// I/O on a listening instance (`ERROR_PIPE_LISTENING`).
    pub const PIPE_LISTENING: Self = Self(0xC000_00B3);
    /// `ImpersonateNamedPipeClient` before anything was read from the pipe
    /// (`ERROR_CANNOT_IMPERSONATE`, D1281).
    pub const CANNOT_IMPERSONATE: Self = Self(0xC000_010D);
    /// `WaitNamedPipe` timed out (`ERROR_SEM_TIMEOUT`).
    pub const IO_TIMEOUT: Self = Self(0xC000_00B5);
    // M6: waits, synchronization objects and threads.
    pub const ABANDONED_WAIT_0: Self = Self(0x0000_0080);
    pub const USER_APC: Self = Self(0x0000_00C0);
    pub const ALERTED: Self = Self(0x0000_0101);
    pub const TIMEOUT: Self = Self(0x0000_0102);
    pub const NO_YIELD_PERFORMED: Self = Self(0x4000_0024);
    /// `NtSetTimer` with `ResumeTimer`: the timer is set, the resume is
    /// not supported (D253).
    pub const TIMER_RESUME_IGNORED: Self = Self(0x4000_0025);
    /// `NtSetTimerResolution` releasing a resolution the process did not
    /// ask for (D345).
    pub const TIMER_RESOLUTION_NOT_SET: Self = Self(0xC000_0245);
    pub const INVALID_CID: Self = Self(0xC000_000B);
    pub const MUTANT_NOT_OWNED: Self = Self(0xC000_0046);
    pub const SEMAPHORE_LIMIT_EXCEEDED: Self = Self(0xC000_0047);
    pub const SUSPEND_COUNT_EXCEEDED: Self = Self(0xC000_004A);
    pub const THREAD_IS_TERMINATING: Self = Self(0xC000_004B);
    pub const CANT_TERMINATE_SELF: Self = Self(0xC000_00DB);
    pub const INVALID_PARAMETER_4: Self = Self(0xC000_00F2);
    pub const INVALID_PARAMETER_5: Self = Self(0xC000_00F3);
    pub const MUTANT_LIMIT_EXCEEDED: Self = Self(0xC000_0191);
    pub const PROCESS_IS_TERMINATING: Self = Self(0xC000_010A);
    /// M9 Task 14 (D278): the exit code of a child ended by `SIGINT`.
    pub const CONTROL_C_EXIT: Self = Self(0xC000_013A);
    pub const RESOURCE_NOT_OWNED: Self = Self(0xC000_0264);
    pub const FILE_CLOSED: Self = Self(0xC000_0128);
    pub const TOO_MANY_THREADS: Self = Self(0xC000_0129);
    pub const NOT_FOUND: Self = Self(0xC000_0225);
    pub const DUPLICATE_OBJECTID: Self = Self(0xC000_022A);
    pub const HANDLE_NOT_CLOSABLE: Self = Self(0xC000_0235);
    /// M9 Task 17 (D302): `FSCTL_GET_REPARSE_POINT` on a file that is not
    /// one (`ERROR_NOT_A_REPARSE_POINT`, 4390).
    pub const NOT_A_REPARSE_POINT: Self = Self(0xC000_0275);
    /// M11 (D833): a reserved reparse tag (`ERROR_REPARSE_TAG_INVALID`, 4393).
    pub const IO_REPARSE_TAG_INVALID: Self = Self(0xC000_0276);
    /// M11 (D833): a reparse buffer whose lengths or names are wrong; an
    /// empty symlink target (`ERROR_INVALID_REPARSE_DATA`, 4392).
    pub const IO_REPARSE_DATA_INVALID: Self = Self(0xC000_0278);
    /// M11 (D1304): the reparse point is of another tag
    /// (`ERROR_REPARSE_TAG_MISMATCH`, 4394).
    pub const IO_REPARSE_TAG_MISMATCH: Self = Self(0xC000_0277);
    /// M11 (D1304): a volume label too long for the file system.
    pub const INVALID_VOLUME_LABEL: Self = Self(0xC000_0086);
    /// M11 (D1120): a name opened with `OBJ_DONT_REPARSE` leads through a
    /// reparse point (`ERROR_REPARSE_POINT_ENCOUNTERED`, 4395).
    pub const REPARSE_POINT_ENCOUNTERED: Self = Self(0xC000_050B);
    // M7: exceptions.
    pub const GUARD_PAGE_VIOLATION: Self = Self(0x8000_0001);
    pub const IN_PAGE_ERROR: Self = Self(0xC000_0006);
    pub const BREAKPOINT: Self = Self(0x8000_0003);
    pub const SINGLE_STEP: Self = Self(0x8000_0004);
    // D1326: debugging. The first two pairs are what a debugger continues
    // an event with.
    pub const DBG_EXCEPTION_HANDLED: Self = Self(0x0001_0001);
    pub const DBG_CONTINUE: Self = Self(0x0001_0002);
    pub const DBG_REPLY_LATER: Self = Self(0x4001_0001);
    pub const DBG_TERMINATE_THREAD: Self = Self(0x4001_0003);
    pub const DBG_TERMINATE_PROCESS: Self = Self(0x4001_0004);
    pub const DBG_EXCEPTION_NOT_HANDLED: Self = Self(0x8001_0001);
    /// 32-bit code's breakpoint and single step, as a 64-bit debugger sees
    /// them.
    pub const WX86_SINGLE_STEP: Self = Self(0x4000_001E);
    pub const WX86_BREAKPOINT: Self = Self(0x4000_001F);
    pub const PORT_ALREADY_SET: Self = Self(0xC000_0048);
    pub const DEBUGGER_INACTIVE: Self = Self(0xC000_0354);
    /// `ProcessDebugObjectHandle` of a process nobody debugs.
    pub const PORT_NOT_SET: Self = Self(0xC000_0353);
    pub const LONGJUMP: Self = Self(0x8000_0026);
    pub const UNWIND_CONSOLIDATE: Self = Self(0x8000_0029);
    pub const NONCONTINUABLE_EXCEPTION: Self = Self(0xC000_0025);
    pub const INVALID_DISPOSITION: Self = Self(0xC000_0026);
    pub const UNWIND: Self = Self(0xC000_0027);
    pub const BAD_STACK: Self = Self(0xC000_0028);
    pub const INVALID_UNWIND_TARGET: Self = Self(0xC000_0029);
    pub const ARRAY_BOUNDS_EXCEEDED: Self = Self(0xC000_008C);
    pub const FLOAT_DENORMAL_OPERAND: Self = Self(0xC000_008D);
    pub const FLOAT_DIVIDE_BY_ZERO: Self = Self(0xC000_008E);
    pub const FLOAT_INEXACT_RESULT: Self = Self(0xC000_008F);
    pub const FLOAT_INVALID_OPERATION: Self = Self(0xC000_0090);
    pub const FLOAT_OVERFLOW: Self = Self(0xC000_0091);
    pub const FLOAT_STACK_CHECK: Self = Self(0xC000_0092);
    pub const FLOAT_UNDERFLOW: Self = Self(0xC000_0093);
    pub const INTEGER_OVERFLOW: Self = Self(0xC000_0095);
    pub const PRIVILEGED_INSTRUCTION: Self = Self(0xC000_0096);
    pub const BAD_FUNCTION_TABLE: Self = Self(0xC000_00FF);
    pub const UNHANDLED_EXCEPTION: Self = Self(0xC000_0144);
    pub const STACK_BUFFER_OVERRUN: Self = Self(0xC000_0409);
    /// A delay-loaded DLL or one of its imports could not be bound
    /// (`LdrResolveDelayLoadsFromDll`, D667 item 4).
    pub const DELAY_LOAD_FAILED: Self = Self(0xC000_0412);
    pub const ASSERTION_FAILURE: Self = Self(0xC000_0420);
    // M8b: file sections and views (D170).
    pub const INVALID_VIEW_SIZE: Self = Self(0xC000_001F);
    pub const INVALID_FILE_FOR_SECTION: Self = Self(0xC000_0020);
    /// `SectionImageInformation` of a section that is not an image (D445).
    pub const SECTION_NOT_IMAGE: Self = Self(0xC000_0049);
    pub const SECTION_TOO_BIG: Self = Self(0xC000_0040);
    pub const SECTION_PROTECTION: Self = Self(0xC000_004E);
    pub const NOT_MAPPED_DATA: Self = Self(0xC000_0088);
    pub const MAPPED_FILE_SIZE_ZERO: Self = Self(0xC000_011E);
    pub const TOO_MANY_OPENED_FILES: Self = Self(0xC000_011F);
    /// A cancelled I/O request (D255).
    pub const CANCELLED: Self = Self(0xC000_0120);
    pub const IO_DEVICE_ERROR: Self = Self(0xC000_0185);
    pub const MAPPED_ALIGNMENT: Self = Self(0xC000_0220);
    pub const USER_MAPPED_FILE: Self = Self(0xC000_0243);
    pub const INVALID_PARAMETER_6: Self = Self(0xC000_00F4);
    pub const INVALID_PARAMETER_7: Self = Self(0xC000_00F5);
    pub const INVALID_PARAMETER_8: Self = Self(0xC000_00F6);
    pub const INVALID_PARAMETER_9: Self = Self(0xC000_00F7);
    // The registry (M9 Task 19, D305 to D308).
    pub const REGISTRY_CORRUPT: Self = Self(0xC000_014C);
    pub const REGISTRY_IO_FAILED: Self = Self(0xC000_014D);
    pub const NOT_REGISTRY_FILE: Self = Self(0xC000_015C);
    pub const KEY_DELETED: Self = Self(0xC000_017C);
    pub const KEY_HAS_CHILDREN: Self = Self(0xC000_0180);
    pub const CHILD_MUST_BE_VOLATILE: Self = Self(0xC000_0181);
    pub const INVALID_TRANSACTION: Self = Self(0xC019_0002);
    pub const INVALID_ACL: Self = Self(0xC000_0077);
    pub const INVALID_SID: Self = Self(0xC000_0078);
    pub const INVALID_SECURITY_DESCR: Self = Self(0xC000_0079);
    /// An owner the caller may not assign (D844).
    pub const INVALID_OWNER: Self = Self(0xC000_005A);
    // Thread tokens and access checks (D909).
    pub const NO_TOKEN: Self = Self(0xC000_007C);
    pub const NO_IMPERSONATION_TOKEN: Self = Self(0xC000_005C);
    pub const BAD_IMPERSONATION_LEVEL: Self = Self(0xC000_00A5);
    pub const CANT_OPEN_ANONYMOUS: Self = Self(0xC000_00A6);
    pub const BAD_TOKEN_TYPE: Self = Self(0xC000_00A8);
    pub const GENERIC_NOT_MAPPED: Self = Self(0xC000_00E6);
    // Security descriptors and privileges in ntdll (D1273).
    pub const INVALID_PRIMARY_GROUP: Self = Self(0xC000_005B);
    pub const NO_SUCH_PRIVILEGE: Self = Self(0xC000_0060);
    pub const BAD_DESCRIPTOR_FORMAT: Self = Self(0xC000_00E7);
    pub const INVALID_USER_BUFFER: Self = Self(0xC000_00E8);
    // Tokens and object names (D1300).
    pub const CANT_DISABLE_MANDATORY: Self = Self(0xC000_005D);
    pub const NO_SUCH_LOGON_SESSION: Self = Self(0xC000_005F);
    pub const INVALID_LABEL: Self = Self(0xC000_0446);
    pub const NOT_SAME_OBJECT: Self = Self(0xC000_01AC);
    pub const CANT_ENABLE_DENY_ONLY: Self = Self(0xC000_02B3);
    // UUIDs, sections that grow, extended attributes (D1301).
    pub const RETRY: Self = Self(0xC000_022D);
    pub const SECTION_NOT_EXTENDED: Self = Self(0xC000_0087);
    pub const INVALID_EA_NAME: Self = Self(0x8000_0013);
    pub const EA_LIST_INCONSISTENT: Self = Self(0x8000_0014);
    pub const NO_MORE_EAS: Self = Self(0x8000_0012);
    pub const EAS_NOT_SUPPORTED: Self = Self(0xC000_004F);
    pub const EA_TOO_LARGE: Self = Self(0xC000_0050);
    pub const NONEXISTENT_EA_ENTRY: Self = Self(0xC000_0051);
    pub const NO_EAS_ON_FILE: Self = Self(0xC000_0052);

    /// `NT_SUCCESS(status)`: success and informational codes.
    pub const fn is_success(self) -> bool {
        (self.0 as i32) >= 0
    }

    /// `NT_ERROR(status)`: the error severity (the top two bits set).
    /// Warnings and informational codes are not errors.
    pub const fn is_error(self) -> bool {
        self.0 >> 30 == 3
    }

    /// The value as the guest receives it in `EAX`/`RAX`.
    pub const fn to_raw(self) -> u32 {
        self.0
    }

    const fn name(self) -> Option<&'static str> {
        Some(match self.0 {
            0x0000_0000 => "STATUS_SUCCESS",
            0x0000_0103 => "STATUS_PENDING",
            0x0000_0105 => "STATUS_MORE_ENTRIES",
            0x0000_0106 => "STATUS_NOT_ALL_ASSIGNED",
            0x0000_0107 => "STATUS_SOME_NOT_MAPPED",
            0x0000_010B => "STATUS_NOTIFY_CLEANUP",
            0x0000_010C => "STATUS_NOTIFY_ENUM_DIR",
            0x4000_0000 => "STATUS_OBJECT_NAME_EXISTS",
            0x4000_0003 => "STATUS_IMAGE_NOT_AT_BASE",
            0x4000_000E => "STATUS_IMAGE_MACHINE_TYPE_MISMATCH",
            0x4000_0019 => "STATUS_WAS_LOCKED",
            0x4000_0036 => "STATUS_IMAGE_AT_DIFFERENT_BASE",
            0x8000_0002 => "STATUS_DATATYPE_MISALIGNMENT",
            0x8000_0005 => "STATUS_BUFFER_OVERFLOW",
            0x8000_0006 => "STATUS_NO_MORE_FILES",
            0x8000_001A => "STATUS_NO_MORE_ENTRIES",
            0xC000_0001 => "STATUS_UNSUCCESSFUL",
            0xC000_0002 => "STATUS_NOT_IMPLEMENTED",
            0xC000_0003 => "STATUS_INVALID_INFO_CLASS",
            0xC000_0004 => "STATUS_INFO_LENGTH_MISMATCH",
            0xC000_0005 => "STATUS_ACCESS_VIOLATION",
            0xC000_0008 => "STATUS_INVALID_HANDLE",
            0xC000_000D => "STATUS_INVALID_PARAMETER",
            0xC000_000F => "STATUS_NO_SUCH_FILE",
            0xC000_0010 => "STATUS_INVALID_DEVICE_REQUEST",
            0xC000_0011 => "STATUS_END_OF_FILE",
            0xC000_0017 => "STATUS_NO_MEMORY",
            0xC000_0018 => "STATUS_CONFLICTING_ADDRESSES",
            0xC000_0019 => "STATUS_NOT_MAPPED_VIEW",
            0xC000_001A => "STATUS_UNABLE_TO_FREE_VM",
            0xC000_001B => "STATUS_UNABLE_TO_DELETE_SECTION",
            0xC000_001C => "STATUS_INVALID_SYSTEM_SERVICE",
            0xC000_001D => "STATUS_ILLEGAL_INSTRUCTION",
            0xC000_0022 => "STATUS_ACCESS_DENIED",
            0xC000_0023 => "STATUS_BUFFER_TOO_SMALL",
            0xC000_0024 => "STATUS_OBJECT_TYPE_MISMATCH",
            0xC000_002A => "STATUS_NOT_LOCKED",
            0xC000_002D => "STATUS_NOT_COMMITTED",
            0xC000_0030 => "STATUS_INVALID_PARAMETER_MIX",
            0xC000_0033 => "STATUS_OBJECT_NAME_INVALID",
            0xC000_0034 => "STATUS_OBJECT_NAME_NOT_FOUND",
            0xC000_0035 => "STATUS_OBJECT_NAME_COLLISION",
            0xC000_0039 => "STATUS_OBJECT_PATH_INVALID",
            0xC000_003A => "STATUS_OBJECT_PATH_NOT_FOUND",
            0xC000_003B => "STATUS_OBJECT_PATH_SYNTAX_BAD",
            0xC000_0043 => "STATUS_SHARING_VIOLATION",
            0xC000_0045 => "STATUS_INVALID_PAGE_PROTECTION",
            0xC000_0054 => "STATUS_FILE_LOCK_CONFLICT",
            0xC000_0055 => "STATUS_LOCK_NOT_GRANTED",
            0xC000_0056 => "STATUS_DELETE_PENDING",
            0xC000_0059 => "STATUS_REVISION_MISMATCH",
            0xC000_005A => "STATUS_INVALID_OWNER",
            0xC000_005C => "STATUS_NO_IMPERSONATION_TOKEN",
            0xC000_007C => "STATUS_NO_TOKEN",
            0xC000_00A5 => "STATUS_BAD_IMPERSONATION_LEVEL",
            0xC000_00A6 => "STATUS_CANT_OPEN_ANONYMOUS",
            0xC000_00A8 => "STATUS_BAD_TOKEN_TYPE",
            0xC000_00E6 => "STATUS_GENERIC_NOT_MAPPED",
            0xC000_0122 => "STATUS_INVALID_COMPUTER_NAME",
            0xC000_0162 => "STATUS_UNMAPPABLE_CHARACTER",
            0xC000_0221 => "STATUS_IMAGE_CHECKSUM_MISMATCH",
            0xC000_0427 => "STATUS_FILE_SYSTEM_LIMITATION",
            0xC000_0061 => "STATUS_PRIVILEGE_NOT_HELD",
            0xC000_007A => "STATUS_PROCEDURE_NOT_FOUND",
            0xC000_007B => "STATUS_INVALID_IMAGE_FORMAT",
            0xC000_012F => "STATUS_INVALID_IMAGE_NOT_MZ",
            0xC000_007E => "STATUS_RANGE_NOT_LOCKED",
            0xC000_007F => "STATUS_DISK_FULL",
            0xC000_0094 => "STATUS_INTEGER_DIVIDE_BY_ZERO",
            0xC000_009A => "STATUS_INSUFFICIENT_RESOURCES",
            0xC000_009F => "STATUS_FREE_VM_NOT_AT_BASE",
            0xC000_00A0 => "STATUS_MEMORY_NOT_ALLOCATED",
            0xC000_00A1 => "STATUS_WORKING_SET_QUOTA",
            0xC000_00A3 => "STATUS_DEVICE_NOT_READY",
            0xC000_00BA => "STATUS_FILE_IS_A_DIRECTORY",
            0xC000_00BB => "STATUS_NOT_SUPPORTED",
            0xC000_00D4 => "STATUS_NOT_SAME_DEVICE",
            0xC000_00E5 => "STATUS_INTERNAL_ERROR",
            0xC000_0602 => "STATUS_FAIL_FAST_EXCEPTION",
            0xC000_01A1 => "STATUS_INVALID_LOCK_RANGE",
            0xC000_000E => "STATUS_NO_SUCH_DEVICE",
            0xC000_009D => "STATUS_DEVICE_NOT_CONNECTED",
            0xC000_0184 => "STATUS_INVALID_DEVICE_STATE",
            0xC000_0206 => "STATUS_INVALID_BUFFER_SIZE",
            0xC000_02B6 => "STATUS_DEVICE_REMOVED",
            0xC000_00EF => "STATUS_INVALID_PARAMETER_1",
            0xC000_00F0 => "STATUS_INVALID_PARAMETER_2",
            0xC000_00F1 => "STATUS_INVALID_PARAMETER_3",
            0xC000_00FD => "STATUS_STACK_OVERFLOW",
            0xC000_0100 => "STATUS_VARIABLE_NOT_FOUND",
            0xC000_0101 => "STATUS_DIRECTORY_NOT_EMPTY",
            0xC000_0103 => "STATUS_NOT_A_DIRECTORY",
            0xC000_0106 => "STATUS_NAME_TOO_LONG",
            0xC000_0121 => "STATUS_CANNOT_DELETE",
            0xC000_0135 => "STATUS_DLL_NOT_FOUND",
            0xC000_0138 => "STATUS_ORDINAL_NOT_FOUND",
            0xC000_0139 => "STATUS_ENTRYPOINT_NOT_FOUND",
            0xC000_0141 => "STATUS_INVALID_ADDRESS",
            0xC000_0098 => "STATUS_FILE_INVALID",
            0xC000_0142 => "STATUS_DLL_INIT_FAILED",
            0xC000_014B => "STATUS_PIPE_BROKEN",
            0xC000_00B1 => "STATUS_PIPE_CLOSING",
            0xC000_00D9 => "STATUS_PIPE_EMPTY",
            0xC000_00AC => "STATUS_PIPE_NOT_AVAILABLE",
            0xC000_00AB => "STATUS_INSTANCE_NOT_AVAILABLE",
            0xC000_00AD => "STATUS_INVALID_PIPE_STATE",
            0xC000_00AE => "STATUS_PIPE_BUSY",
            0xC000_00AF => "STATUS_ILLEGAL_FUNCTION",
            0xC000_00B0 => "STATUS_PIPE_DISCONNECTED",
            0xC000_00B2 => "STATUS_PIPE_CONNECTED",
            0xC000_00B3 => "STATUS_PIPE_LISTENING",
            0xC000_00B5 => "STATUS_IO_TIMEOUT",
            0x0000_0080 => "STATUS_ABANDONED_WAIT_0",
            0x0000_00C0 => "STATUS_USER_APC",
            0x0000_0101 => "STATUS_ALERTED",
            0x0000_0102 => "STATUS_TIMEOUT",
            0x4000_0024 => "STATUS_NO_YIELD_PERFORMED",
            0x4000_0025 => "STATUS_TIMER_RESUME_IGNORED",
            0xC000_0245 => "STATUS_TIMER_RESOLUTION_NOT_SET",
            0xC000_000B => "STATUS_INVALID_CID",
            0xC000_0046 => "STATUS_MUTANT_NOT_OWNED",
            0xC000_0047 => "STATUS_SEMAPHORE_LIMIT_EXCEEDED",
            0xC000_004A => "STATUS_SUSPEND_COUNT_EXCEEDED",
            0xC000_004B => "STATUS_THREAD_IS_TERMINATING",
            0xC000_00DB => "STATUS_CANT_TERMINATE_SELF",
            0xC000_00F2 => "STATUS_INVALID_PARAMETER_4",
            0xC000_00F3 => "STATUS_INVALID_PARAMETER_5",
            0xC000_0191 => "STATUS_MUTANT_LIMIT_EXCEEDED",
            0xC000_0120 => "STATUS_CANCELLED",
            0xC000_010A => "STATUS_PROCESS_IS_TERMINATING",
            0xC000_010D => "STATUS_CANNOT_IMPERSONATE",
            0xC000_013A => "STATUS_CONTROL_C_EXIT",
            0xC000_0264 => "STATUS_RESOURCE_NOT_OWNED",
            0xC000_0128 => "STATUS_FILE_CLOSED",
            0xC000_0129 => "STATUS_TOO_MANY_THREADS",
            0xC000_0225 => "STATUS_NOT_FOUND",
            0xC000_022A => "STATUS_DUPLICATE_OBJECTID",
            0xC000_0235 => "STATUS_HANDLE_NOT_CLOSABLE",
            0xC000_0275 => "STATUS_NOT_A_REPARSE_POINT",
            0x8000_0001 => "STATUS_GUARD_PAGE_VIOLATION",
            0xC000_0006 => "STATUS_IN_PAGE_ERROR",
            0x8000_0003 => "STATUS_BREAKPOINT",
            0x8000_0004 => "STATUS_SINGLE_STEP",
            0x0001_0001 => "DBG_EXCEPTION_HANDLED",
            0x0001_0002 => "DBG_CONTINUE",
            0x4001_0001 => "DBG_REPLY_LATER",
            0x8001_0001 => "DBG_EXCEPTION_NOT_HANDLED",
            0x4000_001E => "STATUS_WX86_SINGLE_STEP",
            0x4000_001F => "STATUS_WX86_BREAKPOINT",
            0xC000_0048 => "STATUS_PORT_ALREADY_SET",
            0xC000_0353 => "STATUS_PORT_NOT_SET",
            0xC000_0354 => "STATUS_DEBUGGER_INACTIVE",
            0x8000_0026 => "STATUS_LONGJUMP",
            0x8000_0029 => "STATUS_UNWIND_CONSOLIDATE",
            0xC000_0025 => "STATUS_NONCONTINUABLE_EXCEPTION",
            0xC000_0026 => "STATUS_INVALID_DISPOSITION",
            0xC000_0027 => "STATUS_UNWIND",
            0xC000_0028 => "STATUS_BAD_STACK",
            0xC000_0029 => "STATUS_INVALID_UNWIND_TARGET",
            0xC000_008C => "STATUS_ARRAY_BOUNDS_EXCEEDED",
            0xC000_008D => "STATUS_FLOAT_DENORMAL_OPERAND",
            0xC000_008E => "STATUS_FLOAT_DIVIDE_BY_ZERO",
            0xC000_008F => "STATUS_FLOAT_INEXACT_RESULT",
            0xC000_0090 => "STATUS_FLOAT_INVALID_OPERATION",
            0xC000_0091 => "STATUS_FLOAT_OVERFLOW",
            0xC000_0092 => "STATUS_FLOAT_STACK_CHECK",
            0xC000_0093 => "STATUS_FLOAT_UNDERFLOW",
            0xC000_0095 => "STATUS_INTEGER_OVERFLOW",
            0xC000_0096 => "STATUS_PRIVILEGED_INSTRUCTION",
            0xC000_00FF => "STATUS_BAD_FUNCTION_TABLE",
            0xC000_0144 => "STATUS_UNHANDLED_EXCEPTION",
            0xC000_0409 => "STATUS_STACK_BUFFER_OVERRUN",
            0xC000_0412 => "STATUS_DELAY_LOAD_FAILED",
            0xC000_0420 => "STATUS_ASSERTION_FAILURE",
            0xC000_001F => "STATUS_INVALID_VIEW_SIZE",
            0xC000_0020 => "STATUS_INVALID_FILE_FOR_SECTION",
            0xC000_0049 => "STATUS_SECTION_NOT_IMAGE",
            0xC000_0040 => "STATUS_SECTION_TOO_BIG",
            0xC000_004E => "STATUS_SECTION_PROTECTION",
            0xC000_0088 => "STATUS_NOT_MAPPED_DATA",
            0xC000_011E => "STATUS_MAPPED_FILE_SIZE_ZERO",
            0xC000_011F => "STATUS_TOO_MANY_OPENED_FILES",
            0xC000_0185 => "STATUS_IO_DEVICE_ERROR",
            0xC000_0220 => "STATUS_MAPPED_ALIGNMENT",
            0xC000_0243 => "STATUS_USER_MAPPED_FILE",
            0xC000_00F4 => "STATUS_INVALID_PARAMETER_6",
            0xC000_00F6 => "STATUS_INVALID_PARAMETER_8",
            0xC000_00F7 => "STATUS_INVALID_PARAMETER_9",
            0xC000_014C => "STATUS_REGISTRY_CORRUPT",
            0xC000_014D => "STATUS_REGISTRY_IO_FAILED",
            0xC000_015C => "STATUS_NOT_REGISTRY_FILE",
            0xC000_017C => "STATUS_KEY_DELETED",
            0xC000_0180 => "STATUS_KEY_HAS_CHILDREN",
            0xC000_0181 => "STATUS_CHILD_MUST_BE_VOLATILE",
            0xC019_0002 => "STATUS_INVALID_TRANSACTION",
            0xC000_0077 => "STATUS_INVALID_ACL",
            0xC000_0078 => "STATUS_INVALID_SID",
            0xC000_0079 => "STATUS_INVALID_SECURITY_DESCR",
            0xC000_005B => "STATUS_INVALID_PRIMARY_GROUP",
            0xC000_0060 => "STATUS_NO_SUCH_PRIVILEGE",
            0xC000_00E7 => "STATUS_BAD_DESCRIPTOR_FORMAT",
            0xC000_00E8 => "STATUS_INVALID_USER_BUFFER",
            0xC000_005D => "STATUS_CANT_DISABLE_MANDATORY",
            0xC000_005F => "STATUS_NO_SUCH_LOGON_SESSION",
            0xC000_0446 => "STATUS_INVALID_LABEL",
            0xC000_02B3 => "STATUS_CANT_ENABLE_DENY_ONLY",
            0xC000_022D => "STATUS_RETRY",
            0xC000_0087 => "STATUS_SECTION_NOT_EXTENDED",
            0x8000_0013 => "STATUS_INVALID_EA_NAME",
            0x8000_0014 => "STATUS_EA_LIST_INCONSISTENT",
            0x8000_0012 => "STATUS_NO_MORE_EAS",
            0xC000_004F => "STATUS_EAS_NOT_SUPPORTED",
            0xC000_0050 => "STATUS_EA_TOO_LARGE",
            0xC000_0051 => "STATUS_NONEXISTENT_EA_ENTRY",
            0xC000_0052 => "STATUS_NO_EAS_ON_FILE",
            _ => return None,
        })
    }
}

impl core::fmt::Debug for NtStatus {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self.name() {
            Some(n) => write!(f, "{n} ({:#010x})", self.0),
            None => write!(f, "NTSTATUS({:#010x})", self.0),
        }
    }
}

impl core::fmt::Display for NtStatus {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        core::fmt::Debug::fmt(self, f)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn success_classification() {
        assert!(NtStatus::SUCCESS.is_success());
        assert!(NtStatus::PENDING.is_success());
        assert!(!NtStatus::ACCESS_VIOLATION.is_success());
        assert!(!NtStatus::NOT_IMPLEMENTED.is_success());
        // NT_ERROR: only the error severity; a warning is not an error.
        assert!(NtStatus::END_OF_FILE.is_error());
        assert!(!NtStatus::SUCCESS.is_error() && !NtStatus::PENDING.is_error());
        assert!(!NtStatus(0x8000_0005).is_error(), "STATUS_BUFFER_OVERFLOW is a warning");
    }

    /// A full share catalog fails the open with this status (D294).
    #[test]
    fn insufficient_resources_is_the_windows_value() {
        assert_eq!(NtStatus::INSUFFICIENT_RESOURCES.to_raw(), 0xC000_009A);
        assert_eq!(NtStatus::INSUFFICIENT_RESOURCES.name(), Some("STATUS_INSUFFICIENT_RESOURCES"));
        assert!(NtStatus::INSUFFICIENT_RESOURCES.is_error());
    }

    /// A prefix whose share catalog cannot be used fails the open with this
    /// status (D294 point 4).
    #[test]
    fn notify_statuses_are_the_windows_values_and_succeed() {
        assert_eq!(NtStatus::NOTIFY_CLEANUP.0, 0x0000_010B);
        assert_eq!(NtStatus::NOTIFY_ENUM_DIR.0, 0x0000_010C);
        assert!(NtStatus::NOTIFY_ENUM_DIR.is_success() && !NtStatus::NOTIFY_ENUM_DIR.is_error());
        assert!(NtStatus::NOTIFY_CLEANUP.is_success());
    }

    #[test]
    fn device_not_ready_is_the_windows_value() {
        assert_eq!(NtStatus::DEVICE_NOT_READY.to_raw(), 0xC000_00A3);
        assert_eq!(NtStatus::DEVICE_NOT_READY.name(), Some("STATUS_DEVICE_NOT_READY"));
        assert!(NtStatus::DEVICE_NOT_READY.is_error());
    }
}
