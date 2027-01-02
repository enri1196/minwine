//! The call record that crosses the gate, and the syscall table.
//!
//! Syscall numbers are **our own** and stable (plan §4.1). They have nothing
//! to do with Windows' per-build syscall numbers, which guests must never
//! rely on. Rules:
//!
//! - Never renumber or reuse a number. Retired calls keep their slot.
//! - Every `Nt*` entry's name must exist in `api/reference/nt-syscalls-x64.tsv`
//!   (checked by `cargo xtask api-status --check`).
//! - `Ldr*` entries are the loader's `Local` calls (plan M3). They are not
//!   syscalls on Windows, so their names must be ntdll exports instead.
//! - `Minwine*` entries are private calls of the runtime with no Windows
//!   name, which ntdll never exports: `Local` ones made by code the loader
//!   generates (M4: the fail-closed import thunks, D54), and `Broker` ones
//!   the runtime makes on its own behalf (M5: diagnostics and process
//!   start, D65, D66).
//! - `argc` is the exact Win64 argument count of the Nt function. The decoder
//!   rejects a `RawCall` whose `argc` differs.

use crate::abi::Plain;

/// Maximum number of arguments a call can carry.
pub const MAX_ARGS: usize = 16;

crate::abi_struct! {
    #[layout(size = 136, no_padding, plain)]
    /// The fixed-size record an ntdll stub builds on the guest stack and
    /// passes through the gate page. This is the only thing that crosses the
    /// gateway; decoding happens on the broker side (plan §4.1).
    ///
    /// Its layout, as D3 and `docs/abi.md` give it: the runtime's `dispatch`
    /// reads `argc` at 4 before the arguments, and loader `thunks.rs` builds
    /// it in machine code at these offsets (D700). Its bytes are written and
    /// read through [`Plain`], little-endian at these offsets.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    #[repr(C)]
    pub struct RawCall {
        pub nr: u32 = 0,
        pub argc: u32 = 4,
        pub args: [u64; MAX_ARGS] = 8,
    }
}

impl RawCall {
    /// Size of the record in guest memory.
    pub const SIZE: usize = 8 + 8 * MAX_ARGS;

    pub const fn new(nr: Sysno, args: &[u64]) -> Self {
        let mut a = [0u64; MAX_ARGS];
        let mut i = 0;
        while i < args.len() && i < MAX_ARGS {
            a[i] = args[i];
            i += 1;
        }
        Self { nr: nr as u32, argc: args.len() as u32, args: a }
    }

    /// Serialize for the guest stack (little-endian, no padding).
    pub fn to_bytes(&self) -> [u8; Self::SIZE] {
        let mut out = [0u8; Self::SIZE];
        self.write_to(&mut out);
        out
    }

    /// Deserialize a record that was copied out of guest-writable memory.
    /// Callers must copy the bytes first, then call this (plan §4.3).
    pub fn from_bytes(b: &[u8; Self::SIZE]) -> Self {
        Self::read_from(b).expect("a whole record")
    }
}

/// Where a call is handled (plan §2, principle 2).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Class {
    /// Handled in the guest process: address space, image mapping, thread
    /// mechanics. Not a security boundary.
    Local,
    /// Dispatched through `NtGateway` to the in-process NT layer.
    Broker,
}

macro_rules! syscalls {
    ($( $nr:literal $name:ident $class:ident $argc:literal ; )*) => {
        /// Our syscall numbers.
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        #[repr(u32)]
        pub enum Sysno { $( $name = $nr, )* }

        /// The syscall table: number, NT name, class and argument count.
        pub const SYSCALLS: &[SyscallDesc] = &[
            $( SyscallDesc { nr: Sysno::$name, name: stringify!($name), class: Class::$class, argc: $argc }, )*
        ];
    };
}

/// One row of the syscall table.
#[derive(Clone, Copy, Debug)]
pub struct SyscallDesc {
    pub nr: Sysno,
    pub name: &'static str,
    pub class: Class,
    pub argc: u32,
}

// nr  name                         class   argc
syscalls! {
    1  NtTerminateProcess           Broker  2;
    2  NtWriteFile                  Broker  9;
    3  NtReadFile                   Broker  9;
    4  NtCreateFile                 Broker  11;
    5  NtClose                      Broker  1;
    6  NtQueryInformationFile       Broker  5;
    7  NtSetInformationFile         Broker  5;
    8  NtQueryInformationProcess    Broker  5;
    9  NtQuerySystemInformation     Broker  4;
    10 NtAllocateVirtualMemory      Local   6;
    11 NtFreeVirtualMemory          Local   4;
    12 NtProtectVirtualMemory       Local   5;
    13 NtQueryVirtualMemory         Local   6;
    14 NtOpenFile                   Broker  6;
    15 LdrLoadDll                   Local   4;
    16 LdrGetDllHandle              Local   4;
    17 LdrGetProcedureAddress       Local   4;
    18 LdrUnloadDll                 Local   1;
    19 LdrShutdownProcess           Local   0;
    20 LdrAddRefDll                 Local   2;
    21 LdrDisableThreadCalloutsForDll Local 1;
    22 MinwineFailClosedThunk       Local   1;
    23 NtQuerySystemTime            Local   1;
    24 NtQueryPerformanceCounter    Local   2;
    25 NtFlushInstructionCache      Local   3;
    26 NtQueryAttributesFile        Broker  2;
    27 NtQueryFullAttributesFile    Broker  2;
    28 NtQueryDirectoryFile         Broker  11;
    29 NtQueryDirectoryFileEx       Broker  10;
    30 NtDeleteFile                 Broker  1;
    31 NtFlushBuffersFile           Broker  2;
    32 NtQueryVolumeInformationFile Broker  5;
    33 NtDuplicateObject            Broker  7;
    34 NtQueryObject                Broker  5;
    35 NtSetInformationObject       Broker  4;
    36 NtLockFile                   Broker  10;
    37 NtUnlockFile                 Broker  5;
    38 MinwineLog                   Broker  2;
    // 39 retired: MinwineProcessStarted (typed host setup, M8a).
    // M6: synchronization objects, waits and threads (D69 to D75).
    40 NtCreateEvent                Broker  5;
    41 NtOpenEvent                  Broker  3;
    42 NtSetEvent                   Broker  2;
    43 NtResetEvent                 Broker  2;
    44 NtClearEvent                 Broker  1;
    45 NtPulseEvent                 Broker  2;
    46 NtQueryEvent                 Broker  5;
    47 NtSetEventBoostPriority      Broker  1;
    48 NtCreateMutant               Broker  4;
    49 NtOpenMutant                 Broker  3;
    50 NtReleaseMutant              Broker  2;
    51 NtQueryMutant                Broker  5;
    52 NtCreateSemaphore            Broker  5;
    53 NtOpenSemaphore              Broker  3;
    54 NtReleaseSemaphore           Broker  3;
    55 NtQuerySemaphore             Broker  5;
    56 NtWaitForSingleObject        Broker  3;
    57 NtWaitForMultipleObjects     Broker  5;
    58 NtSignalAndWaitForSingleObject Broker 4;
    59 NtCreateThreadEx             Local   11;
    // 60 retired: MinwineCreateThread (typed host setup, M8a).
    // 61 retired: MinwineThreadStart (typed host setup, M8a).
    62 NtTerminateThread            Broker  2;
    63 NtResumeThread               Broker  2;
    64 NtSuspendThread              Broker  2;
    65 NtOpenThread                 Broker  4;
    66 NtQueryInformationThread     Broker  5;
    67 NtSetInformationThread       Broker  4;
    68 NtDelayExecution             Local   2;
    69 NtYieldExecution             Local   0;
    70 NtWaitForAlertByThreadId     Local   2;
    71 NtAlertThreadByThreadId      Local   1;
    72 LdrShutdownThread            Local   0;
    73 LdrLockLoaderLock            Local   3;
    74 LdrUnlockLoaderLock          Local   2;
    // M8b: cancelling I/O on a handle (D114).
    75 NtCancelIoFileEx             Broker  3;
    // M8b: file sections and views (D170).
    76 NtCreateSection              Broker  7;
    77 NtOpenSection                Broker  3;
    78 NtMapViewOfSection           Local   10;
    79 NtUnmapViewOfSection         Local   2;
    80 NtFlushVirtualMemory         Local   4;
    // M9 private owned service and registered callback bridges (D230–D232).
    81 MinwinePlatformRequest       Local   4;
    82 MinwineCallback              Local   5;
    83 MinwineWindow                Local   3;
    // M9 Task 07: user APCs (D245).
    84 NtQueueApcThread             Local   5;
    // M9 Task 07 follow-up: the thread alert (D246).
    85 NtAlertThread                Broker  1;
    86 NtTestAlert                  Local   0;
    // M9 Task 07: ntdll takes the user APCs it calls itself (D249).
    87 MinwineNextUserApc           Local   1;
    // M9 Task 07: the APC dispatch frames on the stack, for an unhandled
    // exception (D252).
    88 MinwineUserApcFrame           Local   1;
    // M9 Task 08: waitable timers (D253). Set and cancel are `Local`: the
    // runtime's scheduler must hear of them.
    89 NtCreateTimer                Broker  4;
    90 NtOpenTimer                  Broker  3;
    91 NtSetTimer                   Local   7;
    92 NtCancelTimer                Local   2;
    // M9 Task 11: the calling thread's requests on a file (D261).
    93 NtCancelIoFile               Broker  2;
    // M9 Task 12: completion ports (D267).
    94 NtCreateIoCompletion         Broker  4;
    95 NtOpenIoCompletion           Broker  3;
    96 NtSetIoCompletion            Broker  5;
    97 NtSetIoCompletionEx          Broker  6;
    98 NtRemoveIoCompletion         Broker  5;
    99 NtRemoveIoCompletionEx       Broker  6;
    100 NtQueryIoCompletion         Broker  5;
    // M9 Task 14: application child processes (D278). The create call is
    // private and `Local`: the runtime launches the child.
    101 MinwineCreateProcess        Local   1;
    102 NtOpenProcess               Broker  4;
    103 NtGetNextProcess            Broker  5;
    // M9 Task 15: anonymous pipes and FSCTL_PIPE_PEEK (D282).
    104 NtCreateNamedPipeFile       Broker  14;
    105 NtFsControlFile             Broker  10;
    // M9 Task 16: directory change notifications (D297).
    106 NtNotifyChangeDirectoryFile   Broker  9;
    107 NtNotifyChangeDirectoryFileEx Broker  10;
    // M9 Task 19: the registry (D305 to D308).
    108 NtCreateKey                 Broker  7;
    109 NtOpenKey                   Broker  3;
    110 NtOpenKeyEx                 Broker  4;
    111 NtQueryKey                  Broker  5;
    112 NtEnumerateKey              Broker  6;
    113 NtQueryValueKey             Broker  6;
    114 NtEnumerateValueKey         Broker  6;
    115 NtSetValueKey               Broker  6;
    116 NtDeleteKey                 Broker  1;
    117 NtDeleteValueKey            Broker  2;
    118 NtFlushKey                  Broker  1;
    119 NtRenameKey                 Broker  2;
    120 NtSetInformationKey         Broker  4;
    121 NtQueryMultipleValueKey     Broker  6;
    122 NtNotifyChangeKey           Broker  10;
    123 NtNotifyChangeMultipleKeys  Broker  12;
    124 NtCreateKeyTransacted       Broker  8;
    125 NtLoadKey                   Broker  2;
    126 NtLoadKeyEx                 Broker  8;
    127 NtUnloadKey                 Broker  1;
    128 NtUnloadKeyEx               Broker  2;
    129 NtSaveKey                   Broker  2;
    130 NtSaveKeyEx                 Broker  3;
    131 NtRestoreKey                Broker  3;
    132 NtReplaceKey                Broker  3;
    133 NtCompactKeys               Broker  2;
    134 NtCompressKey               Broker  1;
    135 NtQueryOpenSubKeys          Broker  2;
    136 NtQueryOpenSubKeysEx        Broker  4;
    // Private: a key's security descriptor (D307), with
    // NtQuerySecurityObject's and NtSetSecurityObject's arguments.
    137 MinwineQueryKeySecurity     Broker  5;
    138 MinwineSetKeySecurity       Broker  3;
    // M9 Task 08 follow-up (D345): the timer rows Task 08 left. The query
    // and the sets are `Local`: they need the clocks, the scheduler or a
    // probe of their output before they change anything.
    139 NtQueryTimer                Local   5;
    140 NtSetTimerEx                Local   4;
    141 NtQueryTimerResolution      Broker  3;
    142 NtSetTimerResolution        Local   3;
    143 NtCreateTimer2              Broker  5;
    144 NtSetTimer2                 Local   4;
    145 NtCancelTimer2              Local   2;
    // M9 Task 07 follow-up (D349): the reopened APC rows.
    146 NtQueueApcThreadEx          Local   6;
    147 NtAlertResumeThread         Broker  2;
    // Cancel the synchronous request a thread waits in (D362; 148 at the
    // merge with D344 to D349, D364).
    148 NtCancelSynchronousIoFile   Broker  3;
    // The section queries (D445).
    149 NtQuerySection              Broker  5;
    // D543: read-only process tokens (150 to 152 at the merge with D445).
    150 NtOpenProcessToken          Broker  3;
    151 NtOpenProcessTokenEx        Broker  4;
    152 NtQueryInformationToken     Broker  5;
    // D575: \Device\CNG's random bytes (M9 Task 35).
    153 NtDeviceIoControlFile       Broker  10;
    // D651: the console's private operations (M9 Task 40 slice 2,
    // `nt_types::console`).
    154 MinwineConsole              Broker  7;
    // D730: write watches (M9 Task 52), on the VA manager.
    155 NtGetWriteWatch             Local   7;
    156 NtResetWriteWatch           Local   3;
    // D749: ws2_32's private operations (M9 Task 46, `nt_types::socket`).
    157 MinwineSocket               Broker  7;
    // D750: winhttp's private operations (M9 Task 46, `nt_types::http`).
    158 MinwineHttp                 Broker  7;
    // D754: vulkan-1.dll's one call (M10, `nt_types::vulkan`): command
    // index, argument block, result slot.
    159 MinwineVulkan               Local   3;
    // D777: the processor records and CPU sets (M10, The target program).
    160 NtQuerySystemInformationEx  Broker  6;
    // D778: powrprof's `ProcessorInformation`, `PROCESSOR_POWER_INFORMATION`
    // per processor (M10, The target program): level, output, length. ntdll's
    // `NtPowerInformation` stays unexported (wontfix, D436).
    161 MinwinePowerInformation     Broker  3;
    // 162 retired: MinwineSteam (D787), replaced by the generic
    // MinwineExtension (172, D837).
    // D792: another thread's context (M11, a target program): only a
    // thread that has not passed its start gate; ntdll answers for the
    // calling thread itself.
    163 NtGetContextThread          Broker  2;
    164 NtSetContextThread          Broker  2;
    // D798: the process token's privileges (M11, a target program) and job
    // objects that record their limits and kill their child processes
    // when the last handle closes.
    165 NtAdjustPrivilegesToken     Broker  6;
    166 NtCreateJobObject           Broker  3;
    167 NtOpenJobObject             Broker  3;
    168 NtAssignProcessToJobObject  Broker  2;
    169 NtSetInformationJobObject   Broker  4;
    170 NtQueryInformationJobObject Broker  5;
    // D832: a process-wide write barrier (M11, a target program Part I):
    // `membarrier` on the host's threads of the process.
    171 NtFlushProcessWriteBuffers  Local   0;
    // D837: a host extension the embedder registered (`nt_types::extension`):
    // extension id, operation, argument block, its size, result slot.
    172 MinwineExtension            Local   5;
    // D838: VirtualAlloc2's call (M11, a target program Part I's EOS SDK):
    // `Local`, on the VA manager, with its address requirements and NUMA
    // node parameters.
    173 NtAllocateVirtualMemoryEx   Local   7;
    // D844: an object's security descriptor (M11, a target program Part I's
    // GetNamedSecurityInfoW): keys as 137 and 138, files and directories.
    174 NtQuerySecurityObject       Broker  5;
    175 NtSetSecurityObject         Broker  3;
    // D921: msi.dll's package reads (M11, installer slice 3,
    // `nt_types::msi`): the shape and checks of MinwineHttp.
    176 MinwineMsi                  Broker  7;
    // D907: is a process in a job (M11, Clair Obscur's IsProcessInJob):
    // process, job (NULL: any job).
    177 NtIsProcessInJob            Broker  2;
    // D909: thread impersonation tokens and access checks (M11, Clair
    // Obscur's dbghelp: ImpersonateSelf, OpenThreadToken, AccessCheck).
    178 NtOpenThreadToken           Broker  4;
    179 NtOpenThreadTokenEx         Broker  5;
    180 NtImpersonateThread         Broker  3;
    181 NtAccessCheck               Broker  8;
    // D942: the host's HID collections, for setupapi's GUID_DEVINTERFACE_HID
    // sets (M11, Clair Obscur's DualSense, `nt_types::hid`): index, record,
    // its size.
    182 MinwineHidDevice            Broker  3;
    // D978: keyed events (M11, the PS PC SDK packer's ZwWaitForKeyedEvent),
    // as native run 50316184658 shows them on Windows 26100.
    183 NtCreateKeyedEvent          Broker  4;
    184 NtOpenKeyedEvent            Broker  3;
    185 NtWaitForKeyedEvent         Broker  4;
    186 NtReleaseKeyedEvent         Broker  4;
    // D984: the \KnownDlls object directory and its KnownDllPath link (M11,
    // the PS PC SDK packer's NtOpenSection(\KnownDlls\ntdll.dll)), as
    // native run 50474286286 shows them on Windows 26100.
    187 NtOpenDirectoryObject       Broker  3;
    188 NtQueryDirectoryObject      Broker  7;
    189 NtOpenSymbolicLinkObject    Broker  3;
    190 NtQuerySymbolicLinkObject   Broker  3;
    // D988 to D991: the PS PC SDK packer's four raw calls, as native run
    // 50495258775 shows them on Windows 26100. NtReadVirtualMemory and
    // NtCreateUserProcess run on the VA manager and the launcher.
    191 NtReadVirtualMemory         Local   5;
    192 NtGetNextThread             Broker  6;
    193 NtSetInformationProcess     Broker  4;
    194 NtCreateUserProcess         Local   11;
    // D1111, D1113: writing, locking and prefetching memory, ending a job
    // (M11, the kernel32 gaps). MinwineAdviseVirtualMemory is private: the
    // operations of Discard-, Offer- and ReclaimVirtualMemory
    // (`nt_types::procinfo::advise`): operation, base, size.
    200 NtWriteVirtualMemory        Local   5;
    201 NtLockVirtualMemory         Local   4;
    202 NtUnlockVirtualMemory       Local   4;
    203 NtSetInformationVirtualMemory Local 6;
    204 NtTerminateJobObject        Broker  2;
    205 MinwineAdviseVirtualMemory  Local   3;
    // D1300: tokens that can be copied, changed and compared, and access
    // checks by object type (M11, base-API package P05).
    220 NtDuplicateToken            Broker  6;
    221 NtSetInformationToken       Broker  4;
    222 NtFilterToken               Broker  6;
    223 NtAdjustGroupsToken         Broker  6;
    224 NtPrivilegeCheck            Broker  3;
    225 NtAccessCheckByType         Broker  11;
    226 NtAccessCheckByTypeResultList Broker 11;
    227 NtCompareTokens             Broker  3;
    228 NtImpersonateAnonymousToken Broker  1;
    // Object directories, symbolic links, private namespaces and whether two
    // handles are one object's (D1300).
    229 NtCreateDirectoryObjectEx   Broker  5;
    230 NtCreateSymbolicLinkObject  Broker  4;
    231 NtMakeTemporaryObject       Broker  1;
    232 NtMakePermanentObject       Broker  1;
    233 NtSetInformationSymbolicLink Broker 4;
    234 NtCreatePrivateNamespace    Broker  4;
    235 NtOpenPrivateNamespace      Broker  4;
    236 NtDeletePrivateNamespace    Broker  1;
    237 NtCompareObjects            Broker  2;
    // D1301: whole processes, and state change objects.
    238 NtSuspendProcess            Broker  1;
    239 NtResumeProcess             Broker  1;
    240 NtCreateProcessStateChange  Broker  5;
    241 NtChangeProcessState        Broker  6;
    242 NtCreateThreadStateChange   Broker  5;
    243 NtChangeThreadState         Broker  6;
    // The extended attributes of a file.
    244 NtQueryEaFile               Broker  9;
    245 NtSetEaFile                 Broker  4;
    246 NtCreateMailslotFile        Broker  8;
    // Reserve objects, a section made larger, sessions and activity
    // references.
    247 NtAllocateReserveObject     Broker  3;
    248 NtExtendSection             Broker  2;
    249 NtOpenSession               Broker  3;
    250 NtNotifyChangeSession       Broker  8;
    251 NtAcquireProcessActivityReference Broker 3;
    // D1326: debug objects. The NT layer talks to the other process, without
    // its lock.
    260 NtCreateDebugObject         Broker  4;
    261 NtDebugActiveProcess        Broker  2;
    262 NtDebugContinue             Broker  3;
    263 NtRemoveProcessDebug        Broker  2;
    264 NtSetInformationDebugObject Broker  5;
    265 NtWaitForDebugEvent         Broker  4;
    // ntdll's exception dispatcher asks this process's debugger (D1326).
    266 MinwineDebugReport          Local   3;
    // D1304: a volume's label; the DOS device names programs define and the
    // mounted folders (`nt_types::volume`).
    280 NtSetVolumeInformationFile  Broker  5;
    281 MinwineDosDevices           Broker  6;
    // D1661: gdi32's D3DKMT calls on shared GPU objects (`nt_types::gpushare`).
    290 MinwineGpuShare             Broker  2;
}

impl Sysno {
    /// Look up a number from a `RawCall`. Unknown numbers yield `None`, which
    /// the dispatcher turns into `STATUS_NOT_IMPLEMENTED`.
    pub fn from_raw(nr: u32) -> Option<Self> {
        match ROWS.get(nr as usize) {
            Some(&row) if row != 0 => Some(SYSCALLS[row as usize - 1].nr),
            _ => None,
        }
    }

    pub fn desc(self) -> &'static SyscallDesc {
        // The table is generated from the same macro input as the enum, so
        // every variant has exactly one row.
        &SYSCALLS[ROWS[self as usize] as usize - 1]
    }
}

/// The highest syscall number.
const MAX_NR: usize = {
    let mut max = 0;
    let mut i = 0;
    while i < SYSCALLS.len() {
        if SYSCALLS[i].nr as usize > max {
            max = SYSCALLS[i].nr as usize;
        }
        i += 1;
    }
    max
};

/// Each number's row in [`SYSCALLS`] plus 1 (0: no such number), built at
/// compile time: every gate call looks its number up, and a lookup reads
/// one entry instead of searching the table (D600).
const ROWS: [u16; MAX_NR + 1] = {
    let mut rows = [0u16; MAX_NR + 1];
    let mut i = 0;
    while i < SYSCALLS.len() {
        rows[SYSCALLS[i].nr as usize] = i as u16 + 1;
        i += 1;
    }
    rows
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table_is_consistent() {
        for (i, a) in SYSCALLS.iter().enumerate() {
            assert!(a.nr as u32 != 0, "0 is reserved as invalid");
            assert!(a.argc as usize <= MAX_ARGS, "{} has too many args", a.name);
            match a.class {
                Class::Broker => assert!(
                    a.name.starts_with("Nt") || a.name.starts_with("Minwine"),
                    "{} must be Nt* or Minwine*",
                    a.name
                ),
                Class::Local => assert!(
                    a.name.starts_with("Nt") || a.name.starts_with("Ldr") || a.name.starts_with("Minwine"),
                    "{} must be Nt*, Ldr* or Minwine*",
                    a.name
                ),
            }
            for b in &SYSCALLS[i + 1..] {
                assert_ne!(a.nr as u32, b.nr as u32, "duplicate number");
                assert_ne!(a.name, b.name, "duplicate name");
            }
        }
    }

    #[test]
    fn lookup() {
        assert_eq!(Sysno::from_raw(2), Some(Sysno::NtWriteFile));
        assert_eq!(Sysno::from_raw(0), None);
        for retired in [39, 60, 61] {
            assert_eq!(Sysno::from_raw(retired), None, "retired setup number");
        }
        assert_eq!(Sysno::from_raw(u32::MAX), None);
        assert_eq!(Sysno::NtWriteFile.desc().argc, 9);
        assert_eq!(Sysno::NtAllocateVirtualMemory.desc().class, Class::Local);
        // D170: appended after 75, the retired numbers untouched.
        assert_eq!(Sysno::from_raw(76), Some(Sysno::NtCreateSection));
        assert_eq!(Sysno::NtCreateSection.desc().class, Class::Broker);
        assert_eq!(Sysno::NtMapViewOfSection.desc().argc, 10);
        assert_eq!(Sysno::NtFlushVirtualMemory.desc().class, Class::Local);
        // D231: append-only private bridge entries, not retired slots.
        assert_eq!(Sysno::from_raw(81), Some(Sysno::MinwinePlatformRequest));
        assert_eq!(Sysno::from_raw(82), Some(Sysno::MinwineCallback));
        assert_eq!(Sysno::MinwinePlatformRequest.desc().argc, 4);
        assert_eq!(Sysno::MinwineCallback.desc().argc, 5);
        assert_eq!(Sysno::from_raw(83), Some(Sysno::MinwineWindow));
        // D245: appended after the private bridges.
        assert_eq!(Sysno::from_raw(84), Some(Sysno::NtQueueApcThread));
        assert_eq!(Sysno::NtQueueApcThread.desc().class, Class::Local);
        assert_eq!(Sysno::NtQueueApcThread.desc().argc, 5);
        // D246: appended after 84.
        assert_eq!(Sysno::from_raw(85), Some(Sysno::NtAlertThread));
        assert_eq!(Sysno::NtAlertThread.desc().class, Class::Broker);
        assert_eq!(Sysno::NtAlertThread.desc().argc, 1);
        assert_eq!(Sysno::from_raw(86), Some(Sysno::NtTestAlert));
        assert_eq!(Sysno::NtTestAlert.desc().class, Class::Local);
        assert_eq!(Sysno::NtTestAlert.desc().argc, 0);
        // D249: appended after 86.
        assert_eq!(Sysno::from_raw(87), Some(Sysno::MinwineNextUserApc));
        assert_eq!(Sysno::MinwineNextUserApc.desc().class, Class::Local);
        assert_eq!(Sysno::MinwineNextUserApc.desc().argc, 1);
        // D252: appended after 87.
        assert_eq!(Sysno::from_raw(88), Some(Sysno::MinwineUserApcFrame));
        assert_eq!(Sysno::MinwineUserApcFrame.desc().class, Class::Local);
        assert_eq!(Sysno::MinwineUserApcFrame.desc().argc, 1);
        // D253: appended after 88.
        assert_eq!(Sysno::from_raw(89), Some(Sysno::NtCreateTimer));
        assert_eq!(Sysno::NtCreateTimer.desc().class, Class::Broker);
        assert_eq!(Sysno::NtCreateTimer.desc().argc, 4);
        assert_eq!(Sysno::from_raw(90), Some(Sysno::NtOpenTimer));
        assert_eq!(Sysno::NtOpenTimer.desc().class, Class::Broker);
        assert_eq!(Sysno::NtOpenTimer.desc().argc, 3);
        assert_eq!(Sysno::from_raw(91), Some(Sysno::NtSetTimer));
        assert_eq!(Sysno::NtSetTimer.desc().class, Class::Local);
        assert_eq!(Sysno::NtSetTimer.desc().argc, 7);
        assert_eq!(Sysno::from_raw(92), Some(Sysno::NtCancelTimer));
        assert_eq!(Sysno::NtCancelTimer.desc().class, Class::Local);
        assert_eq!(Sysno::NtCancelTimer.desc().argc, 2);
        // D261: appended after 92.
        assert_eq!(Sysno::from_raw(93), Some(Sysno::NtCancelIoFile));
        assert_eq!(Sysno::NtCancelIoFile.desc().class, Class::Broker);
        assert_eq!(Sysno::NtCancelIoFile.desc().argc, 2);
        // D267: appended after 93.
        assert_eq!(Sysno::from_raw(94), Some(Sysno::NtCreateIoCompletion));
        assert_eq!(Sysno::NtCreateIoCompletion.desc().argc, 4);
        assert_eq!(Sysno::from_raw(99), Some(Sysno::NtRemoveIoCompletionEx));
        assert_eq!(Sysno::NtRemoveIoCompletionEx.desc().argc, 6);
        assert_eq!(Sysno::from_raw(100), Some(Sysno::NtQueryIoCompletion));
        assert_eq!(Sysno::NtQueryIoCompletion.desc().class, Class::Broker);
        // D278: appended after 100.
        assert_eq!(Sysno::from_raw(101), Some(Sysno::MinwineCreateProcess));
        assert_eq!(Sysno::MinwineCreateProcess.desc().class, Class::Local);
        assert_eq!(Sysno::from_raw(102), Some(Sysno::NtOpenProcess));
        assert_eq!(Sysno::NtOpenProcess.desc().argc, 4);
        assert_eq!(Sysno::from_raw(103), Some(Sysno::NtGetNextProcess));
        assert_eq!(Sysno::NtGetNextProcess.desc().argc, 5);
        // D282: appended after 103.
        assert_eq!(Sysno::from_raw(104), Some(Sysno::NtCreateNamedPipeFile));
        assert_eq!(Sysno::NtCreateNamedPipeFile.desc().class, Class::Broker);
        assert_eq!(Sysno::NtCreateNamedPipeFile.desc().argc, 14);
        assert_eq!(Sysno::from_raw(105), Some(Sysno::NtFsControlFile));
        assert_eq!(Sysno::NtFsControlFile.desc().argc, 10);
        // D297: appended after 105.
        assert_eq!(Sysno::from_raw(106), Some(Sysno::NtNotifyChangeDirectoryFile));
        assert_eq!(Sysno::NtNotifyChangeDirectoryFile.desc().class, Class::Broker);
        assert_eq!(Sysno::NtNotifyChangeDirectoryFile.desc().argc, 9);
        assert_eq!(Sysno::from_raw(107), Some(Sysno::NtNotifyChangeDirectoryFileEx));
        assert_eq!(Sysno::NtNotifyChangeDirectoryFileEx.desc().argc, 10);
        // D305 to D308: appended after 107.
        assert_eq!(Sysno::from_raw(108), Some(Sysno::NtCreateKey));
        assert_eq!(Sysno::NtCreateKey.desc().argc, 7);
        assert_eq!(Sysno::from_raw(122), Some(Sysno::NtNotifyChangeKey));
        assert_eq!(Sysno::NtNotifyChangeKey.desc().argc, 10);
        assert_eq!(Sysno::NtNotifyChangeMultipleKeys.desc().argc, 12);
        assert_eq!(Sysno::from_raw(136), Some(Sysno::NtQueryOpenSubKeysEx));
        assert_eq!(Sysno::from_raw(138), Some(Sysno::MinwineSetKeySecurity));
        assert_eq!(Sysno::from_raw(139), Some(Sysno::NtQueryTimer));
        assert_eq!(Sysno::NtSetTimerResolution.desc().class, Class::Local);
        assert_eq!(Sysno::from_raw(145), Some(Sysno::NtCancelTimer2));
        assert_eq!(Sysno::from_raw(146), Some(Sysno::NtQueueApcThreadEx));
        assert_eq!(Sysno::from_raw(147), Some(Sysno::NtAlertResumeThread));
        // D362, D364: appended after 147.
        assert_eq!(Sysno::from_raw(148), Some(Sysno::NtCancelSynchronousIoFile));
        assert_eq!(Sysno::NtCancelSynchronousIoFile.desc().argc, 3);
        assert_eq!(Sysno::from_raw(149), Some(Sysno::NtQuerySection));
        assert_eq!(Sysno::NtQuerySection.desc().argc, 5);
        // D543: appended after 149.
        assert_eq!(Sysno::from_raw(150), Some(Sysno::NtOpenProcessToken));
        assert_eq!(Sysno::from_raw(151), Some(Sysno::NtOpenProcessTokenEx));
        assert_eq!(Sysno::from_raw(152), Some(Sysno::NtQueryInformationToken));
        assert_eq!(Sysno::NtQueryInformationToken.desc().argc, 5);
        // D575: appended after 152.
        assert_eq!(Sysno::from_raw(153), Some(Sysno::NtDeviceIoControlFile));
        assert_eq!(Sysno::NtDeviceIoControlFile.desc().class, Class::Broker);
        assert_eq!(Sysno::NtDeviceIoControlFile.desc().argc, 10);
        // D651: appended after 153.
        assert_eq!(Sysno::from_raw(154), Some(Sysno::MinwineConsole));
        assert_eq!(Sysno::MinwineConsole.desc().class, Class::Broker);
        assert_eq!(Sysno::MinwineConsole.desc().argc, 7);
        // D730: appended after 154.
        assert_eq!(Sysno::from_raw(155), Some(Sysno::NtGetWriteWatch));
        assert_eq!(Sysno::NtGetWriteWatch.desc().class, Class::Local);
        assert_eq!(Sysno::NtGetWriteWatch.desc().argc, 7);
        assert_eq!(Sysno::from_raw(156), Some(Sysno::NtResetWriteWatch));
        assert_eq!(Sysno::NtResetWriteWatch.desc().class, Class::Local);
        assert_eq!(Sysno::NtResetWriteWatch.desc().argc, 3);
        assert_eq!(Sysno::from_raw(157), Some(Sysno::MinwineSocket));
        // D750: appended after 157.
        assert_eq!(Sysno::from_raw(158), Some(Sysno::MinwineHttp));
        assert_eq!(Sysno::MinwineHttp.desc().class, Class::Broker);
        assert_eq!(Sysno::MinwineHttp.desc().argc, 7);
        // D754: appended after 158.
        assert_eq!(Sysno::from_raw(159), Some(Sysno::MinwineVulkan));
        assert_eq!(Sysno::MinwineVulkan.desc().class, Class::Local);
        assert_eq!(Sysno::MinwineVulkan.desc().argc, 3);
        // D777, D778: appended after 159.
        assert_eq!(Sysno::from_raw(160), Some(Sysno::NtQuerySystemInformationEx));
        assert_eq!(Sysno::NtQuerySystemInformationEx.desc().class, Class::Broker);
        assert_eq!(Sysno::NtQuerySystemInformationEx.desc().argc, 6);
        assert_eq!(Sysno::from_raw(161), Some(Sysno::MinwinePowerInformation));
        assert_eq!(Sysno::MinwinePowerInformation.desc().class, Class::Broker);
        assert_eq!(Sysno::MinwinePowerInformation.desc().argc, 3);
        // D787's 162 is retired (D837): never reused.
        assert_eq!(Sysno::from_raw(162), None);
        // D792: appended after 162.
        assert_eq!(Sysno::from_raw(163), Some(Sysno::NtGetContextThread));
        assert_eq!(Sysno::from_raw(164), Some(Sysno::NtSetContextThread));
        assert_eq!(Sysno::NtGetContextThread.desc().class, Class::Broker);
        assert_eq!(Sysno::NtSetContextThread.desc().argc, 2);
        // D798: appended after 164.
        assert_eq!(Sysno::from_raw(165), Some(Sysno::NtAdjustPrivilegesToken));
        assert_eq!(Sysno::NtAdjustPrivilegesToken.desc().argc, 6);
        assert_eq!(Sysno::from_raw(166), Some(Sysno::NtCreateJobObject));
        assert_eq!(Sysno::from_raw(170), Some(Sysno::NtQueryInformationJobObject));
        assert_eq!(Sysno::NtQueryInformationJobObject.desc().class, Class::Broker);
        assert_eq!(Sysno::NtSetInformationJobObject.desc().argc, 4);
        // D832: appended after 170.
        assert_eq!(Sysno::from_raw(171), Some(Sysno::NtFlushProcessWriteBuffers));
        assert_eq!(Sysno::NtFlushProcessWriteBuffers.desc().class, Class::Local);
        assert_eq!(Sysno::NtFlushProcessWriteBuffers.desc().argc, 0);
        // D837: appended after 171.
        assert_eq!(Sysno::from_raw(172), Some(Sysno::MinwineExtension));
        assert_eq!(Sysno::MinwineExtension.desc().class, Class::Local);
        assert_eq!(Sysno::MinwineExtension.desc().argc, 5);
        // D838: appended after 172.
        assert_eq!(Sysno::from_raw(173), Some(Sysno::NtAllocateVirtualMemoryEx));
        assert_eq!(Sysno::NtAllocateVirtualMemoryEx.desc().class, Class::Local);
        assert_eq!(Sysno::NtAllocateVirtualMemoryEx.desc().argc, 7);
        // D844: appended after 173.
        assert_eq!(Sysno::from_raw(174), Some(Sysno::NtQuerySecurityObject));
        assert_eq!(Sysno::NtQuerySecurityObject.desc().class, Class::Broker);
        assert_eq!(Sysno::NtQuerySecurityObject.desc().argc, 5);
        assert_eq!(Sysno::from_raw(175), Some(Sysno::NtSetSecurityObject));
        assert_eq!(Sysno::NtSetSecurityObject.desc().argc, 3);
        // D921: appended after 175.
        assert_eq!(Sysno::from_raw(176), Some(Sysno::MinwineMsi));
        assert_eq!(Sysno::MinwineMsi.desc().class, Class::Broker);
        assert_eq!(Sysno::MinwineMsi.desc().argc, 7);
        // D907: appended after 176.
        assert_eq!(Sysno::from_raw(177), Some(Sysno::NtIsProcessInJob));
        assert_eq!(Sysno::NtIsProcessInJob.desc().class, Class::Broker);
        assert_eq!(Sysno::NtIsProcessInJob.desc().argc, 2);
        // D909: appended after 177.
        assert_eq!(Sysno::from_raw(178), Some(Sysno::NtOpenThreadToken));
        assert_eq!(Sysno::NtOpenThreadToken.desc().argc, 4);
        assert_eq!(Sysno::from_raw(179), Some(Sysno::NtOpenThreadTokenEx));
        assert_eq!(Sysno::NtOpenThreadTokenEx.desc().argc, 5);
        assert_eq!(Sysno::from_raw(180), Some(Sysno::NtImpersonateThread));
        assert_eq!(Sysno::NtImpersonateThread.desc().argc, 3);
        assert_eq!(Sysno::from_raw(181), Some(Sysno::NtAccessCheck));
        assert_eq!(Sysno::NtAccessCheck.desc().class, Class::Broker);
        assert_eq!(Sysno::NtAccessCheck.desc().argc, 8);
        // D942: appended after 181.
        assert_eq!(Sysno::from_raw(182), Some(Sysno::MinwineHidDevice));
        assert_eq!(Sysno::MinwineHidDevice.desc().class, Class::Broker);
        assert_eq!(Sysno::MinwineHidDevice.desc().argc, 3);
        // D978: appended after 182.
        assert_eq!(Sysno::from_raw(183), Some(Sysno::NtCreateKeyedEvent));
        assert_eq!(Sysno::from_raw(184), Some(Sysno::NtOpenKeyedEvent));
        assert_eq!(Sysno::from_raw(185), Some(Sysno::NtWaitForKeyedEvent));
        assert_eq!(Sysno::from_raw(186), Some(Sysno::NtReleaseKeyedEvent));
        assert_eq!(Sysno::NtWaitForKeyedEvent.desc().class, Class::Broker);
        assert_eq!(Sysno::NtReleaseKeyedEvent.desc().argc, 4);
        // D984: appended after 186.
        assert_eq!(Sysno::from_raw(187), Some(Sysno::NtOpenDirectoryObject));
        assert_eq!(Sysno::from_raw(188), Some(Sysno::NtQueryDirectoryObject));
        assert_eq!(Sysno::from_raw(189), Some(Sysno::NtOpenSymbolicLinkObject));
        assert_eq!(Sysno::from_raw(190), Some(Sysno::NtQuerySymbolicLinkObject));
        assert_eq!(Sysno::NtQueryDirectoryObject.desc().argc, 7);
        assert_eq!(Sysno::NtQuerySymbolicLinkObject.desc().class, Class::Broker);
        // D988 to D991: appended after 190.
        assert_eq!(Sysno::from_raw(191), Some(Sysno::NtReadVirtualMemory));
        assert_eq!(Sysno::from_raw(192), Some(Sysno::NtGetNextThread));
        assert_eq!(Sysno::from_raw(193), Some(Sysno::NtSetInformationProcess));
        assert_eq!(Sysno::from_raw(194), Some(Sysno::NtCreateUserProcess));
        assert_eq!(Sysno::NtReadVirtualMemory.desc().class, Class::Local);
        assert_eq!(Sysno::NtCreateUserProcess.desc().argc, 11);
        // D1111, D1113: appended from 200.
        assert_eq!(Sysno::from_raw(200), Some(Sysno::NtWriteVirtualMemory));
        assert_eq!(Sysno::NtWriteVirtualMemory.desc().class, Class::Local);
        assert_eq!(Sysno::NtSetInformationVirtualMemory.desc().argc, 6);
        assert_eq!(Sysno::from_raw(204), Some(Sysno::NtTerminateJobObject));
        assert_eq!(Sysno::NtTerminateJobObject.desc().class, Class::Broker);
        assert_eq!(Sysno::from_raw(205), Some(Sysno::MinwineAdviseVirtualMemory));
        assert_eq!(Sysno::from_raw(206), None);
        // D1300: from 220.
        assert_eq!(Sysno::from_raw(220), Some(Sysno::NtDuplicateToken));
        assert_eq!(Sysno::from_raw(228), Some(Sysno::NtImpersonateAnonymousToken));
        assert_eq!(Sysno::NtAccessCheckByTypeResultList.desc().argc, 11);
    }

    #[test]
    fn raw_call_roundtrip() {
        let c = RawCall::new(Sysno::NtClose, &[0x44]);
        assert_eq!(c.argc, 1);
        assert_eq!(RawCall::from_bytes(&c.to_bytes()), c);
        assert_eq!(core::mem::size_of::<RawCall>(), RawCall::SIZE);
    }
}
