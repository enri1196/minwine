//! Synchronization objects and threads (M6): access rights, object types,
//! information classes and the structures their calls exchange. Values
//! are 10.0.19045's (`ntddk.h`, `winnt.h`, phnt).

use crate::file::access::{READ_CONTROL, STANDARD_RIGHTS_REQUIRED, SYNCHRONIZE};

/// `STANDARD_RIGHTS_READ`, `_WRITE` and `_EXECUTE` are all `READ_CONTROL`.
const STANDARD_RIGHTS: u32 = READ_CONTROL;

/// The access rights of one object type and how its generic rights map.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Mapping {
    pub read: u32,
    pub write: u32,
    pub execute: u32,
    pub all: u32,
}

impl Mapping {
    /// Replace the generic rights by the type's specific ones; `MAXIMUM_ALLOWED`
    /// grants everything (there is no security descriptor to limit it).
    pub const fn map(&self, mask: u32) -> u32 {
        use crate::file::access::{GENERIC_ALL, GENERIC_EXECUTE, GENERIC_READ, GENERIC_WRITE, MAXIMUM_ALLOWED};
        let mut m = mask & !(GENERIC_ALL | GENERIC_EXECUTE | GENERIC_READ | GENERIC_WRITE | MAXIMUM_ALLOWED);
        if mask & GENERIC_READ != 0 {
            m |= self.read;
        }
        if mask & GENERIC_WRITE != 0 {
            m |= self.write;
        }
        if mask & GENERIC_EXECUTE != 0 {
            m |= self.execute;
        }
        if mask & (GENERIC_ALL | MAXIMUM_ALLOWED) != 0 {
            m |= self.all;
        }
        m
    }
}

pub mod event {
    use super::*;
    pub const QUERY_STATE: u32 = 0x0001;
    pub const MODIFY_STATE: u32 = 0x0002;
    pub const ALL_ACCESS: u32 = STANDARD_RIGHTS_REQUIRED | SYNCHRONIZE | 0x3;
    pub const MAPPING: Mapping = Mapping {
        read: STANDARD_RIGHTS | QUERY_STATE,
        write: STANDARD_RIGHTS | MODIFY_STATE,
        execute: STANDARD_RIGHTS | SYNCHRONIZE,
        all: ALL_ACCESS,
    };
    /// `EVENT_TYPE`.
    pub const NOTIFICATION: u32 = 0;
    pub const SYNCHRONIZATION: u32 = 1;
    /// `EVENT_INFORMATION_CLASS`: `EventBasicInformation` {EventType,
    /// EventState}, 8 bytes.
    pub const BASIC_INFORMATION: u32 = 0;
    pub const BASIC_INFORMATION_SIZE: usize = 8;
}

pub mod mutant {
    use super::*;
    pub const QUERY_STATE: u32 = 0x0001;
    pub const ALL_ACCESS: u32 = STANDARD_RIGHTS_REQUIRED | SYNCHRONIZE | 0x1;
    pub const MAPPING: Mapping = Mapping {
        read: STANDARD_RIGHTS | QUERY_STATE,
        write: STANDARD_RIGHTS,
        execute: STANDARD_RIGHTS | SYNCHRONIZE,
        all: ALL_ACCESS,
    };
    /// `MUTANT_INFORMATION_CLASS`: `MutantBasicInformation` {CurrentCount,
    /// OwnedByCaller, AbandonedState}, 8 bytes; `MutantOwnerInformation`
    /// (a `CLIENT_ID`), 16 bytes.
    pub const BASIC_INFORMATION: u32 = 0;
    pub const BASIC_INFORMATION_SIZE: usize = 8;
    pub const OWNER_INFORMATION: u32 = 1;
    pub const OWNER_INFORMATION_SIZE: usize = 16;
    /// The most a mutex can be acquired recursively (`MINLONG` as a count).
    pub const MAX_RECURSION: u32 = 0x7FFF_FFFF;
}

pub mod semaphore {
    use super::*;
    pub const QUERY_STATE: u32 = 0x0001;
    pub const MODIFY_STATE: u32 = 0x0002;
    pub const ALL_ACCESS: u32 = STANDARD_RIGHTS_REQUIRED | SYNCHRONIZE | 0x3;
    pub const MAPPING: Mapping = Mapping {
        read: STANDARD_RIGHTS | QUERY_STATE,
        write: STANDARD_RIGHTS | MODIFY_STATE,
        execute: STANDARD_RIGHTS | SYNCHRONIZE,
        all: ALL_ACCESS,
    };
    /// `SEMAPHORE_INFORMATION_CLASS`: `SemaphoreBasicInformation`
    /// {CurrentCount, MaximumCount}, 8 bytes.
    pub const BASIC_INFORMATION: u32 = 0;
    pub const BASIC_INFORMATION_SIZE: usize = 8;
}

/// Timers (M9 Task 08, D253): the rights and generic mapping of an event.
pub mod timer {
    use super::*;
    pub const QUERY_STATE: u32 = 0x0001;
    pub const MODIFY_STATE: u32 = 0x0002;
    pub const ALL_ACCESS: u32 = STANDARD_RIGHTS_REQUIRED | SYNCHRONIZE | 0x3;
    pub const MAPPING: Mapping = Mapping {
        read: STANDARD_RIGHTS | QUERY_STATE,
        write: STANDARD_RIGHTS | MODIFY_STATE,
        execute: STANDARD_RIGHTS | SYNCHRONIZE,
        all: ALL_ACCESS,
    };
    /// `TIMER_TYPE`: `NotificationTimer` (manual reset) and
    /// `SynchronizationTimer` (auto reset).
    pub const NOTIFICATION: u32 = 0;
    pub const SYNCHRONIZATION: u32 = 1;
}

/// Completion ports (M9 Task 12, D267).
pub mod io_completion {
    use super::*;
    pub const QUERY_STATE: u32 = 0x0001;
    pub const MODIFY_STATE: u32 = 0x0002;
    pub const ALL_ACCESS: u32 = STANDARD_RIGHTS_REQUIRED | SYNCHRONIZE | 0x3;
    pub const MAPPING: Mapping = Mapping {
        read: STANDARD_RIGHTS | QUERY_STATE,
        write: STANDARD_RIGHTS | MODIFY_STATE,
        execute: STANDARD_RIGHTS | SYNCHRONIZE,
        all: ALL_ACCESS,
    };
    /// `IO_COMPLETION_INFORMATION_CLASS`: `IoCompletionBasicInformation`
    /// {Depth: LONG}, 4 bytes.
    pub const BASIC_INFORMATION: u32 = 0;
    pub const BASIC_INFORMATION_SIZE: usize = 4;
    /// `FILE_IO_COMPLETION_INFORMATION` {KeyContext, ApcContext,
    /// IoStatusBlock}: the layout of `OVERLAPPED_ENTRY` too.
    pub mod entry {
        pub const SIZE: usize = 32;
        pub const KEY: usize = 0;
        pub const CONTEXT: usize = 8;
        pub const STATUS: usize = 16;
        pub const INFORMATION: usize = 24;
    }
    /// The most packets one `NtRemoveIoCompletionEx` takes (D267 item 7).
    pub const MAX_REMOVE: usize = 1024;
    /// `FILE_COMPLETION_INFORMATION` {Port, Key}.
    pub const FILE_COMPLETION_INFORMATION_SIZE: usize = 16;
}

/// Process access rights (D278): `PROCESS_*`, and the process type's
/// generic mapping (10.0.19045: read 0x20410, write 0x20BEA, execute
/// 0x121001).
pub mod process {
    use super::*;
    pub const TERMINATE: u32 = 0x0001;
    pub const CREATE_THREAD: u32 = 0x0002;
    pub const VM_OPERATION: u32 = 0x0008;
    pub const VM_READ: u32 = 0x0010;
    pub const VM_WRITE: u32 = 0x0020;
    pub const DUP_HANDLE: u32 = 0x0040;
    pub const CREATE_PROCESS: u32 = 0x0080;
    pub const SET_QUOTA: u32 = 0x0100;
    pub const SET_INFORMATION: u32 = 0x0200;
    pub const QUERY_INFORMATION: u32 = 0x0400;
    pub const SUSPEND_RESUME: u32 = 0x0800;
    pub const QUERY_LIMITED_INFORMATION: u32 = 0x1000;
    pub const ALL_ACCESS: u32 = STANDARD_RIGHTS_REQUIRED | SYNCHRONIZE | 0xFFFF;
    pub const MAPPING: Mapping = Mapping {
        read: STANDARD_RIGHTS | VM_READ | QUERY_INFORMATION,
        write: STANDARD_RIGHTS
            | CREATE_THREAD
            | VM_OPERATION
            | VM_WRITE
            | DUP_HANDLE
            | CREATE_PROCESS
            | SET_QUOTA
            | SET_INFORMATION
            | SUSPEND_RESUME,
        execute: STANDARD_RIGHTS | SYNCHRONIZE | QUERY_LIMITED_INFORMATION | TERMINATE,
        all: ALL_ACCESS,
    };
    /// The valid access bits.
    pub const VALID: u32 = ALL_ACCESS;
    /// A full query right implies the limited one.
    pub const fn with_implied(mask: u32) -> u32 {
        if mask & QUERY_INFORMATION != 0 { mask | QUERY_LIMITED_INFORMATION } else { mask }
    }
    /// `NtGetNextProcess` `Flags`: 1 walks backwards.
    pub const NEXT_FLAGS_VALID: u32 = 1;
}

pub mod thread {
    use super::*;
    pub const TERMINATE: u32 = 0x0001;
    pub const SUSPEND_RESUME: u32 = 0x0002;
    /// `THREAD_ALERT` (`NtAlertThread`, D246).
    pub const ALERT: u32 = 0x0004;
    pub const GET_CONTEXT: u32 = 0x0008;
    pub const SET_CONTEXT: u32 = 0x0010;
    pub const SET_INFORMATION: u32 = 0x0020;
    pub const QUERY_INFORMATION: u32 = 0x0040;
    pub const SET_THREAD_TOKEN: u32 = 0x0080;
    pub const IMPERSONATE: u32 = 0x0100;
    pub const DIRECT_IMPERSONATION: u32 = 0x0200;
    pub const SET_LIMITED_INFORMATION: u32 = 0x0400;
    pub const QUERY_LIMITED_INFORMATION: u32 = 0x0800;
    pub const RESUME: u32 = 0x1000;
    pub const ALL_ACCESS: u32 = STANDARD_RIGHTS_REQUIRED | SYNCHRONIZE | 0xFFFF;
    pub const MAPPING: Mapping = Mapping {
        read: STANDARD_RIGHTS | GET_CONTEXT | QUERY_INFORMATION,
        write: STANDARD_RIGHTS
            | TERMINATE
            | SUSPEND_RESUME
            | SET_CONTEXT
            | SET_INFORMATION
            | SET_LIMITED_INFORMATION
            | ALERT,
        execute: STANDARD_RIGHTS | SYNCHRONIZE | QUERY_LIMITED_INFORMATION,
        all: ALL_ACCESS,
    };
    /// A full right implies its limited form, as Windows grants it.
    pub const fn with_implied(mask: u32) -> u32 {
        let mut m = mask;
        if m & QUERY_INFORMATION != 0 {
            m |= QUERY_LIMITED_INFORMATION;
        }
        if m & SET_INFORMATION != 0 {
            m |= SET_LIMITED_INFORMATION;
        }
        m
    }

    /// `NtCreateThreadEx` `CreateFlags` (`THREAD_CREATE_FLAGS_*`).
    pub const CREATE_SUSPENDED: u32 = 0x01;
    pub const SKIP_THREAD_ATTACH: u32 = 0x02;
    pub const HIDE_FROM_DEBUGGER: u32 = 0x04;
    pub const LOADER_WORKER: u32 = 0x10;
    pub const SKIP_LOADER_INIT: u32 = 0x20;
    pub const BYPASS_PROCESS_FREEZE: u32 = 0x40;
    pub const CREATE_FLAGS_VALID: u32 = 0x7F;

    /// `THREADINFOCLASS` values minwine answers.
    pub const BASIC_INFORMATION: u32 = 0;
    pub const TIMES: u32 = 1;
    pub const PRIORITY: u32 = 2;
    pub const BASE_PRIORITY: u32 = 3;
    pub const AFFINITY_MASK: u32 = 4;
    pub const QUERY_SET_WIN32_START_ADDRESS: u32 = 9;
    pub const ZERO_TLS_CELL: u32 = 10;
    pub const AM_I_LAST_THREAD: u32 = 12;
    pub const IDEAL_PROCESSOR: u32 = 13;
    pub const PRIORITY_BOOST: u32 = 14;
    pub const IS_IO_PENDING: u32 = 16;
    pub const HIDE_FROM_DEBUGGER_CLASS: u32 = 17;
    pub const IS_TERMINATED: u32 = 20;
    pub const SUSPEND_COUNT: u32 = 35;
    pub const NAME_INFORMATION: u32 = 38;
    /// One past the last class 10.0.26100 defines (`MaxThreadInfoClass`):
    /// r1 `classes-thread-query`, 59 the last valid one, 60 and up
    /// `STATUS_INVALID_INFO_CLASS` (D597).
    pub const MAX_CLASS: u32 = 60;

    /// `THREAD_BASIC_INFORMATION`: ExitStatus (NTSTATUS), TebBaseAddress,
    /// ClientId {UniqueProcess, UniqueThread}, AffinityMask, Priority,
    /// BasePriority.
    pub mod basic_information {
        pub const SIZE: usize = 48;
        pub const EXIT_STATUS: usize = 0;
        pub const TEB_BASE_ADDRESS: usize = 8;
        pub const CLIENT_ID: usize = 16;
        pub const AFFINITY_MASK: usize = 32;
        pub const PRIORITY: usize = 40;
        pub const BASE_PRIORITY: usize = 44;
    }

    /// The process's base priority (`NORMAL_PRIORITY_CLASS`).
    pub const PROCESS_BASE_PRIORITY: i32 = 8;
    /// The base-priority increments a thread can have: -2..=2, and the two
    /// saturating ones `THREAD_PRIORITY_TIME_CRITICAL` and `_IDLE` pass as
    /// (`HIGH_PRIORITY` + 1) / 2 = 16 and its negation.
    pub const SATURATION: i32 = 16;

    /// `PS_ATTRIBUTE` numbers `NtCreateThreadEx` reads from its attribute
    /// list: `PsAttributeClientId` and `PsAttributeTebAddress` (outputs).
    pub const ATTRIBUTE_CLIENT_ID: u64 = 0x0001_0003;
    pub const ATTRIBUTE_TEB_ADDRESS: u64 = 0x0001_0004;
    /// The largest attribute list read.
    pub const MAX_ATTRIBUTES: usize = 32;
}

/// `WAIT_TYPE` of `NtWaitForMultipleObjects`.
pub mod wait_type {
    pub const WAIT_ALL: u32 = 0;
    pub const WAIT_ANY: u32 = 1;
}

/// The wait statuses: `STATUS_WAIT_0 + i`, `STATUS_ABANDONED_WAIT_0 + i`.
pub const STATUS_WAIT_0: u32 = 0x0000_0000;
pub const STATUS_ABANDONED_WAIT_0: u32 = 0x0000_0080;
/// `MAXIMUM_WAIT_OBJECTS`.
pub const MAXIMUM_WAIT_OBJECTS: usize = 64;

/// NT time (100 ns since 1601-01-01) of the Unix epoch.
pub const UNIX_EPOCH_AS_NT: i64 = 116_444_736_000_000_000;

/// The object directories named events, mutexes and semaphores may live in
/// (D74, D75): the global one and the session's.
pub const GLOBAL_OBJECTS: &str = r"\BaseNamedObjects\";
pub const SESSION_OBJECTS: &str = r"\Sessions\1\BaseNamedObjects\";
/// The session the process runs in (`PEB.SessionId`).
pub const SESSION_ID: u32 = 1;

/// `OBJ_OPENIF`.
pub const OBJ_OPENIF: u32 = 0x80;

/// `CLIENT_ID`: UniqueProcess, UniqueThread.
pub const CLIENT_ID_SIZE: usize = 16;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timer_rights_are_the_documented_values() {
        // winnt.h: TIMER_QUERY_STATE 0x1, TIMER_MODIFY_STATE 0x2,
        // TIMER_ALL_ACCESS 0x1F0003 (D253).
        assert_eq!((timer::QUERY_STATE, timer::MODIFY_STATE, timer::ALL_ACCESS), (0x1, 0x2, 0x1F_0003));
        assert_eq!(timer::MAPPING.map(0x8000_0000), READ_CONTROL | timer::QUERY_STATE, "GENERIC_READ");
        assert_eq!(timer::MAPPING.map(0x4000_0000), READ_CONTROL | timer::MODIFY_STATE, "GENERIC_WRITE");
        assert_eq!(timer::MAPPING.map(0x2000_0000), READ_CONTROL | SYNCHRONIZE, "GENERIC_EXECUTE");
        assert_eq!(timer::MAPPING.map(0x1000_0000), timer::ALL_ACCESS, "GENERIC_ALL");
    }

    #[test]
    fn completion_port_rights_are_the_documented_values() {
        // winnt.h: IO_COMPLETION_QUERY_STATE 0x1, IO_COMPLETION_MODIFY_STATE
        // 0x2, IO_COMPLETION_ALL_ACCESS 0x1F0003 (D267).
        use io_completion as c;
        assert_eq!((c::QUERY_STATE, c::MODIFY_STATE, c::ALL_ACCESS), (0x1, 0x2, 0x1F_0003));
        assert_eq!(c::MAPPING.map(0x4000_0000), READ_CONTROL | c::MODIFY_STATE, "GENERIC_WRITE");
        assert_eq!(c::MAPPING.map(0x1000_0000), c::ALL_ACCESS, "GENERIC_ALL");
        assert_eq!(c::entry::SIZE, 32);
    }
}
