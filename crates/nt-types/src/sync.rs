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
    /// `EVENT_INFORMATION_CLASS`: `EventBasicInformation`
    /// (`abi::EventBasicInformation`).
    pub const BASIC_INFORMATION: u32 = 0;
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
    /// `MUTANT_INFORMATION_CLASS`: `MutantBasicInformation` and
    /// `MutantOwnerInformation` (`abi::MutantBasicInformation`,
    /// `abi::MutantOwnerInformation`).
    pub const BASIC_INFORMATION: u32 = 0;
    pub const OWNER_INFORMATION: u32 = 1;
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
    /// (`abi::SemaphoreBasicInformation`).
    pub const BASIC_INFORMATION: u32 = 0;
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
    /// (`abi::IoCompletionBasicInformation`). `NtRemoveIoCompletionEx`'s
    /// entries are `abi::FileIoCompletionInformation`.
    pub const BASIC_INFORMATION: u32 = 0;
    /// The most packets one `NtRemoveIoCompletionEx` takes (D267 item 7).
    pub const MAX_REMOVE: usize = 1024;
}

/// Keyed events (D978): `KEYEDEVENT_WAIT` and `KEYEDEVENT_WAKE` (observed:
/// run 50316184658 refuses a wait without 1 and a release without 2), and
/// `KEYEDEVENT_ALL_ACCESS` (phnt). The generic mapping is inferred from the
/// rights' names, as the job type's is.
pub mod keyed_event {
    use super::*;
    pub const WAIT: u32 = 0x0001;
    pub const WAKE: u32 = 0x0002;
    pub const ALL_ACCESS: u32 = STANDARD_RIGHTS_REQUIRED | 0x3;
    pub const MAPPING: Mapping = Mapping {
        read: STANDARD_RIGHTS | WAIT,
        write: STANDARD_RIGHTS | WAKE,
        execute: STANDARD_RIGHTS,
        all: ALL_ACCESS,
    };
    /// The system's keyed event (`\KernelObjects\CritSecOutOfMemoryEvent`),
    /// which a NULL handle names.
    pub const SYSTEM_NAME: &str = "\\KernelObjects\\CritSecOutOfMemoryEvent";
}

/// Object directories (D984): `DIRECTORY_*` rights (`wdm.h`). The generic
/// mapping is the documented one of the directory type (inferred: read and
/// execute query and traverse, write creates).
pub mod directory {
    use super::*;
    pub const QUERY: u32 = 0x0001;
    pub const TRAVERSE: u32 = 0x0002;
    pub const CREATE_OBJECT: u32 = 0x0004;
    pub const CREATE_SUBDIRECTORY: u32 = 0x0008;
    pub const ALL_ACCESS: u32 = STANDARD_RIGHTS_REQUIRED | 0xF;
    pub const MAPPING: Mapping = Mapping {
        read: STANDARD_RIGHTS | QUERY | TRAVERSE,
        write: STANDARD_RIGHTS | CREATE_OBJECT | CREATE_SUBDIRECTORY,
        execute: STANDARD_RIGHTS | QUERY | TRAVERSE,
        all: ALL_ACCESS,
    };
    /// `OBJECT_DIRECTORY_INFORMATION`: two `UNICODE_STRING`s, the name and
    /// the type name.
    pub const ENTRY_SIZE: usize = 32;
}

/// Symbolic link objects (D984): `SYMBOLIC_LINK_QUERY` and
/// `SYMBOLIC_LINK_ALL_ACCESS` (`wdm.h`); the generic mapping is inferred
/// from the right's name.
pub mod symbolic_link {
    use super::*;
    pub const QUERY: u32 = 0x0001;
    pub const ALL_ACCESS: u32 = STANDARD_RIGHTS_REQUIRED | QUERY;
    pub const MAPPING: Mapping = Mapping {
        read: STANDARD_RIGHTS | QUERY,
        write: STANDARD_RIGHTS,
        execute: STANDARD_RIGHTS | QUERY,
        all: ALL_ACCESS,
    };
}

/// Process and thread state change objects (D1301): phnt's
/// `PROCESS_STATE_CHANGE_STATE` and `THREAD_STATE_CHANGE_STATE`, one value, and
/// the two actions. The generic mapping is inferred from the right's name.
pub mod state_change {
    use super::*;
    pub const CHANGE_STATE: u32 = 0x0001;
    pub const ALL_ACCESS: u32 = STANDARD_RIGHTS_REQUIRED | SYNCHRONIZE | CHANGE_STATE;
    pub const MAPPING: Mapping = Mapping {
        read: STANDARD_RIGHTS,
        write: STANDARD_RIGHTS | CHANGE_STATE,
        execute: STANDARD_RIGHTS,
        all: ALL_ACCESS,
    };
    pub const SUSPEND: u32 = 0;
    pub const RESUME: u32 = 1;
}

/// Reserve objects (D1301): phnt's `MEMORY_RESERVE_TYPE` and the rights its
/// comments name, 0xF0003 for all and 2 to use one. The generic mapping is
/// inferred.
pub mod memory_reserve {
    use super::*;
    pub const USE: u32 = 0x0002;
    pub const ALL_ACCESS: u32 = STANDARD_RIGHTS_REQUIRED | 0x0003;
    pub const MAPPING: Mapping = Mapping {
        read: STANDARD_RIGHTS | 0x0001,
        write: STANDARD_RIGHTS | USE,
        execute: STANDARD_RIGHTS,
        all: ALL_ACCESS,
    };
    pub const USER_APC: u32 = 0;
    pub const IO_COMPLETION: u32 = 1;
}

/// Session objects (D1301): `SESSION_QUERY_ACCESS` and
/// `SESSION_MODIFY_ACCESS` (`winnt.h`), whose generic mapping is inferred from
/// the names.
pub mod session {
    use super::*;
    pub const QUERY: u32 = 0x0001;
    pub const MODIFY: u32 = 0x0002;
    pub const ALL_ACCESS: u32 = STANDARD_RIGHTS_REQUIRED | QUERY | MODIFY;
    pub const MAPPING: Mapping = Mapping {
        read: STANDARD_RIGHTS | QUERY,
        write: STANDARD_RIGHTS | MODIFY,
        execute: STANDARD_RIGHTS,
        all: ALL_ACCESS,
    };
    /// The most bytes `NtNotifyChangeSession`'s payload has (phnt).
    pub const MAX_PAYLOAD: u32 = 0x100;
}

/// Process activity references (D1301), which have no rights of their own
/// (inferred).
pub mod activity_reference {
    use super::*;
    pub const ALL_ACCESS: u32 = STANDARD_RIGHTS_REQUIRED;
    pub const MAPPING: Mapping =
        Mapping { read: STANDARD_RIGHTS, write: STANDARD_RIGHTS, execute: STANDARD_RIGHTS, all: ALL_ACCESS };
}

/// Job objects (D798): `JOB_OBJECT_*` rights (`winnt.h`), the limit
/// information classes and flags minwine reads. The generic mapping is
/// inferred from the rights' names, not read from a native run.
pub mod job {
    use super::*;
    pub const ASSIGN_PROCESS: u32 = 0x0001;
    pub const SET_ATTRIBUTES: u32 = 0x0002;
    pub const QUERY: u32 = 0x0004;
    pub const TERMINATE: u32 = 0x0008;
    pub const SET_SECURITY_ATTRIBUTES: u32 = 0x0010;
    pub const ALL_ACCESS: u32 = STANDARD_RIGHTS_REQUIRED | SYNCHRONIZE | 0x1F;
    pub const MAPPING: Mapping = Mapping {
        read: STANDARD_RIGHTS | QUERY,
        write: STANDARD_RIGHTS | ASSIGN_PROCESS | SET_ATTRIBUTES | TERMINATE,
        execute: STANDARD_RIGHTS | SYNCHRONIZE,
        all: ALL_ACCESS,
    };
    /// `JOBOBJECTINFOCLASS`: `JobObjectBasicLimitInformation` (a 64-byte
    /// `JOBOBJECT_BASIC_LIMIT_INFORMATION`) and
    /// `JobObjectExtendedLimitInformation` (a 144-byte
    /// `JOBOBJECT_EXTENDED_LIMIT_INFORMATION`, the basic one first).
    pub const BASIC_LIMIT_INFORMATION: u32 = 2;
    pub const EXTENDED_LIMIT_INFORMATION: u32 = 9;
    pub const BASIC_LIMIT_SIZE: usize = 64;
    pub const EXTENDED_LIMIT_SIZE: usize = 144;
    /// The highest class 10.0.19045 names (phnt's
    /// `MaxJobObjectInfoClass` less one); higher is an invalid class.
    pub const MAX_CLASS: u32 = 0x2F;
    /// `JOB_OBJECT_LIMIT_*`: the basic structure's flags (0x1 to 0x80), the
    /// extended one's (to `SUBSET_AFFINITY`), and the two minwine acts on.
    pub const LIMIT_SCHEDULING_CLASS: u32 = 0x0080;
    pub const LIMIT_BREAKAWAY_OK: u32 = 0x0800;
    pub const LIMIT_SILENT_BREAKAWAY_OK: u32 = 0x1000;
    pub const LIMIT_KILL_ON_JOB_CLOSE: u32 = 0x2000;
    pub const BASIC_LIMIT_VALID: u32 = 0x00FF;
    pub const EXTENDED_LIMIT_VALID: u32 = 0x7FFF;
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
    pub const SET_LIMITED_INFORMATION: u32 = 0x2000;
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
    /// `ThreadImpersonationToken` (D909): set only.
    pub const IMPERSONATION_TOKEN: u32 = 5;
    pub const QUERY_SET_WIN32_START_ADDRESS: u32 = 9;
    pub const ZERO_TLS_CELL: u32 = 10;
    pub const AM_I_LAST_THREAD: u32 = 12;
    pub const IDEAL_PROCESSOR: u32 = 13;
    pub const PRIORITY_BOOST: u32 = 14;
    pub const IS_IO_PENDING: u32 = 16;
    pub const HIDE_FROM_DEBUGGER_CLASS: u32 = 17;
    pub const IS_TERMINATED: u32 = 20;
    /// `ThreadCycleTime`: a `THREAD_CYCLE_TIME_INFORMATION`, the accumulated
    /// cycles and the current cycle count (this class and the ones D1107
    /// adds below have phnt's numbers, not observed).
    pub const CYCLE_TIME: u32 = 23;
    /// `ThreadPagePriority`: the memory priority, a `ULONG` (D1107).
    pub const PAGE_PRIORITY: u32 = 24;
    /// `ThreadWow64Context`: a 32-bit thread's `WOW64_CONTEXT` (D1326).
    pub const WOW64_CONTEXT: u32 = 29;
    pub const SUSPEND_COUNT: u32 = 35;
    pub const NAME_INFORMATION: u32 = 38;
    /// `ThreadSelectedCpuSets`: a `KAFFINITY` per processor group (D1107).
    pub const SELECTED_CPU_SETS: u32 = 39;
    /// `ThreadDynamicCodePolicyInfo`: a `ULONG` (D1107).
    pub const DYNAMIC_CODE_POLICY: u32 = 42;
    /// One past the last class 10.0.26100 defines (`MaxThreadInfoClass`):
    /// r1 `classes-thread-query`, 59 the last valid one, 60 and up
    /// `STATUS_INVALID_INFO_CLASS` (D597).
    pub const MAX_CLASS: u32 = 60;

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
    }
}
