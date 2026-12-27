//! Debug objects (D1326): what `NtWaitForDebugEvent` answers and what the
//! debug NT calls take. The names and numbers are phnt's (`ntdbg.h`) and
//! winbase.h's.

use crate::file::access::{READ_CONTROL, SYNCHRONIZE};
use crate::sync::Mapping;

pub mod query;
pub mod snapshot;

/// Rights of a debug object.
pub const READ_EVENT: u32 = 0x1;
pub const PROCESS_ASSIGN: u32 = 0x2;
pub const SET_INFORMATION: u32 = 0x4;
pub const QUERY_INFORMATION: u32 = 0x8;
pub const ALL_ACCESS: u32 = 0x1F_000F;

/// The generic mapping of a debug object (inferred from the rights' names).
pub const MAPPING: Mapping = Mapping {
    read: READ_CONTROL | READ_EVENT | QUERY_INFORMATION,
    write: READ_CONTROL | PROCESS_ASSIGN | SET_INFORMATION,
    execute: READ_CONTROL | SYNCHRONIZE,
    all: ALL_ACCESS,
};

/// `NtCreateDebugObject`'s only flag: the debuggees end with the object.
pub const KILL_ON_CLOSE: u32 = 0x1;
/// `NtSetInformationDebugObject`'s only class, a `ULONG` of flags.
pub const KILL_PROCESS_ON_EXIT_INFORMATION: u32 = 1;

/// `DBGUI_WAIT_STATE_CHANGE.NewState` (`DBG_STATE`).
pub mod state {
    pub const IDLE: u32 = 0;
    pub const REPLY_PENDING: u32 = 1;
    pub const CREATE_THREAD: u32 = 2;
    pub const CREATE_PROCESS: u32 = 3;
    pub const EXIT_THREAD: u32 = 4;
    pub const EXIT_PROCESS: u32 = 5;
    pub const EXCEPTION: u32 = 6;
    pub const BREAKPOINT: u32 = 7;
    pub const SINGLE_STEP: u32 = 8;
    pub const LOAD_DLL: u32 = 9;
    pub const UNLOAD_DLL: u32 = 10;
}

/// `DEBUG_EVENT.dwDebugEventCode`.
pub mod event {
    pub const EXCEPTION: u32 = 1;
    pub const CREATE_THREAD: u32 = 2;
    pub const CREATE_PROCESS: u32 = 3;
    pub const EXIT_THREAD: u32 = 4;
    pub const EXIT_PROCESS: u32 = 5;
    pub const LOAD_DLL: u32 = 6;
    pub const UNLOAD_DLL: u32 = 7;
    pub const OUTPUT_DEBUG_STRING: u32 = 8;
    pub const RIP: u32 = 9;
}

/// The exceptions `DbgPrint`, `OutputDebugStringW` and `RtlRip` raise for a
/// debugger.
pub const PRINT_EXCEPTION: u32 = 0x4001_0006;
pub const RIP_EXCEPTION: u32 = 0x4001_0007;
pub const PRINT_EXCEPTION_WIDE: u32 = 0x4001_000A;

/// `MinwineDebugReport`'s flags.
pub mod report {
    /// No handler of the program has seen the exception yet.
    pub const FIRST_CHANCE: u32 = 1;
    /// The processor raised it at an `INT3`, which the debugger finds the
    /// thread past.
    pub const AFTER_BREAKPOINT: u32 = 2;
}

crate::abi_struct! {
    #[layout(size = 184, x86 = 184, no_padding, plain)]
    /// The x64 `DBGUI_WAIT_STATE_CHANGE`, which `NtWaitForDebugEvent` answers
    /// for either width (ntdll makes the x86 one of it). `info` is the
    /// union, by `NewState`: [`exception`], [`create_thread`],
    /// [`create_process`], [`load_dll`]; an exit's status and an unload's
    /// base are its first field.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct WaitStateChange {
        pub new_state: u32 = 0 | 0,
        pub _pad: u32 = 4 | 4,
        pub process_id: u64 = 8 | 8,
        pub thread_id: u64 = 16 | 16,
        pub info: [u64; 20] = 24 | 24,
    }
}

/// Places in [`WaitStateChange::info`], in `u64`s.
pub mod info {
    /// `EXCEPTION_RECORD64`'s: `ExceptionCode` and `ExceptionFlags`,
    /// `ExceptionRecord`, `ExceptionAddress`, `NumberParameters` and the
    /// parameters; then `FirstChance`.
    pub const EXCEPTION_CODE: usize = 0;
    pub const EXCEPTION_NEXT: usize = 1;
    pub const EXCEPTION_ADDRESS: usize = 2;
    pub const EXCEPTION_COUNT: usize = 3;
    pub const EXCEPTION_PARAMETERS: usize = 4;
    pub const FIRST_CHANCE: usize = 19;

    pub const THREAD_HANDLE: usize = 0;
    pub const THREAD_START: usize = 2;

    pub const PROCESS_HANDLE: usize = 0;
    pub const PROCESS_THREAD: usize = 1;
    pub const PROCESS_FILE: usize = 3;
    pub const PROCESS_BASE: usize = 4;
    /// `DebugInfoFileOffset`, `DebugInfoSize`.
    pub const PROCESS_DEBUG_INFO: usize = 5;
    pub const PROCESS_START: usize = 7;

    pub const DLL_FILE: usize = 0;
    pub const DLL_BASE: usize = 1;
    pub const DLL_DEBUG_INFO: usize = 2;
    /// The address, in the debuggee, of a pointer to the DLL's name.
    pub const DLL_NAME: usize = 3;
}

crate::abi_struct! {
    #[layout(size = 176, x86 = 96, no_padding)]
    /// `DEBUG_EVENT`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct DebugEvent {
        pub code: u32 = 0 | 0,
        pub process_id: u32 = 4 | 4,
        pub thread_id: u32 = 8 | 8,
        pub _pad: [u8; crate::pick(4, 0)] = 12 | 12,
        /// The union `u`, in pointer-sized words.
        pub u: [crate::Ptr; crate::pick(20, 21)] = 16 | 12,
    }
}

impl Default for DebugEvent {
    fn default() -> Self {
        DebugEvent { code: 0, process_id: 0, thread_id: 0, _pad: [0; crate::pick(4, 0)], u: [0; crate::pick(20, 21)] }
    }
}

crate::abi_struct! {
    #[layout(size = 32, x86 = 32, no_padding)]
    /// A handle that came with an event, in the list of
    /// kernelbase at the debugger thread's `TEB.DbgSsReserved[0]`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug)]
    pub struct Kept {
        pub next: u64 = 0 | 0,
        pub handle: u64 = 8 | 8,
        pub process_id: u32 = 16 | 16,
        /// 0: the process's handle.
        pub thread_id: u32 = 20 | 20,
        /// Its exit event was seen: closed when that is continued.
        pub ended: u32 = 24 | 24,
        pub _pad: u32 = 28 | 28,
    }
}
