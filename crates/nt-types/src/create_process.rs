//! The request block of the private `MinwineCreateProcess(Request)` call
//! (D278, `docs/abi.md` "M9 CreateProcess") and its values: one definition
//! that kernelbase writes, nt-abi copies in and the runtime writes the
//! outputs into (D701). It replaced `layout::create_process`, whose offsets
//! the struct's asserts repeat.

crate::abi_struct! {
    #[layout(size = 168, no_padding, plain)]
    /// The request (D701). 8-byte aligned, little-endian; the strings are
    /// counted UTF-16 units (no terminator needed; the environment block's
    /// count includes its double NUL). The outputs are written back into
    /// the block on success. 168 bytes since D1110 (144 before: no parent
    /// process and no job list).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct CreateProcessRequest {
        /// The resolved image: a full DOS path.
        pub image: u64 = 0,
        pub image_len: u32 = 8,
        pub creation_flags: u32 = 12,
        pub command_line: u64 = 16,
        pub command_line_len: u32 = 24,
        /// `STARTUPINFO.dwFlags`.
        pub startup_flags: u32 = 28,
        pub environment: u64 = 32,
        pub environment_len: u32 = 40,
        /// `FLAG_*` below.
        pub flags: u32 = 44,
        /// The child's current directory: a full DOS path.
        pub current_directory: u64 = 48,
        pub current_directory_len: u32 = 56,
        pub handle_count: u32 = 60,
        /// `PROC_THREAD_ATTRIBUTE_HANDLE_LIST`'s handles (`handle_count` of
        /// them).
        pub handle_list: u64 = 64,
        /// `STARTUPINFO.hStdInput`, `hStdOutput`, `hStdError`.
        pub std_handles: [u64; 3] = 72,
        /// Outputs: the process and thread handles and ids.
        pub process_handle: u64 = 96,
        pub thread_handle: u64 = 104,
        pub process_id: u32 = 112,
        pub thread_id: u32 = 116,
        /// `PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE`'s `HPCON` (with
        /// [`FLAG_PSEUDOCONSOLE`]; M9 Task 40 slice 6, D655 item 4).
        pub pseudoconsole: u64 = 120,
        /// `STARTUPINFO.lpReserved2` and `cbReserved2`, the C runtime's data
        /// (with [`FLAG_RUNTIME_DATA`]; M9 Task 42, D674 item 7): its
        /// address and its length in bytes (at most [`MAX_RUNTIME_DATA`]).
        pub runtime_data: u64 = 128,
        pub runtime_data_len: u32 = 136,
        /// `STARTUPINFO.wShowWindow` with [`STARTF_USESHOWWINDOW`], else 0
        /// (D1138; a reserved `u32` before).
        pub show_window: u32 = 140,
        /// `PROC_THREAD_ATTRIBUTE_PARENT_PROCESS`'s handle (with
        /// [`FLAG_PARENT_PROCESS`]; D1110).
        pub parent_process: u64 = 144,
        /// `PROC_THREAD_ATTRIBUTE_JOB_LIST`'s handles, `job_count` of them
        /// (with [`FLAG_JOB_LIST`]; D1110).
        pub job_list: u64 = 152,
        pub job_count: u32 = 160,
        /// The debug object the child reports to (with
        /// [`FLAG_DEBUG_OBJECT`]; D1326, reserved before).
        pub debug_object: u32 = 164,
    }
}

/// `bInheritHandles`.
pub const FLAG_INHERIT_HANDLES: u32 = 1;
/// `lpProcessAttributes->bInheritHandle`.
pub const FLAG_INHERIT_PROCESS_HANDLE: u32 = 2;
/// `lpThreadAttributes->bInheritHandle`.
pub const FLAG_INHERIT_THREAD_HANDLE: u32 = 4;
/// A handle list attribute is present (it may be empty).
pub const FLAG_HANDLE_LIST: u32 = 8;
/// A pseudoconsole attribute is present: the child attaches to it
/// (D655 item 4).
pub const FLAG_PSEUDOCONSOLE: u32 = 16;
/// Runtime data is present: `runtime_data` and `runtime_data_len`
/// (D674 item 7).
pub const FLAG_RUNTIME_DATA: u32 = 32;
/// A parent process attribute is present: `parent_process` (D1110).
pub const FLAG_PARENT_PROCESS: u32 = 64;
/// A job list attribute is present: `job_list` and `job_count` (D1110).
pub const FLAG_JOB_LIST: u32 = 128;
/// The child runs elevated ([`ATTRIBUTE_ELEVATED`], D1138; 64 until D1154).
pub const FLAG_ELEVATED: u32 = 256;
/// The child is debugged through `debug_object` (D1326): with
/// [`DEBUG_ONLY_THIS_PROCESS`] in `creation_flags` its own children are not.
pub const FLAG_DEBUG_OBJECT: u32 = 512;
pub const FLAGS_VALID: u32 = 1023;

/// Bounds: a path or the command line (32,767 units, Windows' limit),
/// the environment block, the handle list.
pub const MAX_STRING: u32 = 32_767;
pub const MAX_ENVIRONMENT: u32 = 4 << 20;
pub const MAX_HANDLES: u32 = 4096;
/// The runtime data's bound: `cbReserved2` is a WORD.
pub const MAX_RUNTIME_DATA: u32 = 65_535;

/// `STARTF_USESHOWWINDOW`: `wShowWindow` counts.
pub const STARTF_USESHOWWINDOW: u32 = 0x1;
/// `STARTF_USESTDHANDLES`.
pub const STARTF_USESTDHANDLES: u32 = 0x100;

/// `dwCreationFlags` (D278's table).
pub const DEBUG_PROCESS: u32 = 0x1;
pub const DEBUG_ONLY_THIS_PROCESS: u32 = 0x2;
pub const CREATE_SUSPENDED: u32 = 0x4;
pub const DETACHED_PROCESS: u32 = 0x8;
pub const CREATE_NEW_CONSOLE: u32 = 0x10;
/// The child leads a new console process group and starts with
/// `CTRL_C_EVENT` ignored (D654 item 2).
pub const CREATE_NEW_PROCESS_GROUP: u32 = 0x200;
pub const CREATE_UNICODE_ENVIRONMENT: u32 = 0x400;
pub const CREATE_PROTECTED_PROCESS: u32 = 0x4_0000;
pub const EXTENDED_STARTUPINFO_PRESENT: u32 = 0x8_0000;
pub const CREATE_SECURE_PROCESS: u32 = 0x40_0000;
pub const CREATE_NO_WINDOW: u32 = 0x800_0000;
/// Refused with `STATUS_NOT_SUPPORTED`.
pub const UNSUPPORTED: u32 = CREATE_PROTECTED_PROCESS | CREATE_SECURE_PROCESS;
/// Accepted: the supported flags and those with no effect here
/// (`CREATE_SEPARATE_WOW_VDM` 0x800,
/// `CREATE_SHARED_WOW_VDM` 0x1000, `INHERIT_PARENT_AFFINITY` 0x10000,
/// `CREATE_BREAKAWAY_FROM_JOB` 0x100_0000,
/// `CREATE_PRESERVE_CODE_AUTHZ_LEVEL` 0x200_0000,
/// `CREATE_DEFAULT_ERROR_MODE` 0x400_0000, the priority classes 0x20,
/// 0x40, 0x80, 0x100, 0x4000, 0x8000, and `PROFILE_USER`,
/// `PROFILE_KERNEL`, `PROFILE_SERVER`, `CREATE_IGNORE_SYSTEM_DEFAULT`
/// 0x1000_0000 to 0x8000_0000).
pub const ACCEPTED: u32 = DEBUG_PROCESS
    | DEBUG_ONLY_THIS_PROCESS
    | CREATE_SUSPENDED
    | DETACHED_PROCESS
    | CREATE_NEW_CONSOLE
    | 0x20
    | 0x40
    | 0x80
    | 0x100
    | CREATE_NEW_PROCESS_GROUP
    | CREATE_UNICODE_ENVIRONMENT
    | 0x800
    | 0x1000
    | 0x4000
    | 0x8000
    | 0x1_0000
    | EXTENDED_STARTUPINFO_PRESENT
    | 0x100_0000
    | 0x200_0000
    | 0x400_0000
    | CREATE_NO_WINDOW
    | 0xF000_0000;

/// `PROC_THREAD_ATTRIBUTE_HANDLE_LIST` and `..._PARENT_PROCESS`.
pub const ATTRIBUTE_HANDLE_LIST: u64 = 0x2_0002;
pub const ATTRIBUTE_PARENT_PROCESS: u64 = 0x2_0000;
/// `PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE`: its value is the `HPCON`
/// itself.
pub const ATTRIBUTE_PSEUDOCONSOLE: u64 = 0x2_0016;
/// minwine's own attribute (D1138), which shell32's `runas` gives
/// `CreateProcessW`: the child runs elevated. On Windows the Application
/// Information service creates such a process; a number Windows does not
/// use, with the value's bytes not read.
pub const ATTRIBUTE_ELEVATED: u64 = 0x2_F0E1;
/// The other `PROC_THREAD_ATTRIBUTE_*` values of `winbase.h` (D1110 says
/// what `CreateProcess` does with each).
pub const ATTRIBUTE_GROUP_AFFINITY: u64 = 0x3_0003;
pub const ATTRIBUTE_PREFERRED_NODE: u64 = 0x2_0004;
pub const ATTRIBUTE_IDEAL_PROCESSOR: u64 = 0x3_0005;
pub const ATTRIBUTE_UMS_THREAD: u64 = 0x3_0006;
pub const ATTRIBUTE_MITIGATION_POLICY: u64 = 0x2_0007;
pub const ATTRIBUTE_SECURITY_CAPABILITIES: u64 = 0x2_0009;
pub const ATTRIBUTE_PROTECTION_LEVEL: u64 = 0x2_000B;
pub const ATTRIBUTE_JOB_LIST: u64 = 0x2_000D;
pub const ATTRIBUTE_CHILD_PROCESS_POLICY: u64 = 0x2_000E;
pub const ATTRIBUTE_ALL_APPLICATION_PACKAGES_POLICY: u64 = 0x2_000F;
pub const ATTRIBUTE_WIN32K_FILTER: u64 = 0x2_0010;
pub const ATTRIBUTE_DESKTOP_APP_POLICY: u64 = 0x2_0012;
pub const ATTRIBUTE_MITIGATION_AUDIT_POLICY: u64 = 0x2_0018;
pub const ATTRIBUTE_MACHINE_TYPE: u64 = 0x2_0019;
pub const ATTRIBUTE_COMPONENT_FILTER: u64 = 0x2_001A;
pub const ATTRIBUTE_ENABLE_OPTIONAL_XSTATE_FEATURES: u64 = 0x3_001B;
pub const ATTRIBUTE_TRUSTED_APP: u64 = 0x2_001D;
/// `PROTECTION_LEVEL_SAME`: the only documented level a program may ask
/// for. `PROTECTION_LEVEL_NONE` is what an unprotected process reports.
pub const PROTECTION_LEVEL_SAME: u32 = 0xFFFF_FFFF;
pub const PROTECTION_LEVEL_NONE: u32 = 0xFFFF_FFFE;
/// The most jobs one list names here.
pub const MAX_JOBS: u32 = 64;

/// `NtCreateUserProcess` (D991): its `PS_CREATE_INFO`, attribute list and
/// flags. The numbers are phnt's; native run 50495258775 observed the size,
/// the states `PsCreateInitialState` and `PsCreateSuccess`, and
/// `PS_ATTRIBUTE_IMAGE_NAME`.
pub mod user {
    /// `sizeof(PS_CREATE_INFO)` on x64; another size is
    /// `STATUS_INVALID_PARAMETER` (observed).
    pub const CREATE_INFO_SIZE: u64 = 0x58;
    /// `PS_CREATE_INFO.State` (a `ULONG` at 8) and, from 0x10, the state's
    /// union; `OutputFlags` is the success state's first `ULONG`.
    pub const STATE_OFFSET: u64 = 8;
    pub const UNION_OFFSET: u64 = 0x10;
    /// The same in 32-bit code (phnt's structure laid out for x86, inferred):
    /// `Size` and the handles are 4 bytes, the union's `ULONGLONG`s keep it
    /// 8-aligned.
    pub const CREATE_INFO_SIZE_X86: u64 = 0x48;
    pub const STATE_OFFSET_X86: u64 = 4;
    pub const UNION_OFFSET_X86: u64 = 8;
    pub const STATE_INITIAL: u32 = 0;
    pub const STATE_SUCCESS: u32 = 6;
    /// `PS_ATTRIBUTE_LIST`: `TotalLength`, then 32-byte `PS_ATTRIBUTE`s
    /// (`Attribute`, `Size`, `Value`, `ReturnLength`).
    pub const ATTRIBUTE_LIST_HEADER: u64 = 8;
    pub const ATTRIBUTE_SIZE: u64 = 32;

    crate::abi_struct! {
        #[layout(size = 32, no_padding, plain)]
        /// `PS_ATTRIBUTE` (phnt's layout): one entry of a
        /// `PS_ATTRIBUTE_LIST`, after its 8-byte `TotalLength`.
        #[repr(C)]
        #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
        pub struct PsAttribute {
            pub attribute: u64 = 0,
            pub size: u64 = 8,
            /// The value itself or its address, as the attribute says.
            pub value: u64 = 16,
            pub return_length: u64 = 24,
        }
    }
    /// The attributes minwine reads: the image (required, observed), the
    /// client id written back, a handle list, the parent process (this
    /// process only), and two with no effect here (a priority class, an
    /// error mode). Every other attribute is `STATUS_NOT_SUPPORTED`.
    pub const ATTRIBUTE_PARENT_PROCESS: u64 = 0x6_0000;
    pub const ATTRIBUTE_CLIENT_ID: u64 = 0x1_0003;
    /// `PS_ATTRIBUTE_DEBUG_OBJECT`: the debug object's handle (D1326).
    pub const ATTRIBUTE_DEBUG_OBJECT: u64 = 0x6_0001;
    pub const ATTRIBUTE_IMAGE_NAME: u64 = 0x2_0005;
    pub const ATTRIBUTE_PRIORITY_CLASS: u64 = 0x2_0008;
    pub const ATTRIBUTE_ERROR_MODE: u64 = 0x2_0009;
    pub const ATTRIBUTE_HANDLE_LIST: u64 = 0x2_000B;
    /// `PROCESS_CREATE_FLAGS_*`: breakaway has no effect here (no jobs to
    /// break away from), no-debug-inherit is `DEBUG_ONLY_THIS_PROCESS`, inherit
    /// handles is `bInheritHandles`; the other defined flags are
    /// `STATUS_NOT_SUPPORTED`, undefined ones `STATUS_INVALID_PARAMETER`.
    pub const PROCESS_BREAKAWAY: u32 = 0x1;
    pub const PROCESS_NO_DEBUG_INHERIT: u32 = 0x2;
    pub const PROCESS_INHERIT_HANDLES: u32 = 0x4;
    pub const PROCESS_ACCEPTED: u32 = PROCESS_BREAKAWAY | PROCESS_NO_DEBUG_INHERIT | PROCESS_INHERIT_HANDLES;
    pub const PROCESS_DEFINED: u32 = 0x0007_FFFF;
    /// `THREAD_CREATE_FLAGS_CREATE_SUSPENDED`, and
    /// `..._HIDE_FROM_DEBUGGER` with no effect here (no debugger); the other
    /// defined thread flags are `STATUS_NOT_SUPPORTED`.
    pub const THREAD_SUSPENDED: u32 = 0x1;
    pub const THREAD_HIDE_FROM_DEBUGGER: u32 = 0x4;
    pub const THREAD_ACCEPTED: u32 = THREAD_SUSPENDED | THREAD_HIDE_FROM_DEBUGGER;
    pub const THREAD_DEFINED: u32 = 0x0000_007F;
    /// `RTL_USER_PROCESS_PARAMETERS.ConsoleHandle`'s markers
    /// (`CONSOLE_DETACHED_PROCESS`, `CONSOLE_NEW_CONSOLE`,
    /// `CONSOLE_CREATE_NO_WINDOW`), as `CreateProcess`'s flags.
    pub const CONSOLE_DETACHED: u64 = u64::MAX;
    pub const CONSOLE_NEW: u64 = u64::MAX - 1;
    pub const CONSOLE_NO_WINDOW: u64 = u64::MAX - 2;
}
