//! The request block of the private `MinwineCreateProcess(Request)` call
//! (D278, `docs/abi.md` "M9 CreateProcess") and its values: one definition
//! that kernelbase writes, nt-abi copies in and the runtime writes the
//! outputs into (D701). It replaced `layout::create_process`, whose offsets
//! the struct's asserts repeat.

crate::abi_struct! {
    #[layout(size = 144, no_padding, plain)]
    /// The request (D701). 8-byte aligned, little-endian; the strings are
    /// counted UTF-16 units (no terminator needed; the environment block's
    /// count includes its double NUL). The outputs are written back into
    /// the block on success. 144 bytes since D674 item 7 (128 before: no
    /// runtime data).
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
        /// address, its length in bytes (at most [`MAX_RUNTIME_DATA`]) and a
        /// reserved `u32` that is always 0.
        pub runtime_data: u64 = 128,
        pub runtime_data_len: u32 = 136,
        pub reserved: u32 = 140,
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
pub const FLAGS_VALID: u32 = 63;

/// Bounds: a path or the command line (32,767 units, Windows' limit),
/// the environment block, the handle list.
pub const MAX_STRING: u32 = 32_767;
pub const MAX_ENVIRONMENT: u32 = 4 << 20;
pub const MAX_HANDLES: u32 = 4096;
/// The runtime data's bound: `cbReserved2` is a WORD.
pub const MAX_RUNTIME_DATA: u32 = 65_535;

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
pub const UNSUPPORTED: u32 = DEBUG_PROCESS | DEBUG_ONLY_THIS_PROCESS | CREATE_PROTECTED_PROCESS | CREATE_SECURE_PROCESS;
/// Accepted: the supported flags and those with no effect here
/// (`CREATE_SEPARATE_WOW_VDM` 0x800,
/// `CREATE_SHARED_WOW_VDM` 0x1000, `INHERIT_PARENT_AFFINITY` 0x10000,
/// `CREATE_BREAKAWAY_FROM_JOB` 0x100_0000,
/// `CREATE_PRESERVE_CODE_AUTHZ_LEVEL` 0x200_0000,
/// `CREATE_DEFAULT_ERROR_MODE` 0x400_0000, the priority classes 0x20,
/// 0x40, 0x80, 0x100, 0x4000, 0x8000, and `PROFILE_USER`,
/// `PROFILE_KERNEL`, `PROFILE_SERVER`, `CREATE_IGNORE_SYSTEM_DEFAULT`
/// 0x1000_0000 to 0x8000_0000).
pub const ACCEPTED: u32 = CREATE_SUSPENDED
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
