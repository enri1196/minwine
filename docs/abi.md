# Guest ABI

Everything the guest can observe and depend on. Changing any of it is an
ABI break: update this file and `docs/decisions/README.md` in the same change.
`crates/nt-types` is the source of truth for the values; this file explains
them.

M8a uses one host process with in-process NT dispatch and guarded direct
memory copies (D92–D96). `Broker` remains an internal syscall routing label,
not a process or security boundary. NT-layer IDs and standard handles pass as
host types; PEB publication, thread registration, rollback and suspended start
gates use host methods. The ring, bootstrap wire format and transport slots
are removed. Public syscall numbers and guest-observable thread behavior are
unchanged; retired private setup numbers remain reserved. Failed guest copies
return access-violation errors; partial writes are not transactional.

## Launcher terminal-status channel (M8a, D94)

`minwine run --status-fd N ...` optionally writes one record
on an inherited writable nonblocking pipe/FIFO, N >= 3. The CLI retains a
CLOEXEC duplicate and leaves the original descriptor and its flags alone.
Keep that shared open-file description nonblocking until the child exits.
Close launcher write ends after spawn to allow EOF.

| Offset | Size | Value |
|---:|---:|---|
| 0 | 4 | ASCII `MWST` |
| 4 | 2 | u16 version, 1 |
| 6 | 2 | u16 record length, 16 |
| 8 | 4 | u32 kind: 1 guest, 2 fatal fault, 3 host panic, 4 startup failure |
| 12 | 4 | u32 full terminal NTSTATUS |

All integer fields are little-endian. Select the first terminal outcome once;
publish it with one nonblocking write smaller than PIPE_BUF. A closed/full
channel or interrupted publication leaves no record, with no retry. Validate
exact length, magic, version and kind. Absence or invalid bytes are not an NT
status. Inspect host wait status as well: a host signal death remains distinct
even if bytes arrived before that signal; SIGKILL cannot publish a record.
Guest/fatal/panic Unix exit codes still contain the selected low eight bits.
Startup errors preserve existing Unix codes 1/2; kind 4 retains an NT startup
error where available, otherwise STATUS_UNSUCCESSFUL. CLI parse/descriptor
validation failures produce no record. Ordinary runs add no output to guest
stdout/stderr. See D94 for ownership and failure details.

## Syscall numbers

Our own numbers (`nt_types::SYSCALLS`), unrelated to Windows' per-build
numbers. Never renumber or reuse a number. `cargo xtask api-status --check`
verifies that every `Nt*` name is a real syscall of 10.0.26100 (D596), that
every `Ldr*` name (the loader's `Local` calls, D47) is an ntdll export, and
that a `Minwine*` name (a runtime-private call with no Windows counterpart,
D54, D65) is not exported by our ntdll; it may be `Local` or `Broker`.
It also compares this table with `nt_types::SYSCALLS`, row for row (D828);
a retired number stays as a `reserved (retired <name>)` row.

| nr | syscall | class | argc |
|---:|---|---|---:|
| 1 | NtTerminateProcess | Broker | 2 |
| 2 | NtWriteFile | Broker | 9 |
| 3 | NtReadFile | Broker | 9 |
| 4 | NtCreateFile | Broker | 11 |
| 5 | NtClose | Broker | 1 |
| 6 | NtQueryInformationFile | Broker | 5 |
| 7 | NtSetInformationFile | Broker | 5 |
| 8 | NtQueryInformationProcess | Broker | 5 |
| 9 | NtQuerySystemInformation | Broker | 4 |
| 10 | NtAllocateVirtualMemory | Local | 6 |
| 11 | NtFreeVirtualMemory | Local | 4 |
| 12 | NtProtectVirtualMemory | Local | 5 |
| 13 | NtQueryVirtualMemory | Local | 6 |
| 14 | NtOpenFile | Broker | 6 |
| 15 | LdrLoadDll | Local | 4 |
| 16 | LdrGetDllHandle | Local | 4 |
| 17 | LdrGetProcedureAddress | Local | 4 |
| 18 | LdrUnloadDll | Local | 1 |
| 19 | LdrShutdownProcess | Local | 0 |
| 20 | LdrAddRefDll | Local | 2 |
| 21 | LdrDisableThreadCalloutsForDll | Local | 1 |
| 22 | MinwineFailClosedThunk | Local | 1 |
| 23 | NtQuerySystemTime | Local | 1 |
| 24 | NtQueryPerformanceCounter | Local | 2 |
| 25 | NtFlushInstructionCache | Local | 3 |
| 26 | NtQueryAttributesFile | Broker | 2 |
| 27 | NtQueryFullAttributesFile | Broker | 2 |
| 28 | NtQueryDirectoryFile | Broker | 11 |
| 29 | NtQueryDirectoryFileEx | Broker | 10 |
| 30 | NtDeleteFile | Broker | 1 |
| 31 | NtFlushBuffersFile | Broker | 2 |
| 32 | NtQueryVolumeInformationFile | Broker | 5 |
| 33 | NtDuplicateObject | Broker | 7 |
| 34 | NtQueryObject | Broker | 5 |
| 35 | NtSetInformationObject | Broker | 4 |
| 36 | NtLockFile | Broker | 10 |
| 37 | NtUnlockFile | Broker | 5 |
| 38 | MinwineLog | Broker | 2 |
| 39 | reserved (retired MinwineProcessStarted) | — | — |
| 40 | NtCreateEvent | Broker | 5 |
| 41 | NtOpenEvent | Broker | 3 |
| 42 | NtSetEvent | Broker | 2 |
| 43 | NtResetEvent | Broker | 2 |
| 44 | NtClearEvent | Broker | 1 |
| 45 | NtPulseEvent | Broker | 2 |
| 46 | NtQueryEvent | Broker | 5 |
| 47 | NtSetEventBoostPriority | Broker | 1 |
| 48 | NtCreateMutant | Broker | 4 |
| 49 | NtOpenMutant | Broker | 3 |
| 50 | NtReleaseMutant | Broker | 2 |
| 51 | NtQueryMutant | Broker | 5 |
| 52 | NtCreateSemaphore | Broker | 5 |
| 53 | NtOpenSemaphore | Broker | 3 |
| 54 | NtReleaseSemaphore | Broker | 3 |
| 55 | NtQuerySemaphore | Broker | 5 |
| 56 | NtWaitForSingleObject | Broker | 3 |
| 57 | NtWaitForMultipleObjects | Broker | 5 |
| 58 | NtSignalAndWaitForSingleObject | Broker | 4 |
| 59 | NtCreateThreadEx | Local | 11 |
| 60 | reserved (retired MinwineCreateThread) | — | — |
| 61 | reserved (retired MinwineThreadStart) | — | — |
| 62 | NtTerminateThread | Broker | 2 |
| 63 | NtResumeThread | Broker | 2 |
| 64 | NtSuspendThread | Broker | 2 |
| 65 | NtOpenThread | Broker | 4 |
| 66 | NtQueryInformationThread | Broker | 5 |
| 67 | NtSetInformationThread | Broker | 4 |
| 68 | NtDelayExecution | Local | 2 |
| 69 | NtYieldExecution | Local | 0 |
| 70 | NtWaitForAlertByThreadId | Local | 2 |
| 71 | NtAlertThreadByThreadId | Local | 1 |
| 72 | LdrShutdownThread | Local | 0 |
| 73 | LdrLockLoaderLock | Local | 3 |
| 74 | LdrUnlockLoaderLock | Local | 2 |
| 75 | NtCancelIoFileEx | Broker | 3 |
| 76 | NtCreateSection | Broker | 7 |
| 77 | NtOpenSection | Broker | 3 |
| 78 | NtMapViewOfSection | Local | 10 |
| 79 | NtUnmapViewOfSection | Local | 2 |
| 80 | NtFlushVirtualMemory | Local | 4 |
| 81 | MinwinePlatformRequest | Local | 4 |
| 82 | MinwineCallback | Local | 5 |
| 83 | MinwineWindow | Local | 3 |
| 84 | NtQueueApcThread | Local | 5 |
| 85 | NtAlertThread | Broker | 1 |
| 86 | NtTestAlert | Local | 0 |
| 87 | MinwineNextUserApc | Local | 1 |
| 88 | MinwineUserApcFrame | Local | 1 |
| 89 | NtCreateTimer | Broker | 4 |
| 90 | NtOpenTimer | Broker | 3 |
| 91 | NtSetTimer | Local | 7 |
| 92 | NtCancelTimer | Local | 2 |
| 93 | NtCancelIoFile | Broker | 2 |
| 94 | NtCreateIoCompletion | Broker | 4 |
| 95 | NtOpenIoCompletion | Broker | 3 |
| 96 | NtSetIoCompletion | Broker | 5 |
| 97 | NtSetIoCompletionEx | Broker | 6 |
| 98 | NtRemoveIoCompletion | Broker | 5 |
| 99 | NtRemoveIoCompletionEx | Broker | 6 |
| 100 | NtQueryIoCompletion | Broker | 5 |
| 101 | MinwineCreateProcess | Local | 1 |
| 102 | NtOpenProcess | Broker | 4 |
| 103 | NtGetNextProcess | Broker | 5 |
| 104 | NtCreateNamedPipeFile | Broker | 14 |
| 105 | NtFsControlFile | Broker | 10 |
| 106 | NtNotifyChangeDirectoryFile | Broker | 9 |
| 107 | NtNotifyChangeDirectoryFileEx | Broker | 10 |
| 108 | NtCreateKey | Broker | 7 |
| 109 | NtOpenKey | Broker | 3 |
| 110 | NtOpenKeyEx | Broker | 4 |
| 111 | NtQueryKey | Broker | 5 |
| 112 | NtEnumerateKey | Broker | 6 |
| 113 | NtQueryValueKey | Broker | 6 |
| 114 | NtEnumerateValueKey | Broker | 6 |
| 115 | NtSetValueKey | Broker | 6 |
| 116 | NtDeleteKey | Broker | 1 |
| 117 | NtDeleteValueKey | Broker | 2 |
| 118 | NtFlushKey | Broker | 1 |
| 119 | NtRenameKey | Broker | 2 |
| 120 | NtSetInformationKey | Broker | 4 |
| 121 | NtQueryMultipleValueKey | Broker | 6 |
| 122 | NtNotifyChangeKey | Broker | 10 |
| 123 | NtNotifyChangeMultipleKeys | Broker | 12 |
| 124 | NtCreateKeyTransacted | Broker | 8 |
| 125 | NtLoadKey | Broker | 2 |
| 126 | NtLoadKeyEx | Broker | 8 |
| 127 | NtUnloadKey | Broker | 1 |
| 128 | NtUnloadKeyEx | Broker | 2 |
| 129 | NtSaveKey | Broker | 2 |
| 130 | NtSaveKeyEx | Broker | 3 |
| 131 | NtRestoreKey | Broker | 3 |
| 132 | NtReplaceKey | Broker | 3 |
| 133 | NtCompactKeys | Broker | 2 |
| 134 | NtCompressKey | Broker | 1 |
| 135 | NtQueryOpenSubKeys | Broker | 2 |
| 136 | NtQueryOpenSubKeysEx | Broker | 4 |
| 137 | MinwineQueryKeySecurity | Broker | 5 |
| 138 | MinwineSetKeySecurity | Broker | 3 |
| 139 | NtQueryTimer | Local | 5 |
| 140 | NtSetTimerEx | Local | 4 |
| 141 | NtQueryTimerResolution | Broker | 3 |
| 142 | NtSetTimerResolution | Local | 3 |
| 143 | NtCreateTimer2 | Broker | 5 |
| 144 | NtSetTimer2 | Local | 4 |
| 145 | NtCancelTimer2 | Local | 2 |
| 146 | NtQueueApcThreadEx | Local | 6 |
| 147 | NtAlertResumeThread | Broker | 2 |
| 148 | NtCancelSynchronousIoFile | Broker | 3 |
| 149 | NtQuerySection | Broker | 5 |
| 150 | NtOpenProcessToken | Broker | 3 |
| 151 | NtOpenProcessTokenEx | Broker | 4 |
| 152 | NtQueryInformationToken | Broker | 5 |
| 153 | NtDeviceIoControlFile | Broker | 10 |
| 154 | MinwineConsole | Broker | 7 |
| 155 | NtGetWriteWatch | Local | 7 |
| 156 | NtResetWriteWatch | Local | 3 |
| 157 | MinwineSocket | Broker | 7 |
| 158 | MinwineHttp | Broker | 7 |
| 159 | MinwineVulkan | Local | 3 |
| 160 | NtQuerySystemInformationEx | Broker | 6 |
| 161 | MinwinePowerInformation | Broker | 3 |
| 163 | NtGetContextThread | Broker | 2 |
| 164 | NtSetContextThread | Broker | 2 |
| 165 | NtAdjustPrivilegesToken | Broker | 6 |
| 166 | NtCreateJobObject | Broker | 3 |
| 167 | NtOpenJobObject | Broker | 3 |
| 168 | NtAssignProcessToJobObject | Broker | 2 |
| 169 | NtSetInformationJobObject | Broker | 4 |
| 170 | NtQueryInformationJobObject | Broker | 5 |
| 171 | NtFlushProcessWriteBuffers | Local | 0 |
| 172 | MinwineExtension | Local | 5 |
| 173 | NtAllocateVirtualMemoryEx | Local | 7 |
| 174 | NtQuerySecurityObject | Broker | 5 |
| 175 | NtSetSecurityObject | Broker | 3 |
| 176 | MinwineMsi | Broker | 7 |
| 177 | NtIsProcessInJob | Broker | 2 |
| 178 | NtOpenThreadToken | Broker | 4 |
| 179 | NtOpenThreadTokenEx | Broker | 5 |
| 180 | NtImpersonateThread | Broker | 3 |
| 181 | NtAccessCheck | Broker | 8 |
| 182 | MinwineHidDevice | Broker | 3 |
| 183 | NtCreateKeyedEvent | Broker | 4 |
| 184 | NtOpenKeyedEvent | Broker | 3 |
| 185 | NtWaitForKeyedEvent | Broker | 4 |
| 186 | NtReleaseKeyedEvent | Broker | 4 |
| 187 | NtOpenDirectoryObject | Broker | 3 |
| 188 | NtQueryDirectoryObject | Broker | 7 |
| 189 | NtOpenSymbolicLinkObject | Broker | 3 |
| 190 | NtQuerySymbolicLinkObject | Broker | 3 |
| 191 | NtReadVirtualMemory | Local | 5 |
| 192 | NtGetNextThread | Broker | 6 |
| 193 | NtSetInformationProcess | Broker | 4 |
| 194 | NtCreateUserProcess | Local | 11 |
| 200 | NtWriteVirtualMemory | Local | 5 |
| 201 | NtLockVirtualMemory | Local | 4 |
| 202 | NtUnlockVirtualMemory | Local | 4 |
| 203 | NtSetInformationVirtualMemory | Local | 6 |
| 204 | NtTerminateJobObject | Broker | 2 |
| 205 | MinwineAdviseVirtualMemory | Local | 3 |
| 220 | NtDuplicateToken | Broker | 6 |
| 221 | NtSetInformationToken | Broker | 4 |
| 222 | NtFilterToken | Broker | 6 |
| 223 | NtAdjustGroupsToken | Broker | 6 |
| 224 | NtPrivilegeCheck | Broker | 3 |
| 225 | NtAccessCheckByType | Broker | 11 |
| 226 | NtAccessCheckByTypeResultList | Broker | 11 |
| 227 | NtCompareTokens | Broker | 3 |
| 228 | NtImpersonateAnonymousToken | Broker | 1 |
| 229 | NtCreateDirectoryObjectEx | Broker | 5 |
| 230 | NtCreateSymbolicLinkObject | Broker | 4 |
| 231 | NtMakeTemporaryObject | Broker | 1 |
| 232 | NtMakePermanentObject | Broker | 1 |
| 233 | NtSetInformationSymbolicLink | Broker | 4 |
| 234 | NtCreatePrivateNamespace | Broker | 4 |
| 235 | NtOpenPrivateNamespace | Broker | 4 |
| 236 | NtDeletePrivateNamespace | Broker | 1 |
| 237 | NtCompareObjects | Broker | 2 |
| 238 | NtSuspendProcess | Broker | 1 |
| 239 | NtResumeProcess | Broker | 1 |
| 240 | NtCreateProcessStateChange | Broker | 5 |
| 241 | NtChangeProcessState | Broker | 6 |
| 242 | NtCreateThreadStateChange | Broker | 5 |
| 243 | NtChangeThreadState | Broker | 6 |
| 244 | NtQueryEaFile | Broker | 9 |
| 245 | NtSetEaFile | Broker | 4 |
| 246 | NtCreateMailslotFile | Broker | 8 |
| 247 | NtAllocateReserveObject | Broker | 3 |
| 248 | NtExtendSection | Broker | 2 |
| 249 | NtOpenSession | Broker | 3 |
| 250 | NtNotifyChangeSession | Broker | 8 |
| 251 | NtAcquireProcessActivityReference | Broker | 3 |
| 260 | NtCreateDebugObject | Broker | 4 |
| 261 | NtDebugActiveProcess | Broker | 2 |
| 262 | NtDebugContinue | Broker | 3 |
| 263 | NtRemoveProcessDebug | Broker | 2 |
| 264 | NtSetInformationDebugObject | Broker | 5 |
| 265 | NtWaitForDebugEvent | Broker | 4 |
| 266 | MinwineDebugReport | Local | 3 |
| 280 | NtSetVolumeInformationFile | Broker | 5 |
| 281 | MinwineDosDevices | Broker | 6 |
| 290 | MinwineGpuShare | Broker | 2 |

Number 162 (`MinwineSteam`, D787) is retired (D837): it is not in the
table, decodes as unknown, and is never reused.

Numbers 94 to 100 are the completion-port calls ("M9 completion ports and
thread-pool I/O" below).

The classes of `NtQueryInformationProcess`, `NtQuerySystemInformation`,
`NtQueryInformationThread` and `NtQuerySystemInformationEx` are rows of
`crates/nt-types/src/classes.rs` (D1645): lengths, alignment, order of checks,
rights and statuses, for each width. The paragraphs below say what some of
them answer.

`NtQuerySystemInformationEx` (160, D777) has, with
phnt's numbers: `SystemLogicalProcessorAndGroupInformation`
(107; the input a 4-byte `LOGICAL_PROCESSOR_RELATIONSHIP`, the output
`SYSTEM_LOGICAL_PROCESSOR_INFORMATION_EX` records with one group) and
`SystemCpuSetInformation` (175; the input an 8-byte process handle, NULL
allowed, the output a 32-byte `SYSTEM_CPU_SET_INFORMATION` per processor). A
short buffer is `STATUS_INFO_LENGTH_MISMATCH` (107) or
`STATUS_BUFFER_TOO_SMALL` (175) with the length needed; an unknown
relationship is `STATUS_UNSUCCESSFUL` (D781), a wrong input length
`STATUS_INVALID_PARAMETER`.
The records' layout is `nt_types::abi`'s `ProcessorRelationship`,
`NumaNodeRelationship`, `CacheRelationship`, `GroupRelationship` and
`SystemCpuSetInformation`. Two more classes (D1107, phnt's numbers) take a
2-byte processor group and give a `ULONG64` per processor:
`SystemProcessorIdleCycleTimeInformation` (83) and
`SystemProcessorCycleTimeInformation` (108, interrupts and DPCs). A group
other than 0 is `STATUS_INVALID_PARAMETER`.

`NtFlushProcessWriteBuffers()` (171, D832) takes no arguments and returns
`STATUS_SUCCESS` once every thread of the process has passed a memory
barrier: the runtime calls the host's `membarrier` (private expedited,
registered at the first call; global, then a fence, where the host lacks
it). `NtQuerySystemInformation` answers `SystemProcessInformation` (5,
D832): one `SYSTEM_PROCESS_INFORMATION` (256 bytes, `nt_types::abi`'s
`SystemProcessInformation`) per process, each followed by its
`SYSTEM_THREAD_INFORMATION`s (80 bytes) and its NUL-terminated name, the
entry padded to 8 bytes and `NextEntryOffset` 0 on the last. The list is
the idle process (pid 0, no name), `System` (pid 4), then the live members
of the prefix's process family; only the calling process's entry carries
threads, a handle count and times. A buffer too small is
`STATUS_INFO_LENGTH_MISMATCH` with the length needed in `ReturnLength`.
`NtQueryInformationProcess` answers `ProcessHandleCount` (20, D832): a
4-byte count of the process's handles, or 8 bytes (the count twice, no
high watermark kept; `ReturnLength` is 4 for both, D1645); another length
`STATUS_INFO_LENGTH_MISMATCH`.

`NtAllocateVirtualMemoryEx(ProcessHandle, *BaseAddress, *RegionSize,
AllocationType, PageProtection, ExtendedParameters, ParameterCount)` (173,
D838) is `NtAllocateVirtualMemory` with ZeroBits 0 and an array of 16-byte
`MEM_EXTENDED_PARAMETER`s (a type in the low 8 bits of the first word, the
other 56 bits reserved, then the value). The call is `Local`: the runtime
copies the array in, at most 16 entries.

- **AddressRequirements (1)**: a pointer to a 24-byte
  `MEM_ADDRESS_REQUIREMENTS` (lowest start, highest end, alignment; 0 is
  "none" for each), copied in; NULL is `STATUS_ACCESS_VIOLATION`. With it
  the base must be NULL, the lowest address a multiple of 64 KiB, the
  highest one less than a multiple of 64 KiB and at most
  0x7FFF_FFFE_FFFF, the lowest below the highest, the alignment a power of
  two of at least 64 KiB, and the window at least the size; otherwise
  `STATUS_INVALID_PARAMETER`. The reservation is the lowest free base in
  the window on the alignment (the guest range ends at 64 TiB);
  `STATUS_NO_MEMORY` when none is free.
- **NumaNode (2)**: a node the processor records name (D777); another
  node or a value past 32 bits `STATUS_INVALID_PARAMETER`. Memory has no
  node affinity.
- **AttributeFlags (5)**: 0 is taken; other flags, and the partition (3),
  user-physical (4) and image-machine (6) parameters, are
  `STATUS_NOT_SUPPORTED`.
- **Shape**: type 0 or 7 and up, reserved bits, a type given twice, or a
  count with a NULL array are `STATUS_INVALID_PARAMETER`.
- **Placeholders**: `MEM_RESERVE_PLACEHOLDER` (0x40000) without
  `MEM_RESERVE`, with `MEM_COMMIT` or with a protection other than
  `PAGE_NOACCESS` is `STATUS_INVALID_PARAMETER`; a valid placeholder
  request, and `MEM_REPLACE_PLACEHOLDER` (0x4000), are
  `STATUS_NOT_SUPPORTED` (minwine has no placeholders).

`NtIsProcessInJob(ProcessHandle, JobHandle)` (177, D907) answers
`STATUS_PROCESS_IN_JOB` (0x124) or `STATUS_PROCESS_NOT_IN_JOB` (0x123),
both success statuses (phnt's names and values, not observed). The process
handle needs `PROCESS_QUERY_LIMITED_INFORMATION`, a job handle
`JOB_OBJECT_QUERY` (`STATUS_ACCESS_DENIED` otherwise); a NULL job asks
whether the process is in any job. The process is the caller or a child
the caller created (another family member is `STATUS_NOT_SUPPORTED`).
`NtQueryInformationThread` answers `ThreadTimes` (1, D907): a 32-byte
`KERNEL_USER_TIMES` with the thread's creation time, its exit time (0
while it runs) and its kernel and user time, read from the host thread's
`/proc` entry; another length is `STATUS_INFO_LENGTH_MISMATCH`.

The scheduling classes of D1107 (phnt's numbers, statuses inferred). All
are recorded, none is applied to the host:

| class | call | information |
|---|---|---|
| thread 23 `ThreadCycleTime` | query, limited right | accumulated cycles, the counter now (16 bytes) |
| thread 24 `ThreadPagePriority` | query, set | `ULONG` 1 to 5, 5 at first |
| thread 39 `ThreadSelectedCpuSets` | query, set, limited rights | a processor mask (8 bytes), 0 for none |
| thread 42 `ThreadDynamicCodePolicyInfo` | query | `ULONG` 0 |
| process 38 `ProcessCycleTime` | query, limited right | as thread 23; a child's too |
| process 45 `ProcessAffinityUpdateMode` | query, set | `ULONG` 0 or 1; 1 after a 0 was set is `STATUS_ACCESS_DENIED` |
| process 47 `ProcessGroupInformation` | query, limited right | a `USHORT` 0; a child's too; no room is `STATUS_BUFFER_TOO_SMALL` with the length needed |
| process 66 `ProcessDefaultCpuSetsInformation` | query, set, limited rights | as thread 39 |

Keyed events (183 to 186, D978), as native run 50316184658 shows them on
Windows 26100. `NtWaitForKeyedEvent(Handle, Key, Alertable, Timeout)` and
`NtReleaseKeyedEvent` check the key's low bit first
(`STATUS_INVALID_PARAMETER_1`, even with a bad handle or timeout pointer),
then the timeout pointer (`STATUS_ACCESS_VIOLATION`), then the handle:
not open `STATUS_INVALID_HANDLE`, a pseudo-handle or another type
`STATUS_OBJECT_TYPE_MISMATCH`, a wait without `KEYEDEVENT_WAIT` (1) or a
release without `KEYEDEVENT_WAKE` (2) `STATUS_ACCESS_DENIED`. A wait
pairs with a release on the same key: whichever comes first blocks until
the other comes (both `STATUS_SUCCESS`) or its timeout passes
(`STATUS_TIMEOUT`, leaving nothing behind); an alertable one ends for user
APCs as the other waits do. A NULL handle is the system keyed event,
`\KernelObjects\CritSecOutOfMemoryEvent`, one per process in minwine
(Windows pairs only threads of one process; inferred). Opening that name
grants `KEYEDEVENT_WAIT`, `KEYEDEVENT_WAKE` and `READ_CONTROL` at most
(`KEYEDEVENT_ALL_ACCESS | SYNCHRONIZE` is `STATUS_ACCESS_DENIED`).
`NtCreateKeyedEvent`'s `Flags` other than 0 are
`STATUS_INVALID_PARAMETER_4`; named keyed events share the namespace of
events and sections. A keyed event is not waitable and is not inherited.
Each new export has a `Zw*` alias, so the raw-syscall numbers (D953), which
follow the `Zw*` exports' address order, change with this build.

`\KnownDlls` (187 to 190, D984), as native run 50474286286 shows it on
Windows 26100. The object directory `\KnownDlls` holds one `SEC_IMAGE`
section for each of the run's 43 DLL names that minwine's System32 holds,
backed by minwine's own DLL, and the symbolic link `KnownDllPath`, whose
target is `C:\Windows\System32`; `\KnownDlls32` is an empty directory. The
names' case is Windows' (`NTDLL.DLL` without `OBJ_CASE_INSENSITIVE` is
`STATUS_OBJECT_NAME_NOT_FOUND`).
`NtOpenDirectoryObject(Handle, Access, ObjectAttributes)` and
`NtOpenSymbolicLinkObject` open these two names only (other names are
`STATUS_NOT_IMPLEMENTED`). `NtOpenSection` opens `\KnownDlls\<name>`, or a
name relative to a directory handle with `DIRECTORY_TRAVERSE`, granting
`SECTION_MAP_READ`, `_MAP_EXECUTE`, `_MAP_WRITE`, `_QUERY` and
`READ_CONTROL` at most (`SECTION_ALL_ACCESS` and 0 are
`STATUS_ACCESS_DENIED`). The section's `AllocationAttributes` are
`SEC_FILE | SEC_IMAGE`; it is made at the first open and kept for the
process; a view of it follows D981 (away from a loaded image's base,
`STATUS_IMAGE_NOT_AT_BASE`).
`NtQueryDirectoryObject(Handle, Buffer, Length, ReturnSingleEntry,
RestartScan, Context, ReturnLength)` needs `DIRECTORY_QUERY` and returns
`OBJECT_DIRECTORY_INFORMATION` entries (Name, TypeName), a zeroed one,
then the strings; `STATUS_NO_MORE_ENTRIES` at the end,
`STATUS_MORE_ENTRIES` (0x105) when not all fit, `STATUS_BUFFER_TOO_SMALL`
when none does. `NtQuerySymbolicLinkObject(Handle, LinkTarget,
ReturnedLength)` needs `SYMBOLIC_LINK_QUERY` and writes the target and a
NUL; `ReturnedLength` counts the NUL (40). ntdll also exports
`_snwprintf_s`. The raw-syscall numbers (D953) change with this build.

The packer's four calls (191 to 194, D988 to D991), as native run
50495258775 shows them on Windows 26100:

- `NtReadVirtualMemory(Process, BaseAddress, Buffer, NumberOfBytesToRead,
  NumberOfBytesRead)` (191, `Local`) reads the current process only. It
  copies the whole range, or nothing with `STATUS_PARTIAL_COPY`
  (0x8000000D) and 0 read, when a source page is not readable committed
  memory or a destination page is not writable.
- `NtGetNextThread(Process, Thread, Access, HandleAttributes, Flags,
  NewThread)` (192) walks the current process's live threads in creation
  order, from the first for a NULL `Thread`. After the last, it returns
  `STATUS_NO_MORE_ENTRIES` and writes no handle. Any `Flags` is
  `STATUS_INVALID_PARAMETER`.
- `NtSetInformationProcess(Process, Class, Information, Length)` (193)
  serves `ProcessInstrumentationCallback` (40) for the current process:
  - the information is the callback's address (8 bytes) or `{Version 0,
    Reserved, Callback}` (16 bytes);
  - the buffer must be 8-aligned (`STATUS_DATATYPE_MISALIGNMENT`);
  - ntdll then returns every `Nt*` stub call and every raw `syscall`
    through the callback, with RAX the status, RCX the callback and R10
    the return address;
  - a query of class 40 is `STATUS_INVALID_INFO_CLASS`.

  It also serves classes 45 and 66 (D1107, above). Other classes are
  `STATUS_NOT_IMPLEMENTED`.
- `NtCreateUserProcess` (194, `Local`) takes the image from
  `PS_ATTRIBUTE_IMAGE_NAME` (a `\??\` path) and normalized parameters, and
  starts the child the way `MinwineCreateProcess` does. The image may be a
  DLL: its entry runs as the initial thread's start, with the PEB as its
  first argument. On success it writes both handles and `State` 6
  (`PsCreateSuccess`) with the rest of the union zeroed, plus the client
  id when that attribute asks for it. A child's bootstrap marks a DLL
  image with `thread_flags` bit 1.

The raw-syscall numbers (D953) change with this build.

Thread tokens (D909). A thread of this process can hold an impersonation
token of the process's own identity at a `SECURITY_IMPERSONATION_LEVEL`:
`NtImpersonateThread(Server, Client, SecurityQos)` (180) gives the server
thread (`THREAD_IMPERSONATE`) one at the quality of service's level, at
most the client's (`THREAD_DIRECT_IMPERSONATION`) own when it
impersonates; a NULL quality of service is `STATUS_ACCESS_VIOLATION`, a
level past `SecurityDelegation` `STATUS_BAD_IMPERSONATION_LEVEL`.
`NtSetInformationThread` class 5 (`ThreadImpersonationToken`, an 8-byte
handle, `THREAD_SET_THREAD_TOKEN`) sets it from an impersonation token
handle with `TOKEN_IMPERSONATE` (a primary token is
`STATUS_BAD_TOKEN_TYPE`) or removes it for NULL.
`NtOpenThreadToken(Thread, Access, OpenAsSelf, Token)` (178) and
`NtOpenThreadTokenEx(..., HandleAttributes, Token)` (179) open it
(`THREAD_QUERY_LIMITED_INFORMATION`, inferred): `STATUS_NO_TOKEN` without
one, `STATUS_CANT_OPEN_ANONYMOUS` at the anonymous level; any token right
is granted. `NtQueryInformationToken` answers `TokenType` (8) for both
kinds and `TokenImpersonationLevel` (9) for impersonation tokens.
`NtAccessCheck(SecurityDescriptor, ClientToken, DesiredAccess,
GenericMapping, PrivilegeSet, PrivilegeSetLength, GrantedAccess,
AccessStatus)` (180) needs an impersonation token
(`STATUS_NO_IMPERSONATION_TOKEN`) with `TOKEN_QUERY` at the
identification level or above; unmapped generic rights are
`STATUS_GENERIC_NOT_MAPPED`; a privilege set shorter than 20 bytes is
`STATUS_BUFFER_TOO_SMALL` with 20 written back. It writes an empty
privilege set, the granted access (0 on a denial) and the check's status:
the DACL walked in order for the token's user and enabled groups, the
owner given `READ_CONTROL | WRITE_DAC` unless an `OWNER RIGHTS` entry
says otherwise, `ACCESS_SYSTEM_SECURITY` denied (no privilege is held for
it).

### Host extensions (D837)

`MinwineExtension(ULONG Extension, ULONG64 Operation, PVOID Block,
ULONG BlockSize, PULONG64 Result)` (172) is a generic call to a host
extension: code the embedder (the `minwine` CLI) registers with the runtime
by a `u32` id. The runtime knows no extension by name.

- **The table.** `runtime::run` and `runtime::run_child` take a provider
  from the embedder, and `RunConfig.host` lists the ids to enable. Each
  id the provider gives is in the process's table. A child gets its
  creator's ids through bootstrap section 12 (below).
- **The call.** The runtime copies the block in (at most
  `nt_types::extension::MAX_BLOCK`, 256 bytes), gives it and the operation
  to the extension, and writes the extension's `u64` result at `Result`.
- **Statuses.**
  - An id not in the table: `STATUS_NOT_IMPLEMENTED`.
  - `BlockSize` above 256: `STATUS_INVALID_PARAMETER_4`.
  - A NULL or unreadable block with a nonzero size:
    `STATUS_ACCESS_VIOLATION`.
  - A misaligned or unwritable `Result`: the pointer checks' status.
  - The extension's own failure status passes through unchanged, and
    `Result` is not written.
- **32-bit callers** (D1180, D1186). The five arguments are 64-bit values in both
  widths, and a block's fields have the same fixed widths, so one block
  layout serves both. Of the 32-bit DLLs the media ones and the Steam bridge
  call it.
- **What an extension is given** (`runtime::extension::Call`): the
  operation, the block, the guest's memory, the log, and `paths` (D1043), which
  converts file names over the process's namespace. `host_path` takes an
  absolute DOS name in UTF-16 and gives the host path it names, whether or not
  the file is there; `dos_path` takes an absolute host path and gives its DOS
  name in the form the process's module names have (links resolved, `C:`
  inside the prefix, `Z:` outside, no separator at the end). A name that is
  not absolute is `STATUS_OBJECT_PATH_SYNTAX_BAD`, a drive that is not mapped
  or a UNC name `STATUS_OBJECT_PATH_NOT_FOUND`, a device
  `STATUS_OBJECT_TYPE_MISMATCH`, a name NT refuses
  `STATUS_OBJECT_NAME_INVALID`. No lock is held when either returns.
- **Number 162** (`MinwineSteam`, D787) is retired: it decodes as unknown
  (`STATUS_NOT_IMPLEMENTED`), and its number is never reused.
- **The Steam extension** (id 1, `crates/steam`, enabled only by
  `--steam`) takes a 128-byte block of 16 slots. Its operations and their
  slots are `steam_abi::op`'s (D787, D788, D1053, D1057). Operation 10, `CLIENT`, is the
  `steam.exe` helper's: slot 0 a buffer of UTF-16 units, slot 1 its
  length. The result is 1 with the client DLL's Windows path written there,
  NUL-terminated, or 0 when no Linux Steam client runs.
  - Three operations serve the 32-bit bridge, whose game cannot name the
    client's memory (D1180): 14 `CLIENT_READ` (client address, game address,
    length; result 1), 15 `CLIENT_TEXT` (client address, game buffer, size;
    result the length with its NUL, written only when it fits) and 16
    `CLIENT_WRITE` (client address, game address, length; result 1).
  - Operation 17, `DOS_PATH` (D1611): slot 0 an absolute host path
    (NUL-terminated, at most 4096 bytes with the NUL), slot 1 a buffer of
    UTF-16 units, slot 2 its length. The result is the length of the path's
    DOS name with its NUL, written there, or 0 for a path that has none. It
    needs no client library.
  - A block of another size: `STATUS_INVALID_PARAMETER`.
  - A fault in the block's strings: `STATUS_ACCESS_VIOLATION`.
  - No client library: `STATUS_DLL_NOT_FOUND`.
  - An object the host never returned: `STATUS_INVALID_HANDLE`.
  - A slot the table does not convert: `STATUS_NOT_IMPLEMENTED`.
- **The media extension** (id 2, `crates/media`, in every process; D1005)
  takes a 64-byte block of 8 `u64` slots; slot 7 is the address of a
  10-slot reply. Its operations are `mfcore::bridge::op`'s: `CREATE`
  (slot 0 the stream's length; result a session handle), `PROBE`, `INFO`
  (slot 1 a stream index), `READ` (slots 1 to 4: stream, output format,
  buffer, capacity), `SEEK` (slot 1 a time in 100 ns), `FEED` (slots 1 to 4:
  the bytes asked for, their count, and the pending `READ`'s buffer and
  capacity) and `CLOSE`, each with the session in slot 0. The result is
  `DONE` (0), `NEED` (1: the reply holds an offset and a length the guest
  must `FEED`), `FAILED` (2) or `SMALL` (3: the reply holds the size
  needed). The reply's other slots are per operation (`mfcore::bridge`).
  - Four more operations decode packets of Windows Media Audio that come
    without a container, for `wmadmod.dll` (D1602). `OPEN_PACKETS` (7; slots 0
    to 6: format tag, rate, channels, bytes a second, block alignment, the
    codec's own data and its length) gives a decoder's handle, which `CLOSE`
    ends too. `SEND` (8; slots 1 to 3: packets, their length, the output's
    sample format) decodes, and with a length of 0 gives out what the decoder
    still holds. `RECEIVE` (9; slots 1 and 2: buffer, capacity) moves samples
    that are ready into the buffer, their bytes in the reply. `RESTART` (10)
    begins another stream.
  - A bad session: `STATUS_INVALID_HANDLE`.
  - A block of another size or a `FEED` above 16 MiB:
    `STATUS_INVALID_PARAMETER`.
  - More than 64 sessions: `STATUS_INSUFFICIENT_RESOURCES`.
- **Export redirects.** `RunConfig.host` also carries the loader's export
  redirects, each a module's DOS path and a target's. A DLL loaded from a
  module path is mapped without running it, and each export jumps to the
  target's export of the same name, or to a fail-closed thunk (D790's
  rule, now generic). Under `--steam` with the user's Valve-signed client,
  there are two redirects under `C:\Program Files (x86)\Steam\`:
  `steamclient64.dll` to `minwine_steamclient64.dll`, and `steamclient.dll` to
  `minwine_steamclient.dll` (D1181). The jump written over an export is 14 bytes
  in a PE32+ image and 5 (`E9`, relative) in a PE32 one.
- **Added exports** (D1610). `RunConfig.host` also carries up to 64 added
  exports, each a module's file name, an export name, a target DLL's DOS path
  and an export of the target. When `LdrGetProcedureAddress` asks the module
  for that name, exactly spelled, and the module has none, the loader loads the
  target (its `DllMain` runs before the call returns) and gives the address of
  the target's export. The module's export table does not change; ordinals,
  static imports, other modules and other names are as without it. A target
  that does not load (a 64-bit one in a 32-bit process) or lacks the export
  leaves the plain miss, `STATUS_ENTRYPOINT_NOT_FOUND`, and a log line. The
  one use is `minwine run --steam --steam-install-script`: kernel32's
  `wine_get_dos_file_name` leads to the bridge's `minwine_dos_file_name`
  (D1611).

`MinwinePowerInformation(level, output, length)` (161, D778) is
powrprof's `CallNtPowerInformation` (ntdll's `NtPowerInformation`
stays unexported, wontfix by D436). It answers `ProcessorInformation`
(11): a 24-byte `PROCESSOR_POWER_INFORMATION` (`nt_types::abi`'s
`ProcessorPowerInformation`) per processor, in the topology's order.
An output shorter than all of them is `STATUS_BUFFER_TOO_SMALL`; other
levels `STATUS_NOT_SUPPORTED`.

`NtGetContextThread(thread, context)` and `NtSetContextThread(thread,
context)` (163, 164, D792) are Windows' own calls with minwine's numbers.
ntdll answers for the calling thread itself (D78) and sends any other
thread here. The broker answers only for a thread that has not passed
its start gate (created suspended and not resumed, or not yet started):
the context it will start with. That is the one the runtime gives when
the thread's stack exists (RIP `RtlUserThreadStart`, RCX the start
routine, RDX its argument, RSP 40 bytes below the stack's top, the user
selectors, MXCSR 0x1F80, x87 control word 0x27F), with what earlier sets
changed. `context` is a 16-byte-aligned `CONTEXT` (`nt_types::abi`'s
`Context`); NULL is `STATUS_ACCESS_VIOLATION`, misaligned
`STATUS_DATATYPE_MISALIGNMENT`. A get copies the parts its
`ContextFlags` name into it and needs `THREAD_GET_CONTEXT`. A set
replaces those parts and needs `THREAD_SET_CONTEXT`; a nonzero debug
register is `STATUS_NOT_SUPPORTED`. A thread that ended is
`STATUS_THREAD_IS_TERMINATING`; one that runs guest code is
`STATUS_NOT_IMPLEMENTED`. A thread whose context was set starts with it:
the runtime writes it 64-byte aligned below its RSP, runs the thread's
`DLL_THREAD_ATTACH` calls and APCs below it, and enters
`RtlRestoreContext` with it.

`MinwineFailClosedThunk(id)` is what a fail-closed thunk calls: the runtime
logs the function's name and terminates the process with
`STATUS_NOT_IMPLEMENTED` (D54). It never returns.

`MinwineLog(Message, Length)` is the runtime's diagnostic line: at most
512 bytes (`Length` is a `ULONG`; more is `STATUS_INVALID_PARAMETER`),
printed by the broker as `minwine[guest]: ...` with control characters
escaped (D66). A message identical to one already printed is dropped and
not counted; at most 4096 are printed per process, then one line says how
many were printed and how many repeats were dropped, and the rest are
dropped. The host variable `MINWINE_GUEST_LOG_LIMIT=<n>` sets the limit,
`0` removes it (D851).
Numbers 39, 60 and 61 are retired and never reused. Raw calls to them return
`STATUS_NOT_IMPLEMENTED`. Process PEB registration and thread allocation/start
are typed host operations (D93, D96), unreachable through guest syscall data.
The start gate still waits outside the NT-layer mutex while a thread is
suspended and accepts a TEB once per thread.

**File sections (D170, implemented in M8b Task 16).** `NtCreateSection` and
`NtOpenSection` are broker calls; `NtCreateSection`'s host work (`fstat`,
extension, the descriptor duplicate or memfd) runs without the NT-layer
lock and its handle is published under it again. A named pagefile section
is backed by a file of `<prefix>/run/sections/` instead of a memfd (D532),
so that another family member can open it; `NtOpenSection` of another
member's section opens that file in the same lock-free phase. The three view calls are
`Local`: the NT-layer and VM locks are never held together, and flush data
work runs outside every lock.

Views are `MEM_MAPPED` regions of the VA manager backed by a host file or
memfd mapping (`MAP_SHARED`, `MAP_PRIVATE` for copy-on-write), never a byte
copy. Section offsets and requested bases must be 64 KiB aligned. See D170
for the request fields, statuses and lifetime rules.

`api/STATUS.md` regenerates this table from the code; if the two disagree,
the code wins.

## RawCall

```text
offset  size  field
0       4     nr     (u32, little-endian)
4       4     argc   (u32; must equal the table's argc)
8       128   args   ([u64; 16]; unused slots are zero)
total   136
```

ntdll stubs build it on the guest stack and pass its address in RCX to the
gate entry.

## Raw `syscall` instructions (M11, D953)

Guest code may issue its own `syscall` instructions. These numbers are not
the table above, and they are not Windows':

- **Number.** Number `n` names the `n`-th `Zw*` export of minwine's ntdll,
  counted from 0 in address (RVA) order. Forwarders are skipped, and two
  names at one address keep a number each. The numbers can change with any
  ntdll build. A program derives them from the ntdll it runs with, as the
  PlayStation PC SDK's packer does (D953). Windows' per-build numbers are
  not provided. Each `Zw*` export's stub loads its own number (`mov eax,
  imm32`), as Windows' do (D1029, next section).
- **Arguments** are Windows': R10, RDX, R8, R9, then the caller's stack from
  `[RSP + 0x28]` at the `syscall` (the stub's return address at `[RSP]`).
  At most 16 arguments are passed. The NTSTATUS comes back in RAX at the
  instruction after the `syscall`. RCX holds that instruction's address,
  and R11 and RFLAGS hold the flags the `syscall` was issued with (RF
  clear), as `SYSRET` leaves them (D975). As on Windows 26100 (D977): RDX,
  R9 and R10 are zero, R8 holds the caller's RSP, XMM0 to XMM5 are zero,
  RAX is the status zero-extended except `STATUS_ACCESS_VIOLATION`, which is
  sign-extended, and nothing below the caller's RSP is written. The other
  registers are preserved under the Win64 convention.
- **Trap flag** (D982). A `syscall` issued with TF set steps as one
  instruction, as on Windows 26100 (native run 50469788426): the single
  step is reported at the instruction after it (`ExceptionAddress` = RIP),
  with RAX the status and the flags the `syscall` was issued with. Nothing
  of minwine's runs with TF. A `call` into the gate (any minwine ntdll call)
  with TF set also steps as one instruction, the step reported at the
  return address; a single step that reaches host code any other way is
  dropped and logged once.
- **Unknown numbers** return `STATUS_INVALID_SYSTEM_SERVICE` (0xC000001C).
  A win32k number (bit 12 set) issued while `user32.dll` is not loaded is
  instead an access violation at address 0 in ntdll's
  `minwine_raw_syscall_callback` frame; unhandled, it goes to the
  unhandled-exception filter (D982) and then ends the process with
  `STATUS_FATAL_USER_CALLBACK_EXCEPTION` (0xC000041D, D977). ntdll logs each
  such number once.
- **Mechanism.** Each guest thread runs with Linux Syscall User Dispatch on.
  The allowed region is `[0x4000_0000_0000, 1 << 57)`, the host range above
  the guest range, and there is no selector byte. A `syscall` in the guest
  range raises `SIGSYS`. `sys`'s handler sets RCX to the resume address,
  R11 to RFLAGS and RIP to ntdll's private export `minwine_raw_syscall`
  (RAX already holds the number), and writes no guest memory.
  `minwine_raw_syscall` moves to the thread's raw-syscall stack (D977: 64
  KiB, its lowest page a guard, its top in the TEB block at 0x1918), pushes
  a machine frame with unwind data (`.seh_pushframe`) so the unwinder
  reaches the caller, copies the stack arguments, calls the export, sets
  the registers above, restores RFLAGS, moves back to the caller's RSP and
  jumps to the resume address. With TF in the issued flags, the handler
  clears TF for the entry (R11 keeps it), and the entry returns through
  `popfq; iretq` over its machine frame, so the step lands at the resume
  address (D982). A
  `SIGSYS` outside these conditions terminates the process with
  `STATUS_INVALID_SYSTEM_SERVICE`.
- **Host.** This needs Linux 5.11 (`minwine doctor`:
  `syscall.user_dispatch`, optional). Without it, or with the host variable
  `MINWINE_RAW_SYSCALLS=0` (or `off`), raw `syscall` instructions go to
  Linux as before.

## ntdll's system call stubs (M11, D1029)

Every `Nt*` export of ntdll that has a `Zw*` alias, and the alias, is the
address of a 32-byte stub, 32-byte aligned, of Windows x64's shape:

| offset | bytes | instruction |
|---|---|---|
| +0x00 | `4C 8B D1` | `mov r10, rcx` |
| +0x03 | `B8 N` | `mov eax, N`: the raw-syscall number (D953) |
| +0x08 | `E9 rel32` | `jmp` to the Rust function (Windows: `test byte [0x7FFE0308], 1`) |
| +0x0D | `0F 1F 44 00 00` | `nop`, never run (Windows: the rest of the `test`, `jne +3`) |
| +0x12 | `0F 05`, `C3` | `syscall; ret`, never run by minwine's own path |
| +0x15 | `CD 2E`, `C3` | `int 0x2E; ret` |
| +0x18 | `0F 1F 84 00 00 00 00 00` | `nop` |

- **The path taken** is `mov r10, rcx`, `mov eax, N` and the `jmp`: no
  `syscall` runs, and RAX and R10 are volatile under Win64, so the Rust
  function sees an ordinary call. Calls between ntdll's own Rust functions
  do not go through the stubs.
- **`N`** is the export's position among the `Zw*` exports in address
  order, so a raw `syscall` with `N` reaches the same function through
  D953's dispatcher. Jumping to +0x12 with RAX and R10 set is such a raw
  `syscall`, and its `ret` returns to the jumper's caller.
- **Order.** The stubs lie in byte order of their `Zw*` names, 0x20 apart,
  in the section `.text$zw`. guest-build generates them from the
  `ZwX = NtX` lines of `guest-dlls/ntdll/exports.def`
  (`guest_build::syscall_stubs_asm`, labels `minwine_sys_NtX`).
  `cargo xtask check-guest-binaries` checks the built DLL against this
  table. Adding a `Zw*` export renumbers those after it.
- `NtAlertThread`, `NtTestAlert` and `NtGetTickCount`, which have no
  `Zw*` alias, are Rust functions without a stub.

## Fixed addresses

| what | address | notes |
|---|---|---|
| guest range | `0x1_0000` to `0x4000_0000_0000` (exclusive) | every guest mapping lies here (D26) |
| `KUSER_SHARED_DATA` | `0x7FFE_0000` | one page, read-only to the guest; the time fields are live, rewritten every 15.625 ms (D31, D53). At `+0xF00`, past Windows' structure, minwine's performance counter mapping: `ULONG Sequence` (0 = none: use `NtQueryPerformanceCounter`), `ULONG` reserved, `ULONG64 Scale`, `LONG64 Offset`; the counter is `(lfence; rdtsc) * Scale >> 64` plus `Offset`, read again if `Sequence` changed (D109). At `+0xF18`, minwine's `ULONG` diagnostic flags, set once before the guest runs: bit 0 (`EXIT_STACK`) when the host variable `MINWINE_EXIT_STACK=1` is set, so ntdll logs the call stack of a process that ends itself with a non-zero status (D853) and, through its private export `VOID minwine_report_unhandled(PEXCEPTION_POINTERS)`, which kernelbase's `UnhandledExceptionFilter` calls first, the record, registers and call stack of an exception that reaches that filter (D854); the other bits are 0 |
| gate page | `0x7FFD_0000` | read-only; first 8 bytes = address of `sys::gate::gate_entry` (D32, D39); next 8 bytes = where ntdll's `minwine_call_from_host` goes after a call for the runtime (D1642) |
| fast-sync arena | `0x7FF0_0000` | `0xA_0000` bytes, read-write: the handle entries and state words of the fast path for events and semaphores (D421) and the threads' alert words (D423), below |

Everything else is placed by the VA manager at run time, bottom-up from the
start of the range: the stack, the environment, the process parameters, the
PEB and the TEB. The exe and the DLLs go at their preferred bases if those
are free (D36). `NtQueryVirtualMemory` refuses addresses at or above the end
of the guest range, which `SystemBasicInformation` reports as the highest
user address (D42).
It answers `MemoryBasicInformation` (class 0), `MemoryRegionInformation`
(class 3: the whole allocation, 32 or 48 bytes, D997) and, for the working
set and mapped files (D1118), `MemoryWorkingSetInformation` (1: a count and
8 bytes a page), `MemoryMappedFilenameInformation` (2: a `UNICODE_STRING` and
its text, a device path) and `MemoryWorkingSetExInformation` (4: 16-byte
entries, addresses in and attributes out); the other classes below 16 are
`STATUS_NOT_IMPLEMENTED`. The class numbers are phnt's, not observed.

## Process entry (M2 to M7)

- GS base = the TEB. `gs:[0x30]` is `NtTib.Self`, and `gs:[0x60]` is the
  PEB.
- `ClientId` is synthetic and assigned by the broker: process 8, main
  thread 12, passed through typed host startup (D93). Ids are
  multiples of 4 in one namespace for processes and threads, never 0 or
  4, and never host pids or tids (D37, D40). `NtQueryInformationProcess`
  reports the same process id.
- ntdll.dll is always loaded. The exe's static imports are bound against
  DLLs from the executable's actual directory, then `C:\Windows\System32`;
  API set hosts come from System32 (D55). A missing export binds to a fail-closed thunk, and
  a missing DLL listed in `docs/known-dlls.txt` is synthesized (D54).
- Before the exe, ntdll's entry point is called as `DllMain(ntdll base,
  DLL_PROCESS_ATTACH, PEB)`. It creates the process heap
  (`PEB.ProcessHeap`) and the PEB lock and TLS bitmaps. Then each DLL, in
  dependency order, gets its TLS callbacks (`reserved` NULL) and
  `DllMain(base, DLL_PROCESS_ATTACH, PEB)`; then the exe's TLS callbacks
  run (D55).
- The main thread enters `ntdll!RtlUserThreadStart(entry, PEB)` on the
  guest stack (RSP 8 below a 16-byte boundary with 32 bytes of shadow space
  above it, the return address 0, every register but RCX, RDX, R8 and R9 zero),
  which has kernel32's `BaseThreadInitThunk(0, entry, PEB)` call the exe's entry
  point as `extern "win64" fn(peb: *mut PEB) -> u32` (D75, D1642). kernel32 gives
  ntdll the thunk's address with ntdll's private export `VOID
  minwine_thread_init_thunk(Thunk)`; without a kernel32 `RtlUserThreadStart`
  calls the function itself. Before that the runtime
  registers its TEB and passes the typed host start gate.
- The entry point's return value goes to `RtlExitUserThread`: the Windows
  rule (D75). If the main thread is the last one, the process exits with
  it after `LdrShutdownProcess`, as `ExitProcess` (`RtlExitUserProcess`)
  does; otherwise only the main thread ends and the process goes on until
  its last thread exits. `NtTerminateProcess(-1, status)` exits with its
  status at once, with no detach. Every orderly exit reaches the broker as
  an `NtTerminateProcess`, which the runtime sends itself when the guest
  did not (D66).
- Guest stack: a `SizeOfStackReserve` reservation (rounded up to 64 KiB, at
  most 1 GiB), fully committed except the lowest page, which stays
  `PROT_NONE` as the guard page. `StackBase` is the top, `StackLimit` is the
  base plus a page, and `DeallocationStack` is the base.
- `ThreadLocalStoragePointer` points at the thread's TLS array, one page
  in the guest range with a block per module that has a TLS directory;
  each module's `_tls_index` holds its index (D55). Every thread has its
  own array and blocks, and a module loaded later gets a block in each
  live thread (D73).
- A fault in guest code is an exception, and an unhandled exception ends
  the process with its code (M7, below). D38's stopgap is gone.

## Threads (M6)

- `NtCreateThreadEx` is a `Local` call (D71, D75): the runtime checks it,
  registers its thread through the host NT-layer API, builds the stack (the requested reserve or
  commit, else the exe's `SizeOfStackReserve`, committed but the guard
  page) and the TEB, and starts a host thread. Its `PS_ATTRIBUTE_LIST`
  may ask for the client id (`0x10003`) and the TEB address (`0x10004`);
  any other attribute is `STATUS_INVALID_PARAMETER`.
- A new thread passes its typed host start gate, gets its static TLS, runs
  every module's TLS callbacks and `DllMain(DLL_THREAD_ATTACH)` in
  initialization order under the loader lock (unless created with
  `THREAD_CREATE_FLAGS_SKIP_THREAD_ATTACH`, or the module disabled thread
  calls), then enters `ntdll!RtlUserThreadStart(start, argument)`.
- Every call of the runtime into 64-bit guest code but a thread's start goes
  through ntdll's private `minwine_call_from_host` (D1642), found the same way as
  the exports below. It is no function to call: the runtime makes its frame, 0x90
  bytes below the stack top (sixteen argument slots, eight bytes, a return
  address of 0), and jumps to it with the function in RAX, the arguments in the
  frame and the registers, and every other register zero. Without the export the
  function returns to the runtime directly.
- Each `DllMain(DLL_THREAD_ATTACH)` is called through ntdll's private
  export `BOOL minwine_call_init_routine(Entry, Base, Reason, Reserved)`
  (D687), which the runtime finds next to `RtlUserThreadStart`: on a thread
  that has an activation stack it pushes a frame with context NULL and
  `Flags` 0x20 (no cookie sequence taken), calls
  `Entry(Base, Reason, Reserved)`, and pops that frame and any left above
  it. Without the export the runtime calls `DllMain` directly.
- Each TLS callback with `DLL_THREAD_ATTACH` is called through ntdll's
  private export `VOID minwine_call_tls_callback(Callback, Base, Reason,
  Reserved)` (D981), found the same way: an exception the callback does
  not handle unwinds to the end of that call, one `MinwineLog` line names
  the code, and the next callback runs. Without the export the runtime
  calls the callback directly.
- The runtime tells ntdll's private export `VOID
  minwine_dll_notification(Base, Reason, NULL)` (D1277), found the same way in
  either width, of each DLL a load of the program brings (`Reason` 1, all of
  them before the first `DllMain`) and an unload frees (2, after the last): it
  calls the functions of `LdrRegisterDllNotification`.
- Around the entry points of a DLL that was loaded with its own manifest
  (D1625) the runtime calls ntdll's private export `BOOL
  minwine_module_context(Data, Enter, NULL)`, found the same way in either
  width: `Data` is the compiled activation context, which stays for the rest of
  the process; `Enter` 1 makes it the thread's active context, 0 takes it off
  with what the DLL left above it. Without the export the DLL is entered in the
  thread's own context.
- A managed program (D1621) is entered at `mscoree.dll!_CorExeMain` instead of
  its file's entry point; the module list's `EntryPoint` of such a program is 0.
  An AnyCPU image, a PE32 file, is a PE32+ one in a 64-bit process's memory.
  `C:\Windows\mono` is the shipped Wine Mono, read-only (D1622).
- Until the first thread enters `RtlUserThreadStart` (the main thread,
  after process initialization), ntdll's function lookup
  (`RtlLookupFunctionEntry`, `RtlLookupFunctionTable`,
  `RtlPcToFileHeader`, the exception dispatcher) also finds a `MEM_IMAGE`
  view the loader does not list, through `NtQueryVirtualMemory` and the
  view's own headers (D981).
- `RtlExitUserThread(status)` ends the process if the caller is the last
  thread (`ThreadAmILastThread`), else runs the thread's FLS callbacks,
  `LdrShutdownThread` (`DLL_THREAD_DETACH` in reverse order, then the TLS
  blocks go) and `NtTerminateThread(-2, status)`.
- Thread ids continue the client-id sequence: 16, 20, ... A thread object
  is signaled when its thread ends; its exit status is `STILL_ACTIVE`
  (0x103) until then. The thread's mutexes are abandoned.
- `NtTerminateProcess(NULL, status)` ends every other thread (their
  objects are signaled with `status`) and parks them at a safe point with
  glibc's `SIGRTMIN` (D72, D75); `RtlExitUserProcess` takes the loader
  lock, the PEB lock and the process heap's lock first. After it, and
  before the DLLs' detach, no heap releases memory any more (D1079). A
  lock whose owner has ended or stays suspended is not waited for: the
  exit then skips the DLLs' detach (D1106).
- `NtSuspendThread`, `NtGetContextThread`, `NtSetContextThread` and
  `NtTerminateThread` take any thread of the process (D1106). The same
  signal stops a thread in guest code where it is; one in host code stops
  as its call returns, and its registers are those of the call:
  - RIP after the stub's `call` to the gate, RSP, RBX, RBP, RSI, RDI, R12
    to R15 and XMM6 to XMM15 as the program had them, the others 0.
    `CONTEXT_EXCEPTION_REQUEST` answers `CONTEXT_EXCEPTION_REPORTING`,
    with `CONTEXT_SERVICE_ACTIVE` in a call;
  - registers set meanwhile take effect as the call returns; they do not
    end a wait.
- A guest DLL that takes one of minwine's own spin locks raises the TEB's
  no-stop count (0x1928) first. The signal handler then sets 0x1930 and lets
  the thread go on; the code that brings the count back to 0 calls the gate
  if 0x1930 is set. 0x192C is 1 while the thread is in an address wait of
  ntdll's, and only puts off its end; the host sets it to 0 when it sends the
  thread somewhere else. 0x1940 is the address of the thread's node in ntdll's
  wait table (`WaitNode`, 64 bytes), which is never freed: the host writes 1 to
  its `ended` (`+0x24`) once the thread has left guest code (D1218). 32-bit
  code keeps them in its TEB32, at 0x1068, 0x106C, 0x1070 and 0x1080 (D1154).
- A gate call never runs host code with the program's AC or NT flag, and gives
  them back as it returns (D1219).
- `NtSetInformationThread(ThreadZeroTlsCell)` takes a `ULONG` cell and writes 0 to
  it in every thread of the process; from 64 + 1024 on it does nothing and
  succeeds (D1216, D1252).
- Named events, mutants and semaphores live in `\BaseNamedObjects\` and
  `\Sessions\1\BaseNamedObjects\`, flat; `RootDirectory` must be NULL
  (D74, D75).

## Exceptions (M7)

- **Faults.** SIGSEGV, SIGBUS, SIGILL, SIGFPE and SIGTRAP run `sys`'s
  handler on the thread's alternate stack (D76, D85). A fault is
  dispatched to the guest when the thread is armed (the runtime arms
  every guest thread with ntdll's `KiUserExceptionDispatcher` and its
  stack's guard page), runs guest code, has RIP in the guest range, was
  raised by an instruction (`si_code > 0`) and is not already being
  delivered. The handler writes the frame below at `(RSP - 0x5C0) & ~15`
  and returns through `sigreturn` with RIP = `KiUserExceptionDispatcher`,
  RSP = the frame, DF and TF clear, MXCSR = 0x1F80 and the x87 control
  word = 0x27F.

  ```text
  0x000  CONTEXT (0x4D0): ContextFlags 0x10001F, the general registers,
         SegCs 0x33, SegSs/Ds/Es/Gs 0x2B, SegFs 0x53, EFlags, the FXSAVE
         image in FltSave (its last 96 bytes zero), the thread's debug
         registers (D1656)
  0x4D0  zero (room for a CONTEXT_EX)
  0x4F0  EXCEPTION_RECORD (0x98)
  0x590  MACHINE_FRAME: RIP, CS 0x33, EFLAGS, RSP (the faulting one), SS 0x2B
  0x5B8  padding; the frame is 0x5C0 bytes
  ```

  `KiUserExceptionDispatcher`'s unwind information is `.seh_pushframe`
  plus a 0x590-byte allocation, so unwinders walk from it to the faulting
  frame.
- **Codes.** Access violation (SIGSEGV, SIGBUS): two parameters, {0 read,
  1 write, 8 execute} from the page-fault error code, then the address;
  a general-protection fault reports address `~0`, or
  `STATUS_PRIVILEGED_INSTRUCTION` for `hlt`, `cli`, `sti`, `in`, `out`,
  `ins`, `outs` and `0F 00/01/06-09/20-23/30/32/35`. SIGILL:
  `STATUS_ILLEGAL_INSTRUCTION`. SIGFPE by `si_code`: 1 (`#DE`) integer
  overflow when the faulting `div`/`idiv`'s divisor is nonzero
  (`INT_MIN / -1`, a quotient too large), divide by zero when it is zero
  or cannot be read (D85), 2 integer overflow, 3 to 7 the
  `STATUS_FLOAT_*` codes, 8 array bounds.
  `int3`: `STATUS_BREAKPOINT` at the `int3` itself (the context's RIP too),
  one parameter, 0. The trap flag: `STATUS_SINGLE_STEP`, TF cleared in the
  context. A hardware breakpoint (`si_code` 6, `TRAP_PERF`; D1656):
  `STATUS_SINGLE_STEP` at the context's RIP, no parameters, the slot's bit in
  `Dr6`, and RF in the flags for one on execution, which ntdll keeps when it
  goes on. One that hits in host code, in the gate, during a delivery or
  under a lock of ntdll's is ignored.
- **Fatal, no dispatch** (exit with the code; the optional status channel
  and best-effort stderr report it): a fault on a thread that is not armed, in host code, sent
  with `kill`, in the guard page or with no room above it
  (`STATUS_STACK_OVERFLOW`), a frame outside the guest range, a fault
  while writing the frame (the first fault's code), and `int 0x29`
  (`__fastfail`: `STATUS_STACK_BUFFER_OVERRUN`). A thread asked to park
  (D72) parks instead.
- **Dispatch** (ntdll): the vectored exception handlers, the frames'
  handlers (found through `KiUserInvertedFunctionTable`, then the dynamic
  tables), then the vectored continue handlers if the exception is
  continued. What nothing handles ends the process: one `MinwineLog` line
  and `NtTerminateProcess(-1, code)` (D78).
- **Unhandled exceptions.** Every thread runs inside
  `RtlUserThreadStart`'s handler (D79). It calls the filter registered
  with `RtlSetUnhandledExceptionFilter` (kernelbase's
  `UnhandledExceptionFilter`, which calls the program's
  `SetUnhandledExceptionFilter` filter). `EXCEPTION_CONTINUE_EXECUTION`
  resumes; anything else logs `unhandled exception 0x<code> at 0x<address>`
  and calls `NtTerminateProcess(-1, code)` from the search phase: no
  `__finally` block runs and there is no `DLL_PROCESS_DETACH` (D84). The
  exit status is the code's low byte.
- **`KiUserInvertedFunctionTable`** (ntdll `.data` export): `CurrentSize`,
  `MaximumSize` (512), `Epoch`, `Overflow` (u32 each), then entries sorted
  by image base: function table, image base (u64 each), image size, table
  size in bytes (u32 each). The runtime rewrites it on every image map and
  unmap under the loader lock, `Epoch` odd while it writes (D77).
- **`_JUMP_BUFFER`** (`_setjmp`, `longjmp`, D80): `Frame`, RBX, RSP, RBP,
  RSI, RDI, R12 to R15, RIP (u64 each at 0x00 to 0x50), MXCSR (0x58), the
  x87 control word (0x5C), XMM6 to XMM15 (0x60).

## C++ exceptions (M8b Tasks 13 and 14, D165, D168)

Built in Task 14: vcruntime140's `_CxxThrowException` and
`__CxxFrameHandler3`, vcruntime140_1's `__CxxFrameHandler4`. The table
layouts and the matching rules are D165's; D168 fixes the rest.

- **The exception record.** `_CxxThrowException(object, info)` raises it
  through ntdll's `RtlRaiseException`:
  - code `0xE06D7363` and flags `EXCEPTION_NONCONTINUABLE`;
  - `NumberParameters` 4: `0x19930520`, the object, the ThrowInfo, and the
    base of the image that holds the ThrowInfo.

  A rethrow (`throw;`) raises the same shape with a null object and
  ThrowInfo; the frame handler uses the thread's current exception.
- **Frame handlers.** `__CxxFrameHandler3` (vcruntime140) reads an FH3
  FuncInfo (magic `0x19930520` to `…22`), and `__CxxFrameHandler4`
  (vcruntime140_1) a compressed FuncInfo4. The handler data in
  `UNWIND_INFO` is the RVA of that FuncInfo. Funclets are called with RCX =
  0 and RDX = the root establisher frame. A catch funclet returns the
  continuation address, or for FH4 the index 0 of the one continuation its
  handler entry lists. Bad metadata is `__fastfail(7)`.
- **Consolidation (ntdll, D168).** A catch is entered through `RtlUnwindEx`
  with a `STATUS_UNWIND_CONSOLIDATE` record whose parameter 0 is vcruntime's
  callback. `RtlRestoreContext` calls the callback from
  `minwine_consolidate`, whose frame holds a copy of the target `CONTEXT`
  at RSP + 0x20 and a machine frame at RSP + 0x4F8. Its unwind codes
  restore RBX, RBP, RSI, RDI, R12 to R15 and XMM6 to XMM15 from the copy,
  and RIP and RSP from the machine frame, so a walk from inside the catch
  block reaches the catching frame next.
- **The consolidation record's parameters** (vcruntime-private, 14): the
  callback, the tag `0x4D57_4548_0000_0003` (FH3) or `…04` (FH4), the
  exception record caught, the target frame, the root frame, the funclet,
  the catch object's address, the CatchableType, the adjectives, the state
  while the catch runs, the FH4 continuation, the target's image base, the
  exception's context, the format.
- **Per-thread state.** vcruntime140 keeps a block of three u64s in an FLS
  slot it allocates at process attach: the current exception record, its
  context, and the head of the catch-record chain. `__current_exception()`
  returns the block's address, `__current_exception_context()` the second
  field's, and vcruntime140_1 finds the chain head at
  `__current_exception() + 16` (a layout contract between the two DLLs,
  D168).
- **Catch records** (64 bytes, in the consolidation callback's frame): the
  next record, the target establisher frame, the state while the catch
  runs, the exception record, the previous current exception and context,
  the status (1 active, 2 unwound), the thrown object.

## Gate calling convention

`extern "win64" fn(call: *const RawCall) -> u32 /* NTSTATUS */`.

- Callee-saved: RBX, RBP, RDI, RSI, R12 to R15, XMM6 to XMM15.
- The caller provides 32 bytes of shadow space, and RSP is 16-byte aligned
  before the `call`.
- The gate switches to a per-thread host stack and returns the status in
  EAX. A gate call on a thread without a gate returns
  `STATUS_INTERNAL_ERROR` (D39). Guest code the runtime calls while it
  handles a gate call (`DllMain`, TLS and FLS callbacks) runs below the
  caller's guest frame and may make gate calls of its own, up to 16 levels
  deep (D52).
- The `RawCall` is copied out of guest memory once; a record that cannot
  be read gives `STATUS_ACCESS_VIOLATION`, an unknown number
  `STATUS_NOT_IMPLEMENTED`, a wrong `argc` `STATUS_INVALID_PARAMETER`.
- Output pointers must be aligned for their type (8 for
  `IO_STATUS_BLOCK`, handles, `PVOID`/`SIZE_T`; 4 for `ULONG`), or the
  call returns `STATUS_DATATYPE_MISALIGNMENT` (D45).

## Guest DLL preferred bases

All guest DLLs are relocatable; these are only preferences. They are set in
each DLL's `build.rs`. `FileAlignment` is 0x1000, equal to
`SectionAlignment`, so the loader can map the sections from the file (D1064).

| DLL | preferred base |
|---|---|
| ntdll.dll | `0x3FF8_0000_0000` |
| kernelbase.dll | `0x3FF8_0100_0000` |
| kernel32.dll | `0x3FF8_0200_0000` |
| ucrtbase.dll (M8) | `0x3FF8_0300_0000` |
| vcruntime140.dll (M8) | `0x3FF8_0400_0000` |
| msvcrt.dll (M8, D107) | `0x3FF8_0500_0000` |
| vcruntime140_1.dll (M8, D166) | `0x3FF8_0600_0000` |
| msvcp140.dll (M8, D166, D169) | `0x3FF8_0700_0000` |
| user32.dll (M9 Task 04, D233) | `0x3FF8_0800_0000` |
| advapi32.dll (M9 Task 19, D307) | `0x3FF8_0900_0000` |
| combase.dll (M9 Task 21) | `0x3FF8_0A00_0000` |
| ole32.dll (M9 Task 21) | `0x3FF8_0B00_0000` |
| oleaut32.dll (M9 Task 21) | `0x3FF8_0C00_0000` |
| shlwapi.dll (M9 Task 22) | `0x3FF8_0D00_0000` |
| shell32.dll (M9 Task 22) | `0x3FF8_0E00_0000` |
| gdi32.dll (M9 Task 24) | `0x3FF8_0F00_0000` |
| shcore.dll (M9 Task 25) | `0x3FF8_1000_0000` |
| comctl32.dll (M9 Task 26, D372) | `0x3FF8_1100_0000` |
| imm32.dll (M9 Task 27, D410) | `0x3FF8_1200_0000` |
| uxtheme.dll (M9 Task 46, D437) | `0x3FF8_1300_0000` |
| dwmapi.dll (M9 Task 46, D437) | `0x3FF8_1400_0000` |
| dbghelp.dll (M9 Task 46, D445) | `0x3FF8_1500_0000` |
| xinput1_4.dll (M9 Task 29, D454) | `0x3FF8_1600_0000` |
| dinput8.dll (M9 Task 30, D460) | `0x3FF8_1700_0000` |
| dinput.dll (M9 Task 30, D460) | `0x3FF8_1800_0000` |
| mmdevapi.dll (M9 Task 32, D479) | `0x3FF8_1900_0000` |
| winmm.dll (M9 Task 33, D505) | `0x3FF8_1A00_0000` |
| xaudio2_9.dll (M9 Task 34, D549, D550) | `0x3FF8_1B00_0000` |
| bcrypt.dll (M9 Task 35, D569) | `0x3FF8_1C00_0000` |
| version.dll (M9 Task 41, D667) | `0x3FF8_1D00_0000` |
| msimg32.dll (M9 Task 46, D737) | `0x3FF8_1E00_0000` |
| sensapi.dll (M9 Task 46, D737) | `0x3FF8_1F00_0000` |
| wininet.dll (M9 Task 46, D737) | `0x3FF8_2000_0000` |
| userenv.dll (M9 Task 46, D737) | `0x3FF8_2100_0000` |
| bcryptprimitives.dll (M9 Task 46, D736, D737) | `0x3FF8_2200_0000` |
| crypt32.dll (M9 Task 46, D739) | `0x3FF8_2300_0000` |
| wintrust.dll (M9 Task 46, D739) | `0x3FF8_2400_0000` |
| ws2_32.dll (M9 Task 46, D749) | `0x3FF8_2500_0000` |
| gdiplus.dll (M9 Task 46, D744) | `0x3FF8_2600_0000` |
| winhttp.dll (M9 Task 46, D750) | `0x3FF8_2700_0000` |
| usp10.dll (M9 Task 46, D752) | `0x3FF8_2800_0000` |
| comdlg32.dll (M9 Task 46, D753) | `0x3FF8_2900_0000` |
| winspool.drv (M9 Task 46, D753) | `0x3FF8_2A00_0000` |
| vulkan-1.dll (M10, D754) | `0x3FF8_2B00_0000` |
| setupapi.dll (M10, D764) | `0x3FF8_2C00_0000` |
| hid.dll (M10, D770; imports ntdll, D942) | `0x3FF8_2D00_0000` |
| xinput9_1_0.dll (M10, D770) | `0x3FF8_2E00_0000` |
| powrprof.dll (M10, D770) | `0x3FF8_2F00_0000` |
| avrt.dll (M10, D770) | `0x3FF8_3000_0000` |
| cfgmgr32.dll (M10, D770) | `0x3FF8_3100_0000` |
| secur32.dll (M10, D779) | `0x3FF8_3200_0000` |
| steamclient64.dll (M11, D787) | `0x3FF8_3300_0000` |
| wsock32.dll (M11, D801) | `0x3FF8_3400_0000` |
| d3dcompiler_47.dll (M11, D807) | `0x3FF8_3500_0000` |
| rpcrt4.dll (M11, D808, D963) | `0x3FF8_3600_0000` |
| iphlpapi.dll (M11, D808) | `0x3FF8_3700_0000` |
| dsound.dll (M11, D818) | `0x3FF8_3800_0000` |
| psapi.dll (M11, D832) | `0x3FF8_3900_0000` |
| atiadlxx.dll (M11, D848) | `0x3FF8_3A00_0000` |
| xinput1_3.dll (M11, D852) | `0x3FF8_3C00_0000` |
| xinput1_2.dll (M11, D852) | `0x3FF8_3D00_0000` |
| xinput1_1.dll (M11, D852) | `0x3FF8_3E00_0000` |
| amdxc64.dll (M11, D857) | `0x3FF8_3F00_0000` |
| wtsapi32.dll (M11, D858) | `0x3FF8_4000_0000` |
| uiautomationcore.dll (M11, D858) | `0x3FF8_4100_0000` |
| cryptsp.dll (M11, D880) | `0x3FF8_4200_0000` |
| imagehlp.dll (M11, D884) | `0x3FF8_4300_0000` |
| msi.dll (M11, D924) | `0x3FF8_4400_0000` |
| msvcp140_2.dll (M11, D902) | `0x3FF8_4500_0000` |
| ncrypt.dll (M11, D910) | `0x3FF8_4600_0000` |
| tbs.dll (M11, D955) | `0x3FF8_4700_0000` |
| ntdsapi.dll (M11, D956) | `0x3FF8_4800_0000` |
| mfplat.dll (M11, D1002) | `0x3FF8_4900_0000` |
| mfreadwrite.dll (M11, D1002) | `0x3FF8_4A00_0000` |
| shfolder.dll (M11, D1136) | `0x3FF8_4B00_0000` |
| mpr.dll (M11, D1137) | `0x3FF8_4C00_0000` |
| riched20.dll (M11, D1144) | `0x3FF8_4D00_0000` |
| msftedit.dll (M11, D1144) | `0x3FF8_4E00_0000` |
| msacm32.dll (M11, D1189) | `0x3FF8_5800_0000` |
| faultrep.dll (M11, D1202) | `0x3FF8_5A00_0000` |
| gameux.dll (M11, D1209) | `0x3FF8_5B00_0000` |
| wmadmod.dll (M11, D1602) | `0x3FF8_5C00_0000` |
| mscoree.dll (M11, D1621) | `0x3FF8_5D00_0000` |
| oleacc.dll (M11, D1624) | `0x3FF8_5E00_0000` |
| cabinet.dll (M11, D1627) | `0x3FF8_5F00_0000` |
| urlmon.dll (M11, D1628) | `0x3FF8_6000_0000` |
| advpack.dll (M11, D1630) | `0x3FF8_6100_0000` |
| sfc.dll (M11, D1632) | `0x3FF8_6200_0000` |
| fusion.dll (M11, D1634) | `0x3FF8_6300_0000` |
| msvcr80.dll (M11, D1637), 32-bit only | `0x3FF8_6400_0000` |
| msvcp80.dll (M11, D1637), 32-bit only | `0x3FF8_6500_0000` |
| pdh.dll (M11, D1639) | `0x3FF8_6600_0000` |
| mfmediaengine.dll (M11, D1660) | `0x3FF8_6700_0000` |

`0x3FF8_3B00_0000` was minwine's own `nvapi64.dll`'s until D1080 and is not
used again.

One guest program is built with the DLLs: `steam.exe` (M11, D837), with a
preferred base of `0x1_4000_0000`, a program's usual base. It is a console
program entered at `mainCRTStartup`, and it imports only from
kernel32.dll, kernelbase.dll and user32.dll. `cargo xtask guest-dlls` copies it beside the DLLs. Under
`--steam`, the CLI installs it as `C:\Program Files (x86)\Steam\steam.exe`
and runs `steam.exe <program> <args>`.

- **When the Linux Steam client runs**, `steam.exe` writes
  `HKCU\Software\Valve\Steam\ActiveProcess` (volatile: `pid` its own
  process id, `SteamClientDll64`, `SteamClientDll`) and `InstallPath` of
  `HKLM\SOFTWARE\WOW6432Node\Valve\Steam`.
- **Then it runs the rest of its command line** as its child, without
  handle inheritance. When the child and all that descend from it have
  ended (D1638), it sets `pid` to 0 and exits with the child's exit code.

The absent DLLs of `docs/absent-dlls.txt` (D735) are not built from
`guest-dlls/`: `cargo xtask guest-dlls` writes each as a PE with no
exports, no imports and no code (`pe::absent_dll_image`), all with the
preferred base `0x3FF8_F000_0000`; the first loaded gets it, the others
load elsewhere (they have nothing to relocate). `check-guest-binaries`
compares each file with the generator's bytes.

They sit just below the end of the guest range. Windows uses
`0x7FF8_xxxx_xxxx`, but on Linux that is where host mappings live (D27).
`cargo xtask check-guest-binaries` checks each built DLL's base, and
which of our DLLs it may import from (D103, D164), against a table in
`xtask/src/checks.rs` that a unit test keeps equal to this one.


### vcruntime140.dll (M8b Tasks 12 and 14, D164, D166, D168)

- Exports exactly `_CxxThrowException`, `__C_specific_handler`,
  `__CxxFrameHandler3`, `__current_exception`,
  `__current_exception_context`, `__std_exception_copy`,
  `__std_exception_destroy`, `__std_terminate`, `_purecall`, `memchr`,
  `memcmp`, `memcpy`, `memmove`, `memset`, `strchr` and `strstr`.
  `__C_specific_handler` is an export forwarder to
  `ntdll.__C_specific_handler`, and `strchr` and `strstr` to ucrtbase's,
  so `GetProcAddress` and a program's import slot get those DLLs' functions
  (Microsoft's DLL has its own). `memcpy`, `memmove`, `memset` and `memcmp`
  are guest-common's assembly, the same code ucrtbase and msvcrt export;
  `memchr` is the DLL's own.
- D796 adds `__intrinsic_setjmp` and `longjmp`, export forwarders to
  ntdll's `_setjmp` and `longjmp` (D80), and `__uncaught_exception` and
  `__uncaught_exceptions`, which read the thread block's `unwinding` count
  (offset 0x20; the block is 40 bytes since D796).
- D1640 adds `__C_specific_handler_noexcept` (x64), `__vcrt_GetModuleFileNameW`,
  `__vcrt_InitializeCriticalSectionEx` and `__vcrt_LoadLibraryExW`; the last three call
  kernelbase's functions, so the DLL imports from kernelbase too.
- Win64 convention: RDI and RSI are saved with unwind information, so an
  access violation inside a mem function unwinds to the caller's
  `__except`; the direction flag is clear on return (`memmove` sets it
  only for a backward copy).
- It imports from ntdll (`RtlRaiseException`, `RtlUnwindEx`,
  `RtlPcToFileHeader`, the FLS and heap functions) and ucrtbase
  (`terminate`, `abort`, `malloc`, `free`). Its entry point allocates the
  FLS slot of the per-thread exception block at process attach.
- A program gets it from the DLL set beside `minwine`, or `--system32`'s
  (D1084); it is not copied into a prefix (D164).

### vcruntime140_1.dll (M8b Task 14, D166, D168)

- Exports exactly `__CxxFrameHandler4`. The debugger hooks
  `__NLG_Dispatch2` and `__NLG_Return2` of Microsoft's DLL are absent.
- Imports ntdll's `RtlUnwindEx` and `RtlPcToFileHeader`,
  vcruntime140's `__current_exception` and `__std_terminate`, and
  ucrtbase's `abort` (D1462). It shares
  vcruntime140's glue source and its own copy of the assembly; the
  thread block is vcruntime140's.
- Like vcruntime140, it comes from the DLL set, not from the prefix.

### msvcp140.dll (M8b Task 14, D166, D169)

Built in Task 14 (D166, option A, approved 2026-11-03; D169). The layouts
follow `microsoft/STL` at commit `e1ed302683e5e822f663fbb0f44cee7e9ddc6af0`,
used as a layout reference only (no code; `stl/src` not read). The headers'
SHA-256 are in Task 14's record. Offsets are x64, in hex. Each one that
glslang.exe's inlined code also reads was checked against its machine code.

- **Imports:** ntdll (`RtlInitializeCriticalSection`,
  `RtlEnter/LeaveCriticalSection`, `RtlAcquire/ReleaseSRWLockExclusive`,
  `NtWaitForSingleObject`, `NtQueryInformationThread`, `NtClose`), ucrtbase
  (`malloc`, `free`, `__acrt_iob_func`, `fopen`, `fclose`, `fflush`,
  `fwrite`, `fread`, `fputc`, `fgetc`, `ungetc`, `_fseeki64`, `_ftelli64`,
  `setvbuf`, `_lock_file`, `_unlock_file`, and since D796
  `___lc_codepage_func`, `___mb_cur_max_func`, `___lc_locale_name_func`,
  `_errno`, and since D881 `setlocale`, `localeconv`, `__pctype_func`,
  `rand_s`, `strftime`) and vcruntime140 (`_CxxThrowException`, `__std_exception_copy`,
  `__std_exception_destroy`, and since D796 `__uncaught_exception`).
- **Since D906:**
  - **Imports:** msvcp140 also imports from kernelbase
    (`FormatMessageA`, `LocaleNameToLCID`, `CompareStringA`,
    `LCMapStringA`). It adds ntdll's `RtlPcToFileHeader`,
    `RtlRaiseException`, `RtlRunOnceExecuteOnce` and
    `RtlGetLastWin32Error`; ucrtbase's `realloc`,
    `___lc_collate_cp_func` and `_wcsdup`; and vcruntime140's
    `__current_exception` and `_purecall`.
  - **Layouts:**
    - the `wchar_t` streams have the `char` layouts below, except that
      `basic_ios<wchar_t>` has a `wchar_t` `_Fillch` at 58 (size 60);
    - `codecvt<wchar_t, char, _Mbstatet>` (40) is a `facet` with `_Cvt`
      at 10;
    - `_Collvec` (10) has `_Page` at 0 and `_LocaleName` at 8;
    - `exception_ptr` (10) has the record at 0 and minwine's control
      block at 8;
    - `regex_error` (20) is an `exception` with `_Err` at 18;
    - `future_error` (28) has the `system_error` layout.
  - **Vftables:** the wide streambuf has the 15 `basic_streambuf` slots.
    `codecvt<wchar_t>` has the `codecvt` slots. `ios_base` has one slot,
    and `_Facet_base` has three, the last two `_purecall`.
    `system_category` has the six `error_category` slots, and its
    `_Addr` is 7.
  - **Data exports:** the eight `??_7` vftables are exported as data.
- **Since D911:**
  - **Imports:** kernelbase's `CreateThreadpoolWork`,
    `SubmitThreadpoolWork`, `CloseThreadpoolWork`, `GetModuleHandleExW`,
    `FreeLibraryWhenCallbackReturns` and
    `GetLogicalProcessorInformationEx`; ucrtbase's `_beginthreadex`, `exp`
    and `sinh`.
  - **Layouts** (the first two read from Clair Obscur's `libxess.dll`
    call sites):
    - `Concurrency::details::_Threadpool_chore` (18): 0 the work object;
      8 the callback; 10 its data;
    - `std::function` (40): seven pointers of storage; 38 the
      `_Func_base *` (null when empty, the storage's own address when
      stored locally); `_Func_base` slots 2 `_Do_call`, 4
      `_Delete_this(bool)`. Passed by value as a pointer to the caller's
      copy, which the callee destroys;
    - `task_continuation_context` (10): 0 the context pointer; 8
      `_M_RunInline`.
  - **Vftables:** `overflow_error` has the `exception` slots.
- **Entry point:** at process attach, the `_Lockit` locks, the classic
  locale, the error categories, then `cin`, `cout`, `cerr`.
- **Like the vcruntime DLLs, it comes from the DLL set, not from the
  prefix** (D164, D166, D1084).

| object (header) | size | fields |
|---|---|---|
| `ios_base` (`xiosbase`) | 48 | 0 vfptr; 8 `_Stdstr`; 10 `_Mystate`; 14 `_Except`; 18 `_Fmtfl`; 20 `_Prec`; 28 `_Wide`; 30 `_Arr`; 38 `_Calls`; 40 `_Ploc` |
| `basic_ios<char>` (`ios`) | 60 | `ios_base`; 48 `_Mystrbuf`; 50 `_Tiestr`; 58 `_Fillch` |
| `basic_streambuf<char>` (`streambuf`) | 68 | 0 vfptr; 8 `_Gfirst`; 10 `_Pfirst`; 18 `_IGfirst`; 20 `_IPfirst`; 28 `_Gnext`; 30 `_Pnext`; 38 `_IGnext`; 40 `_IPnext`; 48 `_Gcount` (int); 4C `_Pcount` (int); 50 `_IGcount`; 58 `_IPcount`; 60 `_Plocale` |
| `basic_filebuf<char>` (`__msvc_filebuf.hpp`) | 98 | `basic_streambuf`; 68 `_Pcvt`; 70 `_Mychar`; 71 `_Wrotesome`; 74 `_State` (`_Mbstatet`); 7C `_Closef`; 80 `_Myfile`; 88 `_Set_eback`; 90 `_Set_egptr` |
| `basic_ostream<char>` (`__msvc_ostream.hpp`, `vtordisp(2)`) | 70 | 0 vbptr; C vtordisp; 10 `basic_ios` (virtual) |
| `basic_istream<char>` (`istream`, `vtordisp(2)`) | 78 | 0 vbptr; 8 `_Chcount`; 14 vtordisp; 18 `basic_ios` (virtual) |
| `basic_iostream<char>` (`istream`) | 80 | 0 `basic_istream` part (vbptr, `_Chcount`); 10 `basic_ostream` part (vbptr); 1C vtordisp; 20 `basic_ios` (virtual) |
| `fpos<_Mbstatet>` (`iosfwd`) | 18 | 0 `_Myoff`; 8 `_Fpos`; 10 `_Mystate` (`_Wchar` u32, `_Byte` u16, `_State` u16) |
| `locale` (`xlocale`; two empty bases, "TRANSITION, ABI") | 10 | 8 `_Ptr` |
| `locale::facet` (`xlocale`, `xfacet`) | 10 | 0 vfptr; 8 `_Myrefs` (u32) |
| `locale::_Locimp` (`xlocale`) | 38 | `facet`; 10 `_Facetvec`; 18 `_Facetcount`; 20 `_Catmask`; 24 `_Xparent`; 28 `_Name` (`_Yarn<char>`: 28 `_Myptr`, 30 `_Nul`) |
| `locale::id` (`xlocale`) | 8 | 0 `_Id` |
| `_Lockit` (`yvals.h`) | 4 | 0 `_Locktype` |
| `_Yarn<wchar_t>` (`xlocinfo`, D796) | 10 | 0 `_Myptr`; 8 `_Nul` (u16) |
| `_Locinfo` (`xlocinfo`, D796) | 68 | 0 `_Lock`; 8 `_Days`; 18 `_Months` (`_Yarn<char>`); 28 `_W_Days`; 38 `_W_Months` (`_Yarn<wchar_t>`); 48 `_Oldlocname`; 58 `_Newlocname` |
| `_Cvtvec` (`xlocinfo.h`, D796) | 2C | 0 `_Page` (u32); 4 `_Mbcurmax` (u32); 8 `_Isclocale` (int); C `_Isleadbyte` (32 bytes, a bit per byte value) |
| `_Ctypevec` (`xlocinfo.h`, D881) | 20 | 0 `_Page` (u32); 8 `_Table`; 10 `_Delfl` (int); 18 `_LocaleName` |
| `ctype<char>` (`xlocale`, D881) | 30 | `facet`; 10 `_Ctype` (`_Ctypevec`: `_Table` at 18, as Microsoft's accessor `ctype<char>::table` reads it) |
| `ostreambuf_iterator<char>` (`iterator`, D881) | 10 | 0 `_Failed` (bool); 8 `_Strbuf` |
| `_MP_arr` (`random`, D796) | 28 | five `unsigned long long`; the contents between calls are msvcp140's own (D796) |
| `exception` (`vcruntime_exception.h`, D165) | 18 | 0 vfptr; 8 `_What`; 10 `_DoFree` |
| `system_error`, `ios_base::failure` (`system_error`, `xiosbase`) | 28 | `exception`; 18 `_Mycode._Myval`; 20 `_Mycode._Mycat` |
| `error_category` (`system_error`) | 10 | 0 vfptr; 8 `_Addr` (generic 3, iostream 5) |
| `string` (`xstring`, `_String_val`) | 20 | 0 buffer (16) or pointer; 10 `_Mysize`; 18 `_Myres` (15 when inline) |
| `_Smanip<streamsize>` (`iomanip`) | 10 | 0 `_Pfun`; 8 `_Manarg` |
| `_Thrd_t` (`__msvc_threads_core.hpp`) | 10 | 0 `_Hnd`; 8 `_Id` |
| `_Mtx_internal_imp_t` (`__msvc_threads_core.hpp`) | 50 | 0 `_Type`; 8 critical-section storage (64; 10 `_M_srw_lock`); 48 `_Thread_id` (-1 free); 4C `_Count` |

- **Virtual function slots.** `basic_streambuf`: 0 deleting destructor, 1
  `_Lock`, 2 `_Unlock`, 3 `overflow`, 4 `pbackfail`, 5 `showmanyc`, 6
  `underflow`, 7 `uflow`, 8 `xsgetn`, 9 `xsputn`, 10 `seekoff`, 11
  `seekpos`, 12 `setbuf`, 13 `sync`, 14 `imbue` (glslang's own
  `basic_filebuf` and `basic_stringbuf` tables agree). A facet: 0
  destructor, 1 `_Incref`, 2 `_Decref`; `codecvt` adds 3
  `do_always_noconv`, 4 `do_max_length`, 5 `do_encoding`, 6 `do_in`, 7
  `do_out`, 8 `do_unshift`, 9 `do_length`; `ctype<char>` (D881) adds 3
  `do_tolower(char *, const char *)`, 4 `do_tolower(char)`, 5 and 6 the
  same for `do_toupper`, 7 `do_widen` of a range, 8 `do_widen(char)`, 9
  `do_narrow` of a range, 10 `do_narrow(char, char)`; `time_put<char>`
  (D881) adds 3 `do_put`. Both orders were read from the exported `??_7`
  vftables of Microsoft's msvcp140.dll 14.51.36247.0. `error_category`: 0 destructor, 1
  `name`, 2 `message`, 3 `default_error_condition`, 4
  `equivalent(const error_code&, int)`, 5 `equivalent(int, const
  error_condition&)` (overloads in reverse order). An exception: 0
  destructor, 1 `what`. The streams have one slot, the deleting
  destructor, in the `ios_base` part. The quadword before each vftable is
  0 (no RTTI locator, D169).
- **D796's four rows** (`_Yarn<wchar_t>`, `_Locinfo`, `_Cvtvec`,
  `_MP_arr`) are inferred from the public headers' declarations as
  remembered, not checked against the pinned commit nor against a game's
  machine code: the programs that call them (a target program 2018 and
  target program) were not disassembled.
- **Virtual base tables:** `{0, offset of basic_ios from the vbptr}`: 0x10
  (ostream), 0x18 (istream), 0x20 and 0x10 (iostream's two vbptrs).
- **Calling forms.** A constructor of a class with a virtual base takes the
  "most derived" `int` after its declared parameters. Their destructors
  (`??1`) and the vftable's deleting destructor take `this` at the virtual
  base (as the class's own layout places it, and as the vtordisp corrects
  it). Class results of member functions (`getloc`, `imbue`, `tellg`,
  `seekoff`, `message`, `default_error_condition`) and the 16-byte
  `_Smanip` of `setw` come back through the hidden pointer; `seekpos` and
  `_Thrd_join` take their 24- and 16-byte arguments by reference.
- **ThrowInfo graphs** (D165) for `bad_alloc`, `length_error`,
  `out_of_range`, `bad_function_call`, `system_error` and
  `ios_base::failure`, most derived first, each type with a copy
  constructor, `bad_alloc`'s with property 0x10 (as MSVC emits it).

- **Exports** exactly the 96 names glslang.exe 16.6.0 imports (D166). Its
  `FILE` objects are ucrtbase's, and its exceptions are thrown through
  vcruntime140's `_CxxThrowException`. The six data exports are marked
  `DATA`:

  ```text
  ??0?$basic_ios@DU?$char_traits@D@std@@@std@@IEAA@XZ
  ??0?$basic_iostream@DU?$char_traits@D@std@@@std@@QEAA@PEAV?$basic_streambuf@DU?$char_traits@D@std@@@1@@Z
  ??0?$basic_istream@DU?$char_traits@D@std@@@std@@QEAA@PEAV?$basic_streambuf@DU?$char_traits@D@std@@@1@_N@Z
  ??0?$basic_ostream@DU?$char_traits@D@std@@@std@@QEAA@PEAV?$basic_streambuf@DU?$char_traits@D@std@@@1@_N@Z
  ??0?$basic_streambuf@DU?$char_traits@D@std@@@std@@IEAA@XZ
  ??0_Lockit@std@@QEAA@H@Z
  ??1?$basic_ios@DU?$char_traits@D@std@@@std@@UEAA@XZ
  ??1?$basic_iostream@DU?$char_traits@D@std@@@std@@UEAA@XZ
  ??1?$basic_istream@DU?$char_traits@D@std@@@std@@UEAA@XZ
  ??1?$basic_ostream@DU?$char_traits@D@std@@@std@@UEAA@XZ
  ??1?$basic_streambuf@DU?$char_traits@D@std@@@std@@UEAA@XZ
  ??1_Lockit@std@@QEAA@XZ
  ??5?$basic_istream@DU?$char_traits@D@std@@@std@@QEAAAEAV01@AEAN@Z
  ??6?$basic_ostream@DU?$char_traits@D@std@@@std@@QEAAAEAV01@G@Z
  ??6?$basic_ostream@DU?$char_traits@D@std@@@std@@QEAAAEAV01@H@Z
  ??6?$basic_ostream@DU?$char_traits@D@std@@@std@@QEAAAEAV01@I@Z
  ??6?$basic_ostream@DU?$char_traits@D@std@@@std@@QEAAAEAV01@_J@Z
  ??6?$basic_ostream@DU?$char_traits@D@std@@@std@@QEAAAEAV01@_K@Z
  ??6?$basic_ostream@DU?$char_traits@D@std@@@std@@QEAAAEAV01@M@Z
  ??6?$basic_ostream@DU?$char_traits@D@std@@@std@@QEAAAEAV01@N@Z
  ??6?$basic_ostream@DU?$char_traits@D@std@@@std@@QEAAAEAV01@_N@Z
  ??6?$basic_ostream@DU?$char_traits@D@std@@@std@@QEAAAEAV01@P6AAEAV01@AEAV01@@Z@Z
  ??6?$basic_ostream@DU?$char_traits@D@std@@@std@@QEAAAEAV01@P6AAEAVios_base@1@AEAV21@@Z@Z
  ?always_noconv@codecvt_base@std@@QEBA_NXZ
  ?cerr@std@@3V?$basic_ostream@DU?$char_traits@D@std@@@1@A  DATA
  ?cin@std@@3V?$basic_istream@DU?$char_traits@D@std@@@1@A  DATA
  ?classic@locale@std@@SAAEBV12@XZ
  ?clear@?$basic_ios@DU?$char_traits@D@std@@@std@@QEAAXH_N@Z
  _Cnd_do_broadcast_at_thread_exit
  ?cout@std@@3V?$basic_ostream@DU?$char_traits@D@std@@@1@A  DATA
  ?eback@?$basic_streambuf@DU?$char_traits@D@std@@@std@@IEBAPEADXZ
  ?egptr@?$basic_streambuf@DU?$char_traits@D@std@@@std@@IEBAPEADXZ
  ?epptr@?$basic_streambuf@DU?$char_traits@D@std@@@std@@IEBAPEADXZ
  ?fill@?$basic_ios@DU?$char_traits@D@std@@@std@@QEAADD@Z
  ?fill@?$basic_ios@DU?$char_traits@D@std@@@std@@QEBADXZ
  ?_Fiopen@std@@YAPEAU_iobuf@@PEBDHH@Z
  ?flags@ios_base@std@@QEAAHH@Z
  ?flags@ios_base@std@@QEBAHXZ
  ?flush@?$basic_ostream@DU?$char_traits@D@std@@@std@@QEAAAEAV12@XZ
  ?_Getcat@?$codecvt@DDU_Mbstatet@@@std@@SA_KPEAPEBVfacet@locale@2@PEBV42@@Z
  ?_Getgloballocale@locale@std@@CAPEAV_Locimp@12@XZ
  ?getloc@?$basic_streambuf@DU?$char_traits@D@std@@@std@@QEBA?AVlocale@2@XZ
  ?_Gninc@?$basic_streambuf@DU?$char_traits@D@std@@@std@@IEAAPEADXZ
  ?good@ios_base@std@@QEBA_NXZ
  ?gptr@?$basic_streambuf@DU?$char_traits@D@std@@@std@@IEBAPEADXZ
  ?id@?$codecvt@DDU_Mbstatet@@@std@@2V0locale@2@A  DATA
  ?_Id_cnt@id@locale@std@@0HA  DATA
  ?imbue@?$basic_ios@DU?$char_traits@D@std@@@std@@QEAA?AVlocale@2@AEBV32@@Z
  ?imbue@?$basic_streambuf@DU?$char_traits@D@std@@@std@@MEAAXAEBVlocale@2@@Z
  ?in@?$codecvt@DDU_Mbstatet@@@std@@QEBAHAEAU_Mbstatet@@PEBD1AEAPEBDPEAD3AEAPEAD@Z
  ?_Init@?$basic_streambuf@DU?$char_traits@D@std@@@std@@IEAAXXZ
  ?_Lock@?$basic_streambuf@DU?$char_traits@D@std@@@std@@UEAAXXZ
  _Mtx_lock
  _Mtx_unlock
  ?_Osfx@?$basic_ostream@DU?$char_traits@D@std@@@std@@QEAAXXZ
  ?out@?$codecvt@DDU_Mbstatet@@@std@@QEBAHAEAU_Mbstatet@@PEBD1AEAPEBDPEAD3AEAPEAD@Z
  ?pbase@?$basic_streambuf@DU?$char_traits@D@std@@@std@@IEBAPEADXZ
  ?_Pninc@?$basic_streambuf@DU?$char_traits@D@std@@@std@@IEAAPEADXZ
  ?pptr@?$basic_streambuf@DU?$char_traits@D@std@@@std@@IEBAPEADXZ
  ?precision@ios_base@std@@QEAA_J_J@Z
  ?precision@ios_base@std@@QEBA_JXZ
  ?put@?$basic_ostream@DU?$char_traits@D@std@@@std@@QEAAAEAV12@D@Z
  ?_Raise_handler@std@@3P6AXAEBVexception@stdext@@@ZEA  DATA
  ?rdbuf@?$basic_ios@DU?$char_traits@D@std@@@std@@QEBAPEAV?$basic_streambuf@DU?$char_traits@D@std@@@2@XZ
  ?read@?$basic_istream@DU?$char_traits@D@std@@@std@@QEAAAEAV12@PEAD_J@Z
  ?sbumpc@?$basic_streambuf@DU?$char_traits@D@std@@@std@@QEAAHXZ
  ?seekg@?$basic_istream@DU?$char_traits@D@std@@@std@@QEAAAEAV12@_JH@Z
  ?setbuf@?$basic_streambuf@DU?$char_traits@D@std@@@std@@MEAAPEAV12@PEAD_J@Z
  ?setf@ios_base@std@@QEAAHHH@Z
  ?setstate@?$basic_ios@DU?$char_traits@D@std@@@std@@QEAAXH_N@Z
  ?setw@std@@YA?AU?$_Smanip@_J@1@_J@Z
  ?sgetc@?$basic_streambuf@DU?$char_traits@D@std@@@std@@QEAAHXZ
  ?showmanyc@?$basic_streambuf@DU?$char_traits@D@std@@@std@@MEAA_JXZ
  ?sputc@?$basic_streambuf@DU?$char_traits@D@std@@@std@@QEAAHD@Z
  ?sputn@?$basic_streambuf@DU?$char_traits@D@std@@@std@@QEAA_JPEBD_J@Z
  ?sync@?$basic_streambuf@DU?$char_traits@D@std@@@std@@MEAAHXZ
  ?_Syserror_map@std@@YAPEBDH@Z
  ?tellg@?$basic_istream@DU?$char_traits@D@std@@@std@@QEAA?AV?$fpos@U_Mbstatet@@@2@XZ
  _Thrd_id
  _Thrd_join
  ?_Throw_Cpp_error@std@@YAXH@Z
  ?tie@?$basic_ios@DU?$char_traits@D@std@@@std@@QEBAPEAV?$basic_ostream@DU?$char_traits@D@std@@@2@XZ
  ?uflow@?$basic_streambuf@DU?$char_traits@D@std@@@std@@MEAAHXZ
  ?_Unlock@?$basic_streambuf@DU?$char_traits@D@std@@@std@@UEAAXXZ
  ?unshift@?$codecvt@DDU_Mbstatet@@@std@@QEBAHAEAU_Mbstatet@@PEAD1AEAPEAD@Z
  ?widen@?$basic_ios@DU?$char_traits@D@std@@@std@@QEBADD@Z
  ?width@ios_base@std@@QEAA_J_J@Z
  ?width@ios_base@std@@QEBA_JXZ
  ?_Winerror_map@std@@YAHH@Z
  ?write@?$basic_ostream@DU?$char_traits@D@std@@@std@@QEAAAEAV12@PEBD_J@Z
  ?_Xbad_alloc@std@@YAXXZ
  ?_Xbad_function_call@std@@YAXXZ
  ?_Xlength_error@std@@YAXPEBD@Z
  ?_Xout_of_range@std@@YAXPEBD@Z
  ?xsgetn@?$basic_streambuf@DU?$char_traits@D@std@@@std@@MEAA_JPEAD_J@Z
  ?xsputn@?$basic_streambuf@DU?$char_traits@D@std@@@std@@MEAA_JPEBD_J@Z
  ```

  The demangled list is in Task 13's evidence
  (`target/m8b/task13/inventory-20261103-192859/msvcp140-demangled.tsv`).

## Std handles

| handle | value | access |
|---|---|---|
| stdin | 4 | read |
| stdout | 8 | write |
| stderr | 12 | write |

They are the broker's handles, created first, and stored in
`RTL_USER_PROCESS_PARAMETERS` (`nt_types::Handle::STD_INPUT` and so on).
The current directory's handle there names the executable's directory by
default, or `C:\work` with `--work-dir` (D97), opened before the guest runs.
Handle values are multiples of 4, and the low two bits are ignored, as on Windows.

## Prefix namespace and process names (M8a, D97)

C: is the persistent prefix's drive_c; Z: is the host root. Both use ordinary
host symlinks and case-insensitive component lookup. Two C: folders can be
overlays. `C:\Windows\System32` is the folder `--system32` names, else
`../guest/system32` beside the binary when it holds a guest DLL set (D1084);
without either it is the prefix's own. `C:\work` is the folder `--work-dir`
names. Under the System32 overlay, a name directly in
`C:\Windows\System32` that the overlay lacks opens, stats and lists from the
prefix's own `drive_c/Windows/System32`; the overlay wins for every name it
has (D859). A change to a name directly in `C:\Windows\System32` is made in
the prefix's own System32, never in the overlay (D928): a new file or folder
is created there; an overlay file opened for writing, superseding,
overwriting or `DELETE` is first copied there; a rename or hard link to such
a name lands there. A first folder below System32 the overlay lacks is
walked from the prefix's System32. Default image/current-directory names
are C: paths when inside drive_c and Z: paths otherwise. The command line,
process parameters, PEB/LDR full names and DLL application search use those
same paths. Current-directory storage retains its existing 260-unit bound;
module full names must fit the existing LDR slot rather than being truncated.
Native object names use `\Device\HarddiskVolume1` for C: and
`\Device\HarddiskVolume2` for Z:, with both spellings accepted by the resolver.
`\SystemRoot` names `\??\C:\Windows`, in any case (D953). Every prefix has the
empty system catalog folder
`C:\Windows\System32\CatRoot\{F750E6C3-38EE-11D1-85E5-00C04FC295EE}` (D953).
Volume data stays synthetic. Final-path formatting uses the logical drive;
physical symlink target canonicalization remains unsupported. No syscall
numbers, structure offsets or status-fd framing change.

The environment uses prefix defaults (including the selected user profile and
temp directory), then --env overrides. Host display/Vulkan/SDL environment
variables stay available to host libraries and are not copied into this block.
Conformance explicitly pins its historical C:\app/C:\work layout and guest
variables in a disposable prefix. Runtime launches never delete prefixes.

## TEB / PEB / structure offsets (x64)

See `crates/nt-types/src/layout.rs` and plan §7. Verify any new offset
against the `phnt` headers. The TEB, PEB, `RTL_USER_PROCESS_PARAMETERS`
and `KUSER_SHARED_DATA` offsets used so far were checked in M2 (D31).
`TEB.LastStatusValue` (0x1250) was checked under the oracle in M3, and the
loader structures, TLS fields and `KUSER_SHARED_DATA` time fields in M4.

The version a program sees (D59): `GetVersion(Ex)` and `VerifyVersionInfo`
report 6.2.9200, as for a program without a compatibility manifest;
`RtlGetVersion`, `RtlGetNtVersionNumbers`, `KUSER_SHARED_DATA` and the
PEB report 10.0.26100 (D595; the build number with the 0xF0000000 marker,
0xF00065F4, from `RtlGetNtVersionNumbers`). The suite mask and product type
are a Windows 11 Pro client's, from its run of `m9_version_probe` (D604):
`RtlGetVersion` 0x100 and 1, `KUSER_SHARED_DATA.SuiteMask` 0x110,
`MitigationPolicies` 0x0A and `SharedDataFlags` 0x100 (the edition's bit
only).

| structure | allocated | notes |
|---|---|---|
| TEB | 2 pages | 0x1838 bytes in 10.0.19045; past them, minwine's own: 0x1900 the thread's process-heap cache (D393); 0x1918 the top of the thread's raw-syscall stack (0: none) and 0x1920 the raw-syscall entry's scratch word (D977); 0x1928 how deep the thread is in code where another may not stop it, 0x192C 1 while its end is put off (D1218), and 0x1930 a stop put off meanwhile (D1106); 0x1940 the address of its wait-table node, or 0 (D1218); 0x1938 the host's FS base of a 32-bit program's thread, else 0 (D1154); 0x1948 the thread's `errno` in ntdll (D1272); 0x1950 a word of 8 bytes that is 1 while one of the thread's debug registers is not 0, which the host writes and ntdll reads (D1656). A TEB32 has the stop words at 0x1068, 0x106C and 0x1070, the node at 0x1080, that `errno` at 0x1088, and the debug registers' word at 0x1090 |
| PEB | 1 page | 0x7C8 bytes in 10.0.19045 (10.0.26100's last nonzero byte is at 0x7BD, D595); `Ldr` points at ntdll's `minwine_ldr_data` (D55, D1643); `ProcessHeap` set by ntdll (M3); `FastPebLock`, `LoaderLock` and the TLS bitmaps are ntdll's variables (D1643) |
| `PEB_LDR_DATA`, `LDR_DATA_TABLE_ENTRY` | ntdll's data export `minwine_ldr_data` (D1643), a runtime-owned region | 0x58 and 0x120 bytes; the three module lists, written by the runtime and never read back (D55) |
| `RTL_USER_PROCESS_PARAMETERS` | 0x440 + strings | normalized; the strings follow the structure (D37) |
| environment block | its size | separate allocation; UTF-16 `NAME=value\0`... `\0` (D37) |

## API sets

`api/apiset.txt` is the API set schema of 10.0.26100 at update revision
8037: the in-memory schema of a Windows 11 Pro client, printed by
`m9_version_probe` and generated by `cargo xtask api-ref
import-apiset-observed` (D594, D603; before it, 10.0.19045's from a real
`apisetschema.dll`, D18). One line per contract:

```text
<contract> <host|-> [importer=host ...]
api-ms-win-core-file-l1-2-5     kernelbase.dll
api-ms-win-core-io-l1-1-1       kernel32.dll kernel32.dll=kernelbase.dll
```

- **Lookup:** drop `.dll` and the last `-N` component of the requested name,
  then compare the rest case-insensitively with the contract name minus its
  last `-N`. So `api-ms-win-core-file-l1-2-0.dll` resolves through
  `api-ms-win-core-file-l1-2-5`.
- **Host `-`:** the schema names no host, and loading the contract fails.
- **`importer=host`:** this host replaces the default when the importing
  module is `importer`. kernel32 importing `api-ms-win-core-io-*` gets
  kernelbase, which stops kernel32 from resolving to itself. For a
  forwarder that names an API set, the importer is the forwarding module.
- **Not in the schema:** only names starting with `api-` or `ext-` are
  looked up. One the schema doesn't list is treated as an ordinary DLL name.

The loader doesn't read `api/apiset.txt` at runtime. `cargo xtask
apiset-table` compiles it into `crates/rtl/src/apiset_table.rs`, and CI
checks that the table is up to date (D21).

## msvcrt's descriptor table (M11, D1230)

`msvcrt.dll!__pioinfo` is 64 pointers to blocks of 32 `ioinfo`, 56 bytes on x64
and 36 on x86 (inferred): `osfhnd` at 0; `osfile` u8 at 8 (x86 4); `pipech` u8 at 9
(5), a line feed for none; `lockinitflag` i32 at 12 (8), always 0; a
CRITICAL_SECTION, never initialized, at 16 (12). `__badioinfo` is a free entry.

## CRT locale structures (M8b Task 18, D177)

Both UCRT and Windows 7+ msvcrt expose the Windows `struct lconv` with
size 152 and alignment 8 on x64. Each DLL owns its objects/state; no CRT
export or state is forwarded into the other CRT. Returned strings have
static lifetime. `localeconv` fills a per-thread object; changing its
fields does not change locale settings, and later calls can overwrite it.

| Offset | Type | Fields in order |
|---:|---|---|
| 0..72 | ten `char *` (8 bytes each) | decimal_point, thousands_sep, grouping, int_curr_symbol, currency_symbol, mon_decimal_point, mon_thousands_sep, mon_grouping, positive_sign, negative_sign |
| 80..87 | eight `char` (1 byte each) | int_frac_digits, frac_digits, p_cs_precedes, p_sep_by_space, n_cs_precedes, n_sep_by_space, p_sign_posn, n_sign_posn |
| 88..144 | eight `wchar_t *` (8 bytes each; 16-bit pointees) | _W_decimal_point, _W_thousands_sep, _W_int_curr_symbol, _W_currency_symbol, _W_mon_decimal_point, _W_mon_thousands_sep, _W_positive_sign, _W_negative_sign |

Checked against Microsoft SDK locale.h field definitions and the installed
Windows-target locale.h; guest static assertions check size and offsets.
This corrects D118's legacy-only 88-byte internal storage description.
D177 records the source and the bounded C/English-US conventions, including
unverified exact Windows fields. `_time64` takes an optional pointer to a
signed 64-bit seconds value; it does not expose an NT tick value or local time.
No syscall number or gate layout changes.

## Loaded-image resources and version files (M8b Task 21, D181)

No syscall or gate layout changes. New ntdll exports are guest-local readers
using the existing guest-pointer contract. The following undocumented NT
signatures/layouts are implementation choices still requiring native Windows
verification; the corresponding API statuses remain partial:

- `LdrFindResource_U(base, info, level, out)` and
  `LdrFindResourceDirectory_U(base, info, level, out)` return 32-bit NTSTATUS.
  `info` is three x64 ULONG_PTR fields (type, name, language), using IDs or
  terminated UTF-16 type/name pointers. Level is a 32-bit ULONG.
- `LdrFindResourceEx_U(flags, base, info, level, out)` accepts flags zero in
  this subset. Nonzero flags fail visibly with STATUS_NOT_SUPPORTED.
- `LdrAccessResource(base, entry, data_out, size_out)` returns the image-backed
  payload pointer and DWORD size through optional outputs.
- `LdrEnumResources(base, info, level, count_inout, entries)` uses DWORD count
  and 40-byte x64 records: ULONG_PTR type/name/language at 0/8/16, payload
  pointer at 24, DWORD size/reserved at 32/36. Named record keys point to
  counted PE UTF-16 strings; Win32 callbacks receive temporary terminated
  strings instead. Insufficient capacity returns total required record count
  and STATUS_INFO_LENGTH_MISMATCH, writing only the supplied capacity.
- `RtlFindMessage(base, type, language, id, entry_out)` takes DWORD type,
  language and message ID, and returns a pointer to MESSAGE_RESOURCE_ENTRY,
  including WORD length/flags. The name-1 lookup and precise NT statuses
  remain unverified Windows choices.

The Win32 wrappers resolve NULL HMODULE to the main image; HRSRC identifies a
resource data-entry record. LoadResource returns image data, LockResource
returns that pointer and FreeResource is the documented obsolete FALSE no-op.
Loaded PE32+ images are supported; data-file handles, MUI satellites and full
Windows language fallback remain incomplete. Enumeration callback arguments
use the standard Win64 convention with the caller's original type/name and
LONG_PTR context. ANSI names use the existing ACP conversion.

Kernelbase's version APIs read file bytes through normal NT-backed file I/O;
they never execute the file. The bounded parser is shared from
`crates/pe-core/src/resource_file.rs` (D682). Returned buffers contain the root
VS_VERSION_INFO block, with bounded truncation. MUI merging, full loader search
and ANSI query conversion remain incomplete. VerFindFile supports private
application-directory placement, not shared-system/in-use/search breadth.

## Task 21 native primitive/message observations (D187)

Run 42085711142 observes Windows Server 2025 26100.33674 only. No syscall
number, gate, DLL export signature or pointer-access mechanism changes.

- `short _dnorm(unsigned short *)` and `_o__dnorm` mutate four little-endian
  words; `_fdnorm` mutates two. The fraction alone is normalized, the sign
  retained and exponent cleared, even for normal/infinite/NaN bit patterns.
  Return is the adjusted characteristic `1 - shift` (1 for zero fraction),
  correcting D184's classification hypothesis. Guards, MXCSR and errno were
  unchanged in the capture. Broader build coverage remains open.
- `_except1`/`_o__except1` retain the candidate Win64 signature
  `(ULONG flags, int op, double arg, double result, ULONG cw, void *unknown)`.
  Captured calls establish successful result/MXCSR paths, single-flag raised
  codes, and an App/OS errno split. For the pinned categories App op20 invokes
  the `exp` matherr callback; OS calls bypass it. Positive overflow with
  `cw=0x7f80` returns max finite. Combined-flag dispatch and the exception
  record still differ from the candidate; this is not a complete private ABI.
- `RtlFormatMessage`'s buffer size and success length are bytes, the latter
  including NUL. NULL returned length is allowed; on success NUL is written
  and following buffer units stay untouched. Wrapping/stars/unsupported insert
  letters follow D187's native regressions. Insert-local overflow writes still
  need work. The no-insert `RtlFormatMessageEx` call agrees, but all four probe
  insert calls fault; its candidate final argument is not a verified flags ABI.

D187 and the per-line findings retain the native evidence and limitations.


D188 correction to the Task21 observation notes:236 native `_except1` calls
now have passing D49 replays, including statusfp and App/OS error/callback
state, the captured combined masks and40 full exception records. Flag0x80
is preserved by constructing the bounded EXCEPTION_RECORD and calling the
existing ntdll RtlRaiseException export from ucrtbase (new import only, no
export/syscall signature change). The captured record has Precision0, zero
Operand2, and the exact captured Cause/Enable/Status/Result bytes. Other masks,
operation names and record/callback mutation remain unverified; no broader
private ABI is claimed. Ex's pointer-context ABI and RtlFindMessage/RtlLoadString
remain unverified and have new observation calls. NT insert-local truncation
and the126 public FormatMessageW width controls now have passing regressions.

## M9 original-main service and callback bridge (D230–D232)

Private Local calls appended after 80 (never ntdll exports):

| nr | private call | argc |
|---:|---|---:|
| 81 | MinwinePlatformRequest(envelope, byte_length, completion, capacity) | 4 |
| 82 | MinwineCallback(entry, module_base, frame, byte_length, result_u64_out) | 5 |

All wire integers are little-endian. Platform envelopes are exactly 32 bytes
plus 0–4096 owned payload bytes: u32 version=1, operation (1 identity, 2
initialize Wayland video), payload byte count, timeout milliseconds (1–30000),
u64 service generation, u64 caller correlation ID. Generation zero discovers
the current generation for identity only. Operation 2 requires empty payload.
Unknown versions/operations fail visibly. No address in a request is retained.

Completion capacity is 64–4160 bytes and must fit the result payload (identity
echoes its owned payload; video returns ASCII `wayland`). Completion header:
u32 version=1/status=0/payload length/reserved=0 at offsets 0/4/8/12; u64
service generation/monotonic command sequence/correlation ID at 16/24/32;
u32 SDL-owner Linux TID and calling Windows TID at 40/44; u64 pump count at
48; u32 calling Linux worker TID at 56 and reserved=0 at 60. Payload starts at
64. Errors return NTSTATUS and no completion is valid. Native SDL errors are
logged and return NOT_SUPPORTED; shutdown returns PROCESS_IS_TERMINATING,
queue saturation INSUFFICIENT_RESOURCES, stale generation INVALID_PARAMETER,
and an expired waiter TIMEOUT. Timeout/drop revokes the waiter, not a running
owned native operation. There are at most 64 pending commands per service.

Callback frame bytes: u32 version=1/count (0–16)/FP slot bitmask/reserved=0,
then exactly count u64 argument slots. Mask bits outside count are invalid.
First four integer slots go to RCX/RDX/R8/R9; FP-marked positions also go to
positional XMM0–3 (f32/f64 raw bits, duplicated for varargs). Slots 4–15 go
above the 32-byte shadow space. Pre-call RSP is 16-byte aligned; callee sees
RSP+8 aligned. Aggregates, hidden result pointers and COM `this` are explicitly
marshaled guest pointers. RAX is copied to result_u64_out without truncation;
only declared BOOL/DWORD/NTSTATUS consumers narrow. FP/vector/aggregate return
adapters are outside this integer/pointer bridge. Normal RAX and exit-kind
metadata occupy separate host words; gate NTSTATUS/exit encoding is unchanged.

A registration binds a loaded PE entry/module to the attached Windows thread's
current context and a unique registration ID. It pins that PE for process
lifetime (D232 refinement); detach revokes delivery, and thread/process teardown
revokes every context. Invoke on any other host thread fails. All invocations
use the thread's existing guest stack and nested-entry limits, never a native
SDL stack or a SysV guest pointer cast. SDL native callbacks may enqueue owned
work only. Task 07 adds APC alertable delivery; Tasks 04/21/34 own window/COM/
audio semantics. Task 03 adds no public Windows exports or API status changes.

The original-main loop sleeps without SDL before a video request; it owns video
initialization, pumps and native teardown. Guest initial TID/TEB/TLS and MWST v1
terminal framing stay unchanged. Shutdown stops admission and wakes waiters,
revokes callback contexts and parks workers (D95, no join of blocked native I/O),
destroys native objects on original main, then releases services. Queue locks
never overlap native work, guest calls, waits or detach. No NT/VM/module-table
lock is held across a round trip. Existing D73 loader serialization remains.

## M9 user32 window bridge (D233–D237)

Append Local call **83 MinwineWindow(operation, arguments, result)**, argc=3.
`arguments` is exactly 12 little-endian u64 slots (96 bytes), copied once;
`result` is 16 writable bytes: u64 Windows return, u32 Win32 error (zero means
leave last error unchanged), u32 reserved=0. NTSTATUS reports envelope/memory
failure; normal operations return SUCCESS with Windows result/error. GetMessage
returns -1 on failure, zero for WM_QUIT, positive for other messages. No Windows
export is added to ntdll. user32 uses guest-common's gate helper; since M9
Task 23 it imports ntdll and kernelbase (D329) and no native library. Every
guest memory access on the host is guarded. The table below is Task 04's;
Task 23 changed and added operations (see "M9 window messages").

| op | operation | argument slots |
|---:|---|---|
| 1 | RegisterClassExW | WNDCLASSEXW pointer (80 bytes) |
| 2 | UnregisterClassW | class name/atom, hInstance |
| 3 | CreateWindowExW | CREATESTRUCTW pointer (80 bytes) |
| 4 | DestroyWindow | HWND |
| 5 | ShowWindow | HWND, command |
| 6 | PostMessageW | HWND, message, wParam, lParam |
| 7 | PostQuitMessage | DWORD exit code |
| 8 | PeekMessageW | MSG out, HWND filter, min, max, flags |
| 9 | GetMessageW | MSG out, HWND filter, min, max, 1 |
| 10 | DispatchMessageW | MSG pointer (48 bytes) |
| 11 | DefWindowProcW | HWND, message, wParam, lParam |
| 12 | window long | HWND, signed index, write flag, value, width 4/8 (extra bytes also 2/6, D397) |
| 13 | class long query | HWND, signed index, 0, 0, width 4/8 |
| 14 | TranslateMessage | MSG pointer |

CREATESTRUCTW is user32 stack storage retained until the synchronous create
returns, including nested WM_NCCREATE/WM_CREATE callbacks. Only guest addresses
from the caller appear in it. Callback dispatch uses D230/D232 on the owning
Windows thread; no state lock spans guest entry or native work. HWNDs use
`0x4d57` in bits 48–63, a 32-bit slot generation in bits 16–47, and slot+1
in bits 0–15. Class atoms use `0xc000 | generation<<6 | slot` (64 slots,
256 generations, then retirement). Neither is an SDL pointer or an NT handle.
State is per application runtime and checked against the calling Windows identity.

The current slice supports application classes and top-level Unicode windows.
Class/window extra bytes, WndProc, instance, style, ex-style, ID and userdata
queries are bounded and original guest values. Sent messages, subclass chains,
child controls, class setters and keyboard translation await their owner tasks.
SDL exposes/size events re-present the initial clear surface; close events post
WM_CLOSE. Task 24 owns guest painting. GDI frames reach the screen through
minwine's own `wl_shm` presenter on SDL's `wl_surface` (D1031), speaking
Wayland through the wayland-rs client crates on SDL's `wl_display` with its
own event queue (D1032). SDL is built without OpenGL ES (D1033, superseding
D237's GLES2 window surface), and minwine makes no EGL calls.

## M9 unified NT waits (D243)

No call number or argument layout changes. `NtWaitForSingleObject` (56),
`NtWaitForMultipleObjects` (57) and `NtSignalAndWaitForSingleObject` (58) stay
`Broker` calls that resolve handles under the NT-layer mutex and block in the
userspace sync engine after releasing it (D69). The engine's contract is in
`crates/nt-layer/src/sync.rs` and D243:

- Wait-any returns the lowest takeable index; wait-all takes everything in one
  step under the engine lock and returns 0; an abandoned mutex adds
  `STATUS_ABANDONED_WAIT_0`. A wait ends satisfied, alerted, cancelled or timed
  out, whichever reaches the engine lock first; an alert or a cancellation
  never leaves part of a wait-all taken.
- `NtSignalAndWaitForSingleObject` signals its first object and queues the
  wait in one engine step: a wake the signal causes cannot be lost. Its signal
  errors (`STATUS_MUTANT_NOT_OWNED`, `STATUS_SEMAPHORE_LIMIT_EXCEEDED`) return
  before any wait.
- The `Alertable` arguments are decoded (their low byte) and passed to the
  engine since Task 07 (D245); an alertable wait that a user APC ends
  returns `STATUS_USER_APC`, and ntdll calls the APCs before its stub
  returns (below, D249).
- The order when a wait starts, under the engine lock: a cancelled thread
  ends; the signal of `NtSignalAndWaitForSingleObject` is applied; for an
  alertable wait, user APCs queued for the thread end it before any object
  is tried, and nothing is taken (D247, observed on native Windows); the
  objects are tried; for an alertable wait, a pending `NtAlertThread` alert
  ends it (an object that satisfies the wait wins over that alert, D243); a
  past timeout ends it; otherwise it queues.
- Runtime readiness sources (queues, ports, exits, timers) are engine objects
  with a generation and sequence. No handle resolves to one: `WaitFor*` keeps
  Windows' object-type checks, and an owning task appends a source after the
  resolved objects within the 64-object limit.
- At `NtTerminateProcess(NULL)` every other thread's waits are dequeued at
  once (D72), so the exiting thread's later releases go to nobody that parks.

## M9 guest-side fast path for events and semaphores (D421)

No call number or argument layout changes; the `Nt*` exports stay plain gate
calls. The runtime maps the **fast-sync arena** at `0x7FF0_0000`
(`nt_types::fastsync::Arena`, D720, `0xA_0000` bytes, read-write, a memfd
the host also maps at its own address) before any image:

| offset | what |
|---|---|
| `0x0` | 16384 handle entries, `u64` each, indexed by `handle / 4 - 1` (the low two bits ignored); 0 is no entry |
| `0x2_0000` | 4096 slots of 64 bytes: `+0` the state word (`u64`), `+8` a semaphore's maximum (`u32`) |
| `0x6_0000` | 4096 thread alert words (`u64`), 64 bytes apart, indexed by `(thread id / 4) % 4096` (D423) |

- **Entry:** bits 0..1 the kind (1 manual event, 2 auto event, 3 semaphore);
  bit 2 the handle grants `MODIFY_STATE`; bit 3 it grants `SYNCHRONIZE`; bits
  4..19 the slot; bits 32..61 the slot's tag. The NT layer writes one for each
  handle to a process-local event or semaphore and clears it at close.
- **Word:** bit 63 `SLOW` (no longer fast, or the slot is free), bit 62
  `WAITERS` (the engine has the word pinned), bits 32..61 the tag (the slot's
  generation), bits 0..31 the state (an event's 0 or 1, a semaphore's count).
- **Guest rule:** kernelbase's `SetEvent`, `ResetEvent`, `ReleaseSemaphore`
  (with no previous-count pointer), `WaitForSingleObject(Ex)` and
  `WaitForMultipleObjects(Ex)` (wait-any) that are not alertable change a word
  only with a `lock cmpxchg` that requires `SLOW` and `WAITERS` clear and the
  word's tag equal to the entry's; on any other word, a missing entry or
  right, a wait that would block, or a wait-all, they make the `Nt*` call. A
  wait that would block first re-reads its words for about 2 µs on a
  multiprocessor (D422).
- **Engine rule:** every engine operation on a fast object sets `WAITERS`
  with an atomic OR before it reads the state, and writes the state back with
  `WAITERS` clear when no waiter is queued on it any more. A promoted object
  (inherited, duplicated into another process, named in a process family,
  D272) has `SLOW` set for good.
- **Alert word** (D423): bits 0..31 the thread id that owns it (0: none),
  bit 32 `ALERTED` (an alert is pending), bit 33 `SLEEPING` (the thread sleeps
  in the host on the word's high half). The runtime claims a thread's word
  when it registers the thread, if no live thread holds the index. The
  runtime's `NtAlertThreadByThreadId` sets `ALERTED` with a CAS while the
  word is still the thread's, and wakes the futex only for a sleeping
  thread. ntdll's address waits take a pending `ALERTED` before
  `NtWaitForAlertByThreadId`; their wakers always make the call (D425).
- `MINWINE_FAST_SYNC=0` (or `off`) leaves the arena without entries or
  claimed alert words: every operation takes the gateway.

## M9 user APCs (D245)

Appended `Local` call **84 `NtQueueApcThread(ThreadHandle, ApcRoutine,
ApcArgument1, ApcArgument2, ApcArgument3)`**, argc 5, exported by ntdll with
`ZwQueueApcThread`. kernelbase exports `QueueUserAPC` (kernel32 forwards
it). No other number or layout changes.

- The thread handle needs `THREAD_SET_CONTEXT` (`-2` is the caller). An
  exited or exiting thread gives `STATUS_UNSUCCESSFUL` (`ERROR_GEN_FAILURE`).
  `ApcRoutine` must lie in a loaded, non-synthetic PE image, which is then
  pinned for the process's lifetime (D232); elsewhere (JIT code, a heap) the
  call gives `STATUS_NOT_SUPPORTED`, where Windows accepts any address. The
  user kept this rule for M9 (D250). `QueueUserAPC` is not affected. The
  arguments are guest values; nothing is read.
- The APC runs as `ApcRoutine(ApcArgument1, ApcArgument2, ApcArgument3)` on
  the target thread's guest stack: at a wait, a delay or `NtTestAlert`
  called by ntdll after the gate call returned (D249, below); at the
  thread's start through the callback bridge (D230, D232). RSI, RDI and
  XMM6 to XMM15 are preserved across the waiting call.
- Delivery points, on the target thread only: `NtWaitForSingleObject`,
  `NtWaitForMultipleObjects` and `NtSignalAndWaitForSingleObject` with
  `Alertable` set; `NtDelayExecution` with `Alertable` set; the thread's
  start, after `DLL_THREAD_ATTACH`, before its start routine. Pending APCs
  run one at a time, oldest first, including those queued meanwhile; then the
  call returns `STATUS_USER_APC` (`0xC0`). A pending APC wins over an object
  that is signalled when an alertable wait starts (D247, amending D243): the
  APCs run, the call returns `STATUS_USER_APC`, and the object is not
  consumed (an auto-reset event stays set, a semaphore keeps its count, a
  mutex is not taken). `NtSignalAndWaitForSingleObject` keeps its signal
  then. A non-alertable call never runs one.
- `QueueUserAPC(pfnAPC, hThread, dwData)` queues kernelbase's private
  dispatcher with `pfnAPC`, `dwData` and a zero activation context (Task 20);
  the dispatcher calls `pfnAPC(dwData)`. `SleepEx` returns
  `WAIT_IO_COMPLETION` for `STATUS_USER_APC`.
- A thread's exit drops its queued APCs. An exception an APC does not handle
  reaches the frames of the code that made the alertable wait (D249), and the
  APCs still queued run while it unwinds, before that code's handler (D251);
  at the thread's start it ends the process with its code at the bridge's
  host boundary (D79).

## M9 thread alert (D246)

Appended `Broker` call **85 `NtAlertThread(ThreadHandle)`**, argc 1, and
`Local` call **86 `NtTestAlert()`**, argc 0, both exported by ntdll without
their `Zw` forms (post-M9 rows). No other number or layout changes.

- `NtAlertThread`: the handle needs `THREAD_ALERT` (`0x0004`; `-2` is the
  caller). A bad or stale handle gives `STATUS_INVALID_HANDLE`, another object
  type (`-1` and real process handles included) `STATUS_OBJECT_TYPE_MISMATCH`,
  missing access `STATUS_ACCESS_DENIED`; `-2` from a thread with no NT thread
  object `STATUS_THREAD_IS_TERMINATING`. The thread's alertable wait ends with
  `STATUS_ALERTED` (`0x101`), or the alert stays pending, one per thread,
  until its next alertable wait or `NtTestAlert` takes it. An exited thread
  gives `STATUS_SUCCESS` and keeps nothing. The alert is the D243 engine
  channel; the `NtAlertThreadByThreadId` futex is separate.
- `NtTestAlert`: the calling thread's alert, if set, is taken and the call
  returns `STATUS_ALERTED`, leaving queued APCs queued; otherwise queued APCs
  run on this thread as at an alertable wait (ntdll calls them, D249) and
  the call returns
  `STATUS_SUCCESS`; with neither, `STATUS_SUCCESS`. The status after running
  APCs is observed on native Windows (the r2 run, D248), which replaced D246's
  `STATUS_USER_APC` (`0xC0`).
- An alertable wait or delay ended by the engine alert applies the same
  order: the thread's alert first (`STATUS_ALERTED`, APCs still queued), then
  the APCs (`STATUS_USER_APC`). An object that satisfies the wait when it
  starts wins over the alert alone (D243), but not over queued APCs (D247):
  with both pending, the wait returns `STATUS_ALERTED`, the APCs stay
  queued and the object is not taken.

## M9 APC delivery in ntdll (D249, D251)

Appended private `Local` call **87 `MinwineNextUserApc(Apc)`**, argc 1, not
exported. No other number or layout changes.

- `Apc` points to a 32-byte record: `ApcRoutine`, then `ApcArgument1` to
  `ApcArgument3`, eight bytes each. The call takes the calling thread's
  oldest user APC, writes it there and returns `STATUS_SUCCESS`; with none
  queued (or no NT thread object) it returns `STATUS_NO_MORE_ENTRIES`
  (`0x8000001A`) and writes nothing. NULL gives `STATUS_ACCESS_VIOLATION`, a
  pointer not 8-byte aligned `STATUS_DATATYPE_MISALIGNMENT`; the record is
  checked writable before an APC is taken (`STATUS_ACCESS_VIOLATION`), so a
  bad record loses none. Taking one keeps the engine alert and the "APCs
  queued" mark pending while more are queued (D245, D247).
- The gate call of an alertable `NtWaitForSingleObject`,
  `NtWaitForMultipleObjects`, `NtSignalAndWaitForSingleObject` or
  `NtDelayExecution` that APCs ended returns `STATUS_USER_APC` with the APCs
  still queued, and `NtTestAlert` with no alert returns `STATUS_SUCCESS` with
  them still queued. ntdll's stub then calls `MinwineNextUserApc` and the
  routine in turn until the call returns `STATUS_NO_MORE_ENTRIES`, and
  returns the gate's status. The runtime calls no routine at these delivery
  points.
- Only guest frames lie between a routine and the code that made the wait,
  so an exception the routine does not handle is dispatched into that
  code's frames (the outer filter first, then the routine's `__finally`
  blocks, then the `__except`).
- ntdll calls each routine through its APC dispatch frame,
  `minwine_call_user_apc(ApcRoutine, ApcArgument1, ApcArgument2,
  ApcArgument3)` (assembly, not exported), whose unwind information names an
  unwind handler only (D251). When an unwind passes that frame (an exception
  caught outside the wait, a C++ `catch`, `longjmp`), the handler takes the
  APCs still queued with call 87 and calls each through the same frame until
  none is left, then the unwind goes on. So the order is the outer filter,
  the routine's `__finally` blocks, the remaining APCs (oldest first, each
  once), then the `__except` block, as the native run r5 showed; nothing is
  left queued or pending, and the next alertable call finds nothing. The
  search phase passes the frame by. With no handler in any frame the process
  ends from the search phase (D84) and nothing is unwound; the thread-start
  handler first runs the APCs still queued, if a dispatch frame is on the
  stack, and only then ends the process (D252).
- Private `Local` call **88 `MinwineUserApcFrame(Action)`**, argc 1, not
  exported (D252). `Action` 1 enters an APC dispatch frame of the calling
  thread (the delivery loop starts), 0 leaves one (the loop ends, or its
  unwind handler runs), and 2 asks whether one is on the stack: it returns
  `STATUS_SUCCESS` if so, else `STATUS_NO_MORE_ENTRIES`. Any other action
  returns `STATUS_INVALID_PARAMETER`. The count is kept per host thread by the
  runtime, and it never goes below zero.

## M9 timers (D253)

Appended `Broker` calls **89 `NtCreateTimer(TimerHandle, DesiredAccess,
ObjectAttributes, TimerType)`**, argc 4, and **90 `NtOpenTimer(TimerHandle,
DesiredAccess, ObjectAttributes)`**, argc 3, and `Local` calls **91
`NtSetTimer(TimerHandle, DueTime, TimerApcRoutine, TimerContext, ResumeTimer,
Period, PreviousState)`**, argc 7, and **92 `NtCancelTimer(TimerHandle,
CurrentState)`**, argc 2. ntdll exports all four with their `Zw` forms. No
other number or layout changes.

- A timer is a named-object-namespace object of type `Timer`: an engine
  event (manual reset for `NotificationTimer` 0, auto reset for
  `SynchronizationTimer` 1; any other `TimerType` is
  `STATUS_INVALID_PARAMETER`, checked before any pointer). Rights:
  `TIMER_QUERY_STATE` 0x1, `TIMER_MODIFY_STATE` 0x2, `TIMER_ALL_ACCESS`
  0x1F0003, generic rights mapped as an event's. Names, `OBJ_OPENIF` and
  `OBJECT_NAME_COLLISION` are the event's. `NtSetEvent` and friends,
  `NtQueryEvent` and the signal side of `NtSignalAndWaitForSingleObject`
  refuse a timer (`STATUS_OBJECT_TYPE_MISMATCH`); waits take it.
- `NtSetTimer`: `Period` (a `LONG`, milliseconds) below 0 is
  `STATUS_INVALID_PARAMETER`, checked first; `DueTime` is required
  (`STATUS_ACCESS_VIOLATION`), probed for `ULONG` alignment
  (`STATUS_DATATYPE_MISALIGNMENT`) and read; `PreviousState` (a `BOOLEAN`,
  optional) must be readable at decode and is probed for writing before the
  timer changes. The handle needs `TIMER_MODIFY_STATE`. A negative due time
  is relative on `CLOCK_MONOTONIC`, a positive or zero one an absolute
  system time on `CLOCK_REALTIME` (a clock step moves it); a time already
  past fires at the scheduler's next pass. The set starts a new set
  generation, cancels the earlier set and its completion routine not yet
  run, resets the signal state and writes the state before the reset to
  `PreviousState`. `ResumeTimer` TRUE returns `STATUS_TIMER_RESUME_IGNORED`
  (`0x40000025`): the timer is set, the host is never woken.
  `TimerApcRoutine` (non-zero) must lie in a loaded image, which is pinned,
  as for `NtQueueApcThread` (D250); otherwise `STATUS_NOT_SUPPORTED`.
- At expiry the timer is signalled and its routine, if any, queued as a
  user APC to the thread that set the timer: `TimerApcRoutine(TimerContext,
  low, high)` with the 64-bit system time of the signal, delivered at that
  thread's next alertable wait (D245, D249). At most one APC of a timer is
  queued at a time. A periodic timer's next expiry is one period after the
  expiry that was due, on the monotonic clock; overdue by several periods it
  signals once. If the setting thread has ended, the timer is cancelled at
  expiry without a signal.
- `NtCancelTimer`: `TIMER_MODIFY_STATE`; starts a new generation, disarms
  the timer, takes back its completion routine not yet run, leaves the
  signal state and writes it to `CurrentState` (optional, probed as
  `PreviousState`). Closing the last handle cancels the timer.
- The process's io_uring reactor fires the timers (D722,
  `crates/runtime/src/timers.rs`, `crates/runtime/src/io.rs`): one absolute
  `IORING_OP_TIMEOUT` armed per clock, monotonic and realtime, on the
  `minwine-io` thread, which holds the gateway weakly. Without a ring
  (`MINWINE_IO_URING=off`, a refused `io_uring_setup`, a missing opcode),
  `NtSetTimer` and `NtSetTimer2` fail with `STATUS_NOT_SUPPORTED` before
  changing anything.

## M9 read and write requests (D255)

No number, argument count or layout changes. `NtReadFile(FileHandle, Event,
ApcRoutine, ApcContext, IoStatusBlock, Buffer, Length, ByteOffset, Key)` and
`NtWriteFile` (the same arguments) no longer refuse a non-NULL `Event` or
`ApcRoutine` with `STATUS_NOT_SUPPORTED`.

- Decode is unchanged otherwise (D45): the IOSB is required and 8-byte
  aligned, a write's data, `ByteOffset` and `Key` are copied in, a read's
  length is bounded by `max_io_len`. `Event`, `ApcRoutine` and `ApcContext`
  are taken as given.
- Checked before the operation begins, in order: the file handle, its type
  and access; a non-NULL `Event`, which must be an event handle with
  `EVENT_MODIFY_STATE` (`STATUS_INVALID_HANDLE`, `STATUS_OBJECT_TYPE_MISMATCH`,
  `STATUS_ACCESS_DENIED`); `ByteOffset`, where a negative value other than
  `FILE_USE_FILE_POINTER_POSITION` (-2) and `FILE_WRITE_TO_END_OF_FILE` (-1)
  is `STATUS_INVALID_PARAMETER`, as is an omitted offset (or -2) on an
  asynchronous file object; with `FILE_NO_INTERMEDIATE_BUFFERING`, a `Length`
  or offset (the file pointer when omitted) that is not a multiple of 512 is
  `STATUS_INVALID_PARAMETER`; then the per-process request bound (4096
  requests, 256 MiB of staging), else `STATUS_INSUFFICIENT_RESOURCES`. A
  refused call touches neither the IOSB nor the event.
- A non-zero `ApcRoutine` must lie in a loaded image, which is pinned (D250);
  otherwise `STATUS_NOT_SUPPORTED`, before anything else is checked.
- The event is reset when the operation begins. On completion, under the
  NT-layer lock: a read's data, then the IOSB, then the event is set, then
  `ApcRoutine(ApcContext, IoStatusBlock, 0)` is queued as a user APC on the
  calling thread, delivered at its next alertable wait (D245, D249). The event
  and the APC follow only a status that is not an error: after
  `STATUS_END_OF_FILE` (whose IOSB is written, D45), a failure, or a copy
  fault (`STATUS_ACCESS_VIOLATION`, no IOSB after a data fault) the event
  stays reset and nothing is queued.
- Every file object is still synchronous (`NtCreateFile` without a
  `FILE_SYNCHRONOUS_IO_*` option is `STATUS_NOT_SUPPORTED`), so neither call
  returns `STATUS_PENDING`. After the process's exit is recorded, a late
  completion writes nothing and signals nothing.

## M9 io_uring reactor and NtCancelIoFileEx (D257, D258)

No number, argument count or layout changes; no private call. The ring, its
SQEs and CQEs never reach the guest.

- A read or write of an asynchronous file object (no `FILE_SYNCHRONOUS_IO_*`
  option; `NtCreateFile` opens one from Task 11) with an explicit offset, no
  append and no byte-range lock in the process returns `STATUS_PENDING`
  once its event is reset; the IOSB is not written then. The process's
  io_uring reactor runs it and publishes the outcome in D255's order (data,
  IOSB, event, APC). Other asynchronous requests complete before the call
  returns, as before. With the ring disabled (`MINWINE_IO_URING=off`) or
  unavailable such a request is `STATUS_NOT_SUPPORTED` before anything
  happens (logged once); after the ring failed or stopped,
  `STATUS_IO_DEVICE_ERROR`; past the command queue, `STATUS_INSUFFICIENT_RESOURCES`.
- `NtCancelIoFileEx(FileHandle, IoRequestToCancel, IoStatusBlock)`: the
  pending requests on the handle's file object, from any thread of the
  process, or only the one whose IOSB address is `IoRequestToCancel`, are
  asked to cancel; `STATUS_SUCCESS` with the IOSB set to (0, 0) if one was
  reached, else `STATUS_NOT_FOUND`. A cancelled request completes with
  `STATUS_CANCELLED` (and the bytes already moved), or normally if its
  operation won.

## M9 overlapped I/O and NtCancelIoFile (D260, D261, D262, D263)

- **93 `NtCancelIoFile(FileHandle, IoStatusBlock)`**, Broker, argc 2
  (D261): the live requests on the handle's file object that the calling
  thread issued are asked to cancel, as `NtCancelIoFileEx` asks (D258).
  `STATUS_SUCCESS` with the IOSB set to (0, 0) whether or not one was
  reached; it does not wait. A pseudo-handle or a non-file object is
  `STATUS_OBJECT_TYPE_MISMATCH`, an unknown handle `STATUS_INVALID_HANDLE`,
  the standard streams and the null device succeed with nothing reached;
  the IOSB is checked at decode (D45). `ZwCancelIoFile` is its alias.
- `NtCreateFile` without either `FILE_SYNCHRONOUS_IO_*` option opens an
  asynchronous file object (it was `STATUS_NOT_SUPPORTED`). Its handle, when
  waited on, waits for the file object's own notification event, not
  signalled at creation, reset when a read or write of it is submitted and
  set when the request's event would be set (D260). A synchronous file
  object stays always signalled.
- A zero-length read or write of an asynchronous file object completes
  before the call returns (D260).
- A published `IO_STATUS_BLOCK` is written as two guest copies, Information
  (offset 8) then Status (offset 0, upper half zero) (D263).
- kernelbase passes an `OVERLAPPED` itself as the `IO_STATUS_BLOCK`
  (`Internal` at 0, `InternalHigh` at 8), `&Offset` (16) as `ByteOffset` and
  `hEvent` (24) as the event; `ApcContext` is the `OVERLAPPED` unless the
  event's low bit is set. `ReadFileEx`/`WriteFileEx` pass kernelbase's APC
  bridge as `ApcRoutine` and the completion routine as `ApcContext`.
- `MINWINE_IO_URING_HOLD_MS=<1..60000>` in minwine's host environment holds
  every reactor data request that long before its first operation, a
  diagnostic for conformance cases (D262). It changes no number or layout.

## M9 completion ports and thread-pool I/O (D267, D268, D269)

- Broker calls, appended after 93 (D267):
  **94 `NtCreateIoCompletion(Handle, DesiredAccess, ObjectAttributes, Count)`**
  argc 4; **95 `NtOpenIoCompletion(Handle, DesiredAccess, ObjectAttributes)`**
  argc 3; **96 `NtSetIoCompletion(Port, KeyContext, ApcContext, IoStatus,
  IoStatusInformation)`** argc 5; **97 `NtSetIoCompletionEx(Port, Reserve,
  KeyContext, ApcContext, IoStatus, IoStatusInformation)`** argc 6;
  **98 `NtRemoveIoCompletion(Port, *KeyContext, *ApcContext, IoStatusBlock,
  Timeout)`** argc 5; **99 `NtRemoveIoCompletionEx(Port, Information, Count,
  *Removed, Timeout, Alertable)`** argc 6; **100 `NtQueryIoCompletion(Port,
  Class, Information, Length, ReturnLength)`** argc 5. The `Zw*` names are
  aliases.
- Rights: `IO_COMPLETION_QUERY_STATE` 1, `IO_COMPLETION_MODIFY_STATE` 2,
  `IO_COMPLETION_ALL_ACCESS` 0x1F0003. A port is named in the namespace of
  events and sections; a wait on it is satisfied while a packet is queued and
  takes none. `NtQueryObject` names the type `IoCompletion`.
- `FILE_IO_COMPLETION_INFORMATION` (and `OVERLAPPED_ENTRY`): key at 0,
  `ApcContext` at 8, status at 16 (8 bytes, upper half zero), information at
  24; 32 bytes. `NtRemoveIoCompletionEx` takes at most 1024 per call; `Count`
  0 is `STATUS_INVALID_PARAMETER`; `Removed` is written 0 when nothing is
  taken. A removal ended by the port's last close returns
  `STATUS_ABANDONED_WAIT_0` (0x80).
- `NtSetInformationFile` class 30 `FileCompletionInformation` {Port, Key},
  16 bytes: once per asynchronous file object (a second, or a synchronous
  file object, is `STATUS_INVALID_PARAMETER`, D269); class 41
  `FileIoCompletionNotificationInformation` {Flags}: bits 1, 2 and 4, or-ed
  in; also queried with `NtQueryInformationFile`.
- A read or write posts one packet `{Key, ApcContext, Status, Information}`
  when its file object has a port and its `ApcContext` is not 0; with an
  `ApcRoutine` it is `STATUS_INVALID_PARAMETER` (D269).
- ntdll's `TP_IO` object reserves a word at offset 168
  (`guest_common::pool::TpObject.win32_callback`, D691) for kernelbase's
  `CreateThreadpoolIo`, which stores the application's callback there (D268);
  a private layout of minwine's own two DLLs.

## M9 child bootstrap, inherited handles and the process family (D271–D274)

No guest call number or argument layout changes. Two private formats are
added; both are versioned and owned by M9 Task 13, and neither is visible to
guests.

- **The child bootstrap (D271, D274; `crates/runtime/src/children.rs`).** A
  `SOCK_SEQPACKET` socketpair carries a 32-byte hello (`MWBOOT\0\1`, protocol
  version 2 since D328, 3 since D651, 4 since D655, 5 since D662, 6 since D674, 7 since D837, 11 since D1610, descriptor count, metadata length) with `SCM_RIGHTS`
  descriptors in batches of at most 253; descriptor 0 is a memfd sealed with
  `SHRINK|GROW|WRITE|SEAL` holding the metadata (`MWBOOTMD`, version 9 since D1301, 10 since D1326, 11 since D1610,
  tagged critical sections: process ids and flags (since D662 the child's
  initial `ConsoleFlags`, bit 0 only, after the thread flags), image, command line,
  environment, current directory, prefix, standard handles, family, handle
  records; optional: the console, section 10, and since D674 the runtime
  data, section 11, "M9 CreateProcess" below; since D837 the host setup,
  section 12 `HOST`: a `u32` count and that many extension ids, then a
  `u32` count of export redirects, each two UTF-16 paths (a `u32` unit
  count, then the units), the module's and the target's, then since D1610 a
  `u32` count of added exports, each four such strings: the module's file
  name, the export's name, the target's path and the target's export, and a
  `u32` that is 1 when the log names each program that ends (D1614), else 0; since
  D1326 the
  debugger the child comes to, section 13 `DEBUG`: the debugger's Windows and
  host process ids, `u32`, and a `u64` nonce), descriptor 1 the family
  arena, the rest one per file object,
  directory or section backing. The child answers `MWBOOTOK` and an
  NTSTATUS. Strings are UTF-16 units copied as they are (lossless). The
  child entry finds the socket at descriptor 3, with no launcher option
  (D278, "M9 CreateProcess" below).
- **Inherited handles (D271, D274; `crates/nt-layer/src/inherit.rs`).** A
  child's handle table holds the inherited handles at the parent's values,
  with the same granted access and inherit/protect flags; its standard
  handles are NULL, a value (inherited or naming nothing), a duplicate of
  the creator's handle exported at a free value, or host stream entries at
  the lowest free values (D328). Files, directories, `\Device\Null`, std streams, events, mutexes,
  semaphores, sections, waitable timers and completion ports transfer (the
  last two since D277); an inheritable process or thread handle, a file
  associated with a port and a file with delete-on-close pending end the
  export with `STATUS_NOT_SUPPORTED` (D276).
  `NtCreateFile` records `OBJ_INHERIT` (D274). Since D1301 kinds 16 to 23 are a
  token, directory, link, `\KnownDlls` object, session, activity reference (kind 21, not made since
  D1401), mailslot and shared GPU object (kind 23, D1661): an id shared by the handles of one object, descriptors, and the
  object's own bytes (`inherit/objects.rs`). An anonymous pipe end transfers
  as record kind 12 (D282): descriptor index `u32`; opened access, share
  access, mode `u32`; flags `u32` (bit 1 asynchronous); end `u32` (1 server,
  0 client); direction `u32` (0 the server reads); inbound quota, outbound
  quota, maximum instances `u32` (instances nonzero, D283); the asynchronous end's
  event (slot, generation, present flag) as for kind 1. A `\Device\NamedPipe\`
  handle does not transfer.
- **The family arena (D272, D276, D277; `crates/nt-layer/src/family.rs`).**
  Since D537 it is the prefix object region, `<prefix>/run/objects`
  (`MWFAMLYA`, layout version 10: since D1326 a table names the debugger of
  each member, "M11 debugging" below; since 9 a member slot's word 16 is its
  creator's Windows process id, 0 for a root, not the creator's slot, which
  another process may have by then; header words 160 to 184 (D1067) hold
  the marks of the member, object, waiter, association, name, window and
  posted-record tables, the end of the part in use, where every walk of the
  table stops; since D655 a member slot is 40 bytes, its
  words 28 and 32 the descriptor numbers + 1 of the member's console record
  and terminal, 0 for none, which `AttachConsole` opens again through
  `/proc/<host pid>/fd/<n>`), joined by every root process at startup
  and passed to children as before. A private memfd arena remains only
  for an NT layer that never joined a region. It holds a robust
  process-shared mutex, the id allocator (process and thread ids are never
  reused within a family), 1,024 members, 4,096 objects of 512 bytes (event,
  mutex, semaphore, timer and port state; reference, waiter and port-handle
  bitmaps of 1,024 bits), 1,024 waiter slots (a shared futex poke word each,
  and a port and sequence for removers), 4,096 thread-to-port association
  entries, a pool of 65,536 completion packets and 4,096 catalog names
  (D273). A family timer is fired by its driver, the member that set it, and
  adopted by another member if the driver dies; a family port releases its
  most recent remover first and counts the active threads of every member.
  Liveness is an OFD write lock per member on a byte past the end of the file.
  An exported object's engine object becomes a proxy; waits that involve one
  take the arena lock, then the engine lock. An object never shared stays
  local and its waits are unchanged.
- **The prefix region's lifecycle (D537).** The first root of a fresh prefix
  makes and initialises the file under an OFD lock on an init byte (magic
  last, as the share catalog, D294); it gets process id 8 and thread id 12,
  later roots the next free ids. A damaged file or another layout is made
  again only when no member's liveness byte is held; otherwise the process
  does not start (`STATUS_DEVICE_NOT_READY`). The initialiser empties
  `run/sections/`. The lock's holder (host pid and thread id) is kept in
  header words 128 and 132; a waiter that waits 5 s writes one diagnostic
  naming it and keeps waiting. Indices read from the region (packet links,
  ports, parents, names) are checked before use, and packet chains are
  walked at most the pool's size.
- **Namespace reach (D223, D273).** Named events, mutexes and semaphores of a
  family member are in the family catalog, and so are named pagefile
  sections (D532): a family `Section` object holds the file id, size and
  protection of its `run/sections/` file, which goes with the last
  reference. Ports and timers stay in the creating process. Since D537
  every process of the prefix is a member, so independent root launches
  share these names too. A create looks the name up and makes it in one
  step, so with `OBJ_OPENIF` it never collides with another process's create
  of the same name (D1257).

## M9 anonymous pipes (D282)

- **`NtCreateNamedPipeFile`, 104, `Broker`, argc 14,** Windows' arguments. Only
  an anonymous instance: `RootDirectory` a handle to `\Device\NamedPipe\`
  (which `NtOpenFile`/`NtCreateFile` now open as a stateless pipe-root object,
  device `FILE_DEVICE_NAMED_PIPE`) and an empty name; any other name or root
  is `STATUS_NOT_IMPLEMENTED` until named pipes (Task 15 step 2). The client
  end is an `NtOpenFile`/`NtCreateFile` with the server end as
  `RootDirectory` and an empty name. One Linux pipe (`pipe2(O_CLOEXEC)`) per
  instance; `PIPE_NOWAIT` is `O_NONBLOCK` on the end's open file
  description. The pipe information classes 23 to 25 and the observed
  statuses (`STATUS_PIPE_BROKEN` at end of file, `STATUS_PIPE_CLOSING` for a
  write with no reader, `STATUS_PIPE_EMPTY` for a nonblocking read of nothing)
  are D282's.
- **`NtFsControlFile`, 105, `Broker`, argc 10,** Windows' arguments; the input
  buffer is copied in (at most the information-length bound), the output is
  written by the reply. Only `FSCTL_PIPE_PEEK` (0x11400C) is implemented;
  every other code, and an event or APC routine, is `STATUS_NOT_IMPLEMENTED`.

## M9 named pipes (D284)

- **No new call.** `NtCreateNamedPipeFile` (104) now takes a name: an
  absolute `\Device\NamedPipe\<name>` or `\??\pipe\<name>`, or a name
  relative to a `\Device\NamedPipe\` handle; `NtCreateFile`/`NtOpenFile` of
  such a name is a client open. Message type, message read mode and duplex
  instances are named-pipe only (an anonymous instance keeps D282's
  refusals).
- **`NtFsControlFile` (105)** gains `FSCTL_PIPE_LISTEN` (0x110008: pends on
  an asynchronous server end, with Windows' event, APC and completion-port
  arguments), `FSCTL_PIPE_DISCONNECT` (0x110004) and `FSCTL_PIPE_WAIT`
  (0x110018, on a `\Device\NamedPipe\` handle; input
  `FILE_PIPE_WAIT_FOR_BUFFER`: `Timeout` i64 at 0, `NameLength` u32 (bytes)
  at 8, `TimeoutSpecified` u8 at 12, the name at 14; a `Timeout` of
  `i64::MIN` waits for ever, as kernelbase passes `NMPWAIT_WAIT_FOREVER`).
  `FSCTL_PIPE_TRANSCEIVE` stays `STATUS_NOT_IMPLEMENTED` (kernelbase's
  `TransactNamedPipe` is a write and a read).
- **Host layout.** `<prefix>/named-pipes/<128-bit FNV-1a of the upcased
  UTF-16 name, hex>/`: `lock` (settings at 0: magic `MWPP`, version 1, type,
  configuration, maximum instances, default timeout i64 at 24; slot records
  of 32 bytes from offset 64: state, listening generation, disconnected
  generation, inbound and outbound quota; OFD lock bytes from 1 MiB, one per
  slot, and a creation byte at 1 MiB + 4096) and `s<slot>` listening
  `AF_UNIX` sockets (`SOCK_STREAM` byte type, `SOCK_SEQPACKET` with
  `SO_PASSCRED` message type).
- **Transfer.** Record kind 12 flags: bit 1 asynchronous, bit 2 a named
  client end, bit 3 message type, bit 4 message read mode; for a named end
  the direction field is the configuration (0 inbound, 1 outbound, 2 full
  duplex). A named server end does not transfer (`STATUS_NOT_SUPPORTED`).

## M9 pipe quota and message records (D285, D286)

- **No new call.** The `lock` file of a named pipe is 49,152 bytes; a flow
  block of 128 bytes per slot at 16,384 + 128 × slot: generation `u32` at 0,
  then per direction (client to server at 8, server to client at 56) `sent`
  `u64`, `consumed` `u64`, `seq` `u32` (a shared futex word), `waiters`,
  fragment serial, cut serial and `sender` (a host pid) `u32`.
- **Message records.** Every `SOCK_SEQPACKET` record starts with a tag:
  `M` and a whole message of 0 to 65,536 bytes; `F`, the total length `u64`,
  a serial `u32` and the first 65,536 bytes of a longer message; `C` and up
  to 65,536 more bytes; `A` alone (the message in progress ends).
- **Transfer.** Record kind 12 flags bit 5: a named client end's flow block
  follows the event fields: its directory key (bytes, 32 hex digits), slot
  `u32` and generation `u32` (non-zero).

## M9 registry calls (D305 to D308)

- **Calls 108 to 136** are Windows' key calls with Windows' arguments
  (`NtCreateKey` to `NtQueryOpenSubKeysEx`, table above), all `Broker`.
  The decoder (`nt-abi::registry`) reads `OBJECT_ATTRIBUTES` and
  `UNICODE_STRING`s as the file calls do: a NULL attributes block or name
  pointer is `STATUS_ACCESS_VIOLATION`, an odd name length
  `STATUS_OBJECT_NAME_INVALID`, a wrong `Length` or undefined attribute bits
  `STATUS_INVALID_PARAMETER`; information buffers must be 4-byte aligned
  (`STATUS_DATATYPE_MISALIGNMENT`). The information classes' layouts, the
  `STATUS_BUFFER_TOO_SMALL` (below the fixed part, nothing copied) and
  `STATUS_BUFFER_OVERFLOW` (a partial copy) rules, names, limits and access
  are D305's; notification is D306's; hive files are D308's.
- **`NtNotifyChangeKey` and `NtNotifyChangeMultipleKeys`** are Task 09
  requests (`Operation::KeyNotify`). An armed request completes with
  `STATUS_NOTIFY_ENUM_DIR` (0x10C) and information 0, or
  `STATUS_NOTIFY_CLEANUP` (0x10B) at the handle's last close. Completions
  are queued by the NT layer (`Registry.ready`) and written by the gateway
  after each dispatch; a thread of the gateway (`minwine-registry`) waits
  on the store's change counter (offset 48 of `registry/shared`, D304,
  D306) for other processes' commits. ntdll waits for a synchronous request
  itself: it arms an asynchronous one with the caller's event or a private
  one and waits alertably (D306).
- **`MinwineQueryKeySecurity` (137, argc 5) and `MinwineSetKeySecurity`
  (138, argc 3)** take `NtQuerySecurityObject`'s and
  `NtSetSecurityObject`'s arguments (`Handle, SecurityInformation,
  SecurityDescriptor[, Length, LengthNeeded]`) on key handles only; they
  are kernelbase's `RegGetKeySecurity` and `RegSetKeySecurity` (D307).
  Windows' two exports are 174 and 175 since D844 ("M11 security
  descriptors of files" below).
- **Hive files.** `NtSaveKey(Ex)` writes regf 1.3 (format 1) or 1.5
  (format 2) through the file handle (`registry::regf`); `NtLoadKey(Ex)`
  mounts a file directly below `\REGISTRY\MACHINE` or `\REGISTRY\USER`, or,
  with `REG_APP_HIVE` (0x10), at `\REGISTRY\A\<name>` (`REG_PROCESS_PRIVATE`
  0x20: not shared); a loaded hive is written back at `NtFlushKey`, at
  unload and at process exit (D308).
- **Handles.** A key handle is an `Object::Key` in the process's handle
  table; key handles are not waitable (`STATUS_ACCESS_DENIED`, r3). Its
  handle tags (`KeyHandleTagsInformation`, set class 5) carry kernelbase's
  HKCR half: 1 the user's classes, 2 the machine's (D307).

## M9 directory change notifications (D297, D298)

- **`NtNotifyChangeDirectoryFile`, 106, `Broker`, argc 9,** and
  **`NtNotifyChangeDirectoryFileEx`, 107, `Broker`, argc 10,** Windows'
  arguments (`FileHandle, Event, ApcRoutine, ApcContext, IoStatusBlock,
  Buffer, Length, CompletionFilter, WatchTree[, DirectoryNotifyInformationClass]`).
  The decoder refuses a NULL buffer with a length (`STATUS_ACCESS_VIOLATION`),
  a buffer not 4-byte aligned (`STATUS_DATATYPE_MISALIGNMENT`) and a wrapping
  range. Class 1 (`DirectoryNotifyInformation`) and, since D300, class 2
  (`DirectoryNotifyExtendedInformation`: `FILE_NOTIFY_EXTENDED_INFORMATION`
  records, the name at 84, `FileId` at 64 and `ParentFileId` at 72 from the
  same table as `FileInternalInformation`, each record at a multiple of 8);
  any other class is `STATUS_INVALID_INFO_CLASS`, and a later call with the
  other class than the first is `STATUS_INVALID_PARAMETER`. The request
  is a Task 09 request (`Operation::Notify`) whose data is
  `FILE_NOTIFY_INFORMATION` records (`NextEntryOffset` u32 at 0, `Action` u32
  at 4, `FileNameLength` u32 at 8, the UTF-16 name at 12; each record at a
  multiple of 4), copied out as a read's data. Completion statuses:
  `STATUS_SUCCESS` with the bytes, `STATUS_NOTIFY_ENUM_DIR` (0x10C) with 0 for
  an overflow, `STATUS_NOTIFY_CLEANUP` (0x10B) at the last close,
  `STATUS_CANCELLED`, `STATUS_DELETE_PENDING` once the directory is gone.
- **Host side.** One inotify instance per watched directory file object
  (a watch per subdirectory for `WatchTree`, the parent watched for the
  directory's own removal), read in the background by the process's reactor
  (`Executor::watch`, D298); a waiting request polls the watch's eventfd.
  Nothing of it is guest-visible.

## M9 file system control codes of files (D302)

- **`NtFsControlFile` (Task 15's number) on a file that is not a pipe end**
  takes `FSCTL_SET_SPARSE` (0x900C4), `FSCTL_SET_ZERO_DATA` (0x980C8),
  `FSCTL_QUERY_ALLOCATED_RANGES` (0x940CF, `FILE_ALLOCATED_RANGE_BUFFER`
  records of 16 bytes as output), `FSCTL_GET_REPARSE_POINT` (0x900A8,
  `STATUS_NOT_A_REPARSE_POINT` but for a symbolic link, D833),
  `FSCTL_SET_REPARSE_POINT` (0x900A4, D833), `FSCTL_GET_COMPRESSION` (0x9003C,
  the 2-byte `COMPRESSION_FORMAT_NONE`) and minwine's private copy below;
  any other code on a file is `STATUS_INVALID_DEVICE_REQUEST`. The input is
  copied in once (at most `Limits::max_info_len`); the request is a Task 09
  request (`Operation::Control`) on the blocking executor whose output is
  copied out as a read's data, then the `IO_STATUS_BLOCK`, the event, the
  APC or the port packet. It completes before the call returns, also on an
  asynchronous file object.
- **`FSCTL_MINWINE_COPY_RANGE` = 0x93400**
  (`CTL_CODE(FILE_DEVICE_FILE_SYSTEM, 0xD00, METHOD_BUFFERED, FILE_ANY_ACCESS)`),
  private to minwine's kernelbase (`CopyFileExW`'s chunks): issued on the
  destination handle with 32 bytes of input, four little-endian `u64`:
  the source handle, the source offset, the destination offset and the
  length (at most 1 MiB, `fsctl::MAX_COPY_RANGE`). `Information` is the
  bytes copied, fewer at the source's end of file. The destination needs
  `FILE_WRITE_DATA`, the source `FILE_READ_DATA` (`STATUS_ACCESS_DENIED`);
  a directory or a pipe end on either side is
  `STATUS_INVALID_DEVICE_REQUEST`, after which kernelbase copies with
  `NtReadFile`/`NtWriteFile`. Neither handle's file position moves. On
  Windows the code is an unused function (`ERROR_INVALID_FUNCTION`).
- **`FSCTL_MINWINE_OWN_NAME` = 0x93404**
  (`CTL_CODE(FILE_DEVICE_FILE_SYSTEM, 0xD01, METHOD_BUFFERED, FILE_ANY_ACCESS)`),
  private to minwine's advapi32 (the tree calls, D1282, D1284): the input is an
  8-byte handle to a directory, in both widths. The 4-byte output is 1 when the
  last part of the name the file was opened by is, in that open directory, the
  file itself. It is 0 when it is another file, a symbolic link, a host symlink
  that programs cannot see (D833), or a folder of the prefix kept elsewhere
  (`System32`), and for a root. Another input length is
  `STATUS_INVALID_PARAMETER`, a handle to no directory `STATUS_NOT_A_DIRECTORY`,
  a device `STATUS_INVALID_DEVICE_REQUEST`, a shorter output
  `STATUS_BUFFER_TOO_SMALL`; a host error is the call's status.
- **`FileValidDataLengthInformation` (39, 8 bytes)** in
  `NtSetInformationFile`: `STATUS_ACCESS_DENIED` without `FILE_WRITE_DATA`,
  else `STATUS_PRIVILEGE_NOT_HELD` (`SetFileValidData`).
- **Host side.** The sparse flag is the xattr `user.minwine.sparse` on the
  host file; zeroed whole 64 KiB units are punched (`FALLOC_FL_PUNCH_HOLE`),
  other zeroing writes zeros; ranges come from `SEEK_DATA`/`SEEK_HOLE` on a
  second open file description; the copy is `copy_file_range` with a host
  read/write fallback. Nothing of it is guest-visible beyond the values
  above.

## M9 \Device\CNG and NtDeviceIoControlFile (D571, D574, D575)

- **`NtDeviceIoControlFile` = 153** (`Broker`, ten arguments: FileHandle,
  Event, ApcRoutine, ApcContext, IoStatusBlock, IoControlCode, InputBuffer,
  InputBufferLength, OutputBuffer, OutputBufferLength); ntdll exports it and
  `ZwDeviceIoControlFile`. Decode: a NULL `IO_STATUS_BLOCK` is
  `STATUS_ACCESS_VIOLATION` before the handle, a misaligned one
  `STATUS_DATATYPE_MISALIGNMENT`; a NULL input is no input whatever its
  length, any other input is copied in (at most `Limits::max_info_len`,
  64 KiB, else `STATUS_INVALID_PARAMETER`); the output address and length
  go to the device as given (a wrapping range is `STATUS_ACCESS_VIOLATION`).
- **By handle:** NULL, invalid or stale `STATUS_INVALID_HANDLE`; a
  pseudo-handle or a non-file object `STATUS_OBJECT_TYPE_MISMATCH`;
  `\Device\Null` `STATUS_INVALID_DEVICE_REQUEST` and a disk file
  `STATUS_INVALID_PARAMETER` for every code; directories, pipe ends, the pipe
  root and std streams `STATUS_NOT_IMPLEMENTED` (not observed natively).
  kernelbase's `DeviceIoControl` does not use the call (D568 item 4).
- **`\Device\CNG`** (`NtPath::CngDevice`): the name in any case, with a
  trailing `\` or any sub-path; no DOS name. Every disposition opens it,
  with Information 0. Granted access: a mapped mask inside 0x0012008B, else
  `STATUS_INVALID_PARAMETER`; 0 is `STATUS_ACCESS_DENIED`. No host
  descriptor; inherited as record kind 13 (the synchronous options, a
  `u32`). `NtQueryObject`: type `File`, name `\Device\CNG`.
  `FileFsDeviceInformation`: type 0x3F (`FILE_DEVICE_CRYPT_PROVIDER`),
  characteristics 0x100 (`FILE_DEVICE_SECURE_OPEN`); other volume classes
  `STATUS_INVALID_INFO_CLASS`. `FileModeInformation` is the open's
  synchronous options; `FileBasicInformation` needs `FILE_READ_ATTRIBUTES`.
  `NtReadFile` is `STATUS_END_OF_FILE` (no `IO_STATUS_BLOCK`), `NtWriteFile`
  with write access and `NtFlushBuffersFile` `STATUS_NOT_IMPLEMENTED`, every
  `NtFsControlFile` code `STATUS_INVALID_DEVICE_REQUEST`. Waits: always
  signalled.
- **Codes on `\Device\CNG`:** the code's access bits first
  (`FILE_READ_ACCESS` needs `FILE_READ_DATA`, `FILE_WRITE_ACCESS`
  `FILE_WRITE_DATA`, else `STATUS_ACCESS_DENIED`). `IOCTL_KSEC_RNG`
  (0x390004) and `IOCTL_KSEC_RNG_REKEY` (0x390008): OutputBufferLength
  random bytes, Information = that length; a NULL output with a length, or
  no output and no input length, `STATUS_INVALID_PARAMETER`; an output
  length 0 with an input length succeeds with 0; above 64 MiB
  `STATUS_INSUFFICIENT_RESOURCES`; an unwritable output
  `STATUS_ACCESS_VIOLATION`; the input is ignored. 0x39000E, 0x390012,
  0x390016, 0x39001A, 0x39001E, 0x390022, 0x39007A: `STATUS_NOT_IMPLEMENTED`
  (Windows serves them); 0x390024, 0x390040, 0x390044, 0x390048, 0x390064,
  0x39007E: `STATUS_ACCESS_DENIED`; 0x390073, 0x390074, 0x390084:
  `STATUS_INVALID_PARAMETER`; every other code `STATUS_NOT_SUPPORTED`.
- **Completion:** a Task 09 request (`Operation::Random`) on the blocking
  executor: the bytes as a read's data, then the `IO_STATUS_BLOCK`, the
  event, the APC; before the call returns, on an asynchronous handle too. A
  refusal is returned only. The bytes come from the host's `getrandom`
  (`sys::random`) in 64 KiB chunks; a host failure is
  `STATUS_UNSUCCESSFUL` with nothing written and one diagnostics line per
  process.
- **The bcrypt matrix** the next slices build from is the generated
  `docs/m9-cng-matrix.tsv` (`docs/m9-cng-matrix.awk`, D574; build 26100's
  since D589).

## M9 bcrypt.dll (D568 to D576, D588, D589; hashes and key derivation D579 to D593)

- **Exports** exactly `BCryptOpenAlgorithmProvider`,
  `BCryptCloseAlgorithmProvider`, `BCryptGetProperty`, `BCryptSetProperty`,
  `BCryptEnumAlgorithms`, `BCryptEnumProviders`, `BCryptFreeBuffer`,
  `BCryptGenRandom` and `BCryptGetFipsAlgorithmMode` (D568 item 3), and
  Task 36's eleven: `BCryptCreateHash`, `BCryptHashData`,
  `BCryptFinishHash`, `BCryptDuplicateHash`, `BCryptDestroyHash`,
  `BCryptHash`, `BCryptCreateMultiHash`, `BCryptProcessMultiOperations`,
  `BCryptDeriveKeyPBKDF2`, `BCryptDeriveKeyCapi` and `BCryptKeyDerivation`
  (D592, D593), and Task 37's `BCryptGenerateSymmetricKey` and
  `BCryptDestroyKey` for the seven key derivation algorithms only (D579
  item 2: any other algorithm `STATUS_NOT_IMPLEMENTED` until Task 37); the
  other 42 bcrypt.dll names stay absent until their task (37 to 39). It imports only ntdll (`NtYieldExecution` while
  another thread holds an object, D581 item 8). Its tables are `crates/cng`'s, built at compile time from
  `docs/m9-cng-matrix.tsv` (D576 item 1, D589 item 1): the 53 algorithms
  of Windows 11 24H2's (build 26100) primitive provider, the
  key-encapsulation class 8 and operation bit 0x80 included,
  `Microsoft Primitive Provider`, and every property value of a plain and
  an HMAC open.
- **Algorithm handles** are 32-byte, 16-aligned process-heap blocks whose
  first `u32` is minwine's algorithm tag (`cALG`), then the table index (its
  low 7 bits; the next one is set while a thread changes the object, those
  above number the objects, D1433), the open flags, the chaining mode, the message block length, the effective key
  length (each a `u32`) and the curve (`u64`), each its own aligned word
  (D569, D576 item 4). The tag is written last at open and cleared first at
  close (then the block is zeroed and freed), so a stale or double-closed
  handle is `STATUS_INVALID_HANDLE`. A handle is read through guest memory:
  an unmapped one raises an access violation, as on Windows; a wrong tag
  (a zeroed or filled block, a hash or key handle) is
  `STATUS_INVALID_HANDLE` (D574 item 7).
- **Pseudo-handles:** values with low nibble 1. 0x1 to 0x4A1 in steps of
  0x10 (75 values, named as build 26100 answers them, D588 item 3, D589
  item 7) are honoured: shared state, no heap
  object; close is `STATUS_INVALID_HANDLE` and the value keeps working;
  `BCryptSetProperty` is `STATUS_ACCESS_DENIED`; `ProviderHandle` is the
  address of one static provider object in bcrypt.dll (tag `cPRV`, not an
  algorithm handle). Other low-nibble-1 values are `STATUS_INVALID_HANDLE`
  without a read (D574 item 6, D576 item 4).
- **Enumeration buffers** are process-heap blocks: `BCRYPT_ALGORITHM_IDENTIFIER`
  entries (16 bytes) then the names in the same order; one
  `BCRYPT_PROVIDER_NAME` then the name (66 bytes). `BCryptFreeBuffer` frees
  them on the process heap; NULL does nothing.
- **Properties and settings** answer as the matrix records (D574 item 3,
  D576 items 2 and 3, D589 items 4 and 5): a NULL output is a size query, a
  short buffer `STATUS_BUFFER_TOO_SMALL` with the size and nothing written;
  the curve and OID lists hold pointers into the caller's buffer. The four
  post-quantum algorithms write 0 to `*pcbResult` first and refuse a buffer
  whose NULL-ness differs from a zero length. Settable: `ChainingMode` on
  ciphers, `MessageBlockLength` (not on CHACHA20_POLY1305),
  `EffectiveKeyLength` on RC2 and `ECCCurveName` on the generic ECDH and
  ECDSA (six curves; the other listed curves and the parameters of
  curve25519, secP256k1 and brainpoolP256r1 are `STATUS_NOT_IMPLEMENTED`);
  no algorithm handle takes `ParameterSetName`. What cannot be set is
  `STATUS_INVALID_HANDLE` on hashes, RSA, RSA_SIGN, ML-DSA, Composite-ML-DSA
  and the key derivation algorithms, `STATUS_NOT_SUPPORTED` elsewhere.
- **Hash objects** (D581, D584, D586, D591, D592) live in the caller's
  buffer or in a process-heap block of exactly the algorithm's
  `ObjectLength`; the handle is the buffer's first 16-aligned address, and
  the shortest buffer accepted is the padding to it plus `ObjectLength -
  22`, as on build 26100. The object is a 48-byte header (`u32` tag `cHSH`,
  kind (its low 7 bits; the next one is set while a thread
  holds the object, those above number the objects, D1424, D1434), table index,
  flags (HMAC 0x1, reusable 0x2, provider-allocated 0x4, finished 0x8), an unused word (0), bytes used; `u64` algorithm handle for
  `ProviderHandle`, `u64` heap block; two reserved `u32`) followed at
  offset 48 by `crates/cng`'s state for the algorithm (RustCrypto's types,
  minwine's own layout). CSHAKE and KMAC objects also own a process-heap
  block with their key, N and S (three `u32` lengths, a reserved `u32`,
  then the bytes). The tag is written last at creation and cleared first at
  destroy, which then wipes the bytes the object used and its block.
  `BCRYPT_HASH_DONT_RESET_FLAG` is 0x1 (XOFs only).
- **Multi-hash objects** (D586 item 5, D593 item 1) are the same 48-byte
  header alone in the buffer (kind 2, the element count in the first
  reserved `u32`), with the `n` element states in one process-heap block
  (`u64` heap block field), always reusable. `BCRYPT_MULTI_HASH_OPERATION`
  is 24 bytes (`iHash`, `hashOperation`, `pbBuffer`, `cbBuffer`).
- **KDF keys** (D581 item 7, D593 item 2) live like hash objects in the
  caller's buffer or a process-heap block of `ObjectLength` (702) bytes,
  the shortest buffer the padding plus 672: the same header with tag
  `cKEY` and kind 3 (flags: provider-allocated 0x4, HKDF finalized 0x10,
  PRK is the secret 0x20; the secret's process-heap block and length; the
  HKDF hash in the last `u32`), then the PRK's length at offset 48 and the
  PRK at 64. The key's first three words are the key contract Task 37
  extends to ciphers (D579 item 2).
- **Caller memory** that a call reads or writes after allocating is
  touched (one byte per page) before it allocates, so an access violation
  there leaks nothing (D593 item 5); derivations copy their inputs into one
  wiped process-heap block.
- **`BCryptGenRandom`** opens `\Device\CNG` at its first call (`SYNCHRONIZE |
  FILE_READ_DATA`, read and write sharing, `FILE_SYNCHRONOUS_IO_NONALERT`),
  keeps the one handle for the process (a racing thread closes its own), and
  fills the buffer with `IOCTL_KSEC_RNG` requests of at most 64 MiB through
  `NtDeviceIoControlFile` (D576 item 5). After a device answer of
  `STATUS_ACCESS_VIOLATION` (an unwritable buffer) the calling thread writes
  the bytes itself, from 1 KiB of its stack that is wiped after, so that the
  exception is that of its write (D1422); another failure is returned.
  Nothing is generated in the guest. bcryptprimitives.dll is not loaded (D574 item 8).
- **`BCryptGetFipsAlgorithmMode`** opens
  `\Registry\Machine\System\CurrentControlSet\Control\Lsa\FipsAlgorithmPolicy`
  at every call and writes 1 for a nonzero REG_DWORD `Enabled`, else 0; the
  prefix seed (level 7) holds `Enabled` = 0 (D572, D574 item 9, D576 item 6).

## M9 CreateProcess (D278)

- **`MinwineCreateProcess(Request)`, 101, `Local`, argc 1.** A private call
  (not exported by ntdll); kernelbase's `CreateProcessW` makes it with one
  8-byte-aligned 168-byte request block
  (`nt_types::create_process::CreateProcessRequest`, D701;
  128 bytes before D674, 144 before D1110),
  little-endian: image `u64` pointer + `u32` units (a full DOS path), creation
  flags `u32` (0x0C); command line pointer + units, `STARTUPINFO.dwFlags` `u32`
  (0x1C); environment block pointer + units with its double NUL, flags `u32`
  (0x2C: 1 inherit handles, 2 and 4 the process and thread handles
  inheritable, 8 a handle list present, 16 a pseudoconsole attribute
  present, D655, 32 runtime data present, D674, 64 a parent process and
  128 a job list present, D1110, 256 the child runs elevated, D1138, D1154);
  current directory pointer + units,
  handle count `u32` (0x3C); handle list pointer (0x40); the three
  standard handles (0x48: `STARTUPINFO`'s with `STARTF_USESTDHANDLES`, else
  the creator's current ones; the runtime applies D328's table); outputs on success: process handle
  (0x60), thread handle (0x68), process id `u32` (0x70), thread id `u32`
  (0x74); the `PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE`'s `HPCON` (0x78, read
  with flag 16; an `HPCON` the process does not hold is
  `STATUS_INVALID_PARAMETER`); the runtime data, read with flag 32 (D674
  item 7, D676 item 7): pointer `u64` (0x80), length in bytes `u32` (0x88,
  1 to 65,535); `STARTUPINFO.wShowWindow` with `STARTF_USESHOWWINDOW`, else
  0 (`u32`, 0x8C, at most 0xFFFF, D1138; reserved before); the parent
  process handle (0x90, read with flag 64), the job handle list pointer
  (0x98) and count `u32` (0xA0), both read with flag 128, and a reserved
  `u32` (0xA4) that is always 0 (D1110). Kernelbase
  sets flag 32 from `STARTUPINFO.cbReserved2` (offset 66) and `lpReserved2`
  (offset 72) when both are nonzero (Microsoft documents them as reserved,
  0 and NULL; one without the other passes nothing), for `CreateProcessW`
  and `CreateProcessA` alike. Bounds: 32,767 units for a path or the command line, 4 Mi units for
  the environment, 4,096 handles, 65,535 bytes of runtime data; an unknown
  flag, an empty path, an environment without its double NUL, a show
  command past 0xFFFF, runtime data of 0 bytes or a bound passed is
  `STATUS_INVALID_PARAMETER`; a bad pointer `STATUS_ACCESS_VIOLATION`. The
  runtime launches the child (below) and returns the creation's status.
- **Elevation and the show command (D1138).** `UpdateProcThreadAttribute`
  accepts minwine's own attribute `0x2F0E1` (a 4-byte value that is not
  read), which shell32's `runas` passes: request flag 64, then
  `thread_flags` bit 2 of the bootstrap's process section, also set by an
  elevated creator. That section is 32 bytes since version 8, the last
  `u32` being `0x1_0000 | wShowWindow` or 0. The child's
  `RTL_USER_PROCESS_PARAMETERS` gets `WindowFlags` 1 and `ShowWindowFlags`.
- **The runtime data (D674 item 7).** The bytes cross in bootstrap section
  11 `RUNTIME_DATA` (optional, critical: a `u32` byte count, 1 to 65,535,
  then the bytes; metadata version 6). The child finds them in
  `RTL_USER_PROCESS_PARAMETERS.RuntimeData` (0xE0), a `UNICODE_STRING`
  whose `Length` and `MaximumLength` are the byte count and whose `Buffer`
  points at the bytes after the parameters' strings, as Windows places
  them; without runtime data it is empty. `GetStartupInfoW` and
  `GetStartupInfoA` report `cbReserved2` = `RuntimeData.Length` and
  `lpReserved2` = `RuntimeData.Buffer`, 0 and NULL without it. The bytes
  are opaque to the runtime; UCRT's descriptor table is their usual content
  (a `u32` count, 64 from a UCRT parent, then a flag byte and an unaligned
  8-byte handle per descriptor, D675 item 8), which ucrtbase installs at
  process attach (`crt::fdinherit`).
- **`NtOpenProcess(ProcessHandle, DesiredAccess, ObjectAttributes, ClientId)`,
  102, `Broker`, argc 4; `NtGetNextProcess(ProcessHandle, DesiredAccess,
  HandleAttributes, Flags, NewProcessHandle)`, 103, `Broker`, argc 5.** As
  Windows. `NtOpenProcess` reaches the process itself, the children it
  created (D278) and any other live member of its family by id (D534).
  `NtGetNextProcess` walks only the process and its children. A member that
  is not a child can be waited on and queried, but not terminated
  (`STATUS_NOT_SUPPORTED`). Its exit code is the one it wrote in its arena
  slot as it ended; if it wrote none, `ProcessBasicInformation` fails with
  `STATUS_NOT_SUPPORTED`.
- **The child entry.** `minwine-child`, a second binary of `crates/cli` beside
  `minwine`, private: it takes no arguments; descriptor 3 is the bootstrap
  socket (D271) and descriptor 4 the write end of a nonblocking status pipe on
  which the child's D94 terminal record (`MWST`, kind and full NTSTATUS) is its
  exit status. The parent starts it with `clone3(CLONE_PIDFD |
  CLONE_CLEAR_SIGHANDLER)` and an exec stub (`sys::process::spawn`); every
  other descriptor but 0 to 2 is closed at `execve`. After the bootstrap the
  child answers `MWBOOTOK`; a `CREATE_SUSPENDED` child's initial thread then
  waits for one 16-byte `MWRESUME` record (`MWRESUME` and eight zero bytes) on
  the same socket before any guest code runs.
- **Process and thread objects.** A child is a `Process` object and its initial
  thread a `Thread` object in its creator's handle table; both are signalled
  when the child has been reaped and its exit code taken (the record, a
  `TerminateProcess` code with `SIGKILL`, the host status otherwise).
  `ProcessTimes` (class 4, `KERNEL_USER_TIMES`, 32 bytes) is answered for the
  current process and for children.


## M9 manifests and activation contexts (D313 to D316)

No new call. Before ntdll's initialization the runtime reads the exe's
`RT_MANIFEST` ID 1 resource (any language), else `<exe>.manifest`, and
places two read-only compiled contexts (D313), naming them in the PEB:

| PEB field | Offset | Content |
|---|---|---|
| `ActivationContextData` | 0x2F8 | the process default: the manifest and its resolved dependencies; NULL without a manifest |
| `SystemDefaultActivationContextData` | 0x308 | the system default: Common-Controls 5.82 (D316) |

A compiled context starts with the magic `mwAC` (0x4341776D), version 1,
its total size and a table of eight sections (`crates/manifest/src/blob.rs`);
it is not Windows' `xtcA` format. `RtlCreateActivationContext` takes one.
A manifest that does not compile stops `minwine run` with
`STATUS_SXS_CANT_GEN_ACTCTX` (`STATUS_FILE_INVALID` for an empty one,
FACILITY_WIN32 14105 for one over 8 MiB); `MinwineCreateProcess` (D278)
returns the same statuses before spawning the child.

`TEB.ActivationContextStackPointer` (0x2C8) points at ntdll's activation
stack (`ActiveFrame` at 0, `Flags` at 0x18, `NextCookieSequenceNumber` at
0x1C, the stack id at 0x20), made on the thread's first activation-context
call; Windows makes it at thread start. Cookies are
`(0x10000000 | stack id) << 32 | sequence`, the sequence counting from 1.
Context handles are the addresses of ntdll's context objects; NULL is the
process default.

New prefixes get `C:\Windows\WinSxS\Manifests\` with the built-in store's
manifests (D316), for amd64 and for x86 (D1153); their files resolve to
`C:\Windows\System32`. In a 32-bit process the PEB32 names the contexts too
(0x1F8 and 0x200), and a cookie is
`0x10000000 | (stack id & 0xFFF) << 16 | sequence & 0xFFFF` (D1153).

Windows Installer packages add shared assemblies to that store (D1195): an entry
`<arch>_<name>_<token>_<a.b.c.d>_none_<16 hex digits>` holds its files,
`Manifests\<entry>.manifest` its manifest and `Catalogs\<entry>.cat` its catalog. A
publisher policy is an entry of its own named `policy.<a>.<b>.<name>`. A static import
takes its DLL from the assemblies of the program's manifest first, before the
application directory (D1198).

## M9 COM (D318 to D322)

No new call: combase keeps apartments, stubs, proxies and call queues in
guest memory. Guest-visible details:

- **Exports.** ole32 forwards to combase the functions Windows 10's ole32
  forwards (native run r2); oleaut32's exports carry Windows' ordinals.
  A guest DLL's `exports.def` line `Name @N` makes guest-build emit
  `-export:Name,@N`; such a function is exported through an assembly label
  that jumps to it (rustc would otherwise export it at an ordinal of its
  choosing), and `check-guest-binaries` checks the ordinal.
- **The pump hook.** `HANDLE minwine_com_set_pump(void (*pump)(void))`, a
  combase export of minwine's own (D320): an STA's waits call `pump` each
  time they wake and wake when the returned auto-reset event is signalled;
  NULL removes the pump. Task 23 sets it to the real message pump.
- **The folder dialog.** `PIDLIST_ABSOLUTE minwine_browse_for_folder(BROWSEINFO
  *info, BOOL ansi)`, a comdlg32 export of minwine's own (D1145): shell32's
  `SHBrowseForFolderA/W`, which load comdlg32 when they are called.
- **minwine's own worker threads** (D561). `void
  minwine_com_internal_thread(void)` and `BOOL
  minwine_com_program_mta(void)`, combase exports of minwine's own:
  the first marks the calling thread as one of minwine's DLL workers
  (XAudio2's engine threads, mmdevapi's notification and activation
  workers, winmm's wave worker, combase's MTA workers call it before
  their CoInitializeEx); combase counts the MTA members so marked (in the
  thread state at offset 40). The second answers TRUE while an MTA member
  or a CoIncrementMTAUsage that is not minwine's own exists.
  CoGetApartmentType and the other Windows functions are unchanged.
- **BSTR.** A process-heap block: 4 bytes of padding, the byte length, the
  string, a NUL unit; the BSTR points 8 bytes into the block (8 mod 16),
  `crates/com/src/bstr.rs`. combase makes error objects' strings the same
  way, so oleaut32's `SysFreeString` frees them.
- **Marshal data.** 68 bytes: `MEOW`, `OBJREF_STANDARD`, the IID, a
  STDOBJREF whose OXID, OID and IPID are combase's per-process numbers,
  an empty resolver address; the free-threaded marshaler's data is
  `OBJREF_CUSTOM` with `CLSID_InProcFreeMarshaler` and the object's
  address (`crates/com/src/objref.rs`). Neither means anything outside
  the process.
- **COM server lookups.** `RtlFindActivationContextSectionGuid` for the COM
  server section sets `lpSectionGlobalData`/`ulSectionGlobalDataLength`
  to the compiled context, whose entry names the ProgID and DLL by offset
  (D319).
- **Drag and drop** (D373, D378, D399). A drop target is its window's
  `OleDropTargetInterface` property. DoDragDrop runs in ole32 on the
  calling thread, with the capture on a hidden window of ole32's class
  `minwine OLE drag loop`. It imports its window functions from user32
  and adds no call.


## M9 known folders and path helpers (D325 to D327)

No new call: shell32 makes known-folder paths from the prefix registry and
the process environment; the path helpers work on the caller's buffers.
Guest-visible details:

- **Exports.** kernelbase has the shlwapi `Path*` helpers (A and W) and
  every `PathCch*` function; shlwapi forwards its `Path*` helpers to them
  and has its own `PathIsDirectoryA/W`; shell32 has
  `SHGetKnownFolderPath`, `SHSetKnownFolderPath`, `SHGetFolderPathA/W` and
  `SHGetSpecialFolderPathA/W` only (D325).
- **A new prefix** has the directories a new Windows profile has
  (`crates/shell/src/known_table.rs`'s `new_profile` folders) for the
  prefix user and `C:\Users\Default`, Public, ProgramData's Start menu,
  `Program Files (x86)`, `Windows\SysWOW64`, `Fonts` and `resources`;
  they are made where missing once per prefix and user, remembered by
  `<prefix>/.known-folders-2-<user>` (D326). A profile
  linked from elsewhere gets them too (D1658).
- **Registry seed level 3**: HKCU and HKLM `User Shell Folders` and
  `Shell Folders`, `ProfileList`'s `Default`, `ProgramData` and `Public`,
  and `CurrentVersion`'s Program Files values (`crates/registry/src/seed.rs`).
- **Environment**: `ALLUSERSPROFILE`, `APPDATA`, `LOCALAPPDATA`, `PUBLIC`,
  `HOMEDRIVE`, `HOMEPATH`, `ProgramFiles(x86)`, `ProgramW6432`,
  `CommonProgramFiles`, `CommonProgramFiles(x86)` and `CommonProgramW6432`
  join the guest environment, the per-user ones for the prefix user.

## M9 window messages (D329 to D334)

Call 83 keeps its envelope; operations 1 to 33 are `nt_types::window`.
Window procedures are called by user32, never by the host (D329): the
bridge answers with what to call in a **record**, eight little-endian u64
slots user32 passes by pointer (`nt_types::window::record`): kind, HWND,
message, WPARAM, LPARAM, procedure, flags (bit 0 the procedure is Unicode,
bit 1 the message text is ANSI, bit 4 the calling thread is in the
window's DPI context already, so user32 calls the procedure without
entering it unless a WH_CALLWNDPROC hook ran first, D600), extra (a send's
id, a callback's data, a reply's result). Kinds: 0 nothing, 1 a message
(written to the caller's MSG), 2 sent work (call; its id and result go in
the caller's next PeekMessage or GetMessage step or sender's wait, D600), 3 a callback
result (call `SENDASYNCPROC(hwnd, msg, data, result)`), 4 a send's end, 5 a
procedure to call directly, 6 a pending send (its id and deadline for
`SEND_WAIT`), 7 a notify or callback send queued, 8 a timer procedure.

| op | operation | argument slots |
|---:|---|---|
| 1 | register a class | WNDCLASSEXW pointer, 1 for an ANSI class |
| 3 | create | CREATESTRUCTW pointer: reserves the window; user32 sends WM_NCCREATE, WM_CREATE |
| 4 | destroy begins | HWND |
| 8, 9 | PeekMessage step, GetMessage step | MSG out, HWND filter, min, max, PM flags, record, 1 to be told before waiting, sent work served since the last step and its result (id 0: none, D600) |
| 10 | dispatch | HWND, message, wParam, lParam, record |
| 11 | DefWindowProc's host part | HWND, message, wParam, lParam |
| 12, 13 | window long, class long | as before, then 1 for an ANSI caller |
| 15 | creation ends | HWND, 1 live or 0 roll back |
| 16 | destruction ends | HWND |
| 17 | a window's procedure | HWND, record |
| 18 | send | HWND, message, wParam, lParam, flags, timeout, callback, data, record |
| 19 | a sender's wait | send id, deadline, SMTO_BLOCK, record, sent work served since the last wait and its result (id 0: none, D600) |
| 20 | sent work returned | send id, result (user32 hands results to operations 8, 9 and 19 instead since D600) |
| 21 | ReplyMessage | result |
| 22 | InSendMessageEx | — |
| 23 | MsgWaitForMultipleObjectsEx | count, handles, timeout, mask, flags (the value is an NTSTATUS) |
| 24 | GetQueueStatus | flags |
| 25 | GetInputState | — |
| 26, 27 | SetTimer, KillTimer | HWND, id, elapse, procedure / HWND, id |
| 28 | PostThreadMessage | thread id, message, wParam, lParam |
| 29 | message time, position, extra info | 0, 1 or 2 |
| 30 | IsWindowUnicode | HWND |
| 31 | a procedure handle's procedure | value, record |
| 32 | a timer's procedure exists | HWND, id, procedure |
| 33 | give the thread its queue | — |

Send flags: bit 0 ANSI, bits 4 to 7 the kind (0 SendMessage, 1
SendMessageTimeout, 2 SendNotifyMessage, 3 SendMessageCallback), bits 8 to
15 the SMTO flags. Guest-visible details:

- **Procedure handles** (`GetWindowLongPtr`/`GetClassLongPtr` of
  GWLP_WNDPROC through the other character set) are `0xFFFF0000 | index`
  (D332).
- **Thread timer ids** are `0x70000000 + n`, n counting from 1 per process
  (D330).
- **MsgWait** is an engine wait over the caller's objects and the thread
  queue's readiness source; the queue is index nCount (at most 63 handles;
  D331). A wait the host reports as `STATUS_USER_APC` makes user32 call
  `NtTestAlert`, which runs the APCs, before it returns WAIT_IO_COMPLETION.
- **Exceptions** leaving a procedure user32 calls as a kernel callback end
  the process with `STATUS_FATAL_USER_CALLBACK_EXCEPTION` (0xC000041D);
  a timer procedure's are swallowed (D329, D330).
- **Messages stay in the process** (D334): an HWND of another process is
  invalid here; HWND_BROADCAST reaches this process's windows.
- **combase** looks up user32's `MsgWaitForMultipleObjectsEx`,
  `PeekMessageW` and `GetQueueStatus` with `GetModuleHandleW` (it never
  loads user32) to serve sent messages in an STA's waits (D333).

## M9 painting and GDI (D335 to D338)

Call 83 keeps its envelope; operations 34 to 63 are `nt_types::window`'s
painting (user32) and GDI (gdi32) operations. GDI objects are the host's
(`crates/gdi`, `gdi::objects::Gdi`); a handle is `uniq << 24 | type << 16 |
index` with Windows' type numbers (0x01 DC, 0x04 region, 0x05 bitmap, 0x08
palette, 0x0A font, 0x10 brush, 0x30 pen) and 0x80 in the type byte for a
stock object; it is never an NT handle or a host pointer. gdi32 imports
ntdll only (`NtAllocateVirtualMemory`, `NtFreeVirtualMemory`) and is based
at `0x3FF8_0F00_0000`. user32 calls the painting operations and FillRect's;
it does not import gdi32.

| op | operation | argument slots |
|---:|---|---|
| 34 | GetClientRect | HWND, RECT out |
| 35 | GetDCEx, GetDC, GetWindowDC | HWND (0: the screen), DCX_* flags (GetWindowDC: DCX_WINDOW, 1), hrgnClip, 1 for GetDC and GetWindowDC (clipping from the styles, D443) |
| 36 | ReleaseDC | HWND, HDC |
| 37 | BeginPaint's host part | HWND, PAINTSTRUCT out (72 bytes), record (HWND slot: WM_NCPAINT due; MESSAGE: WM_ERASEBKGND due; EXTRA: fErase without a message) |
| 38 | EndPaint | HWND, PAINTSTRUCT |
| 39 | invalidate or validate | HWND (0: every window), RECT or 0, HRGN or 0 (no region: ERROR_INVALID_HANDLE, D443), RDW_* flags |
| 40 | GetUpdateRect | HWND, RECT out or 0 |
| 41 | GetUpdateRgn | HWND, HRGN |
| 42 | a pending WM_NCPAINT and erase | HWND, record (HWND slot: WM_NCPAINT; PROC: a DC on the update region for WM_ERASEBKGND, or 0) |
| 43 | UpdateWindow has a WM_PAINT to send | HWND |
| 44 | GetStockObject | index |
| 45 | CreateCompatibleDC | HDC |
| 46 | DeleteDC | HDC, free out (16 bytes) |
| 47 | CreateBitmap | width, height, planes, bits per pixel, bits or 0 |
| 48 | CreateCompatibleBitmap | HDC, width, height |
| 49 | CreateDIBSection, check | HDC, BITMAPINFO, usage, out (size; flags: bit 0 leave `*ppvBits`, bit 1 set ERROR_INVALID_PARAMETER on success) |
| 50 | CreateDIBSection, make | HDC, BITMAPINFO, usage, bits gdi32 allocated or mapped, hSection, offset (D744 §9) |
| 51 | SelectObject | HDC, object, free out |
| 52 | DeleteObject | object, free out |
| 53 | GetObjectW/A | object, buffer size, buffer or 0, 1 for ANSI |
| 54 | GetDeviceCaps | HDC, index |
| 55 | CreateSolidBrush | COLORREF |
| 56 | CreateRectRgn | left, top, right, bottom |
| 57 | PatBlt | HDC, x, y, width, height, ROP |
| 58 | FillRect (user32) | HDC, RECT, brush or `COLOR_* + 1` |
| 59 | BitBlt, StretchBlt | destination HDC, x, y, w, h, source HDC, x, y, w, h, ROP, 1 to stretch |
| 60 | SetDIBitsToDevice | HDC, x, y, w, h, source x, y, first scan, scans, bits, BITMAPINFO, usage |
| 61 | StretchDIBits | pointer to its thirteen arguments as u64s |
| 62 | GetDIBits | HDC, HBITMAP, first scan, scans, bits or 0, BITMAPINFO, usage |
| 63 | WM_ERASEBKGND of op 42 returned | HWND, HDC, 1 if it erased |

Coordinates travel as sign-extended slots and are read back as 32-bit
values. Guest-visible details:

- **DIB section bits** are guest memory: the host checks the BITMAPINFO and
  answers the size (op 49), gdi32 commits read-write pages and the host
  makes the section over them (op 50). A **free out** names bits to release
  (base, size), when DeleteObject, SelectObject or DeleteDC ends a section
  (a selected section DeleteObject dooms goes when deselected); gdi32
  releases them. Every other bitmap's bits are host memory.
- **Window DCs** draw on the window's client frame, 32 bpp, which the
  platform owner presents (D337). A released window DC returns to its
  window's cache: the next GetDC or BeginPaint of that window takes the same
  handle, as Windows does (D336). A CS_OWNDC or CS_CLASSDC window has one DC.
- **Painting messages**: user32 sends WM_NCPAINT (wParam 1) and
  WM_ERASEBKGND (wParam the DC) itself, from BeginPaint, from ShowWindow
  of a hidden window, after a visible creation, and for RDW_ERASENOW,
  RDW_UPDATENOW and GetUpdateRect/GetUpdateRgn with bErase, under the
  kernel-callback exception policy (D329).
- **gdi32 reads the BITMAPINFO** of CreateDIBSection, SetDIBitsToDevice,
  StretchDIBits and GetDIBits before the call, so an unreadable one is an
  access violation in the caller, as on Windows (D338).

## M9 DPI, monitors, display modes and window geometry (D339 to D343)

M9 Task 25 appends operations 64 to 89 to the window bridge (call 83,
`nt_types::window`). user32 and the new `shcore.dll` (base
`0x3FF8_1000_0000`, imports ntdll only) call them; the rules are
`crates/display`'s, the state the host's. Coordinates in and out are in
the calling thread's DPI view (D340): per-monitor-aware threads see
monitor pixels, unaware ones the 96-dpi view, system-aware ones the
system-DPI view; the host converts through the monitor holding the point.

| op | function | arguments |
|---|---|---|
| 64 | the DPI functions | selector (`nt_types::window::dpi`), up to two values |
| 65 | GetSystemMetrics(ForDpi) | index, DPI, ForDpi |
| 66 | AdjustWindowRect(Ex)(ForDpi) | record (the frame's sides out), style, menu, extended style, DPI, ForDpi |
| 67 | SystemParametersInfoA/W(ForDpi) | action, uiParam, pvParam, fWinIni, DPI, ForDpi, ANSI |
| 68 | EnumDisplayMonitors | out (HMONITOR and RECT, 24 bytes each), capacity, clip RECT or 0 |
| 69 | GetMonitorInfoA/W | HMONITOR, MONITORINFO(EX), ANSI, its cbSize |
| 70 | MonitorFromPoint/Rect/Window | kind (0, 1, 2), point or RECT or HWND, flags |
| 71 | GetDpiForMonitor, the scale factors | HMONITOR (or device type), type (100, 101 for the factors); value `HRESULT << 32 \| value` |
| 72 | EnumDisplayDevicesW | name or 0, index, DISPLAY_DEVICE, flags, ANSI |
| 73 | EnumDisplaySettings(Ex)A/W | name or 0, mode, DEVMODE, flags, Ex, ANSI |
| 74 | ChangeDisplaySettings(Ex)A/W | name or 0, DEVMODE or 0, HWND, flags, lParam, ANSI; value the DISP_CHANGE code |
| 75 | GetWindowRect | HWND, RECT |
| 76 | MapWindowPoints | from, to, POINTs, count |
| 77 | SetWindowPos begins | HWND, insert-after, x, y, cx, cy, flags, WINDOWPOS out, source (1: the compositor) |
| 78 | the default MINMAXINFO | HWND, MINMAXINFO out; value 1 when WM_GETMINMAXINFO is sent |
| 79 | SetWindowPos computes | WINDOWPOS, MINMAXINFO or 0, NCCALCSIZE_PARAMS out |
| 80 | SetWindowPos applies | WINDOWPOS (its flags become WM_WINDOWPOSCHANGED's), NCCALCSIZE_PARAMS or 0 |
| 81 | DefWindowProc's WM_WINDOWPOSCHANGED | HWND, WINDOWPOS, record (WM_MOVE's lParam, WM_SIZE's wParam and lParam) |
| 82 | DefWindowProc's WM_NCCALCSIZE | HWND, RECT (window in, client out) |
| 83 | ShowWindow's plan | HWND, command, record, source |
| 84 | Get/SetWindowPlacement | HWND, WINDOWPLACEMENT, set |
| 85 | creation geometry | HWND, step (0 bounds, 1 client, 2 first WM_SIZE/WM_MOVE), pointer |
| 86 | ShowWindowAsync | HWND, command |
| 87 | GetDesktopWindow | — (the value 0x10010) |
| 88 | IsIconic, IsZoomed | HWND, which |
| 89 | a DPI change's WM_DPICHANGED | HWND, RECT out (the suggested rectangle), record (the DPI, per monitor v2) |

Guest-visible details:

- **Messages are user32's.** SetWindowPos, ShowWindow, creation and
  DeferWindowPos send WM_WINDOWPOSCHANGING, WM_GETMINMAXINFO,
  WM_NCCALCSIZE, WM_NCPAINT, WM_ERASEBKGND, WM_WINDOWPOSCHANGED,
  WM_SHOWWINDOW and WM_QUERYOPEN in Windows' order; DefWindowProc sends
  WM_MOVE and WM_SIZE (D341).
- **Geometry work from the compositor** (a resize, an output change, a
  maximize or restore, ShowWindowAsync, a DPI change, a SetWindowPos for
  another thread's window) reaches the window's thread as a notify send of
  a private message number (`nt_types::window::private`, from
  `0x7FFF0000`), which user32 handles itself and never passes to a window
  procedure (D341). It runs, like every window procedure user32 calls
  (creation, SendMessage, DispatchMessage, CallWindowProc), with the
  thread in the window's DPI context: DPI selector 15 (`dpi::ENTER`,
  `[hwnd]`) switches it and answers the context to restore with selector
  1, or 0 when nothing changed (D339).
- **WM_DISPLAYCHANGE** goes to every window when the outputs change or the
  process changes its display mode (D342).
- **HMONITOR** values are `0x10000 | n`, kept while an output exists; the
  desktop window's handle is `0x10010` (D340).
- **The process's awareness** comes from its manifest, read by the host from
  the compiled process context before any guest code runs (D339).
- **A NULL output** of GetMonitorInfo, GetScaleFactorForMonitor,
  GetProcessDpiAwareness or AdjustWindowRect(Ex) faults in the guest, as on
  Windows.

## M9 window state, text and parents (D344)

The M9 Task 04 follow-up appends operations 90 to 93 to the window bridge
(call 83, `nt_types::window`), and gives `CLASS_LONG` (13) a set form.

| op | function | arguments |
|---|---|---|
| 90 | IsWindow, IsWindowVisible, IsWindowEnabled, GetWindowThreadProcessId, GetParent | HWND, selector (`nt_types::window::query`) |
| 91 | EnableWindow's style change | HWND, enable; value 1 if the window was disabled |
| 92 | the window text (UTF-16) | HWND, selector (`text::SET` string or 0, `GET` buffer and count, `LENGTH`) |
| 93 | SetParent | HWND, parent; value the previous parent |
| 13 | SetClassLong(Ptr)A/W | HWND, index, 1 (set), value, width (4 or 8), ANSI |

Guest-visible details:

- **IsWindow** leaves the last error alone; every other query of a bad
  window sets ERROR_INVALID_WINDOW_HANDLE.
- **The text** lives in the host window record; DefWindowProc's
  WM_NCCREATE, WM_SETTEXT, WM_GETTEXT and WM_GETTEXTLENGTH use operation
  92, DefWindowProcA in the ANSI code page. Each new text is the SDL
  window's title (the platform service's `Title` command).
- **SetParent** answers the desktop window (`0x10010`) for a top-level
  window set to NULL or the desktop and refuses a real parent with
  ERROR_INVALID_PARAMETER (no child windows yet, Task 26).
- **SetClassLongPtr(GCLP_MENUNAME)** passes a process-heap copy of a menu
  name string, which the class keeps.

## M9 activation, focus, capture and window relations (D366, D367)

M9 Task 26 appends operations 94 and 95 to the window bridge (call 83,
`nt_types::window`), two private messages, a ShowWindow source bit and a
query selector, and widens the platform service's window commands.

| op | function | arguments |
|---|---|---|
| 94 | activation, focus and capture | selector (`nt_types::window::focus`), then its arguments |
| 95 | the window tree | HWND, selector (`nt_types::window::relation`), then its arguments |
| 90 | GetDlgCtrlID | HWND, `query::CONTROL_ID` (6) |

Operation 94's selectors: 0 to 3 read the calling thread's active, focus
and capture windows and the process's foreground window; 4 SetActiveWindow,
5 SetFocus and 13 SetCapture take `[hwnd, plan*]` and answer the previous
window; 6 SetForegroundWindow takes `[hwnd, plan*, forced]` and answers
TRUE or FALSE; 14 ReleaseCapture and 16 DefWindowProc's WM_CANCELMODE take
`[plan*]` and `[hwnd, plan*]`; 7 (a SetWindowPos's activation, `[hwnd,
flags]`), 8 (`[hwnd, after_pos]`: hidden, minimized or destroyed), 9 (the
focus leaves a window: minimizing, disabling) and 10 (restored from
minimized) answer a plan id; 11 NEXT (`[plan, record*, WINDOWPOS*]`) hands
out a plan's next step; 12 ZORDER (`[hwnd, nested]`) makes a z-order
step's move and answers 1 when the order changed; 15 AttachThreadInput
(`[from, to, attach]`).

Operation 95's selectors: 0 GetWindow (`[cmd]`), 1 GetAncestor
(`[flags]`), 2 IsChild (`[child]`), 3 GetLastActivePopup, 4 the top-level
windows of a thread or, for 0, of the process (`[thread, out*, capacity]`,
eight bytes each; the value is how many there are), 5 WindowFromPoint
(`[x, y]` in the caller's view), 6 ChildWindowFromPointEx (`[x, y,
flags]` in client coordinates), 7 the direct children in z-order (`[out*,
capacity]`).

Guest-visible details:

- **A plan** is the messages Windows sends for an activation, focus or
  capture change, in native run r3's order (D367). The host changes the
  state when it makes the plan; user32 sends the steps one at a time with
  SendMessage, each to its window's thread. A step's record: slot 0 is
  `STEP_SEND` (1; slots 1 to 4 hwnd, message, wParam, lParam) or
  `STEP_ZTOP` (2; slot 1 hwnd, slot 5 nested): WM_WINDOWPOSCHANGING with
  SWP_NOSIZE | SWP_NOMOVE and a zero rectangle, operation 94 selector 12,
  then WM_WINDOWPOSCHANGED with flags 0x1803 when the order changed. A
  plan of an input state ends when a newer change of that state was made
  while it was being sent.
- **The last error** is 0 after a call that ran an activation or focus
  plan; capture changes leave it alone (run r3).
- **Private messages** `0x7FFF0007` (the compositor focused this toplevel:
  SetForegroundWindow without the foreground lock, or the window's last
  active popup when it is disabled) and `0x7FFF0008` (send plan wParam,
  made by the host when the native focus left the process).
- **SetWindowPos's source** (operation 77's ninth argument and
  ShowWindow's SetWindowPos) is a bit set: 1 the compositor, 2 ShowWindow.
  A top-level window's z-order move (HWND_TOP, HWND_BOTTOM, HWND_TOPMOST,
  HWND_NOTOPMOST or a window) is a change of its own; a window minimized
  goes to the bottom.
- **The platform service** (D220) gains `Raise` (SDL_RaiseWindow) and
  `Attention` (SDL_FlashWindow until focused) window commands, an
  `activate` flag on `Show` (SDL's ACTIVATE_WHEN_SHOWN hint for that
  show), and a `Focus(id, gained)` window event from SDL's keyboard focus
  events.
- **CreateWindowEx** takes an owner (a top-level window named as the
  parent of a window without WS_CHILD; a child named as owner gives its
  root); WS_CHILD without a parent is ERROR_TLW_WITH_WSCHILD (1406), and
  child windows are still refused with ERROR_NOT_SUPPORTED until Task 26's
  child-window model lands.
- **D401's additions.**
  - op::FOCUS FLASH (17), `[hwnd, flags]`: FlashWindowEx's state, 0 when
    flashing, else 0x8000.
  - op::FOCUS LOCK_UPDATE (18), `[hwnd]`: LockWindowUpdate, 0 unlocking.
    The locked window's DCs and its descendants' get an empty visible
    region.
  - op::RELATION FROM_DC (10), `[hdc]`: WindowFromDC.

## M9 window properties (D366, D378)

M9 Task 26 appends operation **96** to the window bridge (call 83,
`nt_types::window::PROP`): `[hwnd, selector, name, a, b]`, the name a
NUL-terminated UTF-16 string or an atom (at most 0xFFFF). Selectors
(`nt_types::window::prop`): 0 GetProp (the value), 1 SetProp (`[value]`),
2 RemoveProp (the value removed), 3 the list (`[out*, capacity]`: 16 bytes
each, atom then value, newest first; the value is how many there are), 4 a
string atom's name (`[buffer*, capacity]` units with a NUL; the value is
its length).

Guest-visible details:

- **Names** are atoms of the process atom table the runtime keeps with the
  windows (from 0xC000, case-insensitive, at most 255 characters); a string
  that is no atom is ERROR_FILE_NOT_FOUND for GetProp and RemoveProp, an
  empty one ERROR_INVALID_NAME, a NULL one ERROR_INVALID_PARAMETER for
  SetProp and 0 without an error otherwise.
- **The desktop window** has properties too; any thread of the process may
  read and write any window's.
- **ole32** keeps a registered drop target as the window's
  `OleDropTargetInterface` property and needs OleInitialize in effect on
  some thread of the process (E_OUTOFMEMORY otherwise, D378).

## M9 child windows and class lookups (D366, D379)

M9 Task 26 appends operation **97** (`nt_types::window::CLASS`,
`[selector, a, b, c, d]`): 0 GetClassName (`[hwnd, buffer*, count]`,
UTF-16, at most `count - 1` units and a NUL; `count` 0 is
ERROR_INSUFFICIENT_BUFFER; the desktop window's class is `#32769`), 1 GetClassInfoEx (`[instance, name or atom,
WNDCLASSEXW*, flags]`: every field but cbSize and lpszClassName; the value is the
atom; flag 1 gives lpfnWndProc for an ANSI caller; flag 2 looks the class up as
CreateWindowEx does, a NULL instance being any, and gives its own hInstance, else the
one asked for; D1103), 2 FindWindowEx (`[parent or 0, after, class or 0, title* or 0]`), 3
GetDlgItem (`[hwnd, id]`). Operation 95 gains selector 8 (the windows a
window owns, `[out*, capacity]`) and 9 (the "hidden with its minimized
owner" mark, `[0 clear | 1 set | 2 read]`). Operation 93 (SetParent) takes
a third argument, `out*` (0 or two i32: the window's x and y in its new
parent's client). POS_COMMIT (80) answers bit 1024 (`pos::PARENT_ERASE`):
a child moved, shown or hidden, so user32 sends its parent's
WM_ERASEBKGND now.

Guest-visible details:

- **A child window** has no SDL window and no frame: its DCs draw on its
  top-level window's frame at its client's origin, within its visible
  region (its client inside every ancestor's, less visible siblings above
  under WS_CLIPSIBLINGS, less its visible children under
  WS_CLIPCHILDREN). Its rectangle is in its parent's client coordinates;
  GetWindowRect and MapWindowPoints answer screen coordinates.
- **CreateWindowEx with WS_CHILD** needs a parent (ERROR_TLW_WITH_WSCHILD
  otherwise); the child goes to the bottom of its siblings and its parent
  gets WM_PARENTNOTIFY before its show.
- **DestroyWindow** destroys the descendants with the window, whatever
  their threads (their messages are sent to them); WM_DESTROY goes in
  pre-order and WM_NCDESTROY in post-order.
- **SetParent** moves a child between parents, makes a child a top-level
  window with an SDL window (keeping WS_CHILD, adding WS_CLIPSIBLINGS) and
  a top-level window a child (its SDL window goes); a parent that is the
  window or a descendant is ERROR_INVALID_PARAMETER.

## M9 cursors, icons and the caret (D369, D380)

M9 Task 26 appends operation **98** (`nt_types::window::CURSOR`,
`[selector, ...]`, selectors in `nt_types::window::cursor`): 0 a system
cursor or icon (`[icon, id]`), 1 GetIconInfo (`[handle, ICONINFO*]`, new
bitmaps the caller owns), 2 DestroyCursor and DestroyIcon, 3 CreateCursor
and CreateIcon (`[icon, hot x, hot y, width, height, and*, xor*]`), 4
CreateIconIndirect (`[ICONINFO*]`), 5 a copy (`[handle, cx, cy, shared]`),
6 SetCursor, 7 GetCursor, 8 ShowCursor (`[show]`, the new count), 9
DrawIconEx (`[hdc, x, y, handle, cx, cy, flags]`), 10 "is a cursor or
icon", 11 a window's icon (`[hwnd, which, set, value]`), 12 to 16 the
caret (CreateCaret `[hwnd, bitmap, w, h]`, DestroyCaret, ShowCaret and
HideCaret `[hwnd, show]`, SetCaretPos `[x, y]`, GetCaretPos `[POINT*]`),
17 CreateIconFromResourceEx (`[bits*, size, icon, cx, cy]`).

Guest-visible details:

- **Cursor and icon handles** are `0x4d55 << 48 | generation << 16 |
  index + 1`, a process's USER objects; system cursors and icons are
  shared (the same handle every time) and drawn by minwine.
- **Images** are copies: GetIconInfo makes new device bitmaps (a 1-bpp
  mask, twice the height for a monochrome image, and a 32-bpp colour
  bitmap); CreateIconIndirect copies the bitmaps it is given.
- **Module icons and cursors** are read by user32 through kernelbase's
  FindResource, LoadResource and LockResource.
- **The caret** is one per input state (D367). Selector 18
  (`[mode, hwnd, record*]`) says when user32 inverts it; its blink timer
  `cursor::CARET_TIMER` never reaches the program: retrieval answers a
  record of kind 9 (`record::CARET`) instead (D381).
- **Bitmaps**: selector 19 makes a 32-bpp device bitmap of a system bitmap
  (`[0, OBM id]`) or a packed DIB (`[1, bits*, size]`).
- **The platform service** gains `Cursor`, `ShowCursor` and `FreeCursor`
  window commands: the process's cursor over its surfaces (D381).

## M9 clipboard (D368, D382)

M9 Task 26 appends operation **99** (`nt_types::window::CLIPBOARD`,
`[selector, ...]`, selectors in `nt_types::window::clipboard`): 0
OpenClipboard (`[hwnd]`), 1 CloseClipboard (the viewer head to send
WM_DRAWCLIPBOARD to after a change), 2 EmptyClipboard (`[buffer*,
capacity]`: the handles to free), 3 SetClipboardData (`[format, handle,
old*]`), 4 GetClipboardData's step (`[format, rendered, record*]`: a
handle, a render for user32 to ask the owner for, or a conversion), 5 the
render is over, 6 a synthesized handle, 7 IsClipboardFormatAvailable, 8
CountClipboardFormats, 9 EnumClipboardFormats, 10 GetClipboardOwner, 11
GetOpenClipboardWindow, 12 GetClipboardSequenceNumber, 13 a registered
format or window message (`[name*]`), 14 GetClipboardFormatName, 15 a
listener (`[hwnd, add]`), 16 SetClipboardViewer, 17 ChangeClipboardChain
(the head to tell), 18 and 19 an owner window's destruction
(WM_RENDERALLFORMATS due, then done), 20 GetClipboardViewer.

Guest-visible details:

- **Handles** are the program's GlobalAlloc handles: GetClipboardData
  answers the handle SetClipboardData took; user32 frees them with
  GlobalFree when the clipboard releases them, and makes the synthesized
  text formats (CF_TEXT, CF_OEMTEXT, CF_UNICODETEXT, CF_LOCALE) as new
  movable globals at their first request.
- **Metafiles** (D1414): CF_ENHMETAFILE and CF_METAFILEPICT are each made
  from the other in the same way, and user32 frees both with the metafile in
  them. Selector 22 (`[format, record*]`) therefore answers 3 and the handle
  for a format that was made from another one.
- **Code page 437** converts in kernelbase (CP_OEMCP), for CF_OEMTEXT.
- **Other clients** (D383): selectors 21 to 30 build the offer
  (CHANGED, PEEK, SNAPSHOT_RESET, SNAPSHOT_ADD), read another client's
  selection (FETCH, FETCH_COPY, STORE_FETCHED), hand back handles it
  released (ORPHANS) and run a render for another client (RENDER_BEGIN,
  NATIVE_RENDERED, with private message `0x7FFF0009`). Text is offered as
  `text/plain;charset=utf-8`, `text/plain` and `UTF8_STRING`, other formats
  as `application/x-minwine-clipboard;format=<name or CF_n>`. The platform
  service gains `ClipboardOffer` and `ClipboardGet` window commands and a
  `Clipboard { own, mimes }` window event.
- **The offer waits for the keyboard** (D403). CloseClipboard offers the
  selection only while one of the process's surfaces has the compositor's
  keyboard focus (`Input.keyboard`, set by the focus events). Without it
  the offer is kept (`Clipboard.deferred`) and made at the next message
  retrieval once the focus comes. Another client's newer selection drops
  it.

## M9 menus (D370, D384)

M9 Task 26 appends operation **100** (`nt_types::window::MENU`,
`[selector, ...]`, selectors in `nt_types::window::menu`). An item is
named by `item` and `by` (1: a position; 0: a command id, searched in
the submenus too). `mii` is a MENUITEMINFOW (cbSize 80, or 72 without
hbmpItem) whose string is UTF-16.

The selectors:

- 0 CreateMenu or CreatePopupMenu (`[popup]`).
- 1 DestroyMenu, with its submenus.
- 2 IsMenu.
- 3 GetMenuItemCount.
- 4 GetMenuItemID.
- 5 GetMenuState.
- 6 GetMenuStringW (`[menu, item, by, buffer*, capacity]`).
- 7 InsertMenuItemW (`[menu, item, by, mii*]`).
- 8 SetMenuItemInfoW (`[menu, item, by, mii*, replace]`; `replace` is
  ModifyMenu's).
- 9 GetMenuItemInfoW.
- 10 DeleteMenu or RemoveMenu (`[menu, item, by, destroy]`).
- 11 CheckMenuItem.
- 12 CheckMenuRadioItem (`[menu, first, last, check, by]`).
- 13 EnableMenuItem.
- 14 GetMenuDefaultItem.
- 15 SetMenuDefaultItem.
- 16 GetSubMenu.
- 17 GetMenuInfo and 18 SetMenuInfo (`[menu, MENUINFO*]`).
- 19 SetMenu's change (`[hwnd, menu]`).
- 20 GetMenu.
- 21 GetSystemMenu (`[hwnd, revert]`).
- 22 GetMenuBarInfo (`[hwnd, object, item, MENUBARINFO*]`).
- 23 LoadMenu's template (`[template*, size]`, either RT_MENU format).
- 24 paint the menu bar through a window DC (`[hwnd, hdc]`).
- 25 SetMenuItemBitmaps.
- 26 whether a window has a menu bar (DrawMenuBar).
- 27 TrackPopupMenu starts or ends on the calling thread (`[owner, menu,
  begin]`; a second one is ERROR_POPUP_ALREADY_ACTIVE).
- 28 EndMenu.
- 29 whether the calling thread's menu was ended.
- 30 a popup menu window's size (`[menu, owner]`: width << 32 | height).
- 31 paint a popup menu window (`[hwnd, hdc, menu, selected]`).
- 32 the items a key chooses (`[menu, char]`: count << 32 | first).
- 33 POPUP_ITEM_AT (`[window, menu, x, y]`, D446): the item of popup
  menu window `window` (showing `menu`) at screen point (x, y), by the
  popup layout and frame the window is painted with; -1 for none (the
  frame, outside).
- 34 BAR_ITEM_AT (`[hwnd, x, y]`, D446): the item of window `hwnd`'s
  menu bar at screen point (x, y), by the bar's spans (GetMenuBarInfo's
  item rectangles); -1 for none, or for a window without a bar.
- 35 ITEM_RECT (`[window, menu, item, RECT*]`, D446): item `item`'s
  screen rectangle in popup menu window `window`; 0 for a missing item, a
  bad buffer ERROR_NOACCESS (998).

user32 exports GetMenuItemRect and MenuItemFromPoint over 33 to 35 and
GetMenuBarInfo (D446): a popup menu counts only while a menu loop of the
process shows it in a `#32768` window. For its menu loops' show delay,
user32 now imports GetTickCount from kernelbase.

Guest-visible details:

- **Handles**: `0x4D4E << 48 | generation << 16 | index + 1`.
- **The native rectangle**: a top-level window with a menu bar has an SDL
  window and frame of its client plus SM_CYMENU above it. The client sits
  at that offset in the frame, and GetWindowDC of a top-level window
  starts at the window rectangle, clipped to the native rectangle.
- **SetMenu and DrawMenuBar** call SetWindowPos with SWP_FRAMECHANGED |
  SWP_NOSIZE | SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE (0x37) in
  user32. CreateWindowEx loads a class's lpszMenuName for a top-level
  window created without an hMenu.
- **System classes** (D386): op::REGISTER's second argument gains bit 1
  (value 2), a system class. A system class has no instance, any module
  finds it, and a `#n` name answers atom n. user32 registers `#32768` from
  its DllMain at process attach.
- **Built-in controls** (D387): user32's DllMain also registers the
  Button and Static system classes (r3's class data). Their procedures
  are user32's; they draw through the GDI bridge operations.
  GetSysColorBrush is op::GDI_STOCK with a second argument of 1 (the
  colour index first). wsprintfW is an assembly entry exported through
  `.drectve`.
- **Edit** (D394): user32 registers the Edit system class too (style
  0x88, 8 extra bytes, the I-beam). No bridge operation is added: the
  control's logic is the host-tested `controls` crate, compiled into
  user32. Its text is an `LMEM_MOVEABLE` HLOCAL from kernelbase (user32
  now imports LocalAlloc, LocalReAlloc, LocalLock, LocalUnlock, LocalFree
  and LocalSize), and its state is a heap block whose address is the
  window's extra bytes. user32's ANSI/Unicode conversion covers the Edit
  procedure's EM_REPLACESEL, EM_GETLINE and EM_SETPASSWORDCHAR.
- **Popup windows** (D386): a `#32768` window made while its thread tracks
  a menu is an SDL popup menu of the owner's toplevel, through the
  platform's new `Popup` window command. The popup is not focusable, and
  its native rectangle is its whole window rectangle.

## M9 fonts and text output (D385)

M9 Task 26 appends operation **101** (`nt_types::window::GDI_TEXT`,
`[selector, hdc, ...]`, selectors in `nt_types::window::gdi_text`).
Strings are UTF-16, given with a count of units.

The selectors:

- 0 CreateFontIndirectW (`[LOGFONTW*]`).
- 1 the DC's text state (`[hdc, which, set, value]`): the text colour
  (0), the background colour (1), the background mode (2) or the text
  alignment (3). The value is the previous one.
- 2 GetTextMetricsW, or A (`[hdc, out*, ansi]`; 60 or 56 bytes).
- 3 GetTextExtentExPointW (`[hdc, string*, count, max_extent, fit*,
  dx*, size*, kerned]`; a `max_extent` of -1 asks for no fit). `kerned`
  is 1 for DrawText and GetCharacterPlacement, which kern, and 0 for the
  extent functions, which do not (D1404).
- 4 ExtTextOutW (`[hdc, x, y, options, rect*, string*, count, dx*]`). The
  low 32 bits of `options` are the ETO_ flags; bit 32
  (`gdi_text::KERNED`) asks for kerned text, as in 3.
- 5 the fonts EnumFontFamilies reports (`[face*, out*, capacity, ex,
  charset]`): EnumFontFamiliesW's (`ex` 0) or EnumFontFamiliesExW's for
  lfCharSet `charset` (`ex` 1). `face` is a UTF-16 name of up to 32
  units, NULL or empty for every family. Up to `capacity` records of 448
  bytes are written (`gdi_text::ENUM_RECORD`: ENUMLOGFONTEXW, then
  NEWTEXTMETRICEXW at `ENUM_METRICS`, 348); the value is how many fonts
  there are.

gdi32 exports:

- CreateFontIndirectW and CreateFontW;
- ExtTextOutW/A and TextOutW/A;
- GetTextExtentPoint32W/A, GetTextExtentPointW and GetTextExtentExPointW/A;
- GetTextMetricsW;
- EnumFontFamiliesW, EnumFontFamiliesExW and EnumFontFamiliesA, calling
  the procedure in-process over records fetched with selector 5;
- Set/GetTextColor, Set/GetBkColor, Set/GetBkMode and Set/GetTextAlign.

The A forms convert with ntdll's RtlMultiByteToUnicodeN, and
EnumFontFamiliesA's names back with RtlUnicodeToMultiByteN; gdi32 now also
imports RtlAllocateHeap and RtlFreeHeap. The fonts are the system's,
realized by `crates/text` (cosmic-text) in the host.

## M9 scroll bars (D395)

- **op::SCROLL** (102), `[selector, hwnd, bar, ...]` with `bar` SB_HORZ 0,
  SB_VERT 1, SB_CTL 2 (a scroll bar control's own bar) or SB_BOTH 3:
  - INFO 0 `[hwnd, bar, out]`: seven i32 (min, max, page, pos, track,
    disabled arrows, shown); a window with no bars is ERROR_NO_SCROLLBARS;
  - SET 1 `[hwnd, bar, mask, min, max, page, pos, changed*]`: the new
    position; `changed` gets 1 when a window bar's style bit changed
    (user32 then recalculates the frame with SetWindowPos 0x37);
  - SHOW 2 `[hwnd, bar, show]`: 1 when the style changed;
  - ENABLE 3 `[hwnd, bar, arrows]`: 1 when an arrow changed;
  - TRACK 4 `[hwnd, bar, track]`: the tracking position;
  - REGION 5 `[HRGN, RECT*, count]`: the region set to the rectangles'
    union (at most 16), its kind.
- The state is kept with the window in the NT layer, by `controls::scroll`.
- **The native rectangle** of a top-level window holds its scroll bars
  beside the client (`Geometry.scroll`), as it holds the menu bar above it;
  DefWindowProc's WM_NCCALCSIZE takes them from the client.
- user32 registers the ScrollBar system class (style 0x88, 80 extra
  bytes).

## M9 list boxes and combo boxes (D396)

- user32 registers the ListBox (0x88), ComboBox (0x8b) and ComboLBox
  (0x808) system classes; no bridge operation is added.
- **A combo box's dropped list** is a ComboLBox created with the desktop as
  parent and the combo box as its creation parameter (CREATESTRUCT's
  lpCreateParams). The runtime recognises the system class and that
  parameter: the window gets no SDL window at creation
  (`Geometry.own_frame`, `popup_of`); showing it makes an SDL popup of the
  combo box's toplevel at its rectangle (`popup_live`), hiding it destroys
  the popup.
- user32 imports CompareStringW from kernelbase (the list boxes' order and
  searches).

## M9 dialogs and message boxes (D397)

- user32 registers the `#32770` system class: style 0x808, DLGWINDOWEXTRA
  (30) extra bytes. DWLP_MSGRESULT is at 0, DWLP_DLGPROC at 8 and DWLP_USER
  at 16; bytes 24 to 29 hold the dialog manager's private block, a 48-bit
  heap address.
- **op::LONG** (12) takes widths 2 (SetWindowWord) and 6 for extra bytes
  (an index of 0 or more) besides 4 and 8. Other widths are 8.
- **op::UI_STATE** (103), `[hwnd, set, value]`: the window's keyboard-cue
  state, UISF_HIDEFOCUS 1, UISF_HIDEACCEL 2 and UISF_ACTIVE 4. It answers
  the old value; `set` 1 replaces it with `value & 7`. DefWindowProc's
  WM_CHANGEUISTATE, WM_UPDATEUISTATE and WM_QUERYUISTATE use it.
- **Activation.** Activating a `#32770` window gives the focus to nothing:
  the NT layer's plan has no focus step, and DefDlgProc's WM_ACTIVATE
  restores its control's.
- **The native focus.** A compositor focus on a window shown without
  activation is still the compositor's own (D367), except on the window
  its thread already holds as active: that gives the thread the
  foreground back. (D397's request for the focus when the foreground
  window is shown under SWP_NOACTIVATE was withdrawn by D399.)
- MessageBox builds a DLGTEMPLATE in heap memory and runs it as a modal
  dialog; no bridge operation is added.

## M9 comctl32 (D372, D398, D434, D440)

- `comctl32.dll` is a guest DLL at `0x3FF8_1100_0000`. It imports from
  ntdll, kernelbase, user32 and gdi32 and adds no bridge operation.
- **The version.** Both store manifests (D316) put the file in
  `C:\Windows\System32`. The DLL reads `PEB.ActivationContextData`: a
  Common-Controls 6 assembly there makes it version 6 (DllGetVersion
  6.16), otherwise version 5 (5.82). The answer is kept for the process.
- **Image lists** are heap blocks of state words. A table of live handles
  validates them, so a stale handle answers FALSE. Their pixels are two
  top-down DIB sections: 32 bits per pixel, and 1 bit per pixel under
  ILC_MASK. Version 5 lays the images out in one row, version 6 in one
  column.
- **Property sheet pages** are copies after an 8-byte header; the handle
  is the copy.
- **Diagnostics** go through `MinwineLog`: one line per
  InitCommonControls or InitCommonControlsEx call that asks for classes
  minwine does not have (naming them, D440), and one line when comctl32
  runs under an activated context of the program's own.
- **Window classes** (D440). `SysTabControl32`, `ToolbarWindow32`,
  `tooltips_class32`, `msctls_statusbar32` and `ReBarWindow32` are
  registered as the DLL loads, before any InitCommonControlsEx, and
  unregistered when FreeLibrary unloads it (D1231), as
  CS_GLOBALCLASS classes of comctl32's instance with 8 window extra bytes:
  the address of the control's heap block of state. No bridge operation is
  added; the controls draw through gdi32 and user32.
- **`SysListView32`, `SysHeader32`, `SysTreeView32` and
  `msctls_progress32`** (D1142) are classes of the same kind. A tree view's
  HTREEITEM is its item's slot number plus one, never an address; a list
  view's header is its child window with id 0.
- **Application global classes** (D440). The runtime's class lookup
  (`nt_layer::windows::Windows::find`, behind CreateWindowEx,
  GetClassInfo, FindWindow and UnregisterClass; for GetClassInfo a NULL
  instance skips the module's own classes, D1103) finds a module's own class
  first, then a CS_GLOBALCLASS class of the process for any instance, then
  a system class.
- **Tooltip windows** (D440). A top-level window of a class named
  `tooltips_class32` with an owner is drawn in its own frame and shown as
  an SDL tooltip popup (`video::Command::Popup` with `tooltip: true`) over
  its owner's toplevel, made when it shows and destroyed when it hides, as
  a combo box's list is (D396). Without an owner it is an ordinary
  toplevel.
- **WM_PRINT** (D440). user32's DefWindowProc answers WM_PRINT with
  WM_ERASEBKGND (PRF_ERASEBKGND) and WM_PRINTCLIENT (PRF_CLIENT) to the
  window, with the DC; nothing for a hidden window under
  PRF_CHECKVISIBLE.
- **Ordinals** (D434). InitCommonControls is exported at 17, TaskDialog at
  344, TaskDialogIndirect at 345, LoadIconWithScaleDown at 381, and
  SetWindowSubclass, GetWindowSubclass, RemoveWindowSubclass and
  DefSubclassProc at 410 to 413, Windows' ordinals, with their names. The
  other exports have names only; their ordinals are lld's (414 and up).
  All are exported in versions 5.82 and 6.
- **Subclassed windows** (D434) have the window property
  `CC32SubclassInfo`, a heap block of comctl32's, and comctl32's master
  procedure as their window procedure (set with SetWindowLongPtrW, so the
  window is Unicode while subclassed). The original procedure comes back
  when the last callback is removed, unless another procedure was set over
  the master one.
- **Task dialogs** (D434) are `#32770` dialogs with standard child
  controls, not DirectUI. Their control ids (0x3000 up for buttons, 0x3800
  up for radio buttons, 0x3E00 to 0x3E05 for the icon, texts and check box)
  are comctl32's own; TDM_* messages take the caller's ids.

## M9 app identity (D375, D400)

- No guest-visible call. The runtime makes the identity from the exe and
  `RunConfig.app_id` (`minwine run --app-id`), and gives it to the platform
  before the first toplevel (`video::Command::Identity`). The platform
  sets SDL's `SDL_HINT_APP_ID` and `SDL_SetAppMetadata`.
- A toplevel's icon goes to the platform (`video::Command::Icon`) when it
  is made and when WM_SETICON or SetClassLongPtr(GCLP_HICON,
  GCLP_HICONSM) changes it. The images are ARGB, smallest first.
- A child process derives its own identity from its own exe.

## M9 timer follow-up calls (D345, D346)

Appended calls **139 `NtQueryTimer(TimerHandle, TimerInformationClass,
TimerInformation, TimerInformationLength, ReturnLength)`** (`Local`, argc
5), **140 `NtSetTimerEx(TimerHandle, TimerSetInformationClass,
TimerSetInformation, TimerSetInformationLength)`** (`Local`, 4), **141
`NtQueryTimerResolution(MaximumTime, MinimumTime, CurrentTime)`**
(`Broker`, 3), **142 `NtSetTimerResolution(DesiredTime, SetResolution,
ActualTime)`** (`Local`, 3: its output is probed before the request
changes), **143 `NtCreateTimer2(TimerHandle, Reserved1, ObjectAttributes,
Attributes, DesiredAccess)`** (`Broker`, 5), **144 `NtSetTimer2(TimerHandle,
DueTime, Period, Parameters)`** (`Local`, 4) and **145
`NtCancelTimer2(TimerHandle, Parameters)`** (`Local`, 2). ntdll exports all
seven with their `Zw` forms, and the guest-only `RtlCreateTimerQueue`,
`RtlCreateTimer`, `RtlUpdateTimer`, `RtlDeleteTimer`,
`RtlDeleteTimerQueue` and `RtlDeleteTimerQueueEx` (D346). No other number
or layout changes.

- `TimerBasicInformation` is 16 bytes: `RemainingTime` (i64, 100 ns) and
  `TimerState` (one byte); the 7 padding bytes are not written.
- `TIMER_SET_COALESCABLE_TIMER_INFO` is 48 bytes: `DueTime` 0,
  `TimerApcRoutine` 8, `TimerContext` 16, `WakeContext` 24, `Period` 32,
  `TolerableDelay` 36, `PreviousState` 40.
- An `IRTimer` (`NtCreateTimer2`, and `CreateWaitableTimerExW` with
  `CREATE_WAITABLE_TIMER_HIGH_RESOLUTION` and no name) is a timer object
  whose type name is `IRTimer`: `NtSetTimer2`/`NtCancelTimer2` need one,
  `NtQueryTimer` refuses one, `NtSetTimer` takes one. `Attributes` bit 31
  is a notification timer; bits 2 and 3 are accepted.
- A timer queue and a queue timer are process-heap blocks of ntdll, not
  handles.

## M9 named-pipe ids (D347)

No new call. `NtFsControlFile` on a pipe end answers
`FSCTL_PIPE_GET_CONNECTION_ATTRIBUTE` (0x00110030; names `ClientProcessId`,
`ClientSessionId`), `FSCTL_PIPE_SET_PIPE_ATTRIBUTE` (0x0011002C) and
`FSCTL_PIPE_GET_HANDLE_ATTRIBUTE` (0x00110038) as Windows does,
`FSCTL_PIPE_GET_PIPE_ATTRIBUTE` (0x00110028; names `ServerProcessId`,
`ServerSessionId`), `FSCTL_PIPE_SET_CONNECTION_ATTRIBUTE` (0x00110034) and
`FSCTL_PIPE_SET_HANDLE_ATTRIBUTE` (0x0011003C) (D1121). A SET with a value
keeps an attribute of the program's own, which the matching GET through the
same end gives back (D1261). It also answers minwine's private
**`FSCTL_MINWINE_PIPE_SERVER_ATTRIBUTE` (0x00112000)** with the names `ServerProcessId` and `ServerSessionId`: the input is the
name with its NUL, the output a 4-byte value. A named pipe's slot record
(the pipe directory's `lock` file, D284) holds the server's Windows process
id at offset 20 and the connected client's at offset 24 (0 for none).

## M9 shell ID lists (D348)

No new call: shell32 builds ID lists from known-folder paths and reads them
back. Guest-visible details:

- **Exports.** shell32 adds `SHGetFolderLocation`,
  `SHGetSpecialFolderLocation`, `SHGetKnownFolderIDList`,
  `SHGetKnownFolderItem`, `ILFree`, `ILGetSize`, `ILClone`, `ILIsEqual` and
  `SHGetPathFromIDListW/A/Ex` (D348, amending D325's list above), and
  imports `CoTaskMemFree` and `CoGetApartmentType` from combase and
  `FindFirstFileW` and `FindClose` from kernelbase.
- **An ID list** is COM task memory: a 20-byte This PC root item (type
  `0x1F`, `CLSID_MyComputer`), a 25-byte drive item (type `0x2F`,
  `"C:\"`), one item per path component (type `0x31`, a zero byte, the
  component as the file system spells it, UTF-16 with its NUL), then a
  2-byte terminator. The desktop is the empty list. The root and drive
  items have Windows' sizes; folder items are smaller than Windows'.
- **An IShellItem** is a 24-byte COM task-memory block: its vtable (made
  once per process), a reference count and its ID list.

## M9 NtQueueApcThreadEx and NtAlertResumeThread (D349)

Appended **146 `NtQueueApcThreadEx(ThreadHandle, UserApcReserveHandle,
ApcRoutine, ApcArgument1, ApcArgument2, ApcArgument3)`** (`Local`, argc 6:
the routine's image check is the runtime's, D250) and **147
`NtAlertResumeThread(ThreadHandle, PreviousSuspendCount)`** (`Broker`, argc
2; the count pointer is checked readable by the decoder, so a bad one leaves
the thread suspended). ntdll exports both with their `Zw` forms. A NULL
reserve handle queues as call 84; the special-APC flag (1) is
`STATUS_NOT_SUPPORTED`; any other value is a reserve-object handle minwine
never makes. `NtAlertResumeThread`'s alert is a second per-thread flag
beside `NtAlertThread`'s (D246): alertable waits take it after the APCs,
`NtTestAlert` does not; a thread not yet started loses either alert.

## M9 cancelling synchronous I/O (D360 to D364)

- **148 `NtCancelSynchronousIoFile(ThreadHandle, IoRequestToCancel,
  IoStatusBlock)`**, Broker, argc 3 (D362), appended after 147 (139 on its
  branch before the merge with D344 to D349, D364): the
  synchronous request the thread waits in is asked to cancel, or only the
  one whose `IO_STATUS_BLOCK` is at `IoRequestToCancel` when that is not
  NULL. The thread handle needs `THREAD_TERMINATE` (else
  `STATUS_ACCESS_DENIED`); the current-thread pseudo-handle is accepted and
  finds nothing; another object, or a thread of another process, is
  `STATUS_OBJECT_TYPE_MISMATCH`. `STATUS_SUCCESS` with the IOSB set to (0, 0)
  when one was reached, else `STATUS_NOT_FOUND` with the IOSB set to
  (`STATUS_NOT_FOUND`, 0), as observed natively (D363); the IOSB is checked
  at decode (D45). `ZwCancelSynchronousIoFile` is its alias;
  kernelbase's `CancelSynchronousIo` calls it with `IoRequestToCancel` NULL.
- What it reaches (D361): a synchronous pipe end's read,
  `FSCTL_PIPE_LISTEN` on a synchronous server end, a synchronous directory
  change wait and a file's `NtFlushBuffersFile`, while they wait on the
  io_uring reactor. `NtCancelIoFileEx` reaches them too. A regular file's
  read or write is never reached (D360). The cancelled call returns
  `STATUS_CANCELLED` and, having waited, writes its IOSB
  (`STATUS_CANCELLED`, 0) as a pended request does (D363).
- `NtClose` of the last handle of a synchronous file object returns only
  once the call another thread has in progress on it ends (its I/O mutex,
  waited for outside the NT-layer lock; D363).
- With the ring disabled (`MINWINE_IO_URING=off`) these requests run as
  before and nothing reaches them. `IORING_OP_FSYNC` is a required opcode
  of the ring and of `minwine doctor` (`io_uring.op.fsync`).

## M9 keyboard input (D406, D407, D413)

- **op::KEYBOARD** (104), `[selector, ...]`: key state, layouts and
  characters (D406, D407, D414):
  - `GET_KEY_STATE` (0) `[vk]`: the byte of the calling thread's input
    state, 0x80 down and 0x01 toggled; 0 for a value outside 0 to 255.
    user32's GetKeyState turns it into the SHORT (down -128, toggled 1).
  - `GET_ASYNC` (1) `[vk]`: 0x8000 for a key the process saw go down and
    not up while it held the keyboard, with 1 for a key or button that went
    down since this was last asked for it (D1263).
  - `GET_STATE` (2) `[buffer*]` and `SET_STATE` (3) `[buffer*]`: the 256
    bytes; a bad buffer is ERROR_NOACCESS (998).
  - `GET_LAYOUT` (4) `[thread]`, `LAYOUT_LIST` (5) `[count, buffer*]`
    (8-byte HKLs), `LAYOUT_NAME` (6) `[buffer*, ansi]` (nine UTF-16
    units; nine bytes when `ansi` is 1, D775), `LOAD` (7) `[klid*,
    flags]` (UTF-16, at most 32 units read; flags outside KLF_*
    ERROR_INVALID_FLAGS), `ACTIVATE` (8) `[hkl, flags]` (the
    previous HKL, 0 for a bad one; leaving a layout with AltGr posts
    WM_KEYUP(VK_CONTROL, 0x801D0001) to the thread's focus window, else its
    active window; user32 sends WM_IME_NOTIFY and WM_INPUTLANGCHANGE),
    `UNLOAD` (9) `[hkl]`.
  - `TO_UNICODE` (10) `[vk, scan, keys*, buffer*, size, flags, hkl]` (the
    count as a sign-extended value, -1 for a dead key, whose spacing
    character is written), `MAP_VK` (11) `[code, mode, hkl]` (a mode
    outside 0 to 4 ERROR_INVALID_PARAMETER), `VK_SCAN` (12) `[char, hkl]`,
    `KEY_NAME` (13) `[lparam, buffer*, size]`. An HKL of 0 is the calling
    thread's layout; one minwine has no table for answers 0 (0xFFFF for
    `VK_SCAN`).
  - Another selector is ERROR_INVALID_PARAMETER (87).
- **op::TRANSLATE** (14) translates key messages (D407): TRUE for
  WM_KEYDOWN to WM_SYSKEYUP, FALSE for other messages; a key message for no
  window of the process is ERROR_INVALID_WINDOW_HANDLE. The character
  messages are posted to the message's window. user32 reads the MSG first,
  so a NULL one faults in the caller.
- **Character messages** convert between ANSI and Unicode through code page
  1252, the system code page, whatever the process's code page (D408); so do
  ToAscii, MapVirtualKeyA, VkKeyScanA, GetKeyNameTextA and
  LoadKeyboardLayoutA. Strings in messages keep the process's code page.
- **DefWindowProc** takes WM_INPUTLANGCHANGEREQUEST: the layout of lParam is
  activated, the window gets WM_IME_NOTIFY(IMN_OPENSTATUSWINDOW) and
  WM_INPUTLANGCHANGE, and the value is 0 (D414). A later change of the
  compositor's layout group posts it (wParam INPUTLANGCHANGE_SYSCHARSET) to
  the foreground state's focus window (D407).
- **Key input.** The platform's window events gain `Key` (evdev code,
  SDL's scancode, keycode and modifiers, down, repeat, and `reset` for
  SDL's own key-ups at a focus loss), `Text`, `Editing`, `Keymap` (per USB
  HID usage, the keycodes at no modifier, Shift and AltGr) and
  `Keyboard(present)`. The runtime makes WM_KEYDOWN, WM_KEYUP,
  WM_SYSKEYDOWN and WM_SYSKEYUP from `Key` and puts them in the thread's
  input list, retrieved after WM_QUIT and before WM_PAINT; GetMessage and
  PeekMessage hand them to user32 as ordinary message records.
- **GetInputState** (op::INPUT_STATE) answers new key or mouse-button
  input, no longer present input (D406).

## M9 accelerator tables (D409, D416)

- **op::ACCEL** (105), `[selector, ...]`: accelerator tables, USER objects
  the host keeps with their ACCEL entries as given (6 bytes each: fVirt, a
  padding byte, key, cmd):
  - `CREATE` (0) `[entries*, count]`: a new table; a count of 0 or less
    (as an `i32`) is ERROR_INVALID_PARAMETER (87), more than 32767 entries
    or 65535 tables ERROR_NOT_ENOUGH_MEMORY (8), a bad array
    ERROR_NOACCESS (998). user32 answers a NULL array itself (NULL, the
    last error untouched).
  - `COPY` (1) `[table, buffer*, count]`: with a NULL buffer the table's
    count, else the entries written, at most `count`.
  - `DESTROY` (2) `[table]`: 1 once.
  - `LOAD` (3) `[resource*, size]`: a table from an RT_ACCELERATOR
    resource's data (8-byte entries, flag 0x80 ends it and is dropped),
    the same handle for the same address while that table lives; no
    entries is ERROR_RESOURCE_DATA_NOT_FOUND (1812).
  - A dead or foreign table is ERROR_INVALID_ACCEL_HANDLE (1403); another
    selector is ERROR_INVALID_PARAMETER (87).
- The ANSI forms convert in user32 through code page 1252 (D408): the key
  of each entry without FVIRTKEY. TranslateAccelerator matches, looks up
  the menus and sends its messages in user32 (D416).

## M9 input contexts and imm32 (D410, D417)

- `imm32.dll` is a guest DLL at `0x3FF8_1200_0000`. It imports from
  ntdll, kernelbase and user32 (SendMessageW, GetFocus, IsChild), and
  reaches the host through the window bridge.
- **op::IMM** (106), `[selector, ...]`: input contexts, kept by the host
  (one default context per thread, and the contexts ImmCreateContext
  makes). A context that is not live is ERROR_INVALID_HANDLE (6);
  another selector is ERROR_INVALID_PARAMETER (87).
  - `GET_CONTEXT` (0) `[hwnd]`: the window's context; 0 for none, NULL
    or the desktop window; ERROR_INVALID_WINDOW_HANDLE (1400) for a bad
    window.
  - `CREATE` (1); `DESTROY` (2) `[ctx]`: 1; 0 with no error for a
    default context; the locked block to free when one is outstanding.
  - `ASSOCIATE` (3) `[hwnd, ctx, mode]`: mode bit 1 the thread's default
    context, bit 2 the window's descendants too, bit 4 skip windows with
    no context; the window's previous context. imm32 sends the focus
    window WM_IME_SETCONTEXT(0) and (1) when the call covers it.
  - `WINDOW` (4) `[ctx]`: INPUTCONTEXT.hWnd, refreshed from the
    caller's focus window when that window uses the context.
  - `LOCK` (5) `[ctx, block*]`: imm32 offers a fresh 608-byte block; the
    answer is the block in use. At the first lock the host writes the
    x64 INPUTCONTEXT (352 bytes) and four 64-byte sub-blocks the HIMCC
    fields point to; while locked it rewrites the INPUTCONTEXT at every
    change. `UNLOCK` (6) `[ctx]`: the block to free at the last unlock,
    else 1; 0 for a context not locked. `LOCK_COUNT` (7) `[ctx]`.
  - `GET_COMP_FORM` (8) / `SET_COMP_FORM` (9) `[ctx, COMPOSITIONFORM*]`,
    `GET_CAND_FORM` (10) `[ctx, index, CANDIDATEFORM*]` /
    `SET_CAND_FORM` (11) `[ctx, CANDIDATEFORM*]`, `GET_FONT` (12) /
    `SET_FONT` (13) `[ctx, LOGFONTW*]`, `GET_OPEN` (14) `[ctx]` /
    `SET_OPEN` (15) `[ctx, open]`, `GET_CONVERSION` (16) `[ctx, conv*,
    sentence*]` / `SET_CONVERSION` (17) `[ctx, conv, sentence]`,
    `GET_STATUS` (18) / `SET_STATUS` (19) `[ctx, POINT*]`. A getter
    answers 0 for a value never set. A setter answers bit 0 for done
    and bit N for each WM_IME_NOTIFY(N) imm32 sends to the context's
    window (6 to 0xC). A candidate index of 4 or more is refused by
    the setter (0) and answered 1 by the getter, the buffer untouched.
  - `GET_STRING` (20) `[ctx, index, buffer*, length]`:
    ImmGetCompositionStringW in bytes (GCS_CURSORPOS and GCS_DELTASTART
    their value); IMM_ERROR_GENERAL (-2, sign-extended) for another
    index. The A form converts each unit to one byte of code page 1252
    in imm32 (D408).
  - `IS_IME` (21) `[hkl]`: 1 for a loaded layout.
  - `TAKE` (22) `[record*]` (D418): the calling thread's next composition
    event, 1 with the window, message, wParam and lParam in record slots
    1 to 4; its strings are the context's from then on. 0 when none waits.
  - `END` (23) `[ctx, complete]` (D418): ImmNotifyIME's end of the
    context's running composition, SDL's composition cleared: 1 + the
    result's first unit (1 for a cancel or an empty result), 0 when none
    runs. imm32 sends WM_IME_COMPOSITION and WM_IME_ENDCOMPOSITION.
- **DefWindowProc**: WM_IME_CHAR, WM_IME_KEYDOWN and WM_IME_KEYUP post
  WM_CHAR, WM_KEYDOWN and WM_KEYUP; WM_IME_COMPOSITION with GCS_RESULTSTR
  sends WM_IME_CHAR for each unit of the context's result string (D417).
- **Composition from SDL** (D410, D418): SDL's preedit (`Editing`) and
  a commit (`Text` no key made) for the foreground state's focus window
  become queued WM_IME_STARTCOMPOSITION, WM_IME_COMPOSITION and
  WM_IME_ENDCOMPOSITION events. The host posts private message
  `0x7FFF_000A` (IME) to the window's thread, and user32 takes and sends
  them (TAKE).
- **Text input** (D418): the platform's video commands gain `TextInput {
  id, on }`, `TextArea { id, x, y, width, height, cursor }` (logical
  units of toplevel `id`) and `ClearComposition { id }`. The runtime
  turns text input on for the toplevel of the foreground state's focus
  window while it has a context, with the area of its first candidate
  form, its composition form or its caret. It checks this before message
  retrieval and the focus, caret and IMM operations.

## M9 mouse, cursor and raw input (D429 to D432)

- **op::MOUSE** (107), `[selector, ...]`: the mouse, the cursor and raw
  input; the private `input-device-bridge`. Selectors so far:
  - **COMPLETE** (0) `[target, hit, flags]`: the calling thread's first
    pointer record is complete; its message goes to `target` with
    hit-test code `hit`. Flag 1 (`COMPLETE_DROP`) drops it instead
    (eaten, nowhere, a disabled window). It answers 1 when there was a
    record, else 0.
  - **GET_DOUBLE_TIME** (1): GetDoubleClickTime.
  - **SET_DOUBLE_TIME** (2) `[ms]`: SetDoubleClickTime (0 is 500, more
    than 5000 is 5000).
  - **TRACK** (3) `[hwnd, flags, hover]`: TrackMouseEvent's request for
    the calling thread (TME_HOVER, TME_LEAVE, TME_NONCLIENT, TME_CANCEL;
    user32 checks cbSize and unknown flags); a missing window is
    ERROR_INVALID_WINDOW_HANDLE (1400). A hover sets the host timer
    `HOVER_TIMER` (0xFFFF_0B0E) on the window, which retrieval consumes
    like the caret's: the program never sees it.
  - **TRACK_QUERY** (4) `[out*]`: TME_QUERY, three u64 (flags, window,
    hover time); a bad buffer is ERROR_NOACCESS (998).
  - **GET_POS** (5) `[POINT*, physical]`: GetCursorPos in the caller's
    view, or GetPhysicalCursorPos; a bad buffer is 998.
  - **SET_POS** (6) `[x, y, physical]`: SetCursorPos or
    SetPhysicalCursorPos, clamped to the clip and the virtual screen; a
    warp inside the surface the pointer is over, else
    ERROR_ACCESS_DENIED (5). In relative mode it places the virtual
    cursor with no warp and succeeds; a WM_MOUSEMOVE record follows
    unless the raw mouse holds RIDEV_NOLEGACY.
  - **CLIP** (7) `[RECT*]`: ClipCursor; 0 ends the clip; a rectangle
    while no window of the process is foreground is ERROR_ACCESS_DENIED;
    a bad buffer is 998.
  - **GET_CLIP** (8) `[RECT*]`: GetClipCursor in the caller's view.
  - **REPLAY** (9) `[button]` (D446): the press that ended a menu is not
    eaten. A new pointer record of `button` (Windows' order: 0 left, 1
    right, 2 middle, 3 and 4 the X buttons) going down at the current
    cursor point is queued for the toplevel under the pointer, routed as
    a record is routed now (the menu loop released its capture first),
    ahead of the receiving thread's other input and merged with nothing.
    It leaves the button state and the double-click state alone (its
    completion is no double click); its time is the call's. It answers 1
    when queued, 0 when the pointer is over no surface of the process.
  - Raw input (D431). user32's functions pass their arguments through;
    the host validates, writes the counts and sizes and copies the
    structures (Windows' 64-bit layouts) into the guest buffers. An error
    is the UINT functions' -1 (RegisterRawInputDevices' FALSE) with the
    error as the last error; a count or size written with
    ERROR_INSUFFICIENT_BUFFER (122) stays written.
    - **RAW_REGISTER** (10) `[RAWINPUTDEVICE*, count, cbSize]`:
      RegisterRawInputDevices, all or nothing; 1, or 87, 1004 or 998 (an
      unreadable array).
    - **RAW_REGISTERED** (11) `[RAWINPUTDEVICE*, count*, cbSize]`:
      GetRegisteredRawInputDevices, sorted by usage page and usage, without
      RIDEV_DEVNOTIFY; a null count is 998.
    - **RAW_DEVICES** (12) `[RAWINPUTDEVICELIST*, count*, cbSize]`:
      GetRawInputDeviceList: the seat's mouse (`0x2_0001`) and keyboard
      (`0x2_0002`) while SDL reports them.
    - **RAW_DEVICE_INFO** (13) `[device, command, data*, size*, ansi]`:
      GetRawInputDeviceInfoW, or GetRawInputDeviceInfoA with `ansi` 1
      (RIDI_DEVICENAME's size twice the characters, as Windows reports it).
    - **RAW_DATA** (14) `[HRAWINPUT, command, data*, size*, cbSizeHeader]`:
      GetRawInputData on the calling thread's readable record.
    - **RAW_BUFFER** (15) `[RAWINPUT*, size*, cbSizeHeader]`:
      GetRawInputBuffer: the thread's queued records, oldest first, each
      block at the next 8-byte boundary; their WM_INPUT messages go.
  - **SEND_INPUT** (17) `[InjectedInput*, count]` (D1208) inserts `count` (at most
    16, `SEND_MAX`) events in order. The value has the number inserted in bits 0
    to 15, `SEND_HELD` (bit 16) when it stopped after an event a low-level hook
    has to see first, and the Win32 error that stopped it in the high 32 bits.
    An `InjectedInput` has 32 bytes in both widths: `extra` u64 at 0, `kind` u32
    at 8 (0 mouse, 1 key), `flags` u32 at 12, `time` u32 at 16, `data` u32 at 20
    (mouseData or wVk), `x` i32 at 24 (dx or wScan), `y` i32 at 28 (dy, 0 for a
    key).
  - **HELD** (18): 1 while input is held for a low-level hook, else 0. After
    `SEND_HELD` the caller asks until it is 0, then sends the rest.
  - Another selector is ERROR_INVALID_PARAMETER (87).
- **WM_INPUT** (0xFF, D431) is an input-list entry (QS_RAWINPUT, 0x400)
  queued before the legacy message of the same SDL event, wParam
  RIM_INPUT (0), lParam the HRAWINPUT: `(generation << 16) | (slot + 1)`,
  below 2^31, never 0. A record reads from the removal of its WM_INPUT
  until the thread's next removing retrieval; one only peeked does not
  read. RIDEV_NOLEGACY leaves the legacy message out.
  WM_INPUT_DEVICE_CHANGE (0xFE) is posted for RIDEV_DEVNOTIFY with
  GIDC_ARRIVAL (1) or GIDC_REMOVAL (2) and the device handle.
- **Pointer records** (D429, D430). SDL's pointer events become records in
  the input list of the thread owning the window under the pointer, or the
  capture window's thread. GET and PEEK hand the first one out as a
  retrieval record of kind 10 (`record::POINTER`):
  - HWND: the top-level window or popup SDL reported, or the capture
    window;
  - MESSAGE: the message to start from (WM_MOUSEMOVE, WM_xBUTTONDOWN or
    UP, WM_MOUSEWHEEL or WM_MOUSEHWHEEL);
  - WPARAM: its wParam before Shift and Ctrl (the buttons, an X button's
    number or the wheel's delta in the high word);
  - LPARAM: the screen point in the thread's view;
  - FLAGS: 4 (`FLAG_CAPTURED`) when the capture window takes it;
  - EXTRA: GetMessageExtraInfo's value.

  user32 hit-tests with WM_NCHITTEST, sends WM_PARENTNOTIFY and the
  WM_MOUSEACTIVATE chain for a press and activates the window it clicked,
  sends WM_SETCURSOR, answers COMPLETE and retrieves again. A record is
  handed out only to a retrieval whose filter could take a mouse message.
- **op::FOCUS SET_FOREGROUND**'s fourth argument: bit 1 the native focus
  (forced), bit 2 a click's activation (WM_ACTIVATE's WA_CLICKACTIVE,
  D430).
- **comctl32's `_TrackMouseEvent`** is a forwarder to user32's
  TrackMouseEvent (D365, D430).
- **op::MESSAGE_INFO** `[2]`: GetMessageExtraInfo, the last retrieved
  message's extra information (D429).
- **Video commands** (D432): `Warp { id, x, y }` (fixed-point logical
  units), `MouseRect { id, rect }` (logical x, y, width, height, or
  `None`) and `RelativeMouse { id, on }`. The platform's `WindowEvent` gains
  `PointerMotion`, `PointerButton`, `PointerWheel`, `PointerFocus`,
  `Pointers` and `PointerIgnored` (owned values; points fixed point with
  256 per unit, the wheel in thousandths of a notch).
- **Relative mode and the confinement** (D432). The runtime keeps what it
  last sent and sends only changes. It checks before GET, PEEK, FOCUS and
  CURSOR (operation 4) are handled, after FOCUS, CURSOR, DESTROY,
  DESTROY_DONE and every MOUSE selector but COMPLETE, and at a thread's
  end (its windows and raw registrations go). The foreground state's
  active toplevel is in relative mode while the process holds the native
  focus and either a raw mouse (page 1, usage 2) is registered with
  RIDEV_NOLEGACY or RIDEV_CAPTUREMOUSE, or the cursor is hidden
  (ShowCursor's count below 0, or SetCursor(NULL) after a SetCursor) and
  the clip lies inside that window's client (physical view). The
  commands go in this order: `RelativeMouse { old, false }` with a
  `Warp` to the virtual cursor (when it is on that surface and the
  process keeps the focus), the `MouseRect` changes, then
  `RelativeMouse { new, true }`. While SDL reports relative motion its
  deltas, scaled from logical units to the surface's physical pixels
  and with their fractions carried, move the cursor (clamped to the
  clip, then the virtual screen): GetCursorPos, WM_MOUSEMOVE, a press's
  and a wheel turn's point and WH_MOUSE_LL's point follow it. No new
  selector.

## M9 targets' left-out imports (D435) and the power operation (D436)

- **Exports and imports (D435).** shcore exports `CommandLineToArgvW` and
  now imports kernelbase (`LocalAlloc`, `LocalFree`,
  `GetModuleFileNameW`, `SetLastError`); shell32's `CommandLineToArgvW`
  is a forwarder to it (`shcore.CommandLineToArgvW`). shell32 exports
  `DragAcceptFiles`, `DragQueryFileW`, `DragQueryPoint` and `DragFinish`
  and now imports user32 (`IsWindow`, `GetWindowLongPtrW`,
  `SetWindowLongPtrW`). combase exports `PropVariantClear` (ole32
  forwards) and loads oleaut32's `SafeArrayDestroy` at the first SAFEARRAY
  it clears. kernelbase exports `CompareStringA`, ucrtbase `_strrev`,
  `_strlwr`, `_strupr`, `_ismbblead`, `__p__acmdln`, `_wrename` and
  `_assert`. No new call.
- **op::POWER** (108, D436), `[selector, a]`: kernelbase's, handled before
  the bridge gives the calling thread a message queue.
  - **EXECUTION_STATE** (0) `[flags]`: SetThreadExecutionState for the
    calling thread; the previous state (always with ES_CONTINUOUS), or
    ERROR_INVALID_PARAMETER (87) for an unknown bit, ES_USER_PRESENT, or
    ES_AWAYMODE_REQUIRED without ES_CONTINUOUS. The states are per thread
    in the runtime and end at `LdrShutdownThread`.
  - **STATUS** (1) `[out*]`: the 12-byte SYSTEM_POWER_STATUS into
    kernelbase's buffer, which copies it to the caller's; a bad buffer is
    ERROR_NOACCESS (998). The data are `/sys/class/power_supply`'s, read
    only (`sys::power`, `nt_layer::power`).
  - Another selector is ERROR_INVALID_PARAMETER (87).
- **Video command** (D436): `ScreenSaver { allow }`, sent when whether
  some thread holds ES_DISPLAY_REQUIRED with ES_CONTINUOUS changes;
  `SDL_EnableScreenSaver` or `SDL_DisableScreenSaver` on the original
  main thread, kept until video is initialized. SDL's video is now
  initialized with `SDL_HINT_VIDEO_ALLOW_SCREENSAVER` set, so the screen
  saver runs unless a program asks.

## M9 uxtheme and dwmapi (D437)

- `uxtheme.dll` is a guest DLL at `0x3FF8_1300_0000`. It imports from
  user32 (IsWindow, GetParent, GetWindowLongW, MapWindowPoints,
  SendMessageW) and gdi32 (CreateCompatibleDC,
  CreateCompatibleBitmap, CreateDIBSection, SelectObject, BitBlt,
  DeleteDC, DeleteObject) and adds no bridge operation. It exports the 16
  functions of `exports.def` by name only (lld's ordinals 1 to 16).
- **No theme handles.** OpenThemeData always answers NULL, so every
  HTHEME a program passes is E_HANDLE. D1139 adds the rest of the documented
  theme API on that rule; `GetThemeSys*` with a NULL handle answer from
  user32 (GetSysColor, GetSysColorBrush, GetSystemMetrics,
  SystemParametersInfoW).
- **Animation buffers** are slots of a 64-entry table in the DLL: a memory
  DC with the buffer's bitmap selected, the target rectangle's size, its
  viewport origin putting the rectangle's top-left at the buffer's (D438).
  The slot keeps BP_PAINTPARAMS' excluded rectangle and blend function for
  the final copy. A handle is `(serial << 8) | (slot + 1)` in 32 bits, the
  serial of 24 bits, in both widths (D1357).
- **DrawThemeParentBackground** (D438) hands the parent the child's own
  DC: SaveDC, IntersectClipRect to the rectangle, OffsetWindowOrgEx by the
  child's place in the parent, the two messages, RestoreDC. Since D438
  uxtheme also imports SaveDC, RestoreDC, IntersectClipRect,
  ExcludeClipRect, OffsetWindowOrgEx, SetViewportOrgEx and GdiAlphaBlend
  from gdi32.
- `dwmapi.dll` is a guest DLL at `0x3FF8_1400_0000`. It imports user32's
  IsWindow only and adds no bridge operation. It keeps no per-window
  state.
- **Diagnostics** go through `MinwineLog`: uxtheme writes one line the
  first time an animation is asked for, and the first time it refuses a
  buffer for want of a free slot; dwmapi writes D376 `restriction` lines (`dwm-frame-rendering`,
  `dwm-transitions`, `dwm-taskbar-preview`, `dwm-frame-extend`, `dwm-backdrop` (D599)) once per
  process and row, and one line per unimplemented attribute.

## M9 gdi32 DC state, shapes, palettes and the display DC (D438)

M9 Task 46 appends operation **109** (`nt_types::window::GDI_DC`,
`[selector, ...]`, selectors in `nt_types::window::gdi_dc`). Coordinates
are logical unless named device; RECT, POINT, XFORM, LOGPALETTE and
RGBQUAD are Windows' layouts. The selectors STATE, GET_CLIP, PIXEL and
REALIZE set `gdi_dc::OK` (bit 32) in a successful value, so a value of 0 is
a failure; the others answer 0 for a failure as every bridge call does.

- 0 STATE `[hdc, which, set, value]`: SetROP2 (0), SetStretchBltMode (1),
  SetPolyFillMode (2), SetGraphicsMode (3), SetLayout (4), SetDCBrushColor
  (5), the DC pen colour (6), SetMapMode (7); `set` 1 changes it; the
  previous value. LAYOUT_RTL is kept but drawing is not mirrored
  (restriction line `gdi-rtl-layout`).
- 1 POINT `[hdc, which, x, y, out*]`: SetViewportOrgEx (0, device units),
  SetWindowOrgEx (1), OffsetWindowOrgEx (2), SetBrushOrgEx (3, device
  units), MoveToEx (4); the previous point into `out` unless NULL.
- 2 DP_TO_LP `[hdc, points*, count]` (in place); 3 WORLD `[hdc, xform*]`.
- 4 SAVE `[hdc]`; 5 RESTORE `[hdc, level, free*]` (DIB bits to free, as
  GDI_SELECT's).
- 6 COMBINE `[dst, src1, src2, mode]`; 7 ROUND_RGN `[l, t, r, b, w, h]`.
- 8 SELECT_CLIP `[hdc, hrgn, mode]` (SelectClipRgn is RGN_COPY); 9
  CLIP_RECT `[hdc, l, t, r, b, exclude]`; 10 CLIP_BOX `[hdc, rect*]`; 11
  GET_CLIP `[hdc, hrgn]`; 12 RECT_VISIBLE `[hdc, l, t, r, b]`.
- 13 PEN `[style, width, color]`; 14 EXT_PEN `[style, width, brush style,
  brush color, brush hatch, count, styles*]` (gdi32 reads the LOGBRUSH);
  15 HATCH `[style, color]`; 16 PATTERN `[hbitmap]`.
- 17 LINE_TO `[hdc, x, y]`; 18 POLY `[hdc, points*, count, polygon]`; 19
  SHAPE `[hdc, shape, l, t, r, b, w, h]`: Rectangle (0), RoundRect (1),
  Ellipse (2).
- 20 PIXEL `[hdc, x, y, set, color]`: GetPixel (0) or SetPixel (1); the
  COLORREF.
- 21 SET_DIBITS `[hdc, hbitmap, start, lines, bits*, info*, usage]`; 22
  COLOR_TABLE `[hdc, start, count, quads*, set]` (at most 256 entries).
- 23 ALPHA `[dst, x, y, w, h, src, sx, sy, sw, sh, blend]` (the
  BLENDFUNCTION's four bytes).
- 24 PALETTE `[logpalette*]`; 25 SELECT_PALETTE `[hdc, hpal]`; 26 REALIZE
  `[hdc]`.
- 27 DISPLAY_DC `[driver*, device*, info]` (UTF-16, at most 260 units;
  `info` 1 for CreateIC, D1404): a DC of
  the display for "DISPLAY" or a monitor's `\\.\DISPLAYn`; anything else is
  ERROR_INVALID_PRINTER_NAME (1801).
- 28 GAMMA `[hdc, ramp*, set]`: GetDeviceGammaRamp (0) writes the 1536-byte
  identity ramp; SetDeviceGammaRamp (1) fails with restriction line
  `display-gamma`.
- 29 ICM `[hdc, size*, name*]`: GetICMProfileW.
- 30 TRANSPARENT `[dst, x, y, w, h, src, sx, sy, sw, sh, crTransparent]`:
  GdiTransparentBlt (Task 46 step 1, D737).
- 31 GRADIENT `[hdc, vertices*, nVertex, mesh*, nMesh, mode]`:
  GdiGradientFill (D737); the runtime reads the TRIVERTEX array and the
  GRADIENT_RECT or GRADIENT_TRIANGLE array (`nt_types::abi::{TriVertex,
  GradientRect, GradientTriangle}`); a NULL array with a count is
  ERROR_INVALID_PARAMETER, one that cannot be read ERROR_NOACCESS.
- 38 GET_POINT `[hdc, which, out*]` (D1139): GetViewportOrgEx (0),
  GetWindowOrgEx (1), GetBrushOrgEx (3), GetCurrentPositionEx (4),
  GetDCOrgEx (5).
- 39 RGN_BOX `[hrgn, rect*]` (D1139): GetRgnBox; the region's type.
- 40 PALETTE_ENTRIES `[hpal, start, count, entries*]` (D1139):
  GetPaletteEntries; without a buffer the number of entries.
- 41 HALFTONE `[]` (D1139): CreateHalftonePalette.
- 42 BITMAP_BITS `[hbitmap, count, bits*]` (D1139): GetBitmapBits; without
  a buffer the size.
- 43 RGN_PAINT `[hdc, op, hrgn, hbrush, w, h]` (D1139): FillRgn (0),
  FrameRgn (1), PaintRgn (2), InvertRgn (3).
- 44 ARC `[hdc, close, l, t, r, b, x1, y1, x2, y2]` (D1139): Arc (0), Chord
  (1), Pie (2).
- 45 FLOOD `[hdc, x, y, color, type]` (D1139): ExtFloodFill.
- 46 MASK_BLT `[dst, w | h << 32, x, y, src, sx, sy, hbitmap, mx, my,
  rop4]` (D1139): MaskBlt.
- Another selector is ERROR_INVALID_PARAMETER (87).

gdi32 exports, besides the targets' 49 imports of these functions,
SetPolyFillMode. Every drawing operation (PatBlt, FillRect, BitBlt,
StretchBlt, SetDIBitsToDevice, StretchDIBits, ExtTextOut, the new shapes)
maps its logical coordinates to the DC's device coordinates first; the
`gdi` crate has the mapping (`xform`), the rasterizer (`raster`) and the
operations (`objects::dc`, `objects::shapes`). A new object type, the
extended pen, has type byte 0x50 in its handle (Windows' number).


## M9 Task 46 step 1: absent DLLs and small DLLs (D735 to D737)

- **Absent DLLs** (D735): each name in `docs/absent-dlls.txt` is a file in
  System32 written by `cargo xtask guest-dlls` (`pe::absent_dll_image`): a
  PE32+ DLL with one read-only `.rdata` section holding its name, no
  entry point, no exports, no imports and no relocation directory,
  preferred base `0x3FF8_F000_0000`. A static import from one binds to a
  fail-closed thunk (D54); `LdrGetProcedureAddress` on one fails as for
  any missing export and the runtime logs `<dll>!<name> was looked up in an
  absent DLL (D735): not found`. A file of the same name in the prefix's
  System32 goes before the image (D1215).
- **Guest DLLs** msimg32 (forwarders to gdi32's `GdiAlphaBlend`,
  `GdiTransparentBlt`, `GdiGradientFill`), sensapi, wininet, userenv and
  bcryptprimitives, at the bases in the table above. wininet imports
  ntdll since D835 (it had no imports before); userenv imports ntdll and
  kernelbase; bcryptprimitives ntdll.
- **Operation 116** (`nt_types::window::NETWORK`, `[selector]`), sensapi's;
  it does not make the thread a GUI thread. Selector 0 ALIVE: the
  `NETWORK_ALIVE_*` flags of the host's interfaces (`/sys/class/net/*/flags`
  and `type`: up and running, not loopback; PPP is WAN), 0 for none,
  ERROR_NOT_SUPPORTED (50) when the host's interfaces cannot be listed.
  Another selector is ERROR_INVALID_PARAMETER.
- **bcryptprimitives' ProcessPrng** opens `\Device\CNG` once per process
  and issues `IOCTL_KSEC_RNG` requests of at most 64 MiB through
  `NtDeviceIoControlFile`, as bcrypt does (D571).

## M11 wtsapi32.dll and uiautomationcore.dll (D858)

Two guest DLLs, at the bases in the table above, with no new operation or
syscall:

- **wtsapi32.dll** imports user32, kernelbase and ntdll (D1442). It exports
  `WTSRegisterSessionNotification` and `WTSUnRegisterSessionNotification`:
  TRUE for a window (and flags 0 or 1 for the first), else FALSE with
  ERROR_INVALID_PARAMETER. Registrations are counted for each window: an end
  without one is FALSE with ERROR_FILE_NOT_FOUND. No
  `WM_WTSSESSION_CHANGE` is ever sent: the session never changes.
- **uiautomationcore.dll** imports only user32 (`IsWindow`). It
  exports `UiaClientsAreListening` (FALSE), `UiaRaiseAutomationEvent` and
  `UiaRaiseAutomationPropertyChangedEvent` (S_OK, E_INVALIDARG for a NULL
  provider, the provider untouched), `UiaHostProviderFromHwnd`
  (E_INVALIDARG for a NULL out pointer or a non-window, else E_NOTIMPL,
  the out pointer NULL) and `UiaReturnRawElementProvider` (0). The two
  limits are logged once per process as `uiautomationcore: ... (D858)`.
- `mf.dll` is an absent DLL (D735); `mfplat.dll` and `mfreadwrite.dll` are
  guest DLLs since D1002.

## M11 imagehlp.dll (D884)

A guest DLL at the base in the table above, with no new operation or
syscall. It reads the file through a mapping, with kernelbase's functions
(D1440), and exports three functions over the PE attribute
certificate table (data directory entry 4, a file offset and a size; the
table logic is `pe_core::certificates`):

- **`ImageEnumerateCertificates`**: the count of entries of `TypeFilter`'s
  type (`CERT_SECTION_TYPE_ANY` 0xFF: all), and the first `IndexCount`
  indices into `Indices` when it is not NULL. No table: count 0. A table
  that does not end the file or a malformed one: `ERROR_BAD_EXE_FORMAT`,
  before the count pointer is looked at. A NULL count or a handle that
  cannot be read: `ERROR_INVALID_PARAMETER`.
- **`ImageGetCertificateHeader`**: the entry's first
  `sizeof(WIN_CERTIFICATE)` (12) bytes. Every failure
  `ERROR_INVALID_PARAMETER`.
- **`ImageGetCertificateData`**: the whole entry, `dwLength` bytes, and
  `*RequiredLength` set to it. A NULL buffer or one shorter than the entry:
  `ERROR_INSUFFICIENT_BUFFER` with `*RequiredLength` the length needed.
  Other failures `ERROR_INVALID_PARAMETER`.
- An empty file, and memory that cannot be used, are `ERROR_INVALID_PARAMETER`;
  in 32 bits such memory faults (D1442).
- The handle's file pointer is not touched (D1440). The rest of imagehlp is
  absent (D54).

## M11 msi.dll (D924)

A guest DLL at the base in the table above, over `176 MinwineMsi` (the
section on msi.dll's package reads). It imports the heap functions from
ntdll, and `CreateFileW`, `CloseHandle`, `MultiByteToWideChar` and
`WideCharToMultiByte` from kernelbase. Slice 3c exports the read-only
database API, by name only:
- `MsiOpenDatabase`, `MsiDatabaseOpenView`, `MsiDatabaseGetPrimaryKeys`,
  `MsiDatabaseIsTablePersistent`, `MsiRecordGetString`,
  `MsiRecordSetString`, `MsiGetSummaryInformation` and
  `MsiSummaryInfoGetProperty`, each in its W and A forms;
- `MsiGetDatabaseState`, `MsiViewExecute`, `MsiViewFetch`, `MsiViewClose`
  and `MsiViewGetColumnInfo`;
- `MsiCreateRecord`, `MsiRecordGetFieldCount`, `MsiRecordIsNull`,
  `MsiRecordDataSize`, `MsiRecordGetInteger`, `MsiRecordSetInteger`,
  `MsiRecordReadStream` and `MsiRecordClearData`;
- `MsiCloseHandle` and `MsiCloseAllHandles`.

The rest of msi is absent (D54).

- **Handles** are small integers from 1, in one table of 4096 for
  databases, views, records and summary information. They are not the
  addresses guest-common's table hands out, since an `MSIHANDLE` is 32
  bits. The package is closed on the host when nothing uses it any more
  (D1350): no database, view, record with a stream field or session, no
  call that is reading it, and no install that is running from it.
  `MsiCloseAllHandles` closes the handles that its thread made.
- **Read-only** (D924). `szPersist` must be `MSIDBOPEN_READONLY`, with or
  without `MSIDBOPEN_PATCHFILE` (16 in the W form, 32 in the A form).
  Every write mode, and an output path, is `ERROR_CALL_NOT_IMPLEMENTED`
  with a log line. A file that does not open, or is no package, is
  `ERROR_OPEN_FAILED`.
- **Views.** `MsiDatabaseOpenView` sends PREPARE. A BAD_QUERY or NO_TABLE
  answer is `ERROR_BAD_QUERY_SYNTAX`. `MsiViewExecute` sends EXECUTE with
  the record's fields 1 to n as the n markers' values; a missing field, or
  no record, is null. `MsiViewFetch` sends FETCH for one row at a time.
- **Strings** cross as UTF-8. The A forms convert through `CP_ACP`.
  `MsiRecordGetString` and `MsiSummaryInfoGetProperty` follow Learn's
  `ERROR_MORE_DATA` protocol.

## M11 msi.dll's install API and msiexec.exe (D925, D926, D927)

Slice 3d adds no NT call. The install runs in the calling process, over
the package reads of `176 MinwineMsi` (COLUMNS, ROWS, FILE and SUMMARY)
and kernelbase's registry, file, version, environment and system
information calls, which msi.dll now also imports.

- **Exports**, by name only, W and A unless noted: `MsiInstallProduct`,
  `MsiConfigureProduct`, `MsiConfigureProductEx`, `MsiEnableLog`,
  `MsiQueryProductState`, `MsiGetProductInfo`, `MsiEnumProducts`,
  `MsiEnumRelatedProducts`, and `MsiSetInternalUI` (one form). The session
  API (`MsiOpenPackage`, `MsiDoAction`) stays absent (D54).
- **Registration** is D926's per-machine layout under
  `HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion` (`Uninstall`,
  `Installer\UserData\S-1-5-18`) and `HKLM\SOFTWARE\Classes\Installer`. The
  package is cached as `%WindowsFolder%Installer\<8 hex digits>.msi`. A
  per-user install fails with 1603.
- **No UI.** Every install runs at `INSTALLUILEVEL_NONE`; `MsiSetInternalUI`
  keeps and returns levels. `MsiEnableLog`'s file is UTF-16 with a
  byte-order mark.
- **One install per process** at a time; a second is
  `ERROR_INSTALL_ALREADY_RUNNING`.
- **`msiexec.exe`** (`guest-dlls/msiexec`, image base `0x1_4000_0000`, beside
  the DLLs in System32) imports kernelbase and msi.dll. It takes `/i`,
  `/package`, `/x`, `/uninstall` (a package or a product code, also
  `/I{code}`), `/quiet`, `/passive`, `/q[n|b|r|f]`, the restart options,
  `/l…` and `/log`, and `PROPERTY=VALUE`. Its exit code is the install's;
  `ERROR_INVALID_COMMAND_LINE` for a line it does not take,
  `ERROR_INSTALL_PACKAGE_OPEN_FAILED` for a missing package,
  `ERROR_CALL_NOT_IMPLEMENTED` for `/a`, `/j`, `/p`, `/f`, `/update`, `/y`
  and `/z`.
- **The custom action server** (D1151). `msiexec.exe /MinwineCustomAction
  <read> <write>`, two inherited pipe handles in decimal, calls msi.dll's own
  export `minwine_custom_action(HANDLE, HANDLE)` (ordinal 1000). It runs one DLL
  action for an installing process of the other width. A message is four
  `ULONG`s (kind, code, the lengths of two texts) and the texts in UTF-8. The
  installing process sends the package's path and the action, answers the
  session's questions, and gets the entry point's result or a Windows error.

## M11 regsvr32.exe and shell links (D1139)

No NT call is added.

- **`regsvr32.exe`** (`guest-dlls/regsvr32`) is in System32 (image base
  `0x1_4000_0000`) and, built for i686, in SysWOW64 (image base `0x40_0000`).
  It imports kernelbase, ole32 and user32. `shell::regsvr` reads the command
  line: `/s`, `/u`, `/n`, `/i[:text]` and the DLL. Its exit codes are 0, 1
  (command line), 2 (`OleInitialize`), 3 (`LoadLibrary`), 4 (entry point)
  and 5 (the call failed). A DLL of the other width goes to the other
  folder's regsvr32, `SysWOW64`'s or `Sysnative`'s.
- **shell32.dll** exports `DllGetClassObject` and `DllCanUnloadNow`. Its one
  class is `CLSID_ShellLink` (`{00021401-0000-0000-C000-000000000046}`,
  apartment threaded, registered in both views by seed level 19) with
  `IShellLinkW`, `IShellLinkA`, `IPersistFile` and `IPropertyStore`.
  `shell::lnk` has the file format.

## M11 icacls.exe, account names, SID and descriptor strings, file labels (D951)

No NT call is added.

- **`icacls.exe`** (`guest-dlls/icacls`, image base `0x1_4000_0000`, beside
  the DLLs in System32) imports kernelbase and advapi32. Its command line,
  notation, edits and texts are `crates/acl-text`'s; it reads and sets
  descriptors with `GetNamedSecurityInfoW` and `SetNamedSecurityInfoW`
  (`SE_FILE_OBJECT`), writes OEM (code page 437) text to the standard
  handles, and exits with icacls's codes (0, 87, 160, a Win32 error, -1).
- **advapi32 exports** `LookupAccountSidW`, `LookupAccountNameW`,
  `ConvertSidToStringSidW`, `ConvertStringSidToSidW` and
  `ConvertSecurityDescriptorToStringSecurityDescriptorW` (strings and SIDs in
  `LocalAlloc` memory). `SetNamedSecurityInfoW` and `SetSecurityInfo` pass
  `pSacl` for `LABEL_SECURITY_INFORMATION`.
- **`NtQuerySecurityObject` and `NtSetSecurityObject` on a file** take
  `LABEL_SECURITY_INFORMATION` (0x10): read with `READ_CONTROL`, the SACL's
  mandatory-label entries only; set with `WRITE_OWNER`, those entries
  replaced and the SACL's `SE_SACL_AUTO_INHERITED` and `SE_SACL_PROTECTED`
  taken from the new descriptor.

## M9 Winsock (D749)

- **ws2_32.dll** (`guest-dlls/ws2_32`, base in the table above) imports
  ntdll and kernelbase. Its 51 exports sit at Windows' ordinals
  (`exports.def` `Name @N`, each an `own_entry!` label); `htonl`/`ntohl`,
  `htons`/`ntohs` and `freeaddrinfo`/`FreeAddrInfoW` share one function
  each. A SOCKET is the value of an NT handle to `Object::Socket`.
- **`157 MinwineSocket(Handle, Operation, Input, InputLength, Output,
  OutputLength, ReturnLength)`**, Broker class. `Handle` is the socket, or
  NULL for operations that name none. Input and output are each at most
  `MAX_TRANSFER` (1 MiB); input is copied in at decode. The operations
  (`nt_types::socket::op`) are 1 CREATE, 2 CLOSE, 3 BIND, 4 LISTEN,
  5 ACCEPT, 6 CONNECT, 7 SHUTDOWN, 8 SEND, 9 RECV, 10 NAME, 11 SET_OPTION,
  12 GET_OPTION, 13 IOCTL, 14 POLL, 15 EVENT_SELECT, 16 ENUM_EVENTS,
  17 RESOLVE, 18 NAME_INFO, 19 INTERFACES and 20 INFO. Their records
  (`Addr`, 32 bytes; `Create`, 16; `SendHeader`, 40; `RecvHeader`, 16;
  `PollHeader` and `PollEntry`, 16 each; `OptionHeader`, 4; `LingerValue`,
  8; `MembershipV4`, 8; `MembershipV6`, 20; `IoctlRequest`, 8;
  `EventSelect`, 16; `NetworkEvents`, 44; `NameInfoRequest`, 36;
  `NameInfoLengths`, 8; `Interface`, 16; `ResolveHeader`; `ResolvedHeader`,
  8; `Resolved`, 44; `Info`) are `abi_struct!` records, little-endian and
  encoded field by field (`Plain`) in `nt_types::socket`, with
  minwine's own family, type, option and ioctl numbers; ws2_32 translates
  Windows' values with `crates/winsock` and `sys::ip` maps them to the
  host's. The options are `nt_types::socket::opt`; `CONNECT_TIME` (30) is the
  seconds that a connection stands, 0xFFFFFFFF for none, and
  `UPDATE_ACCEPT_CONTEXT` (31) takes the listening socket's handle (D1657).
  SHUTDOWN's input is a direction, or `SHUT_ABORT` (3, D1454): the connection
  is reset, and SEND and RECV fail with `WSAECONNABORTED` from then on.
- **Overlapped calls** (D1657) are `NtDeviceIoControlFile` on the socket with
  the code `TRANSFER` (0xE057_2003, minwine's own). The input is a `Transfer`
  (112 bytes) and its `Part`s (16 each: an address and a length of the
  program's memory); there is no output buffer. The `IO_STATUS_BLOCK`, event,
  APC and APC context (the packet's `OVERLAPPED`, 0 for no packet) are as for
  any request. `Transfer` is `kind` at 0, `flags` 4, `address` (an `Addr`) 8,
  `parts` (how many) 40, `head` 44, `other` (a handle) 48, `offset` 56, `from`
  64, `from_length` 72, `received` 80, `length` 88, `own` 92, `from_room` 96,
  0 at 100, and `moved` 104, where a call that ends in itself writes its byte
  count. The kinds (`nt_types::socket::transfer`) are 0 NOTHING (it ends at
  once), 1 RECEIVE, 2 SEND, 3 ACCEPT, 4 CONNECT, 5 DISCONNECT and 6 FILE;
  the flags of the last two are 1 REUSE and 2 THEN_DISCONNECT. The record is the
  same in both widths: ws2_32 widens its addresses. Another code on a socket is
  `STATUS_INVALID_DEVICE_REQUEST`.
- **Ports and cancels.** `FileCompletionInformation` and
  `FileIoCompletionNotificationInformation` work on a socket.
  `NtCancelIoFile` and `NtCancelIoFileEx` find its overlapped calls;
  `NtCancelIoFileEx` without an `IO_STATUS_BLOCK` also ends the `accept`s
  and receives blocked on it with `WSAEINTR` (D1454).
- **Statuses.** A Winsock error `e` is the status `0xE057_0000 | e`. A
  handle that is not a socket is `STATUS_OBJECT_TYPE_MISMATCH`, a short
  output `STATUS_BUFFER_TOO_SMALL` (RESOLVE writes the size it needs to
  `ReturnLength`).
- **Waits.** ACCEPT, CONNECT, SEND, RECV, POLL, RESOLVE, NAME_INFO and
  INTERFACES make their host calls off the NT-layer lock
  (`Blocking::Socket`, D95); under it they only find the socket. A call
  that would block on a blocking socket waits on a one-shot io_uring
  `POLL_ADD` per descriptor (`Executor::poll_once`) that notifies a
  sync-engine `ReadySource`, then tries again. The other operations are
  single non-blocking host calls under the lock. POLL's output is one `u32` of
  `ready` bits per entry: READ 1, WRITE 2, OOB 4, ERR 8, HUP 0x10, NVAL
  0x20 (not a socket when the call began), CONNECT_FAILED 0x40, CLOSED 0x80
  (its last handle closed during the wait). Closing a socket's last handle
  ends its blocked calls with WSAEINTR.
- **Inheritance.** A socket crosses `CreateProcess` as inherit record kind
  15 (descriptor, family, type, protocol, blocking mode, timeouts; no
  event selection).

## M9 winhttp.dll (D750)

- **winhttp.dll** (`guest-dlls/winhttp`, base in the table above) imports
  ntdll and kernelbase. It exports twelve functions by name; every other
  winhttp export is absent. An `HINTERNET` is the address of one of its own
  objects, checked against its table of live handles. An asynchronous
  request's completions come from the process's completion queue: one
  callback thread per process, made with `CreateThread` at the first
  asynchronous operation, waits on the queue's event, drains it and runs
  the status callbacks (D751).
- **`158 MinwineHttp(Handle, Operation, Input, InputLength, Output,
  OutputLength, ReturnLength)`**, Broker class, the shape and checks of
  `MinwineSocket`. `Handle` is a host object id (a session's or a
  request's, never reused), not an NT handle, or 0 for `OPEN_SESSION`.
  Input and output are each at most `MAX_TRANSFER` (1 MiB). The operations
  (`nt_types::http::op`) are 1 OPEN_SESSION, 2 ADD_ROOT, 3 SET_TIMEOUTS,
  4 OPEN_REQUEST, 5 SEND, 6 RECEIVE, 7 HEADERS, 8 AVAILABLE, 9 READ,
  10 CANCEL, 11 CLOSE, 12 QUEUE, 13 DRAIN (D751), 14 SET_REDIRECTS
  (D835: a request's redirect policy before SEND, a `u32` from
  `nt_types::http::redirect`, 0 NEVER, 1 NOT_TO_HTTP, the default, 2
  ALWAYS; another value is `STATUS_INVALID_PARAMETER`, a session id
  `ERROR_WINHTTP_INCORRECT_HANDLE_TYPE`) and 15 WRITE (D962:
  `WinHttpWriteData`, input the next body bytes of a request whose SEND
  declared `SendHeader.total` past its body; the `Outcome`'s count is the
  bytes written; a request with none left to write answers
  `ERROR_WINHTTP_INCORRECT_HANDLE_STATE`, more bytes than are left
  `ERROR_INVALID_PARAMETER`). SEND's `total` below its body's length is
  `STATUS_INVALID_PARAMETER`; the request's `Content-Length` is `total`. Every output starts
  with an `Outcome` (16 bytes: the WinHTTP or Win32 error, 0 for success;
  the TLS failure flags; a count; the redirects followed); OPEN_SESSION and
  OPEN_REQUEST follow it with the `u64` id, HEADERS and a RECEIVE's
  completion with a `HeadersHeader` (24 bytes) and its UTF-8 blocks, READ
  with the bytes, DRAIN with a `Completion` (24 bytes: the request's tag,
  its id, the operation, 0 for an empty queue, and with an empty queue the
  milliseconds to wait before draining again, 0 for until the event is
  set) and the operation's data. The other records are `SessionHeader`
  (32), `Timeouts` (16), `RequestHeader` (40: `tag`, the guest's value
  given back with each completion, at offset 32; flag 0x10 ASYNC, and flag
  0x20 WININET, D1417: a SEND may come before the response was read to its
  end, and SET_TIMEOUTS is taken while an operation runs, for the next one) and
  `SendHeader` (8), each followed by its UTF-8 strings. QUEUE's input is
  the NT handle of an auto-reset event. `ReturnLength` gets the whole
  answer's length; a short output is `STATUS_BUFFER_TOO_SMALL` (DRAIN
  keeps the completion queued). An unknown id is `STATUS_INVALID_HANDLE`.
- **Futures, not waits (D751).** SEND, WRITE, RECEIVE, AVAILABLE and READ start
  the operation as a future on the process's executor, which the reactor
  polls on its own thread (`Executor::post`, run with the reactor's next
  commands), woken by its one-shot polls (`Executor::poll_once`) and
  timeouts (`Executor::sleep_once`, an `IORING_OP_TIMEOUT` on the poll
  table). For a synchronous request the call then waits off the NT-layer
  lock (`Blocking::Http`), parked on a sync-engine `ReadySource`, for that
  request's completion and answers it. For an asynchronous one it answers
  at once (error 0: accepted) and the completion goes to the process's
  queue, which sets the QUEUE event; DRAIN, also off the lock, takes the
  oldest. One operation at a time runs on a request: another is
  `ERROR_WINHTTP_INCORRECT_HANDLE_STATE` until the first one's answer was
  taken, by its waiting call or by DRAIN (D1352). After a body that broke
  off, READ and AVAILABLE answer the same error until the next SEND
  (D1352). CANCEL ends the operation in flight with
  `ERROR_WINHTTP_OPERATION_CANCELLED`; CLOSE drops the request's future,
  discards a queued completion and ends a synchronous call waiting on it
  with that error. Without a ring the waiting thread (the synchronous
  caller, or DRAIN's) runs the executor in turns, at most 10 ms apart.
- **Inline completion (D1025).** An asynchronous AVAILABLE or READ whose
  `OutputLength` holds at least an `Outcome` and a `Completion` (40 bytes)
  is polled once on the calling thread before the executor takes it. When
  it completes in that poll and its data fits the output, the call answers
  as DRAIN would: the operation's `Outcome` (its error, if it failed), a
  `Completion` with a non-zero operation, then the data (READ's bytes);
  nothing is queued. Otherwise the answer is the `Outcome` alone (error 0:
  accepted) and the completion is queued as above, a ready READ whose
  bytes do not fit included. A shorter output never completes inline:
  winhttp.dll passes one past its nesting bound (four inline completions
  per request) so that a ready operation goes to the callback thread.
  Pending, the future goes on with the executor, woken through the waker
  that first poll registered (`http_client::rt::Exec::spawn_polled`).
  winhttp.dll runs an inline completion's callbacks on the calling thread
  before the call returns, as its callback thread runs a drained one.

## M11 wininet.dll's HTTP client (D835)

- **wininet.dll** (`guest-dlls/wininet`, base `0x3FF8_2000_0000`) imports
  ntdll. Its HTTP client is a guest layer over `158 MinwineHttp`, the
  operations winhttp.dll uses: `InternetOpen` is OPEN_SESSION (and
  ADD_ROOT for the machine roots), `HttpOpenRequest` OPEN_REQUEST,
  SET_TIMEOUTS and SET_REDIRECTS, `HttpSendRequest` SEND and RECEIVE,
  `HttpQueryInfo` HEADERS, `InternetReadFile` READ, `InternetCloseHandle`
  CLOSE. Every call is synchronous. An `HINTERNET` is the address of one
  of wininet's own objects, checked against its table of live handles.
  One send or read at a time uses a request, and the host layer is the
  crate that winhttp.dll links too, `guest-dlls/http-host` (D1352).

## M9 private fonts and glyph data (D439)

M9 Task 46 appends four selectors to operation **101** (`GDI_TEXT`, D385):

- 6 ADD_FONT `[data*, size, flags]`: the bytes of a font file (TrueType,
  OpenType, or a collection) added to the process's font engine; `flags`
  FR_NOT_ENUM (0x20) keeps its faces out of selector 5. The value is the
  number of faces added (0: none could be read, or more than 256 MiB). The
  same bytes added again answer their faces again.
- 7 GLYPH_INDICES `[hdc, string*, count, out*, flags]`: GetGlyphIndicesW,
  `count` WORDs written; `flags` bit 0 GGI_MARK_NONEXISTING_GLYPHS.
- 8 GLYPH_OUTLINE `[hdc, char, format, metrics*, size, buffer*, m11, m12,
  m21, m22]`: GetGlyphOutlineW, the MAT2's FIXED values as 16.16 integers;
  GLYPHMETRICS (20 bytes) written unless `metrics` is NULL. The value is 1
  for GGO_METRICS, the size needed for a NULL buffer or a zero size, else
  the bytes written; GDI_ERROR (0xFFFFFFFF) with no error code for an
  unknown format, a glyph index past the face, a face without outlines, a
  small buffer, or a buffer for a glyph with no bits.
- 9 OUTLINE_METRICS `[hdc, size, out*]`: GetOutlineTextMetricsW's 232-byte
  OUTLINETEXTMETRICW followed by the family, style, face and full names
  (NUL-terminated UTF-16, their offsets in the four name members); the
  size needed when `out` is NULL, else the bytes copied (at most `size`);
  0 for a face without outlines.

gdi32 exports AddFontResourceExW, GetGlyphIndicesW, GetGlyphOutlineW and
GetOutlineTextMetricsW. AddFontResourceExW reads the file itself through
ntdll (RtlDosPathNameToNtPathName_U, NtOpenFile, NtQueryInformationFile,
NtReadFile, NtClose, RtlFreeUnicodeString, which gdi32 now imports), so
the NT file layer resolves the guest path; GetGlyphOutlineW reads the
MAT2 in the caller (a NULL MAT2 is GDI_ERROR). GetGlyphOutlineA converts
the character and makes the same call. The host's `crates/text`
gains `glyph` (skrifa outlines, zeno bitmaps).

## M9 window hooks (D442)

M9 Task 46 appends operation **110** (`nt_types::window::HOOK`,
`[selector, ...]`, selectors in `nt_types::window::hook`). A chain record
is eight slots: the hook procedure, its HHOOK (`0x7A000000 | n`), the
installing thread, its install sequence, 1 for a global hook, its type, 1
when the host pushed a call frame for the calling thread (call the
procedure here) or 0 for another thread's low-level hook (forward it), and
the text flags (D1085): `TEXT_ANSI` (1) for a hook SetWindowsHookExA
installed, `TEXT_FROM_ANSI` (2) in a NEXT record when the hook whose
procedure made the call is one.

- 0 INSTALL `[id, proc, hmod, thread, ansi]`: SetWindowsHookExW (`ansi` 0)
  or SetWindowsHookExA (1, D1085); the HHOOK, or 0
  with ERROR_INVALID_HOOK_FILTER (1426), ERROR_INVALID_FILTER_PROC (1427),
  ERROR_ACCESS_DENIED (5, journaling), ERROR_GLOBAL_ONLY_HOOK (1429),
  ERROR_HOOK_NEEDS_HMOD (1428) or ERROR_INVALID_PARAMETER (87, no such
  thread), checked in that order.
- 1 REMOVE `[hhook]`: 1 with the hook's type in the high half, or 0 with
  ERROR_INVALID_HOOK_HANDLE (1404).
- 2 BEGIN `[id, record*]`: the first hook of type `id` for the calling
  thread (its thread hooks, then the global ones, newest first); 1 with the
  record, 0 for none. 5 BEGIN_AT `[id, sequence, global, record*]`: the
  hook with that sequence or the first after it (a forwarded call).
- 3 NEXT `[record*]`: CallNextHookEx, from the innermost call frame; 4 END
  `[]` ends that frame.
- 6 LL_EVENT `[event, out*]`: a held low-level event's KBDLLHOOKSTRUCT (24
  bytes) or MSLLHOOKSTRUCT (32) into `out`; the value is the type in the
  high half and the message in the low half, 0 when the event is gone.
- 7 SKIP `[MSG*]`: remove that input message from the calling thread's
  input list (a WH_KEYBOARD or WH_MOUSE hook blocked a message PeekMessage
  left).
- 8 FORWARD `[thread, block*, record*]`: a sync send of private message
  `HOOK_FORWARD` (0x7FFF000C, window 0) whose wParam is the six-slot block
  (type, sequence, global, code, wParam, lParam) in the sender's memory;
  the record is a pending send for SEND_WAIT, deadline 1000 ms (an unknown
  thread is ERROR_INVALID_THREAD_ID, 1444).

The retrieval steps change as follows (operations 8 and 9):

- A **hardware input message** (a key or mouse message from the input list)
  comes with record flag `FLAG_INPUT` (8) and its extra information in the
  record's extra slot. user32 calls WH_KEYBOARD or WH_MOUSE first.
- **GetMessage's seventh slot**, when 1, asks for record kind `IDLE` (11)
  before the thread would wait. user32 calls WH_FOREGROUNDIDLE and asks
  again with 0.
- **Sent work addressed to a thread** (record HWND 0) is a hook call: the
  host's `HOOK_LL` (0x7FFF000B, wParam the held event) for a low-level hook
  watching held input, or `HOOK_FORWARD`. user32 runs the chain from there
  and answers with RECEIVED. While a low-level hook of a type is installed,
  platform key or pointer events wait for its answer, and every event
  behind them waits too. A hook that has not answered after 1000 ms is
  removed.

user32 exports SetWindowsHookExW, SetWindowsHookExA, UnhookWindowsHookEx,
CallNextHookEx and NotifyWinEvent (WinEvent hooks: D1316); it calls the hook procedures under the
kernel-callback guard (D329), and converts the text they see (D1085).

## M9 layered windows, window regions and GetDCEx (D443)

M9 Task 46 widens operation **35** (GET_DC) to `[hwnd, flags, hrgnClip,
use_style]`: GetDCEx passes its DCX_* flags and region with `use_style`
0; GetDC passes `[hwnd, 0, 0, 1]` and GetWindowDC `[hwnd, DCX_WINDOW, 0,
1]`, whose clipping follows WS_CLIPCHILDREN, WS_CLIPSIBLINGS and the
class's CS_PARENTDC. Under DCX_INTERSECTRGN or DCX_EXCLUDERGN the host
owns hrgnClip (screen coordinates) once the call succeeds and deletes it
at ReleaseDC. Operation 39 (invalidate) answers ERROR_INVALID_HANDLE for
an HRGN that is no region. Operation 95 (RELATION) CHILD_FROM_POINT takes
`nt_types::window::CWP_HITTEST` (bit 32) above the CWP_* flags: user32's
mouse hit test, which window regions and layered transparency take part
in.

It appends operation **111** (`nt_types::window::SHAPE`, `[selector,
hwnd, ...]`, selectors in `nt_types::window::shape`):

- 0 LAYERED_SET `[hwnd, crKey, bAlpha, dwFlags]`: SetLayeredWindowAttributes;
  1, or 0 with ERROR_INVALID_PARAMETER (87) for unknown flags or a window
  without WS_EX_LAYERED.
- 1 LAYERED_GET `[hwnd, out*]`: the key, alpha and flags as three u32; 0
  with ERROR_INVALID_PARAMETER before SetLayeredWindowAttributes.
- 2 RGN_SET `[hwnd, hrgn, redraw]`: SetWindowRgn's host part; the region
  (window coordinates) becomes the host's, the handle deleted when another
  replaces it or the window goes; with `redraw` a visible window and what
  it uncovers of its parent are invalidated. An hrgn that is no region is
  ERROR_INVALID_HANDLE (6). user32 then sends the position messages with
  SetWindowPos(SWP_NOSIZE | SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE |
  SWP_FRAMECHANGED, and SWP_NOREDRAW without `redraw`).
- 3 RGN_GET `[hwnd, hrgn]`: GetWindowRgn; the region type, ERROR (0)
  without a window region. 4 RGN_BOX `[hwnd, RECT*]`: GetWindowRgnBox.
- 5 HIT `[hwnd, x, y]`: 1 when the window takes the mouse at screen point
  (x, y): inside its window region, not a layered window the mouse passes
  through (WS_EX_TRANSPARENT, no attributes yet, alpha 0), not a
  colour-keyed pixel.
- 6 MSG_FILTER `[hwnd, message, action, CHANGEFILTERSTRUCT* or 0]`:
  ChangeWindowMessageFilterEx; ExtStatus written at offset 4; a cbSize
  other than 8 or an action above 2 is ERROR_INVALID_PARAMETER.

The platform's `video::Command::Create` gains `transparent`
(SDL_WINDOW_TRANSPARENT, for a window created with WS_EX_LAYERED) and a
new `Opacity { id, alpha }` command (SDL_SetWindowOpacity, which needs
the compositor's wp_alpha_modifier_v1). A frame's `shape` (colour key,
window region in frame coordinates, a buffer alpha) makes the owner
present it as premultiplied ARGB. A WS_EX_LAYERED window's native show
waits for its first SetLayeredWindowAttributes.

user32 exports GetDCEx, InvalidateRgn, ValidateRgn, SetWindowRgn,
GetWindowRgn, GetWindowRgnBox, SetLayeredWindowAttributes,
GetLayeredWindowAttributes and ChangeWindowMessageFilterEx.

## M9 image sections (D445)

M9 Task 46 appends syscall **149 `NtQuerySection(SectionHandle,
SectionInformationClass, SectionInformation, SectionInformationLength,
ReturnLength)`** (Broker, 5 arguments; `NtRequest::QuerySection`, the
length a `SIZE_T`, `ReturnLength` an optional `PSIZE_T`, 8-aligned). A
pseudo or non-section handle is `STATUS_OBJECT_TYPE_MISMATCH`, a handle
without `SECTION_QUERY` `STATUS_ACCESS_DENIED`. Classes
(`nt_types::section::class`): 0 `SECTION_BASIC_INFORMATION` (24 bytes:
`BaseAddress` 0, `AllocationAttributes` — `SEC_FILE | SEC_IMAGE` or
`SEC_FILE | SEC_IMAGE_NO_EXECUTE` for an image, `SEC_FILE | SEC_COMMIT`
for a data file, `SEC_COMMIT` for a pagefile section — and
`MaximumSize`); 1 `SECTION_IMAGE_INFORMATION` (64 bytes, layout in
`nt_types::section::image_information`) and 3
`SectionOriginalBaseInformation` (the image base, 8 bytes), both
`STATUS_SECTION_NOT_IMAGE` (0xC0000049) for a section that is not an
image; 2 and 4 `STATUS_NOT_IMPLEMENTED`; others
`STATUS_INVALID_INFO_CLASS`. A buffer shorter than the class is
`STATUS_INFO_LENGTH_MISMATCH`. ntdll exports it and `ZwQuerySection`.

`NtCreateSection` accepts `SEC_IMAGE` and `SEC_IMAGE_NO_EXECUTE` alone
(any other attribute with them is `STATUS_INVALID_PARAMETER_6`; no file is
`STATUS_INVALID_FILE_FOR_SECTION`; `SEC_IMAGE_NO_EXECUTE` with a
protection other than `PAGE_READONLY` is `STATUS_INVALID_PAGE_PROTECTION`).
The file must be an image: empty `STATUS_MAPPED_FILE_SIZE_ZERO`, no `MZ`
or no `PE\0\0` at `e_lfanew` `STATUS_INVALID_IMAGE_NOT_MZ` (D281's
rule), headers the memory manager refuses `STATUS_INVALID_IMAGE_FORMAT`.
`MaximumSize` is not used: the section is `SizeOfImage` rounded up to a
page.

`NtMapViewOfSection` of an image section maps the whole image from
offset 0 (a nonzero offset is `STATUS_INVALID_PARAMETER`, `ViewSize` in is
not used and out is the image's size); `Win32Protect` must be a valid
protection the handle's access allows and otherwise has no effect
(`PAGE_READONLY` only for `SEC_IMAGE_NO_EXECUTE`, else
`STATUS_SECTION_PROTECTION`). Success statuses: `STATUS_SUCCESS` at the
image base, `STATUS_IMAGE_NOT_AT_BASE` (0x40000003) elsewhere, or
`STATUS_IMAGE_AT_DIFFERENT_BASE` (0x40000036) elsewhere when the view was
asked with `MEM_DIFFERENT_IMAGE_BASE_OK` (D981),
`STATUS_IMAGE_MACHINE_TYPE_MISMATCH` (0x4000000E) for an image of a
machine other than x86-64, which takes precedence. An image with
`IMAGE_FILE_RELOCS_STRIPPED` whose base is taken is
`STATUS_CONFLICTING_ADDRESSES`. kernelbase's `MapViewOfFileEx` counts any
`NT_SUCCESS` status a success. The region is `MEM_IMAGE` and
`NtUnmapViewOfSection` unmaps it; a module the loader mapped stays
`STATUS_NOT_SUPPORTED`.

The section's host object is a memfd holding the laid-out image
(`sys::mm::Backing::write_at`), mapped `MAP_PRIVATE`; `Backing` gains a
keep-alive payload (`with_keepalive`), which carries the image's share
catalog record. The catalog's record flags gain `R_IMAGE` (bit 10) for
an image section or view of the file in the member's process; the
catalog layout and version are unchanged.

`LdrLoadDll`'s search flags gain `LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR`
(0x100): with it a name without a path is `STATUS_INVALID_PARAMETER`.

`dbghelp.dll` is a guest DLL at `0x3FF8_1500_0000` that imports nothing
of its own; its three exports are forwarders to ntdll
(`ImageNtHeader`, `ImageRvaToVa`, `ImageDirectoryEntryToData`).


## M9 gamepads and XInput (D453 to D455)

M9 Task 29 appends window-bridge operation **112 `GAMEPAD`**
(`nt_types::window::GAMEPAD`, `LAST` is now 112), `[selector, ...]`.
It is `xinput1_4.dll`'s, handled before the bridge gives the calling
thread a message queue, like `POWER` (D436). No syscall number is added.
The first call of the process starts the platform's gamepad part; without
one (no platform service, no SDL joystick support) the runtime logs
`restriction gamepads-unavailable` once and every slot reads
disconnected.

The value is the DWORD the XInput function returns, plus
`gamepad::LAST_ERROR_ZERO` (bit 32) when the caller must set the last error
to 0: a 1167 or 4306 answer that queried a slot (D453; never while
XInputEnable(FALSE) holds, except for the audio query, which is not
gated). Otherwise the last error is left alone. The bridge's Win32 error is
0, except ERROR_NOACCESS (998), value 0, when a guest buffer the answer
needed could not be read or written (the guest raises or reports it), and
ERROR_INVALID_PARAMETER (87) for an unknown selector. `index` is a DWORD.

| selector | arguments | answer |
|---:|---|---|
| 0 `STATE` | index, out* | XInputGetState: 16-byte XINPUT_STATE (packet number, XINPUT_GAMEPAD), no Guide bit |
| 1 `STATE_EX` | index, out* | ordinal 100: the same 16 bytes with Guide (0x0400) |
| 2 `SET_STATE` | index, vibration* | XInputSetState: the 4-byte XINPUT_VIBRATION, read only for a connected slot |
| 3 `CAPS` | index, flags, out* | XInputGetCapabilities: 20-byte XINPUT_CAPABILITIES |
| 4 `CAPS_EX` | index, flags, out* | ordinal 108 once its first argument was checked: 32-byte XINPUT_CAPABILITIES_EX (vendor, product, version, two zero fields) |
| 5 `BATTERY` | index, device type, out* | XInputGetBatteryInformation: 2-byte XINPUT_BATTERY_INFORMATION; written (`0000`) for an empty slot too |
| 6 `KEYSTROKE` | index, out* | XInputGetKeystroke: 8-byte XINPUT_KEYSTROKE; index 255 is any slot |
| 7 `AUDIO` | index, render*, render count*, capture*, capture count* | XInputGetAudioDeviceIds (u32 counts in WCHARs): a connected pad has no headset (counts 0, an empty string in a buffer of a unit or more) |
| 8 `ENABLE` | enable | XInputEnable; value 0 |

The guest checks D453's arguments first, in Windows' order; the operation
refuses them again itself with 160 and the last error kept: an index other
than 0 to 3 (or 255 for `KEYSTROKE`), flags other than 0 or 1 (`CAPS`,
`CAPS_EX`), a null output or vibration pointer, and for `AUDIO` a buffer
without its count or no count at all. Ordinal 108's first argument (1, else
ERROR_INVALID_DATA) is the guest's alone. A non-null pointer of an empty
slot is never touched. The model is `nt_layer::gamepad`: slots (lowest free;
a fifth pad waits; an SDL instance id is never a slot), D453's conversion,
packet numbers (1 for a new connection, moved only by a data change, the
Guide bit included; kept while disabled), VK_PAD_* keystrokes (dead zones
7849 and 8689, trigger threshold 30, KEYDOWN, KEYUP, KEYDOWN|REPEAT after
400 ms then every 100 ms at reads, 32 events a slot), and the vibration.

**Platform commands** (`platform::gamepad::Command`, inside
`service::Command::Gamepad`, run on the original main thread, no video
needed):

- `Start { script }`: `sys::sdl::Owner::start_gamepads` sets
  `SDL_HINT_JOYSTICK_ALLOW_BACKGROUND_EVENTS`, adds the 753 pinned
  SDL_GameControllerDB Linux mappings (`crates/sys/data/gamecontrollerdb-linux.txt`,
  D455) with `SDL_AddGamepadMapping` before `SDL_InitSubSystem(SDL_INIT_GAMEPAD)`,
  and answers after a first pump. Mappings SDL refuses are reported as a
  pad error record.
- `Rumble { instance, low, high }`: `SDL_RumbleGamepad` for 0xFFFF ms (SDL's
  longest, `SDL_MAX_RUMBLE_DURATION_MS`), 0 ms for zero. The runtime posts
  it without waiting (`Client::post`) when a pad's vibration changes, at
  XInputEnable, and again every 30 s while it runs; at the process's end
  it sends zero to every running pad before the platform stops, and SDL's
  owner stops every pad's motors before closing it.
- `TestStep`: the test script's next step, then a pump.

Once the part is on, the main loop pumps every 4 ms while a pad is open and
every 8 ms otherwise, with or without video. Each pump turns SDL's
`GAMEPAD_ADDED`, `REMOVED`, `REMAPPED`, `AXIS_MOTION`, `BUTTON_DOWN`/`UP`
and `JOYSTICK_BATTERY_UPDATED` into owned records (`PadEvent`: `Added`
with instance id, name, vendor, product, version, wireless, rumble
capability, power and state; `Removed`; `State`, at most one per pad per
pump, the 15 positional buttons as bits 0 to 14 in SDL's order and the six
axes; `Power`; `Error`), which the runtime's pad waker applies to the model
after every pump.

M9 Task 30 (D463) adds joysticks. The part also opens every joystick SDL
reports that is not a gamepad (`SDL_EVENT_JOYSTICK_ADDED` with
`SDL_IsGamepad` false) and turns `JOYSTICK_ADDED`, `REMOVED`,
`AXIS_MOTION`, `HAT_MOTION` and `BUTTON_DOWN`/`UP` of those into their own
records: `JoystickAdded` (`JoystickInfo`: instance id, name, vendor,
product, version, SDL's counts of axes, buttons and hats; and the state),
`JoystickRemoved`, and `JoystickState`, at most one per joystick per pump
(`JoystickState`: every axis, the first 128 buttons as the bits of a
`u128`, every hat as SDL's `SDL_HAT_*` bits). A joystick that a new mapping
makes a gamepad is removed as a joystick before it is added as a pad.
XInput ignores the joystick records; the pad waker feeds them, and the pad
records of the pads that have an XInput slot, to DirectInput's devices
(below). A pad or joystick open keeps the 4 ms pump.

**Test script** (tests only): `MINWINE_TEST_GAMEPADS` names a text file read
when the gamepad part starts. One action per line, `#` comment lines and
blank lines skipped:

```text
attach <label> <vendor hex> <product hex> wired|wireless rumble|norumble <name...>
button <label> <button> down|up
axis <label> <axis> <value>
detach <label>
rumble <label> <low> <high>
joystick <label> <vendor hex> <product hex> <axes> <buttons> <hats> <name...>
hat <label> <hat> <position>
sync
follow
```

`attach` makes an SDL virtual joystick of type gamepad (15 buttons, 6 axes,
SDL's gamepad order) with a rumble callback that only records the last
values, or none; the wireless flag is the script's (SDL's virtual driver
has no connection state). Buttons are SDL's names (`south`, `east`,
`west`, `north`, `back`, `guide`, `start`, `leftstick`, `rightstick`,
`leftshoulder`, `rightshoulder`, `dpup`, `dpdown`, `dpleft`, `dpright`) or
0 to 14; axes `leftx`, `lefty`, `rightx`, `righty`, `lefttrigger`,
`righttrigger` or 0 to 5, with the raw value `SDL_SetJoystickVirtualAxis`
takes (a trigger rests at -32768; SDL's stick Y is positive down).
`rumble` checks the callback's last values. `joystick` (M9 Task 30, D463)
makes an SDL virtual joystick that is not a gamepad (SDL's flight-stick
type, which has no mapping) with the given counts (decimal, 0 to 65535);
`button`, `axis`, `hat` and `detach` work on it, and `button` and `axis`
also take any number 0 to 255 (SDL refuses one the device lacks, which is
a failed line). `hat` sets a virtual hat to `centered`, `up`, `right`,
`down`, `left`, `rightup`, `rightdown`, `leftup`, `leftdown` or SDL's
`SDL_HAT_*` bits as a number 0 to 15. `sync` ends a step: the lines
before the first `sync` are applied at start, and each `XInputEnable(TRUE)`
applies the next step and a pump before it returns. A failed line is logged
as `gamepad-test FAIL <line> (<reason>)`. While a script runs, the gamepad
part opens only the pads and joysticks the script attached: a real pad on
the host gets no slot and a real joystick is not opened
(`Owner::gamepads_virtual_only`). DirectInput's calls do not advance the
steps; only `XInputEnable(TRUE)` does. `follow` (D817) ends the steps:
the file is opened again at start and, at every pump, each complete line
after the `follow` line (those in the file at start, then those appended
later) is applied as it arrives, `sync` ignored; a failed line is logged
the same way. It drives a program that never calls XInputEnable, a game,
from a harness appending to the file.

**`xinput1_4.dll`** (M9 Task 29, D452 to D456) is a guest DLL at
`0x3FF8_1600_0000` that imports nothing; it reaches the runtime only
through operation 112 (`MinwineWindow` through the gate). Its exports are
`XInputGetState` 2, `XInputSetState` 3, `XInputGetCapabilities` 4,
`XInputEnable` 5, `XInputGetBatteryInformation` 7, `XInputGetKeystroke` 8,
`XInputGetAudioDeviceIds` 10, and, without a name as on Windows, 100
(`XInputGetStateEx`) and 108 (`XInputGetCapabilitiesEx`); there is no
`DllMain` export (D11). An `exports.def` line `Name @N NONAME` is an export
by ordinal only: guest-build gives it `-export:Name,@N,NONAME`,
`check-guest-binaries` checks that the binary has it at `N` with no name
and no other nameless entry, and `api-status` takes its status line
without a reference name. Each function checks D453's arguments first
(the index, ordinal 108's first argument, the flags, a null pointer) and
answers them without the operation. The operation writes STATE,
STATE_EX, CAPS, CAPS_EX, BATTERY and KEYSTROKE answers into the DLL's
own stack buffers, which the DLL copies to the caller's pointer when the
answer writes it (a success; for BATTERY a 1167 too), so a bad pointer
faults in the caller's thread and an empty slot's pointer is never
touched. SET_STATE and AUDIO get the caller's pointers, read only for a
connected slot; when the operation answers ERROR_NOACCESS, the DLL makes
the same reads and writes itself, which raise the access violation. The
DLL sets the last error to 0 when the answer carries `LAST_ERROR_ZERO`.

**The older XInput DLLs** (D770, D852) are guest DLLs over xinput1_4 that
import only it: `xinput9_1_0.dll` (`0x3FF8_2E00_0000`) and the DirectX
June 2010 redistributable's `xinput1_3.dll` (`0x3FF8_3C00_0000`),
`xinput1_2.dll` (`0x3FF8_3D00_0000`) and `xinput1_1.dll`
(`0x3FF8_3E00_0000`), each at the names and ordinals of the real DLL's
export table (`docs/m11-evidence/xinput-redist` for the three
redistributable ones): xinput1_3 `XInputGetState` 2, `XInputSetState` 3,
`XInputGetCapabilities` 4, `XInputEnable` 5,
`XInputGetDSoundAudioDeviceGuids` 6, `XInputGetBatteryInformation` 7,
`XInputGetKeystroke` 8 and, without a name, 100 (`XInputGetStateEx`);
xinput1_2 and xinput1_1 `XInputEnable` 2, `XInputGetCapabilities` 3,
`XInputGetDSoundAudioDeviceGuids` 4, `XInputGetState` 5, `XInputSetState`
6. Each export is an entry that jumps through the import of xinput1_4's
function of the same name (ordinal 100 by ordinal), except
`XInputGetDSoundAudioDeviceGuids`, shared by the four
(`guest-dlls/xinput-legacy`): `GUID_NULL` twice for a connected pad,
xinput1_4's answer for an empty slot. An `exports.def` alias given an
ordinal and `NONAME` (`Name = label @N NONAME`) gets
`-export:Name=label,@N,NONAME`. None has a `DllMain` export (D11).

## M9 DirectInput (D460 to D463)

M9 Task 30 appends window-bridge operation **113 `DINPUT`**
(`nt_types::window::DINPUT`, `LAST` is now 113), `[selector, ...]`. It
is `dinput8.dll`'s and `dinput.dll`'s (D460), handled before the bridge
gives the calling thread a message queue, like `GAMEPAD`. No syscall
number is added. The devices live in `nt_layer::dinput`, beside raw input
in the runtime's `Desktop` (D463).

**The DLLs.** `dinput8.dll` (`0x3FF8_1700_0000`: `DirectInput8Create` 1,
`DllCanUnloadNow` 2, `DllGetClassObject` 3) and `dinput.dll`
(`0x3FF8_1800_0000`: `DirectInputCreateA` 1, `DirectInputCreateEx` 2,
`DirectInputCreateW` 3, `DllCanUnloadNow` 4, `DllGetClassObject` 5) are
guest DLLs built from one guest library crate, `guest-dlls/dinput-core`,
of which each links its own copy. They import only ntdll
(`RtlAllocateHeap`, `RtlFreeHeap`, `RtlPcToFileHeader`) and kernelbase
(`GetProcessHeap`, `MultiByteToWideChar`). They have no `DllMain` export
(D11), and neither the registration exports nor `GetdfDIJoystick` (D459).
A module handle is valid when `RtlPcToFileHeader(hinst)` gives `hinst`
back. The registry's seed level 4 adds the four DirectInput classes below
`HKLM\SOFTWARE\Classes\CLSID` (D460), level 21 those of the 32-bit view (D1151).

**Answers.** The value's low 32 bits are the HRESULT the method returns;
`ENUM`, `OBJECTS` and `DATA` put a count in the high 32 bits, `CREATE`
the device id. The bridge's Win32 error is 0, except
ERROR_INVALID_HANDLE (6) for a device id that is not, or no longer, a
device's (value 0), ERROR_INVALID_PARAMETER (87) for an unknown selector,
and ERROR_NOACCESS (998) for guest memory the runtime could not read or
write (value 0; nothing changed). A device id is a nonzero u32: the slot
plus one in bits 0 to 15, the slot's generation (1 to 0x7FFF) in bits 16
to 30; a released device's id is stale. At most 4096 devices are alive
(CREATE answers E_OUTOFMEMORY beyond).

**Pointers** (D457's design). Every structure is Windows' x64 layout.
Inputs (GUIDs, DIDATAFORMAT with its object array and their GUIDs,
DIPROPHEADER and the property's value) are read where the arguments
point: the DLL passes the caller's pointer after touching it, or a copy
in its own memory. Outputs are written into the DLL's own buffer, which
the DLL copies to the caller's only when the HRESULT says the method
wrote (S_OK, and S_FALSE where it carries data: DI_BUFFEROVERFLOW,
USERNAME's empty string). So a bad caller pointer faults in the caller's
thread and a refused call never touches the caller's memory. A NULL caller
pointer is passed as 0 and answered as Windows answers it (E_POINTER or
E_INVALIDARG, per method). `wide` is 1 for a W interface pointer, 0 for
an A one (ANSI names are the ASCII names, other characters `?`).

| selector | arguments | answer and output |
|---:|---|---|
| 0 `ENUM` | type, flags, legacy, wide, out*, first, capacity | EnumDevices' list: the devices from index `first`, at most `capacity`, each a full DIDEVICEINSTANCEW (1100 bytes) or A (580) with dwSize full; high half: how many are listed. `legacy` 1: DirectInput 7's types (DIDEVTYPE_*, with DIDEVTYPE_HID) for the filter and dwDevType. The mouse, the keyboard, then the connected game controllers |
| 1 `STATUS` | guid* | GetDeviceStatus: S_OK, DI_NOTATTACHED (1) for an Em/Em2 alias or a game controller the process saw that is gone, DIERR_DEVICENOTREG, E_POINTER for 0 |
| 2 `FIND` | class guid*, name* (UTF-16), out* | FindDevice: `out` receives the 16-byte instance GUID on S_OK; no path names the keyboard or the mouse (DIERR_DEVICENOTREG); with GUID_DEVCLASS_HIDCLASS or GUID_DEVINTERFACE_HID, a connected game controller's DIPROP_GUIDANDPATH path (any case) names it |
| 3 `CREATE` | guid*, legacy, id | CreateDevice (`id` 0): a new device, its id in the high half. With an `id`: the device's Initialize: another GUID makes it that device with nothing set; the same GUID changes nothing |
| 4 `CLOSE` | id | the device's last Release: unacquired and freed, its event released |
| 5 `INFO` | id, wide, size, out* | GetDeviceInfo with the caller's dwSize (W 1100 or 1080, A 580 or 560): `size` bytes, dwSize as given |
| 6 `CAPS` | id, size, out* | GetCapabilities with dwSize 24 or 44: `size` bytes |
| 7 `OBJECTS` | id, filter, wide, out*, first, capacity | EnumObjects' list as `ENUM`'s: full DIDEVICEOBJECTINSTANCEW (576 bytes) or A (316), native offsets |
| 8 `OBJECT_INFO` | id, obj, how, wide, size, out* | GetObjectInfo with the caller's dwSize (W 576 or 552, A 316 or 292): `size` bytes |
| 9 `SET_FORMAT` | id, DIDATAFORMAT* | SetDataFormat |
| 10 `SET_COOP` | id, hwnd, flags | SetCooperativeLevel; the runtime classifies the window (NULL; a live top-level window of the process or the desktop window; anything else) |
| 11 `GET_PROP` | id, property, header*, out* | GetProperty: `property` is the REFGUID's value (a MAKEDIPROP number up to 0xFFFF, else a GUID's address, which no property matches). `out` receives the header's dwSize bytes: the header as given, then the value |
| 12 `SET_PROP` | id, property, header* | SetProperty: the value follows the header |
| 13 `ACQUIRE` | id | Acquire; DIERR_UNPLUGGED (0x80040209) for a game controller that is gone |
| 14 `UNACQUIRE` | id | Unacquire |
| 15 `POLL` | id | Poll |
| 16 `STATE` | id, size, out* | GetDeviceState: exactly the format's size, `size` bytes |
| 17 `DATA` | id, record size, out*, count, flags | GetDeviceData with the caller's `*pdwInOut` as `count`, `out` 0 for a NULL buffer: the records (24 bytes, or 16 for a legacy device), oldest first; high half: the count to store back. `out` must hold min(count, 65536) records (a device keeps at most 65536). 32-bit dinput takes the 24-byte form too (D1151) |
| 18 `NOTIFY` | id, event handle | SetEventNotification: the runtime resolves the handle (EVENT_MODIFY_STATE) to the event object, which the device keeps |
| 19 `SEND` | id | SendDeviceData's answer: DIERR_NOTACQUIRED, DIERR_INPUTLOST, or E_NOTIMPL when acquired (the DLL then sets the count to 0) |

**What the DLL keeps.** The COM objects, their reference counts and A/W
pointers, class factories, version and hinst checks, and the uninitialized
state of an object a factory made (D460) are the DLL's: an uninitialized
device has no id. `ENUM` and `OBJECTS` fetch the list page by page into
the DLL's buffer; the DLL then calls the program's callback for each entry
in the guest, with no host lock held, and stops at DIENUM_STOP. The NULL
callback checks, the action-mapping methods, the force-feedback methods
and Escape (D461's answers that need no state) are the DLL's too.

**The input path** (D463). The runtime feeds the devices at
`runtime::rawinput::deliver`, before raw input, from the events that make
the window messages: a key's DIK code is its set-1 scan code with 0x80 for
an `E0` key (Pause 0xC5), a key without a scan code makes nothing, an
auto-repeat makes nothing and takes no number; buttons; the wheel in
WHEEL_DELTA units; motion as SDL relative mode's deltas for an exclusive
mouse under the pointer lock, else as the difference between pointer
positions in physical pixels (`restriction directinput-mouse-motion
accelerated`, once). Time stamps are the message time. Every event takes
the next number of the process's one sequence counter; X and Y of one
event share it. A foreground device records while its window is the
foreground window; a background keyboard or mouse while the process has
the keyboard focus or the pointer (`restriction directinput-background
absent`, once). A foreground device whose window stops being the
foreground window or is destroyed is lost (DIERR_INPUTLOST until the next
Acquire). While a foreground exclusive keyboard is acquired the process
gets no legacy key messages; while a foreground exclusive mouse is
acquired its window is in SDL relative mode, the cursor is at the centre
of the window's rectangle, the process gets no legacy mouse messages, and
the cursor goes back where it was when that ends. The process's end
unacquires every device.

**Game controllers** (D462, D463; every value unobserved on Windows). The
platform's gamepad part starts, once and as at XInput's first call, at
the first `DINPUT` call that may involve a game controller: `ENUM` for
type 0 or DI8DEVCLASS_GAMECTRL (4) or the types 0x14 to 0x18 (legacy: 0 or
DIDEVTYPE_JOYSTICK, with or without DIDEVTYPE_HID), `CREATE` and `STATUS`
for a GUID that is not the keyboard's, the mouse's or an alias's, and
`FIND`; the records of its first pump are in the devices before the call
answers. After every pump the pad waker (on the original main thread)
applies the pad records to XInput's model and then, with the pads' lock
still held, takes the windows lock and feeds `nt_layer::dinput`; no code
holds the windows lock across a round trip to the main thread. DirectInput
lists, after the mouse and the keyboard, every pad that has an XInput slot
(in slot order; a fifth pad waiting for a slot is not listed) and every
joystick that is not a gamepad (in connection order):
- dwDevType 0x10215 for a pad (0x10804 legacy), 0x10214 for a joystick
  (0x10204 legacy); usage page and usage 1/5 and 1/4; guidFFDriver
  GUID_NULL; the instance and product names SDL's name;
- guidProduct `{vendor | product << 16, 0, 0, 00 00 'P' 'I' 'D' 'V' 'I'
  'D'}`; guidInstance the same Data1, Data2 the lowest ordinal no connected
  device with the same ids has, Data3 0, Data4 `00 00 'M' 'I' 'N' 'W' 'N'
  'E'`; a device that goes and comes back gets its GUID back, and its old
  device objects take it again;
- DIPROP_GUIDANDPATH: GUID_DEVCLASS_HIDCLASS and
  `\\?\hid#vid_<vvvv>&pid_<pppp>&ig_<nn>#minwine&<ordinal>&0000#{4d1e55b2-f16f-11cf-88cb-001111000030}`
  (`&ig_<nn>`, the XInput slot in hex, for a pad only; ids and ordinal in
  lowercase hex); DIPROP_VIDPID `vendor | product << 16`;
  DIPROP_PRODUCTNAME and DIPROP_INSTANCENAME SDL's name;
  DIPROP_JOYSTICKID the index among the listed game controllers (the last
  one for a device that went); DIPROP_TYPENAME DIERR_UNSUPPORTED;
- objects at `c_dfDIJoystick2`'s native offsets: axes X, Y, Z, Rx, Ry, Rz,
  Slider, Slider at 0 to 28 (DIDFT_ABSAXIS, DIDOI_ASPECTPOSITION, HID
  usages 0x30 to 0x36), POVs at 32 to 44 (DIDFT_POV, `Hat Switch`, usage
  0x39), buttons from 48 (DIDFT_PSHBUTTON, `Button <n>`, page 9 usage
  n + 1), instances per kind from 0; DIPH_BYUSAGE takes
  `DIMAKEUSAGEDWORD(page, usage)`. A pad has X and Y (left stick, Y down as
  SDL reports it), Z (left trigger minus right trigger), Rx and Ry (right
  stick), the D-pad as POV 0, and buttons A, B, X, Y, LB, RB, Back, Start,
  LS, RS (no Guide). A joystick has SDL's first 8 axes, 4 hats and 128
  buttons; one with more logs `restriction directinput-joystick-objects
  truncated` once, at the next `DINPUT` call;
- values: an axis maps SDL's -32768 to 32767 linearly onto its
  DIPROP_RANGE (default 0 to 65535) after DIPROP_DEADZONE (inside it, the
  centre) and DIPROP_SATURATION (beyond it, the end); RANGE, DEADZONE and
  SATURATION are read per axis and set per axis or on the device (every
  axis); a RANGE minimum not below its maximum is E_INVALIDARG;
  LOGICALRANGE and PHYSICALRANGE read -32768 to 32767, GRANULARITY 1;
  AXISMODE reads absolute and setting relative is DI_PROPNOEFFECT; a POV
  reads hundredths of a degree clockwise from up, 0xFFFFFFFF centred; a
  button 0x80 or 0;
- GetCapabilities: DIDC_ATTACHED only (0 once the device is gone), the
  counts above; SetCooperativeLevel takes BACKGROUND with EXCLUSIVE; Poll
  answers DI_NOEFFECT while acquired; a background device records
  whatever the focus, a foreground one while its window is the foreground
  window;
- each pump that changes a controller's state takes one number of the
  process's sequence counter, shared by every record it makes on each
  device (one per changed object, in object order), time-stamped with the
  pump's tick count; the notification event is set once per device the
  pump changed. XInputEnable does not gate it;
- hotplug: a controller that goes makes its acquired devices lost
  (DIERR_INPUTLOST), empties their buffers, leaves EnumDevices, answers
  DI_NOTATTACHED to GetDeviceStatus, and makes Acquire DIERR_UNPLUGGED and
  CreateDevice DIERR_DEVICENOTREG until it comes back.

## M9 audio service (D467 to D469, D472 to D475, D478)

M9 Task 31 appends window-bridge operation **114 `AUDIO`**
(`nt_types::window::AUDIO`, `LAST` is now 114), `[selector, ...]`, the
ledger's private `audio-service-bridge`. It is the guest audio DLLs'
(Tasks 32 to 34), handled before the bridge gives the calling thread a
message queue, like `GAMEPAD` and `DINPUT`. No syscall number and no
Windows export are added.

**Answers** (D475). The value's low 32 bits are an NTSTATUS; some selectors
put a count or a flag in the high 32 bits. The bridge's Win32 error is
always 0: every refusal is an NTSTATUS, an unknown selector
`STATUS_NOT_IMPLEMENTED`. Bad scalar arguments (a direction other than 0
or 1, unknown WRITE flags, a value wider than its field) answer
`STATUS_INVALID_PARAMETER` before anything is touched. Every guest range
is read or written through the guarded copy, once; a failed copy answers
`STATUS_ACCESS_VIOLATION`.

| refusal | NTSTATUS |
|---|---|
| no such stream, a stale id | `STATUS_INVALID_HANDLE` (0xC0000008) |
| 64 streams open, or the relay could not be armed | `STATUS_INSUFFICIENT_RESOURCES` (0xC000009A) |
| a data call of the other direction | `STATUS_INVALID_DEVICE_REQUEST` (0xC0000010) |
| the stream's fixed endpoint went | `STATUS_DEVICE_REMOVED` (0xC00002B6) |
| RESET while running | `STATUS_INVALID_DEVICE_STATE` (0xC0000184) |
| no such active endpoint, no default, or no audio part | `STATUS_NO_SUCH_DEVICE` (0xC000000E) |
| a refused format | `STATUS_NOT_SUPPORTED` (0xC00000BB), the reason in the high half |
| a capacity out of range | `STATUS_INVALID_BUFFER_SIZE` (0xC0000206) |
| a write larger than the free space | `STATUS_BUFFER_TOO_SMALL` (0xC0000023), the padding in the high half |
| a bad gain or factors | `STATUS_INVALID_PARAMETER` (0xC000000D) |
| no memory for the staging buffer | `STATUS_NO_MEMORY` (0xC0000017) |
| PipeWire refused (logged `audio: PipeWire: <error>`) | `STATUS_IO_DEVICE_ERROR` (0xC0000185) |
| START: the audio part could not start | `STATUS_DEVICE_NOT_CONNECTED` (0xC000009D) |

An event handle that is not an event with EVENT_MODIFY_STATE answers as
`NtSetEvent` would (`STATUS_INVALID_HANDLE`, `STATUS_OBJECT_TYPE_MISMATCH`,
`STATUS_ACCESS_DENIED`). The operation keeps the event *object*, so closing
the handle does not stop the signals.

**Start.** The first START, ENDPOINTS, NOTIFICATIONS, NOTIFY, FORMAT or
OPEN of the process starts the platform's audio part (`Audio(Start)` with
the guest executable's base name as the stream name, D467). Without a
platform service or PipeWire, the runtime logs `restriction
audio-unavailable: <error>` once; a connection to PipeWire that breaks later
is logged the same way, by the next call (D1600). START then answers
`STATUS_DEVICE_NOT_CONNECTED`, ENDPOINTS an empty table at generation 0,
FORMAT and OPEN `STATUS_NO_SUCH_DEVICE`. The stream selectors never start
it.

**Arguments.** `direction` is 0 for playback (eRender) and 1 for capture
(eCapture). `guid*` points at a 16-byte Windows `GUID` (an endpoint's, from
ENDPOINTS), or is 0 for the default endpoint of the direction (a
*following* stream, D468). A format is six slots, normalised by the DLL
from WAVEFORMATEX or WAVEFORMATEXTENSIBLE: `tag` (1 `WAVE_FORMAT_PCM`, 3
`WAVE_FORMAT_IEEE_FLOAT`; any other tag is refused as an encoding),
`bits` (`wBitsPerSample`), `valid` (`wValidBitsPerSample`, or `bits`),
`channels`, `rate` and `mask` (`dwChannelMask`, or `NO_MASK` = 1 << 32 for
a plain WAVEFORMATEX). D468 and D474 give the accepted set. An `id` is a
stream id from OPEN: the slot (0 to 63) in bits 0 to 7, the slot's
generation from 1 above it; never 0.

| selector | arguments | answer |
|---:|---|---|
| 0 `START` | — | success, or `STATUS_DEVICE_NOT_CONNECTED` |
| 1 `ENDPOINTS` | out*, first, count | the header, then the records from index `first`, at most `count` and at most 64; high half: records written |
| 2 `NOTIFICATIONS` | out*, count | at most `count` (at most 64) notification records, oldest first; high half: bits 32 to 62 the records written, bit 63 `LOST` |
| 3 `NOTIFY` | event handle | the event set when a notification is queued; 0 clears |
| 4 `FORMAT` | direction, guid*, tag, bits, valid, channels, rate, mask | success when the endpoint is active (or a default exists) and the format is accepted; else `STATUS_NO_SUCH_DEVICE` or `STATUS_NOT_SUPPORTED` with the reason. It never names a closest format |
| 5 `OPEN` | direction, guid*, tag, bits, valid, channels, rate, mask, capacity, event handle, out* | opens a stream (paused) and arms its relay; `out` receives the open record. `capacity` 0 asks for the minimum |
| 6 `CLOSE` | id | the relay ends, then the stream closes |
| 7 `START_STREAM` | id | high half 1 when it was stopped (0: already running) |
| 8 `STOP_STREAM` | id | high half 1 when it was running (0: already stopped); queued data kept |
| 9 `RESET` | id | only when stopped: queue cleared, counts zeroed, a new epoch |
| 10 `WRITE` | id, data*, frames, flags | queues `frames` of the stream's format from `data`, whole, or refuses them whole (`STATUS_BUFFER_TOO_SMALL`, an overflow counted). Flag `SILENT` (1): silence, `data` not read |
| 11 `READ` | id, out*, max frames | at most `max frames` (and the capacity) to `out`; high half: bits 32 to 62 the frames, bit 63 `DISCONTINUITY` (data was discarded before them). `out` 0 is refused before anything is taken; a copy that fails loses those frames and the next read reports the discontinuity |
| 12 `STATUS` | id, out* | the status record; allowed in every state |
| 13 `GAIN` | id, gain, factors*, count | `gain`: an f32's bits (the stream's scalar gain); `count` f32 factors, one per channel (at most 8), applied by the copy, or 0 for none |
| 14 `EVENT` | id, event handle | the event the stream's relay and the audio waker set from now on, replacing OPEN's or an earlier EVENT's; 0 clears it (D478, for `IAudioClient::SetEventHandle` after `Initialize`). A stale id answers `STATUS_INVALID_HANDLE` before the handle is looked at; a refused handle changes nothing. Allowed in every state, invalidated included; it takes only the runtime's stream-metadata lock (no stream lock, no PipeWire call). A wake already being handled may set the previous event once |

FORMAT's and OPEN's reasons (`audio::REASON_*`): 1 the encoding, 2 the
channels, 3 the rate, 4 a mask with fewer speakers than channels, 5 a
speaker the service's layout lacks, 6 two speakers in one place.

**Records** (little-endian; offsets in bytes). Each is one `#[repr(C)]`
struct in `nt_types::window::audio` that the runtime writes and wasapi
parses (D709): `EndpointsHeader`, `EndpointRecord`, `NotificationRecord`,
`OpenRecord` and `StatusRecord`, with the device's format as `DeviceFormat`.

ENDPOINTS' header (16 bytes): u64 generation at 0, u32 total endpoints at
8, u32 records written at 12. An endpoint record (560 bytes):

| offset | field |
|---:|---|
| 0 | GUID (16 bytes, Windows layout) |
| 16 | u32 direction |
| 20 | u32 state: 0 active, 1 absent (kept so a GUID keeps resolving) |
| 24 | u32 1 for the direction's default |
| 28 | u32 the name's full length in UTF-16 units |
| 32 | the device format, the service's choice (D467, D1600): u32 sample format (the values of SDL's `SDL_AudioFormat`, kept), u32 channels, u32 rate, u32 buffer frames |
| 48 | the name: 256 UTF-16 units, NUL-terminated; longer names are cut at 255 units, never inside a surrogate pair |

A notification record (48 bytes): u64 generation at 0 (the table's
generation the change made), u32 direction at 8, u32 kind at 12 (1 added,
2 removed, 3 default changed, 4 format changed), the GUID at 16 (all zero
for "no default"), and for a format change the device format at 32 (as
in the endpoint record). The process keeps at most 64; on overflow the
oldest go and `LOST` is reported once (re-list). A record leaves the
queue only after it was copied.

OPEN's record (24 bytes): u64 stream id at 0, u32 capacity at 8 (the
frames granted: at least one device buffer at the stream's rate,
D474), u32 minimum at 12 and u32 maximum at 16, written only with
`STATUS_INVALID_BUFFER_SIZE` (then the id is 0, the capacity is the one
asked for, and the minimum is 0 when the request exceeded two seconds
before a device was opened), u32 0 at 20. When the record cannot be
written the stream is closed again before the answer.

STATUS's record (136 bytes; frames are the stream's own):

| offset | field |
|---:|---|
| 0 | u32 direction |
| 4 | u32 state: 0 stopped, 1 running, 2 invalidated |
| 8 | u64 epoch (0, then one more per RESET) |
| 16 | u32 capacity |
| 20 | u32 padding: playback, written and not yet taken by PipeWire; capture, ready to read |
| 24 | u64 written (playback) |
| 32 | u64 consumed (playback): the position, frames PipeWire took; not frames played |
| 40 | u64 delivered (capture) |
| 48 | u64 captured (capture), discarded frames included |
| 56 | u32 the device's buffer frames: 10 ms (D939, D1600) (no latency) |
| 60 | u32 flags: bit 0, the device format below is known |
| 64 | the device format, as in the endpoint record: u32 sample format, u32 channels, u32 rate, u32 buffer frames |
| 80 | u64 the latest callback's time, performance-counter units (0 before the first) |
| 88 | u64 this query's time, performance-counter units |
| 96 | u64 underflows (exact) |
| 104 | u64 silent frames (exact, D1600) |
| 112 | u64 overflows |
| 120 | u64 discontinuities |
| 128 | u64 reroutes |

The times are `NtQueryPerformanceCounter`'s counter (10 MHz from process
start, D53, D109): a `CLOCK_MONOTONIC` time `t` is the counter now minus
`(monotonic now - t) / 100`, read together. Underflows, silent frames,
overflows, discontinuities and reroutes count over the stream's life;
the rest is zeroed by RESET (D474).

**Notifications and the relay** (D469, D475). Each stream's PipeWire callback
writes its eventfd. At OPEN the runtime arms a background watch of the io
reactor (D298) on it; if it cannot, OPEN is undone and answers
`STATUS_INSUFFICIENT_RESOURCES`. On each wake, on the reactor thread, the
wake handler drains the eventfd, trims capture past its capacity (a
discontinuity), and the relay sets the stream's event when a callback ran since
the last wake or the stream was found invalidated. After every pump that
queued records, the audio waker (on the original main thread, no lock
held) applies the stream records (device loss invalidates a fixed stream,
a default or format change reroutes a following one) and sets the event
of each stream they changed, then the NOTIFY event when a notification
waits. CLOSE ends the watch; at the process's end `stop_platform` ends
every watch and closes every stream before the platform stops. A process
holds at most 64 streams, so at most 64 eventfds and watches.

## M9 mmdevapi.dll (D477, D479 to D496)

M9 Task 32 adds the guest DLL **`mmdevapi.dll`** (`0x3FF8_1900_0000`),
the first of the audio DLLs over operation 114. No syscall number, NT call
or window-bridge operation is added.

**Exports and imports.** `ActivateAudioInterfaceAsync` (D493) at ordinal
17, `DllCanUnloadNow` at 35 and `DllGetClassObject` at 36, Windows'
ordinals (native runs r1 and r2, D507). It imports ntdll
(`RtlAllocateHeap`, `RtlFreeHeap`, the SRW lock functions), kernelbase
(`GetProcessHeap`, `CreateThread`, `CreateEventW`, `WaitForSingleObject`,
`GetModuleHandleExW`, `CloseHandle`, `SetEvent`, `GetModuleFileNameW`,
`GetCurrentProcessId`) and combase (`CoTaskMemAlloc`,
`CoTaskMemFree`, `CoCreateFreeThreadedMarshaler`, `CoInitializeEx`,
`CoUninitialize`, `CoCreateGuid`). It has no `DllMain` export (D11). The seven
undocumented exports are absent (D477 item 4).

**The class.** The registry's seed level 5 adds
`HKLM\SOFTWARE\Classes\CLSID\{BCDE0395-E52F-467C-8E3D-C4579291692E}`
(`CLSID_MMDeviceEnumerator`) with the subkey `InprocServer32`: default value
`%SystemRoot%\System32\MMDevApi.dll` (REG_EXPAND_SZ, Windows' spelling,
D512; a store seeded before D512 keeps `%SystemRoot%\System32\mmdevapi.dll`
and one seeded before D507 its REG_SZ `C:\Windows\System32\mmdevapi.dll`),
`ThreadingModel` `Both` (D479, D507). Seed level 6 gives the class key its
default value `MMDeviceEnumerator class` (D507). `CoCreateInstance` gives
the process's one enumerator, which the DLL never frees; the DLL is pinned
when it is made (D507). `DllCanUnloadNow` answers `S_OK` exactly when no
object, class factory or `LockServer` lock is alive and the program holds
no reference to the enumerator (its count is at the DLL's own reference,
D516); the notification worker, registrations and the pins do not count
(D512).

**Endpoint IDs** (D480). `{0.0.0.00000000}.{guid}` for a playback endpoint
and `{0.0.1.00000000}.{guid}` for a capture endpoint, where `guid` is the
endpoint's stable GUID from operation 114's ENDPOINTS (D467, D472) in lower
case: 55 UTF-16 units. Operation 114's active endpoints are
`DEVICE_STATE_ACTIVE`, its absent ones `DEVICE_STATE_NOTPRESENT`. The
direction's one default answers all three roles.

**Notifications** (D481, D490). The first successful
`RegisterEndpointNotificationCallback` or `RegisterAudioSessionNotification`
pins the DLL (not counted by `DllCanUnloadNow`, D512) and starts one worker thread for the process (MTA). It owns
operation 114's `NOTIFY` event and is the only reader of `NOTIFICATIONS`;
the guest audio DLLs of Tasks 33 and 34 must not take `NOTIFY` while it
does. It drops what was queued before it started, then calls the
registered clients for each record under an SRW lock that
`UnregisterEndpointNotificationCallback` takes exclusive: an added endpoint
gives `OnDeviceAdded` then `OnDeviceStateChanged(ACTIVE)`, a removed one
`OnDeviceStateChanged(NOTPRESENT)` (never `OnDeviceRemoved`: it stays in the
table, absent) and disconnects its sessions, a default change
`OnDefaultDeviceChanged` once per role, and a format record
`OnPropertyValueChanged(PKEY_AudioEngine_DeviceFormat)` when that property's
value changes. The DLL wakes the same worker with `SetEvent` for session
events. The property store holds `PKEY_Device_FriendlyName` and
`PKEY_AudioEngine_DeviceFormat` (`VT_BLOB`, the endpoint's mix format as a
40-byte `WAVEFORMATEXTENSIBLE` in a CoTaskMem block). `OpenPropertyStore`
gives it for `STGM_READ`, `STGM_WRITE` and `STGM_READWRITE`; it stays
read-only (`SetValue` `E_ACCESSDENIED`, `Commit` `S_OK`, D516).
`IMMDevice::Activate` with a NULL IID faults in the caller (D516).

**Statuses** (D482, D486). `wasapi::status::hresult` maps operation 114's
statuses to HRESULTs; a status without a documented HRESULT answers
`E_FAIL` and logs `mmdevapi: operation 114 answered 0x...` once. Three call
sites map their own: Initialize's OPEN (`STATUS_NO_SUCH_DEVICE` is
`AUDCLNT_E_DEVICE_INVALIDATED`, `STATUS_INVALID_BUFFER_SIZE`
`AUDCLNT_E_BUFFER_SIZE_ERROR`), SetEventHandle's EVENT (a refused handle is
`E_INVALIDARG`) and IsFormatSupported's FORMAT (`STATUS_NO_SUCH_DEVICE` is
`AUDCLNT_E_DEVICE_INVALIDATED`).

**The audio client** (D483 to D486). `IMMDevice::Activate` with
IID_IAudioClient, IID_IAudioClient2 or IID_IAudioClient3 gives one object
(IAudioClient3's vtable, the free-threaded marshaler aggregated) bound to
the endpoint: `Initialize` opens a *fixed* operation 114 stream on the
endpoint's GUID (OPEN, no event), and the last reference closes it
(CLOSE). Its calls map onto operation 114 as follows:

| method | operation 114 |
|---|---|
| GetMixFormat, IsFormatSupported, GetDevicePeriod, IAudioClient3's queries | ENDPOINTS (the endpoint's state and device format), and FORMAT for a format IsFormatSupported supports exactly |
| Initialize, InitializeSharedAudioStream | OPEN with the stream's format (the six slots read from WAVEFORMATEX or WAVEFORMATEXTENSIBLE) and a capacity of at least two device buffers |
| GetCurrentPadding, IAudioRenderClient::GetBuffer, the clock | STATUS (padding, `consumed`, the epoch, the query time) |
| Start, Stop, Reset | START_STREAM, STOP_STREAM, RESET |
| SetEventHandle | EVENT |
| IAudioRenderClient::ReleaseBuffer | WRITE of the released frames from the client's own buffer (flag `SILENT` for `AUDCLNT_BUFFERFLAGS_SILENT`) |
| IAudioStreamVolume's and the session volumes' setters (render) | GAIN: the session's master volume (0 when muted) as the stream's gain, and the stream's times the session's channel levels as one factor per channel (none when all are 1.0) |
| IAudioCaptureClient::GetBuffer | STATUS (padding, `captured`), then READ of the next packet (at most one engine period) into the client's own buffer; a second STATUS after a discontinuity |

The mix format is a `WAVEFORMATEXTENSIBLE`, 32-bit float at 48000 Hz with
the device's channel count (1, 2, 4, 6 or 8, else 2) and its `KSAUDIO_SPEAKER_*`
mask. IsFormatSupported's closest match is the mix format; a format at the
mix rate and channels is supported whatever its mask, and opens in the mix
format's speaker order (D517). GetMixFormat, IsFormatSupported's closest match and
GetCurrentSharedModeEnginePeriod return fresh `CoTaskMemAlloc` blocks.
GetDevicePeriod and GetStreamLatency are the device's buffer as a duration
(no latency is measured). IAudioClock gives bytes and `nAvgBytesPerSec`,
with STATUS's query time as the QPC position (100 ns, D475 item 9).
GetService gives IAudioRenderClient (render) or IAudioCaptureClient
(capture), IAudioClock (IAudioClock2 by QueryInterface) and
IAudioStreamVolume, each holding a reference on its client (the render or
capture client and the clock are one object per client while they live,
D517, D519), and
ISimpleAudioVolume, IChannelAudioVolume and IAudioSessionControl
(IAudioSessionControl2 by QueryInterface), each holding a reference on the
client's session. A refused loopback or rate-adjust stream flag logs
`restriction wasapi-stream-flag absent: ...` once; an unknown flag answers
`AUDCLNT_E_INVALID_STREAM_FLAG` (D517). IAudioClock2's device position
counts across Reset in frames of the device rate (D517). Reset answers
`S_OK` also on a stream already reset, and the first capture packet after
Initialize carries `AUDCLNT_BUFFERFLAGS_DATA_DISCONTINUITY` (D519).

**ActivateAudioInterfaceAsync** (D493, D494, D507, D512). A NULL path or
handler answers `E_INVALIDARG`, a NULL operation pointer `E_POINTER`, with
nothing written; a handler that answers neither IAgileObject nor IMarshal
answers `E_ILLEGAL_METHOD_CALL` with `*activationOperation` NULL and no
completion; then the call AddRefs the handler and reads the IID (a NULL IID
faults in the caller with that reference held, as on Windows); a `VT_BLOB`
with a size and no data answers `STG_E_INVALIDPARAMETER` (`0x80030057`);
otherwise the call copies the path (at most 256 units) and the PROPVARIANT
and returns an `IActivateAudioInterfaceAsyncOperation` (the free-threaded
marshaler aggregated; its IUnknown is another pointer than the operation,
as on Windows) at once. One thread per call (`CreateThread`, the first call
pins the DLL) enters the MTA, activates, stores the result, then calls
`ActivateCompleted` once; `GetActivateResult` answers
`E_ILLEGAL_METHOD_CALL` (`0x8000000E`) before that (writing NULL to the
interface and leaving the result untouched), then `S_OK` with the
result and a new reference on the client (NULL on failure); it writes the
interface, then the result, and a NULL pointer faults in the caller. The operation
holds the handler and the client until it is freed. Paths:
`{E6327CAD-DCEC-4949-AE8A-991E976A79D2}` and
`{2EEF81BE-33FA-4800-9670-1CD474972C3F}` (either case) give a *following*
client: its OPEN and FORMAT name no GUID, so operation 114 reroutes its
stream when the default changes or goes, and it is never invalidated; its
endpoint queries answer for the default at each call, and its session is
on the default at Initialize. `\\?\SWD#MMDEVAPI#<endpoint id>#<class of its
flow>` gives a fixed client, which stays on its endpoint when the default
changes (as one from IMMDevice::Activate does; D497). The results come in
this order (D507): other paths `HRESULT_FROM_WIN32(ERROR_FILE_NOT_FOUND)`
(`0x80070002`), `VAD\Process_Loopback` `E_INVALIDARG` (with
`AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK` parameters logged once as
`restriction wasapi-process-loopback absent: ...`); the session managers,
IAudioEndpointVolume, IAudioMeterInformation and IDeviceTopology
`E_INVALIDARG`, any other interface but IAudioClient/2/3 `E_NOINTERFACE`;
no default `E_NOTFOUND`, an absent
endpoint `AUDCLNT_E_DEVICE_INVALIDATED`. On a device path the activation
parameters are not judged (D516).

**Capture** (D488). A capture client's packet is at most one engine period
of the frames ready; GetCurrentPadding and GetNextPacketSize give the next
packet's size, `AUDCLNT_S_BUFFER_EMPTY` answers an empty GetBuffer, and
`ReleaseBuffer(0)` keeps the packet for the next GetBuffer. READ's
`DISCONTINUITY` bit is `AUDCLNT_BUFFERFLAGS_DATA_DISCONTINUITY`; the device
position is STATUS's `captured` less its padding, flagged
`AUDCLNT_BUFFERFLAGS_TIMESTAMP_ERROR` when a second STATUS disagrees; the QPC
position is STATUS's query time. The capture clock counts `captured`. A
capture stream's stream and session volumes are applied by the DLL to its
copy of each packet; no GAIN is sent for it.

**Sessions** (D489). One table for the process, at most 32 sessions, keyed
by the endpoint, the session GUID (NULL is GUID_NULL, the default session)
and `AUDCLNT_STREAMFLAGS_CROSSPROCESS`; a cross-process session holds this
process's streams only. Each initialised client joins one. The state is
active (a running stream) or inactive, also once the last stream went
(D519: GetState never answers expired); every session gets its own
grouping parameter (`CoCreateGuid`), and every successful SetMasterVolume
or SetMute queues an event, its context a pointer to GUID_NULL when the
caller gave none (D519). `IMMDevice::Activate` gives
IAudioSessionManager and IAudioSessionManager2 on one object (the
free-threaded marshaler aggregated), whose GetAudioSessionControl and
GetSimpleAudioVolume make the session when absent; GetSessionEnumerator,
Register/UnregisterSessionNotification and Register/UnregisterDuckNotification
answer `E_NOTIMPL` and log `restriction wasapi-session-enumeration absent:
...` once. RegisterAudioSessionNotification calls the client's AddRef and
Unregister its Release; at most 64 registrations. Session events
(`OnSimpleVolumeChanged`, `OnChannelVolumeChanged`, `OnStateChanged`,
`OnDisplayNameChanged`, `OnIconPathChanged`, `OnGroupingParamChanged`,
`OnSessionDisconnected(DisconnectReasonDeviceRemoval)`) are queued (at most
64; a loss logs `mmdevapi: session events lost` once) and delivered by the
notification worker under a second SRW lock with D481's no-callback-after-
Unregister rule, while an IAudioSessionControl of the session or a session
manager of its endpoint is alive. A session whose endpoint was removed
answers `AUDCLNT_E_DEVICE_INVALIDATED`. Session channel levels that cannot
be mapped onto a stream of another channel count log `restriction
wasapi-session-channel-volume absent: ...` once.

## M9 winmm.dll (D499 to D518)

Since D1189 `winmm.dll` also exports `mciSendCommandA/W` (@44, @45), the 21
`mmio*` functions (@113 to @133) and the 16 `waveIn*` functions (@144 to @159).
An `HMMIO` is the address of the file's own `MMIOINFO`. `msacm32.dll` imports
ntdll only and exports `acmFormatSuggest`, `acmStreamOpen`, `Close`, `Convert`,
`PrepareHeader`, `Reset`, `Size` and `UnprepareHeader`.

M9 Task 33 adds the guest DLL **`winmm.dll`** (`0x3FF8_1A00_0000`). Slice 2
gives it the time functions and `mmsystemGetVersion`; slice 3 settles them
against native runs r1 to r3 (D509) and adds D499's 19 midiOut and
midiStream functions and the 23 waveOut functions, answering as Windows
does without a device (D510); slice 4 gives waveOut its devices and
streams over our `mmdevapi.dll` (D513, D514); slice 5 adds PlaySound and
sndPlaySound over that waveOut (D518). No syscall number, NT call or
window-bridge operation is added.

**Exports and imports.** 55 functions, each at Windows' ordinal (native
run r1 `exports-winmm`, D510 item 5; the table starts at 10): `PlaySound`,
`PlaySoundA` and `PlaySoundW` (10 to 12; `PlaySound` is an export of its
own that plays as `PlaySoundA`, D520), the 19 MIDI functions (69 to 92),
`mmsystemGetVersion` (134), `sndPlaySoundA` and `sndPlaySoundW` (135, 136),
the seven time functions (137 to 143) and the 23 waveOut functions (160 to
182). It imports ntdll
(`RtlAllocateHeap`, `RtlFreeHeap`, the SRW lock functions, `RtlWaitOnAddress`,
`RtlWakeAddressAll`, `RtlGetInterruptTimePrecise`, `NtSetTimerResolution`)
and kernelbase (`GetProcessHeap`, `CreateThread`, `ResumeThread`,
`SetThreadPriority`, `GetCurrentThreadId`, `GetModuleHandleExW`,
`LoadLibraryW`, `GetProcAddress`, `CreateEventW`, `CreateWaitableTimerExW`,
`SetWaitableTimer`, `WaitForSingleObject`, `WaitForMultipleObjects`,
`SetEvent`, `PulseEvent`, `CloseHandle`, `Sleep`, and for PlaySound
`ResetEvent`, `MultiByteToWideChar`, `SearchPathW`, `CreateFileW`,
`GetFileSizeEx`, `ReadFile`, `GetModuleFileNameW`, `FindResourceW`,
`LoadResource`, `LockResource`, `SizeofResource`, `RegOpenKeyExW`,
`RegQueryValueExW`, `RegCloseKey`, `ExpandEnvironmentStringsW`); user32 is loaded on
first need, for `IsWindow` when an open names a window callback and for
`PostMessageW`/`PostThreadMessageW` when a waveOut stream has a window or
thread callback; combase (`CoInitializeEx`, `CoCreateInstance`,
`CoTaskMemFree`, `PropVariantClear`) and mmdevapi
(`ActivateAudioInterfaceAsync`) are loaded by waveOut's worker thread at
the first call that needs a device (D500 item 7, D513 item 2). It has no
`DllMain` export (D11).
`winmm.dll` stays in `docs/known-dlls.txt`: the loader synthesizes the
fail-closed stand-in only when no `winmm.dll` is found; with this one in
System32 a static import of another winmm name binds to the loader's
logging thunk and `GetProcAddress` of it returns NULL, as before
(D505 item 1).

**Clock.** `timeGetTime` is `RtlGetInterruptTimePrecise / 10,000`,
truncated to a DWORD: milliseconds from process start, the base of
`GetTickCount` (D53), at 1 ms with or without a period (D502 item 3).
`timeGetSystemTime` writes `TIME_MS` and the same value into a 12-byte
`MMTIME` (`TIMERR_STRUCT` below 12 bytes and for NULL, D509 item 2).
`timeGetDevCaps` answers `{1, 1000000}` (`TIMERR_NOCANDO` for NULL or fewer
than 8 bytes). `mmsystemGetVersion` answers `0x030A` (D505 item 6).

**Periods** (D502 item 2, D505 item 5, D509 item 3). A count per value
from 1 up (past 1,000,000 too, as Windows), at most 64 distinct values at
once; 0, an end without a begin and a 65th value answer `TIMERR_NOCANDO`. While any count
is held, winmm holds one `NtSetTimerResolution` request at the smallest held
value × 10,000 (saturated to 32 bits) and releases it with the last count,
so `timeBeginPeriod(1)` gives the guest's threads D391's 1 ns timer slack.

**Multimedia timers** (D502 item 1, D505 items 3 and 4, D509). The first
`timeSetEvent` makes an auto-reset command event and a high-resolution
synchronization timer (an `IRTimer`, D345), pins winmm and starts one timer
thread at `THREAD_PRIORITY_TIME_CRITICAL`, never waited for. The thread
runs every event, one at a time, without the table's lock:
`lpTimeProc(uTimerID, 0, dwUser, 0, 0)`, `SetEvent` or `PulseEvent`.
Deadlines are 64-bit interrupt time; a periodic event's next deadline is its
deadline plus the period, so a deadline missed while a callback ran runs at
once, one run per missed deadline, as Windows catches up. A one-shot event
exists until its callback returns. At most 256 events; IDs are `serial ×
16 + (slot mod 16)` (Windows' deltas), never 0, never one still held.
`timeKillEvent` removes the event; with `TIME_KILL_SYNCHRONOUS`, from
another thread, during its callback, it waits for that callback to return;
an ID that is not an event answers `TIMERR_NOCANDO`, 0 `TIMERR_NOERROR`. A
delay outside 1 to 1,000,000 ms or an unknown `fuEvent` bit answers NULL; a
NULL function (never called) and SET with PULSE (it sets) are accepted. Log lines, once each: `winmm: 256 timer events are set;
timeSetEvent refused`, `winmm: 64 period values are held; timeBeginPeriod
refused`, `winmm: the timer thread could not start; timeSetEvent refused`.

**MIDI, and waveOut without a device** (D510). `midiOutGetNumDevs` answers
0, and so does `waveOutGetNumDevs` when mmdevapi has no active render
endpoint. Capabilities answer 0 for a
size of 0, `MMSYSERR_INVALPARAM` for NULL, then `MMSYSERR_BADDEVICEID` for
every ID, the mappers included. Opens refuse NULL pointers (and, for MIDI,
`cMidi` other than 1 and a window callback that is not a window) with
`MMSYSERR_INVALPARAM`, then answer `MMSYSERR_BADDEVICEID` with the out
handle NULL. Every handle call answers `MMSYSERR_INVALHANDLE`, except that
`midiOutLongMsg` and `waveOutWrite` answer an unprepared header first
(`MIDIERR_UNPREPARED`, `WAVERR_UNPREPARED`), `waveOutUnprepareHeader` of
one answers 0, and the calls that also take a device ID
(`midiOutSetVolume`, `waveOutGetVolume`, `waveOutSetVolume`,
`waveOutMessage`) answer `MMSYSERR_BADDEVICEID`. The error-text functions
give Windows' texts (from run r1) for `MMSYSERR` 0 to 20 and `WAVERR` 32 to
35 or `MIDIERR` 64 to 71, cut to the buffer and NUL-terminated, and
`MMSYSERR_BADERRNUM` otherwise.

**waveOut with devices** (D513, D514; native run r4). Device `i` is the
`i`-th active render endpoint of `IMMDeviceEnumerator::EnumAudioEndpoints`,
read again at every call that names a device ID. One worker thread per
process (MTA, `THREAD_PRIORITY_HIGHEST`, the DLL pinned) makes every COM
call; program threads hand it commands and wait, and a call from a
callback it runs is served inline. `WAVE_MAPPER`, `WAVE_MAPPED` and
`WAVE_MAPPED_DEFAULT_COMMUNICATION_DEVICE` streams are following clients
(`ActivateAudioInterfaceAsync` on `DEVINTERFACE_AUDIO_RENDER`), a device ID
a fixed client (`IMMDevice::Activate`): shared mode, event-driven,
`AUTOCONVERTPCM | SRC_DEFAULT_QUALITY`, a 100 ms buffer, every client's
event the worker's one wake event. A stream's handle is the address of its
heap block. Queued `WAVEHDR`s are linked through their `reserved` field
(`lpNext` and `dwUser` are never written); their bytes are fed as the
client has room, a partial frame at the end of the queue dropped, and each
header is returned (`WHDR_DONE`, then its callback) once the frames
written less the client's padding pass its last frame, never from a timer;
the worker also wakes every 50 ms while a stream is open. Loops follow
`WHDR_BEGINLOOP`/`WHDR_ENDLOOP`/`dwLoops`. `WOM_OPEN` and `WOM_CLOSE` run
on the caller's thread inside `waveOutOpen` and `waveOutClose`, `WOM_DONE`
on the worker (`CALLBACK_FUNCTION`: `proc(hwo, msg, dwInstance, header or 0,
0)`; `CALLBACK_WINDOW`/`_THREAD`: `PostMessageW`/`PostThreadMessageW` with
the same values `0x3BB`, `0x3BC`, `0x3BD`, `wParam` the handle, `lParam` the
header; `CALLBACK_EVENT`: `SetEvent`). `waveOutClose` lets the last 60 ms of
consumed audio play before it stops the client. Volume is the stream's
session: the larger word over 0xFFFF the master volume
(ISimpleAudioVolume), the ratios the channel volumes
(IChannelAudioVolume). Log lines, once each: `restriction winmm-acm absent`,
`restriction winmm-format absent`, `restriction winmm-playback-rate
absent`, `winmm: the waveOut worker thread could not start`, `winmm: COM or
mmdevapi is not available to waveOut`, `winmm: 64 waveOut streams are
open`, `winmm: more render endpoints than waveOut keeps`.

**PlaySound and sndPlaySound** (D518, D520, D523; native runs r1 to r6,
`ps-*`). A NULL name stops the process's asynchronous sound and waits until
it stopped (TRUE); a synchronous sound on another thread is not stopped and
is waited for (D523). The
source is, in order: `SND_ALIAS_ID` (the eight `sndAlias` IDs; another
value `ERROR_RESOURCE_NAME_NOT_FOUND`), `SND_RESOURCE` (`FindResourceW(hmod,
name, "WAVE")`, its error), `SND_MEMORY` (the RIFF image: its chunks walked up to
the RIFF size plus 8 bytes, its `data` chunk read to its own size, D523), `SND_ALIAS`, `SND_FILENAME`, or neither or both of these (the
alias, then a file). An alias is the default value (REG_SZ or
REG_EXPAND_SZ, expanded) of `HKCU\AppEvents\Schemes\Apps\<app>\<alias>\.Current`,
`<app>` `.Default` or, with `SND_APPLICATION`, the executable's name
without its extension; a file is found with `SearchPathW`, `.wav` added
to a name without an extension. A name of 256 characters or more fails
with the last error untouched. A synchronous call whose name is not found
leaves `ERROR_PATH_NOT_FOUND` when the last sound the process started came
from memory and neither `PlaySound(NULL)` nor a refused memory image came
since, else `ERROR_FILE_NOT_FOUND` (D520, D523); an asynchronous one
answers TRUE with `ERROR_FILE_NOT_FOUND`, while an unknown alias ID or
resource answers FALSE either way (D523); without `SND_NODEFAULT`
the alias `.Default` is tried, and minwine seeds no scheme. The parser
takes the first `fmt ` chunk and the first `data` chunk after it, skips the
others, refuses truncated chunks (in memory a `data` chunk past the RIFF
size keeps its own size; its bytes are read on the caller's thread, so an
unreadable page raises the access violation in the call, D523) and any
format `waveOutOpen` on `WAVE_MAPPER` refuses (FALSE, last error
untouched; compressed and beyond-the-service formats logged). One sound at
a time per process: a sound found stops the playing asynchronous one and
waits, or waits for a synchronous one on another thread without stopping
it; a sound not found leaves the playing one; a refused memory image stops
it as a NULL name does (D523); `SND_NOSTOP` answers FALSE while one plays.
A synchronous sound plays on its caller, an asynchronous one (a copy of its
data, made on the caller's thread) on a thread winmm starts for it (the
DLL pinned); beside a synchronous sound on another thread the asynchronous
call returns at once and its thread waits for that sound to end (D523); each is one `WAVE_MAPPER` stream with
`CALLBACK_EVENT` and one header (`WHDR_BEGINLOOP | WHDR_ENDLOOP`, `dwLoops`
0xFFFFFFFF for `SND_LOOP | SND_ASYNC`), reset when stopped. Without a wave
device a synchronous call answers FALSE and an asynchronous one TRUE.
`SND_PURGE`, `SND_NOWAIT`, `SND_SENTRY` and `SND_RING` are ignored. Log
lines, once each: `restriction winmm-acm absent: PlaySound ...`,
`restriction winmm-format absent: PlaySound ...`, `restriction
winmm-playsound-system absent` (`SND_SYSTEM` plays in the process's own
session), `winmm: PlaySound could not start its thread`.

## M9 XAudio2 (D549 to D567, D1601)

The guest DLL **`xaudio2_9.dll`** (`0x3FF8_1B00_0000`, imports ntdll,
kernelbase and ucrtbase; combase and mmdevapi are loaded by its engine
threads) holds XAudio2 2.9 and FAudio's core, which does the mixing. Nothing
of it is on the host side: no syscall and no window-bridge operation. Operation
**115** was XAudio2's until FAudio moved into the DLL (D1601); it is retired,
and its number is never used again.

**FAudio in the DLL.** `cargo xtask guest-dlls` compiles FAudio's 14 core
sources, unmodified, for the DLL's width (`docs/dependencies.md` §5). FAudio's
structures are XAudio2's, packed the same way at both widths
(`nt_types::abi`), so a program's structures and buffers reach it in place. The
DLL gives FAudio its platform functions: a mutex is a critical section, memory
is the process heap's, mathematics is ucrtbase's, and FAudio opens no device and
makes no thread.

**Ids.** The voice, engine and effect objects keep an id: a slot (low 16 bits,
from 1) and a generation (high 16, never 0) in the DLL's tables. A call on
something destroyed finds nothing and is `XAUDIO2_E_INVALID_CALL`.

**Callbacks** (D550 item 6). FAudio calls cdecl functions of the DLL through
its own tables, on the engine's thread inside a pass, and they call the
program's callback objects. A voice destroyed from a callback is called no more
at once, and FAudio destroys it after the pass (D550 item 7). An engine whose
thread a callback ended (ExitThread) leaves FAudio's engine as it is in the
middle of its pass: its memory stays allocated until the process ends.

**Buffers** are read in place (D551). Data that is not readable when it is
submitted is `E_INVALIDARG` with `restriction xaudio2-unreadable-buffer`. Data
freed while it is queued faults on the engine's thread, inside `xaudio2_9.dll`,
as on Windows.

**The DLL** (D550 item 2, D554). Each engine has one processing thread,
made at XAudio2Create: its own MTA, a WASAPI event-driven shared client of
our mmdevapi.dll for the mastering voice (following for NULL, fixed for
`XAUDIO2_NO_VIRTUAL_AUDIO_CLIENT` and endpoint IDs), 32-bit float at the
voice's channels and rate, a buffer of four quanta, one pass per quantum
per buffer event; StopEngine stops the client (D554 item 6).
CreateMasteringVoice answers `CO_E_NOTINITIALIZED` when combase's
CoGetApartmentType shows its caller in no apartment, or in the implicit
MTA while combase's private `minwine_com_program_mta` says no program
thread holds the MTA and no engine of the process has a mastering voice
(D557, D561, D563); a second mastering voice is refused
before that check. The engine thread marks itself with combase's
`minwine_com_internal_thread` before its CoInitializeEx. When the client
answers `AUDCLNT_E_DEVICE_INVALIDATED`, the thread calls each engine
callback's OnCriticalError(`XAUDIO2_E_DEVICE_INVALIDATED`) once, as from
inside a pass, and runs no pass until the mastering voice is destroyed;
StartEngine then answers `XAUDIO2_E_DEVICE_INVALIDATED` (D562). Exports at
Windows' ordinals: XAudio2Create 1, CreateAudioReverb 2,
CreateAudioVolumeMeter 3, CreateFX 4, X3DAudioCalculate 5,
X3DAudioInitialize 6, CreateAudioReverbV2_8 7,
XAudio2CreateWithVersionInfo 9. IXAudio2SubmixVoice's vtable is
IXAudio2Voice's 19 slots. The effect objects (D560) are heap blocks with
an IXAPO vtable (IUnknown and IXAPO, 13 slots) and an IXAPOParameters one
(5 slots) and the effect's id; GetRegistrationProperties and the
format answers are the DLL's own (r1's values, CoTaskMemAlloc blocks). A
program's own `IXAPO` is called through an FAudio effect that the DLL makes for
it for each place in a chain that it has (D1603, D1604);
X3DAudioInitialize and X3DAudioCalculate give F3DAudio the program's own
structures after D560 item 6's checks. Restriction lines:
`restriction xaudio2-xapo-direct absent:
IXAPO::<method> called by the program on this DLL's effect ...`,
`restriction xaudio2-effects absent: a mastering voice's effect chain that
changes its channel count` (or `an effect chain that changes its channel count
twice, to more channels than its voice has`, D1603). Other lines:
`xaudio2: the engine thread could not start`, `xaudio2: COM or mmdevapi is
not available to the engine thread`, `xaudio2: the engine thread did not end
within 10 s`, `xaudio2: FAudio: ...` (a message of FAudio's own),
`xaudio2: combase's CoGetApartmentType is missing; the caller's COM state
is not checked`.

## M11 DirectSound (D818)

The guest DLL **`dsound.dll`** (`0x3FF8_3800_0000`, imports ntdll and
kernelbase; combase and mmdevapi are loaded by its mixing threads) is
DirectSound over our mmdevapi.dll. It adds no window-bridge operation, no
syscall and no host code: each device object's mixing thread is an
ordinary WASAPI client (D500's layering), so the audio service sees it as
one more shared-mode stream.

**Exports**, at Windows' ordinals (not yet confirmed by a native export
dump, D818): `DirectSoundCreate` 1, `DirectSoundEnumerateA` 2,
`DirectSoundEnumerateW` 3, `DllCanUnloadNow` 4, `DllGetClassObject` 5
(D1188), `DirectSoundCreate8` 11. Windows' other six exports (the capture
and full-duplex functions 6 to 8, 10 and 12, `GetDeviceID` 9) are absent
(GetProcAddress NULL, D735's rule).

**Objects.** Each COM object the program holds is a zeroed 16-byte
process-heap block, `dsound::state::Object`: its vtable at 0 and its slot
in the DLL's table at 8, reached only through `GuestPtr` projections (D688
rules 1 and 2). A device object answers `IDirectSound8`'s 12 slots
(`nt_types::abi::IDirectSound8Vtbl`), a buffer `IDirectSoundBuffer8`'s 24
(`IDirectSoundBuffer8Vtbl`); one interface pointer serves every interface
an object answers. Reference counts, formats, positions and the endpoint
stream live in the table: process-heap boxes under one SRW lock, at most
16 device objects and 1024 buffers (`DSERR_OUTOFMEMORY` and a log line
past them). `DSBUFFERDESC` (40 bytes; the 24-byte DirectX 3 form is
taken), `DSCAPS` (96) and `DSBCAPS` (20) are `nt_types::abi`'s
`DsBufferDesc`, `DsCaps` and `DsbCaps`.

**Mixing thread.** One per device object, started by `DirectSoundCreate`
(which waits for its client: none is `DSERR_NODRIVER`) and ended by the
object's last `Release` (waited for up to 10 s). It joins its own MTA,
activates IAudioClient on the default render endpoint, and initializes it
shared, event-driven, 40 ms, `AUTOCONVERTPCM | SRC_DEFAULT_QUALITY`, in
the endpoint's mix format as 32-bit float `WAVEFORMATEXTENSIBLE` (at most
8 channels). The stream starts at the first `Play` and runs, silent when
nothing plays, until the thread ends. Buffers keep their device's table
entry, so a buffer may outlive its device object's thread.

**Log lines**, each once per process: `dsound: COM or mmdevapi is not
available`, `dsound: no render endpoint took the stream`, `dsound: the
mixing thread could not start`, `dsound: the render endpoint went`,
`dsound: IDirectSoundNotify is not served`, `dsound: IDirectSound3DBuffer
and IDirectSound3DListener are not served`, `dsound: a DSBCAPS_CTRL3D
buffer plays without 3D processing`, `dsound: buffer effects (SetFX) are
not served`, `dsound: writing the primary buffer is not served`,
`dsound: SetSpeakerConfig changes nothing`, and the table-full lines.

## M9 console (D650 to D655, D658, D660)

- **`MinwineConsole` = 154** (`Broker`, seven arguments: Handle, Operation,
  Input, InputLength, Output, OutputLength, ReturnLength; constants in
  `nt_types::console`). kernelbase's console calls use it; reads and writes
  of a console handle are `NtReadFile`/`NtWriteFile`. Chosen over
  `NtDeviceIoControlFile` on a `\Device\ConDrv` handle because most console
  calls name no handle and need no `IO_STATUS_BLOCK`, event or APC, and
  Windows' `IOCTL_CONDRV_*` protocol is undocumented. Decode: input and
  output lengths above `MAX_TRANSFER` (64 KiB) `STATUS_INVALID_PARAMETER`; a
  NULL buffer with a length or a wrapping output `STATUS_ACCESS_VIOLATION`;
  ReturnLength optional, 4-byte aligned. An output longer than OutputLength
  is `STATUS_BUFFER_TOO_SMALL` (the title is cut instead, its whole length in
  ReturnLength). Without a console, and for a handle that is not a console
  handle of the process's console, `STATUS_INVALID_HANDLE`; a handle
  operation without `FILE_READ_DATA` access `STATUS_ACCESS_DENIED`
  (`HANDLE_KIND` excepted); an unknown operation or a malformed input
  `STATUS_INVALID_PARAMETER`.
- **Blocks (D692):** every input or output of more than one value below is
  a `#[repr(C)]` struct in `nt_types::console` (`ReadHeader`,
  `InputHeader`, `RectRequest`, `ScrollRequest`, `AllocReply`,
  `ResizePseudoRequest`, ...) or an SDK structure in `nt_types::abi`
  (`Coord`, `SmallRect`, `CharInfo`, `ConsoleScreenBufferInfoEx`,
  `InputRecord`); kernelbase and nt-layer both use them. D692 names each
  block's writer and reader.
- **Operations:** 1 GET_MODE, 2 SET_MODE, 3 GET_CP (input 0 or 1), 4 SET_CP
  (which, code page: 437, 1252, 20127 or 65001), 5 GET_TITLE (0 title, 1
  original; units without NUL; ReturnLength the length), 6 SET_TITLE (units;
  more than 32767 cut; the terminal gets `ESC ] 0 ; <UTF-8> BEL`, control
  characters left out, written without the NT-layer lock), 7
  GET_SCREEN_INFO (a 96-byte `CONSOLE_SCREEN_BUFFER_INFOEX`), 8
  SET_CURSOR_POSITION, 9 GET_CURSOR_INFO, 10 SET_CURSOR_INFO, 11
  SET_BUFFER_SIZE, 12 SET_WINDOW_INFO, 13 GET_LARGEST_WINDOW, 14 HANDLE_KIND.
- **Input operations (D652, `nt_types::console::input_op`):** on an input
  handle (an output handle `STATUS_INVALID_HANDLE`). 15 READ
  (`ReadConsoleW`/`A`; read access): input a 24-byte header (`u32` flags,
  `read_flag::ANSI` only; `u32` `nInitialChars`; `u32`
  `dwCtrlWakeupMask`; `u32` 0; `u64` an `IO_STATUS_BLOCK` address, NULL
  `STATUS_ACCESS_VIOLATION`, not 8-aligned `STATUS_DATATYPE_MISALIGNMENT`)
  then the initial units (their size must fit the output); output the
  buffer (units or bytes). It is a pending request of the calling thread
  that blocks without the NT-layer lock; the reply and the
  `IO_STATUS_BLOCK` carry the status and `Information` the bytes written:
  `STATUS_SUCCESS`, `STATUS_READ_ABORTED` (0x600003E3, a line Ctrl-C ended:
  kernelbase's TRUE with `ERROR_OPERATION_ABORTED`) or `STATUS_CANCELLED`
  (`NtCancelSynchronousIoFile`, `NtCancelIoFileEx`/`NtCancelIoFile` on the
  same handle object, the process's other threads ending). 16
  GET_EVENT_COUNT (read access; output `u32`). 17 READ_INPUT (read access):
  input 16 bytes (`u32` flags: `ANSI` 0x1, `NOREMOVE` 0x10000, `NOWAIT`
  0x20000; `u32` 0; `u64` the `IO_STATUS_BLOCK`), output whole
  `INPUT_RECORD`s; `Information` the bytes; it waits for one record unless
  peeking or `NOWAIT`. 18 FLUSH_INPUT (write access). 19 WRITE_INPUT
  (write access): input `u32` flags (`ANSI`) then whole records;
  ReturnLength the records queued. Malformed input
  `STATUS_INVALID_PARAMETER`.
- **Output operations (D653, D658, `nt_types::console::output_op`):** on an
  output handle (an input handle `STATUS_INVALID_HANDLE`); write access for
  the writes and fills (20, 21, 24, 25, 26, 28), read access for the
  others. 20 WRITE (`WriteConsoleW`: the units; ReturnLength the units), 21
  WRITE_A (`WriteConsoleA`: the bytes through the output code page, an
  unfinished UTF-8 character kept in the buffer for the next write;
  ReturnLength the bytes). 22 READ_CHARS (`COORD`, `u32` count, `u32`
  flags `ANSI`; output units or bytes; ReturnLength the count; a start
  outside the buffer succeeds with 0), 23 READ_ATTRS (`COORD`, `u32` count;
  `u16`s), 24 WRITE_CHARS (`COORD`, `u32` flags, then units or bytes; on
  across rows, stopped at the buffer's end; a start outside
  `STATUS_INVALID_PARAMETER`; ReturnLength the characters, bytes for A
  under 65001), 25 WRITE_ATTRS (`COORD` then `u16`s, the same rules), 26
  FILL (`COORD`, `u32` count, `u32` kind 0 character W, 1 character A, 2
  attribute, `u32` value; clipped at the end; outside 0 with success), 27
  READ_RECT (`SMALL_RECT`, `u32` flags; output the region clipped to the
  buffer then its `CHAR_INFO`s row by row, `STATUS_BUFFER_TOO_SMALL` if
  they do not fit), 28 WRITE_RECT (`SMALL_RECT`, `u32` flags, the region's
  `CHAR_INFO`s; output the clipped region), 29 SCROLL (source `SMALL_RECT`,
  `u32` clip present, clip `SMALL_RECT`, destination `COORD`, fill
  `CHAR_INFO`, `u32` flags; a source outside the buffer
  `STATUS_INVALID_PARAMETER`), 30 SET_TEXT_ATTRIBUTE (`u32`), 31 SET_ACTIVE
  (the handle's buffer made active), 32 CREATE_SCREEN_BUFFER (no handle:
  `u32` access, `u32` attributes with `OBJ_INHERIT`, `u32` flags, only
  `CONSOLE_TEXTMODE_BUFFER`; output the `u64` handle; past 8 buffers
  `STATUS_NO_MEMORY`). Changes to the active buffer reach the terminal
  without the NT-layer lock, before the reply: `CUP`, `SGR` and the text,
  then the cursor back. SET_MODE of an output handle takes the terminal's
  output side and sends `DECAWM` when the wrap bit of the active buffer
  changes; SET_CURSOR_POSITION sends `CUP`, SET_CURSOR_INFO `DECTCEM`;
  SET_BUFFER_SIZE past 2 097 152 cells `STATUS_NO_MEMORY`. On a console
  whose cursor is unknown (a user's terminal; a pseudoconsole started with
  `start_pseudoconsole` knows it) writes never ask: the shadow assumes
  column 0 of the last row. Only GET_SCREEN_INFO, the reads (22, 23, 27)
  and the renders that put the cursor back (24, 25, 26, 28, 29, 31) ask,
  once (`ESC [ 6 n`, at most 200 ms); a report re-bases the shadow's
  cursor, its cells kept.
- **Control-event operations (D654, `nt_types::console::ctrl_op`):** no
  handle. 33 GENERATE (`GenerateConsoleCtrlEvent`): input `u32` event,
  `u32` process group id, 8 bytes exactly; only `CTRL_C_EVENT` (0) and
  `CTRL_BREAK_EVENT` (1), another `STATUS_INVALID_PARAMETER`; group 0 sets
  the event's bit in every live attached process's pending-events word,
  the caller's included; a nonzero group in those whose group is that id,
  and `STATUS_INVALID_PARAMETER` when none is (the caller's own id when it
  leads no group). 34 REGISTER_ROUTINE (kernelbase's `CtrlRoutine`, at its
  process attach): input the `u64` address, nonzero, 8 bytes exactly; the
  runtime first pins the image that holds it (as an APC routine, D250;
  outside a loaded image `STATUS_INVALID_PARAMETER`). For each event the
  process receives, the runtime's control watcher starts a new guest thread
  through `NtCreateThreadEx`'s path, `RtlUserThreadStart(CtrlRoutine,
  event)`, and closes the handle; no guest thread waits idle. An event that
  comes before the registration waits for it at most 2 s; without a
  routine or a thread, the runtime ends the process with
  `STATUS_CONTROL_C_EXIT`, but for `CTRL_C_EVENT` while `ConsoleFlags` bit 0
  is set. After `CTRL_CLOSE_EVENT` the process ends with
  `STATUS_CONTROL_C_EXIT` when the routine's thread returns, or after 5 s.
- **Allocation, attachment and pseudoconsole operations (D655, D658 item 5,
  `nt_types::console::alloc_op`):** no handle, and they work without a
  console. 35 ALLOC (`AllocConsole`, `AllocConsoleWithOptions`): input
  `u32` flags (`alloc_flag::OPTIONS` 0x1, `NO_WINDOW` 0x2), `u32` the NULL
  std slots (bit 0 stdin, 1 stdout, 2 stderr); output at least 32 bytes:
  `u32` result (1 new, 2 existing), `u32` 0, three `u64` handles, a new
  inheritable console handle for each slot asked (input for stdin, output
  for the others), 0 for the rest. While attached `STATUS_ACCESS_DENIED`,
  or with `OPTIONS` result 2 and no handles. The new console is headless
  (no terminal: output updates only the shadow, input only from
  WRITE_INPUT), or a PTY whose master the user's terminal command relays
  (`--new-console-terminal`; never with `NO_WINDOW`); `NO_WINDOW` makes
  output mode 0x3. 36 ATTACH (`AttachConsole`): input `u32` process id
  (`0xFFFFFFFF` the creator), `u32` NULL slots; output as ALLOC's (result
  0). While attached `STATUS_ACCESS_DENIED`; no live family member of that
  id `STATUS_INVALID_PARAMETER`; a member without a console, the process
  itself, and a root process's creator `STATUS_INVALID_HANDLE`. The
  member's record and terminal are opened through `/proc/<host pid>/fd/<n>`
  (the arena's member words); a descriptor that is no console record is
  `STATUS_INVALID_HANDLE`. 37 FREE (`FreeConsole`): every console handle of
  the process is closed, it leaves the record's list (the last to leave a
  terminal restores its termios), its member words are cleared;
  `STATUS_SUCCESS` without a console too. 38 PROCESS_LIST: output the
  listed attached processes' Windows ids (`u32`), newest attach first,
  only if all fit (else nothing); ReturnLength the attached count. 39
  CREATE_PSEUDO: input 24 bytes: a `COORD` size (both positive), `u32`
  flags (`PSEUDOCONSOLE_INHERIT_CURSOR` 0x1 only), `u64` the input handle,
  `u64` the output handle (each a file or pipe object, the input with read
  access, the output with write access; anything else
  `STATUS_INVALID_PARAMETER`); output the `u64` `HPCON` (0xC0F00000010 +
  16·n). A host PTY, both sides raw, of that size; a console record over
  its slave held by the creator but not attached (its titles wait for the
  first client); with flags 0 the start sequence `ESC [ 2 J ESC [ m ESC [
  H` is written and the shadow is blank at 0,0, with
  `PSEUDOCONSOLE_INHERIT_CURSOR` the cursor is asked on first need; two host
  threads relay the input handle's descriptor to the master and the master
  to the output handle's. 40 RESIZE_PSEUDO: input `u64` `HPCON`, a
  positive `COORD`: the PTY's size, then the record's (buffers of the old
  terminal size take the new one; `WINDOW_BUFFER_SIZE_EVENT` with
  `ENABLE_WINDOW_INPUT`). 41 CLOSE_PSEUDO: input `u64` `HPCON`; without the
  NT-layer lock: `CTRL_CLOSE_EVENT` to the attached processes, at most 5 s
  for them to leave and the master's pending output to be relayed, then the
  relays stop and the master closes (the output pipe's reader sees its
  end). An unknown `HPCON` is `STATUS_INVALID_PARAMETER`. The creator's exit
  closes every pseudoconsole it holds without waiting. 42 RELEASE_PSEUDO
  (D1122): input `u64` `HPCON`; it closes as 41 does once the processes
  attached to it have left, and stays open until a first one attaches.
- **Control-event sources (D654 item 3).** A Ctrl-C byte parsed with
  `ENABLE_PROCESSED_INPUT` raises `CTRL_C_EVENT` in every attached process
  (and ends the waiting line reads with `STATUS_READ_ABORTED`); while
  minwine owns the terminal's input side, each attached process's console
  watcher reads the terminal, so a Ctrl-C typed while nothing reads is
  parsed. A process attached to a console catches `SIGINT` and `SIGHUP`
  (the handler sets an atomic and writes the watcher's eventfd): `SIGINT`
  raises `CTRL_C_EVENT` and `SIGHUP` `CTRL_CLOSE_EVENT`, in that process
  (the kernel signals each process of the terminal's foreground group). A
  process without a console keeps the default actions (D280).
- **`ConsoleFlags`** (`RTL_USER_PROCESS_PARAMETERS` 0x18, D654 item 2): bit
  0 is `SetConsoleCtrlHandler(NULL, TRUE)`'s, set and cleared in place by
  kernelbase; a child starts with its creator's bit 0 (D662 item 1), and
  one created with `CREATE_NEW_PROCESS_GROUP` (0x200) on its creator's
  console with it set (not with a new console, D662 item 2); a process
  started by `minwine run` with 0.
- **`NtReadFile` of a console input handle** is the console's cooked read
  (D652 items 3 and 5): bytes through the input code page; a line starting
  with Ctrl-Z is 0 bytes; the same request, cancels and
  `STATUS_READ_ABORTED` as READ. **`NtWriteFile` of an output handle** is
  WRITE_A's path (D653 item 1); Information every byte.
- **Console handles** (`Object::Console`, input or output): `\??\CON`
  (read access the input, write the output, both or neither
  `STATUS_INVALID_PARAMETER`), `\??\CONIN$`, `\??\CONOUT$` (any access,
  share and disposition), `\Device\ConDrv\CurrentIn`, `CurrentOut`,
  `Console` (as `CON`); Information 0. Without a console every name is
  `STATUS_INVALID_HANDLE`. `NtQueryObject`: `File`, `\Device\ConDrv`.
  `FileFsDeviceInformation`: 0x50, characteristics 0x20000. Position
  information 0 (and settable); every other file class
  `STATUS_INVALID_DEVICE_REQUEST`. `NtFlushBuffersFile`: success on an input
  handle, `STATUS_INVALID_HANDLE` on an output handle. Waits: an output
  handle is signalled; an input handle while a record is queued or the
  terminal has unread bytes (D652 item 4), through an engine event the
  process's console watcher thread keeps. Inherited as record kind 14 (`u8`
  0 for input, 1 + the screen buffer's slot for output); the child's copy
  is a new handle object, with its own short-read remainder (D660), naming
  the same screen buffer. `\??\CONOUT$` opens the active screen buffer.
- **The process's console.** At start, each host std descriptor that is
  the first terminal among 0 to 2 becomes a console handle at its std
  handle value (4, 8, 12), access `FILE_GENERIC_READ | FILE_GENERIC_WRITE`,
  inheritable; `minwine run --console=none` keeps D57's model. Its
  `RTL_USER_PROCESS_PARAMETERS.ConsoleHandle` is `CONNECTION_MARKER`
  (0x434F4E53), a value never a handle (tag bits set, past every table);
  NULL without a console. A child created without `CREATE_NEW_CONSOLE`,
  `DETACHED_PROCESS` or `CREATE_NO_WINDOW` attaches to its creator's
  console, and a child with a pseudoconsole attribute to that one (D655):
  bootstrap section 10 (optional) holds the record's and the terminal's
  descriptor indices (`0xFFFFFFFF`: a headless console), the record version
  (5), the child's console process group (D654 item 3: its own Windows id
  with `CREATE_NEW_PROCESS_GROUP`, else its creator's; the console's first
  process is in group 0, no group) and `u32` flags (bit 0: a console of the
  child's own, a pseudoconsole: the creator's console handles name nothing
  in it, its titles become the child's image path, and each NULL std handle
  gets a new inheritable console handle). A child created with
  `CREATE_NEW_CONSOLE`, or `CREATE_NO_WINDOW` without `DETACHED_PROCESS`,
  has no section and makes a new console of its own at its start (output
  mode 0x3 for `CREATE_NO_WINDOW` alone; headless unless
  `MINWINE_NEW_CONSOLE_TERMINAL` names a terminal command), as its first
  process, its NULL std handles filled the same way; `DETACHED_PROCESS`
  has none.
- **The console record** (`crates/nt-layer/src/console.rs`): a memfd of
  67 334 144 bytes mapped `MAP_SHARED` (sparse: only the cells a buffer
  uses are touched), magic `MWCONSL1`, version 5, a robust process-shared
  mutex at 64; the input mode, the active buffer's slot, code pages, the
  output-side owner flag, the terminal's SGR state (and the main screen's),
  the cursor-known flag, the input-side owner flag (160), the next attach
  sequence number (164), a new console's flags (168: 1 titles pending, 2 an owned PTY whose sides stay minwine's), the terminal's
  last size, title lengths, the
  termios saved flag and owner and the attached count from 128; the input
  queue's head and length, the Ctrl-C count, parked cursor reports and the
  VT parser's pending bytes from 196; the saved termios at 320; 256
  attached (Windows id, host id) pairs at 512, their start times (`u64`
  clock ticks) at 2560, their console process groups (`u32`) at 4608 and
  their pending control events (`u32`, bit `1 << event`, bit 31 a wake
  without an event; a shared futex word, set and taken atomically, cleared
  when the slot is freed or taken) at 5632, their attach sequence numbers
  (`u32`, the process list's order) at 6656; the title and the original title, 32767 units
  each, from 8192; the input queue, 4096 `INPUT_RECORD`s, from 139264; 8
  screen-buffer slots of 256 bytes from 221184 (flags, handle references,
  mode, size, window, cursor, cursor size and visibility, attribute,
  `DECSC` state, an A write's unfinished bytes, the VT parser's state and
  up to 64 units, the stored row of row 0); their cells from 225280, 2 097
  152 words (`u16` character, `u16` attribute) per slot, rows of the
  buffer's width. Host-only; never mapped into a guest.
- **The terminal's state** (D652 item 1): untouched until a process first
  uses console input; then saved once in the record and its input side made
  raw (`ICANON`, `ECHO`, `ECHONL`, `IEXTEN`, `ISIG`, `ICRNL`, `INLCR`,
  `IGNCR`, `ISTRIP`, `IXON` off, `VMIN` 1, `VTIME` 0). The last attached
  process to detach restores it; each process that took it restores it on
  its fatal-signal and panic paths (one `tcsetattr`). `SIGWINCH` signals the
  console watcher's eventfd. The output side (D653 item 2: `OPOST` off) is
  taken with the input side and at the first output SET_MODE, and restored
  with it from the same saved termios. The cursor query (never made by a
  write) turns `ICANON` and `ECHO` off for at most 200 ms and puts them
  back.

## M9 UI languages (Task 41 slice 2, D666, D667)

- **State.** ntdll keeps it (`guest-dlls/ntdll/src/uilang.rs`; the rules
  are `crates/rtl/src/uilang.rs`'s). The install language is
  `HKLM\…\Control\Nls\Language` `InstallLanguage`, the user's the first
  installed one of HKCU `Control Panel\Desktop` `PreferredUILanguages` and
  `Desktop\MuiCached` `MachinePreferredUILanguages`, both read once per
  process. en-US is the one installed UI language. The process list is
  ntdll's, under the PEB lock.
- **TEB fields** (offsets from phnt, checked as D31 says): `PreferredLanguages`
  (0x17D0) is the thread's list, `UserPrefLanguages` (0x17D8) and
  `MergedPrefLanguages` (0x17E0) the user and merged lists a merged query
  fills, `MuiImpersonation` (0x17E8) a ULONG it sets to 1. Each list is a
  block of the default process heap with 26100's size (94, 16 and 214
  bytes, native run r1); inside, minwine's layout: a USHORT count, then
  the LANGIDs. A list is replaced by allocating its new block before
  freeing the old one. `RtlCleanUpTEBLangLists` frees the three and clears
  the four fields; `RtlExitUserThread` calls it.
- **Setters.** ntdll exports `RtlSetThreadPreferredUILanguages(Flags,
  Languages, NumLanguages)`, `RtlSetThreadPreferredUILanguages2(..., Snapshot)`,
  `RtlRestoreThreadPreferredUILanguages(Snapshot)` (BOOLEAN, TRUE),
  `RtlSetProcessPreferredUILanguages(Flags, Languages, NumLanguages)` and
  `RtlGetThreadLangIdByIndex(Flags, Index, LangId, Count)`, with the ABI
  native run r2 fixed (D668 item 4); kernelbase's `Set*` and `Restore*`
  functions call them. A snapshot is the previous list's block (an empty
  block when there was none). The `Rtlp*UILanguage*` helpers,
  `LdrRscIsTypeExist`, `LdrSetMUICacheType` and `Nt/ZwGetMUIRegistryInfo`
  are `wontfix` and not exported (D668 item 6).
- **The NT calls** `Nt{Query,Set}DefaultUILanguage`,
  `NtQueryInstallUILanguage`, `NtFlushInstallUILanguage` and
  `NtIsUILanguageComitted` are handled in ntdll; no gate call is added.
- **kernel32's own entries.** Where kernel32 runs kernelbase's function of
  the same name, its export is an assembly label `k32_<name>` that jumps
  through kernel32's import (`exports.def`: `<name> = k32_<name>`); a Rust
  function of that name would be the import's own symbol.
  `EnumUILanguagesA`, `EnumLanguageGroupLocalesA` and
  `NotifyUILanguageChange` are kernel32's code. shlwapi's
  `GetAcceptLanguagesA/W` are the same kind of label (`shlwapi_<name>`) at
  ordinals 14 and 15, comctl32's `GetMUILanguage`/`InitMUILanguage` labels
  at 38 and 84 (0 until `InitMUILanguage` sets a value, then that value,
  D668 item 5).
- **version.dll** is a guest DLL at `0x3FF8_1D00_0000` holding two
  forwarders, `VerLanguageNameA/W` to `KERNEL32` at ordinals 14 and 15
  (guest-build emits `-export:Name=dll.Func,@N` for a forwarder line with
  an ordinal). Its other functions are not exported.
- **Registry seed level 11** holds the language values r1 shows
  (`docs/registry.md`).

## M9 write watches (D729, D730)

- **`NtGetWriteWatch` = 155** (`Local`, seven arguments: ProcessHandle,
  Flags, BaseAddress, RegionSize, UserAddressArray,
  EntriesInUserAddressArray (`PULONG_PTR`), Granularity (`PULONG`)) and
  **`NtResetWriteWatch` = 156** (`Local`, three arguments: ProcessHandle,
  BaseAddress, RegionSize). ntdll exports both with their `Zw` aliases
  (the same addresses, as on Windows); kernelbase's `GetWriteWatch` and
  `ResetWriteWatch` call them on the current process and return 0, or
  `(UINT)-1` with the last error from the status; kernel32's exports of the
  two are labels of its own that jump to kernelbase's (native run r1: not
  kernelbase's address).
- **Decode.** Nothing is read or checked by `nt_abi::local`; the runtime
  (`runtime::local::get_write_watch`, `reset_write_watch`) checks in the
  native runs' order: `NtGetWriteWatch` size 0 `STATUS_INVALID_PARAMETER_4`,
  flags other than `WRITE_WATCH_FLAG_RESET` (1) `_2`,
  `*EntriesInUserAddressArray` unreadable `STATUS_ACCESS_VIOLATION` and 0
  `_5`, a base above `0x7FFF_FFFE_FFFF` `_3`, the process, the range
  (`BaseAddress` rounded down, `BaseAddress + RegionSize` rounded up to
  pages) in one `MEM_WRITE_WATCH` allocation `_1`, then the three outputs
  probed for writing (`STATUS_ACCESS_VIOLATION`; the array for at most as
  many entries as the range has pages). `NtResetWriteWatch`: size 0 `_3`, a
  kernel base `_2`, the process, the range `_1`. The process is
  `NtCurrentProcess()` only: NULL and every other handle
  `STATUS_INVALID_HANDLE`, the current-thread pseudo handle
  `STATUS_OBJECT_TYPE_MISMATCH`.
- **Results.** The page addresses written since the allocation or the last
  reset, ascending, at most `*EntriesInUserAddressArray`; with the flag,
  exactly those pages are reset. `*EntriesInUserAddressArray` receives the
  number returned, `*Granularity` 4096. Nothing is written or reset on
  failure. The scan runs under the VA manager's lock; the outputs are probed
  and written outside it.
- **`NtAllocateVirtualMemory`.** `MEM_WRITE_WATCH` is taken only with
  `MEM_RESERVE` on private memory; without it, with `MEM_RESET`,
  `MEM_RESET_UNDO`, `MEM_LARGE_PAGES` or an unknown bit
  `STATUS_INVALID_PARAMETER`; `MEM_PHYSICAL` stays `STATUS_NOT_SUPPORTED`.
  A host without write watches refuses it with `STATUS_NOT_SUPPORTED` and
  the diagnostic `MEM_WRITE_WATCH refused with STATUS_NOT_SUPPORTED: this
  host gives no write watches (<reason>)`.
- **Host.** One userfaultfd per process, opened at the first watched
  allocation with `UFFD_USER_MODE_ONLY | O_CLOEXEC` and
  `UFFD_FEATURE_WP_ASYNC | UFFD_FEATURE_WP_UNPOPULATED`, and one
  `/proc/self/pagemap` descriptor for `PAGEMAP_SCAN` (`sys::write_watch`).

## M9 gdiplus.dll (D744, D746)

- **The DLL.** `gdiplus.dll` is a guest DLL at `0x3FF8_2600_0000`
  importing ntdll, kernelbase and gdi32. It exports the 35 flat-API
  functions SumatraPDF 3.6.1 reaches and D746's five (`guest-dlls/gdiplus/exports.def`);
  every other gdiplus export is absent (D54, D735). It is no longer on
  `docs/absent-dlls.txt`. D1623 has 222 functions in all.
- **Objects.** A GDI+ pointer (`GpGraphics*`, `GpImage*`, `GpBrush*`,
  `GpPen*`, `GpFont*`, `GpStringFormat*`) is the address of a process-heap
  block whose first `u32` is a tag naming its kind
  (`guest-dlls/gdiplus/src/objects.rs`): graphics 96 bytes since D746 (tag, page
  unit, resolution, compositing quality, then a `GpTarget`), image 40,
  solid fill 8, pen 16, font 100 (tag, hole, LOGFONTW), string format 24.
  `GdipAlloc` blocks are process-heap blocks too. `NotificationHook` and
  `NotificationUnhook` are gdiplus's own functions, not exports.
- **The bridge.** New `GDI_DC` (109) selectors; floats travel as `f32`
  bits in a slot's low half:
  - `GP_FILL` (32) `[target*, argb, x, y, width, height]`;
  - `GP_LINE` (33) `[target*, argb, width (device pixels), x1, y1, x2, y2]`;
  - `GP_STRING` (34) `[target*, string*]`;
  - `GP_PNG` (35) `[bits*, stride (signed), width, height, format, out*,
    capacity]`: the encoded size; the bytes are written when they fit.
  - D746: `GP_LINE` (33) is `[target*, argb, width, x1, y1, x2, y2,
    world]`, the width in world units when `world` is 1 (a World pen),
    else in device pixels; `GP_ELLIPSE` (36) `[target*, argb, x, y,
    width, height]`; `GP_FRAME` (37) `[target*, argb, pen width, x, y,
    width, height, world]`.
  `GpTarget` (`nt_types::window`, 80 bytes since D746): `hdc` 0, `bits` 8,
  `stride` (i64) 16, `width` 24, `height` 28, GDI+ `format` 32,
  `smoothing` 36, `compositing` 40, `text_hint` 44, `scale` (f32, device
  pixels per page unit) 48, the world transform `m11`, `m12`, `m21`,
  `m22`, `dx`, `dy` (f32, GDI+'s Matrix elements, world to page) 52 to
  72, hole 76. A nonzero `hdc` draws on the DC's surface through its
  clip and mapping; otherwise the bitmap's rows in guest memory are
  written. `GpString` (64 bytes): `text` 0, `length` 8, `logfont`
  (LOGFONTW*) 16, the layout rectangle `x`, `y`, `width`, `height` (f32)
  24 to 36, `flags` 40, `align` 44, `line_align` 48, `trimming` 52,
  `argb` 56, hole 60 (`options` since D1623). Errors are Win32 codes that gdiplus maps to
  `Status`: 120 `NotImplemented` (a layout minwine refuses), 87 and 998
  `InvalidParameter`, 8 `OutOfMemory`, others `GenericError`. Like every
  `GDI_DC` call they give the thread a message queue.
- **D1623's additions.** `GpTarget` has 96 bytes: InterpolationMode at 76, the
  clip's HRGN (device pixels, 0 for none) at 80, PixelOffsetMode at 88. A fill
  with a texture has `[bits*, matrix*, wrap]` in slots 9 to 11 of `GP_FILL`,
  `GP_ELLIPSE`, `GP_POLYGON` and `GP_STRING`. New selectors, from 256 on because
  51 to 255 are other functions': `GP_POLYGON` (256) `[target*, argb, points*,
  count, winding]`; `GP_MEASURE` (257) `[target*, string*, out*]`; `GP_FAMILY`
  (258) `[name*, units, out*]`; `GP_ADD_FONT` (259) `[bytes*, length, names*,
  room]`; `GP_DECODE` (260) `[bytes*, length, out*]`; `GP_TAKE` (261) `[token,
  rows*, stride, palette*]`; `GP_CONVERT` (262) `[from*, to*]`; `GP_IMAGE` (263)
  `[target*, bits*, rects*]`. Their structures, `GpMeasure`, `GpFamily`,
  `GpPicture` and `GpBits`, are in `nt_types::window`.
- **gdi32's CreateDIBSection over a file mapping** (D744 §9): gdi32 maps a
  read-write view (`NtMapViewOfSection`, `ViewShare`, from the 64 KiB
  granularity below `dwOffset`) and passes the bits, `hSection` and
  `dwOffset` to op 50; GetObject's DIBSECTION reports `dshSection` and
  `dsOffset`; when the host hands the bits back, gdi32 unmaps the view
  (`NtUnmapViewOfSection`) instead of freeing pages.

## M9 usp10.dll (D752)

- **The DLL.** `usp10.dll` is a guest DLL at `0x3FF8_2800_0000` importing
  ntdll alone. It exports the seven Uniscribe functions OpenTTD 15.3
  calls (`ScriptItemize`, `ScriptShape`, `ScriptPlace`, `ScriptLayout`,
  `ScriptBreak`, `ScriptGetLogicalWidths`, `ScriptFreeCache`,
  `guest-dlls/usp10/exports.def`); every other usp10 export, the
  `ScriptString*` family included, is absent (D54, D735). It is no longer
  on `docs/absent-dlls.txt`.
- **Structures** (`nt_types::abi`, D752 §2, checked against clang's record
  layouts in `docs/m9-evidence/task46-usp10/`): `SCRIPT_STATE` (2 bytes),
  `SCRIPT_ANALYSIS` (4: a WORD of bit fields, then the state at 2),
  `SCRIPT_ITEM` (8: `iCharPos` 0, the analysis at 4), `SCRIPT_CONTROL`
  (4), `SCRIPT_VISATTR` (2), `SCRIPT_LOGATTR` (1), `GOFFSET` (8), `ABC`
  (12). Bit fields are their storage word's bits from bit 0 in
  declaration order.
- **eScript** is minwine's numbering (D752 §3): 0 `SCRIPT_UNDEFINED`,
  script *n* the *n*-th of the 178 ISO 15924 codes of unicode-script 0.5.9
  in ASCII order (Arab 4, Hebr 54, Latn 75, Zinh 176, Zyyy 177, Zzzz 178);
  a later script goes after the last, so a number never moves. Windows'
  numbers are not reproduced; programs compare `eScript` values only with
  each other and with `SCRIPT_UNDEFINED`.
- **The script cache** (`SCRIPT_CACHE`) is the address of a process-heap
  block of 100 bytes: the tag `mwUSPsc1` (8 bytes), then the LOGFONTW of
  the DC's current font when the cache was made. `ScriptFreeCache` clears
  the tag before freeing it.
- **Operation 117** (`nt_types::window::UNISCRIBE`, `[selector, ...]`),
  usp10's; like the power, network and audio operations it does not make
  the thread a GUI thread. The value is the HRESULT; the bridge error is
  set only when a guest buffer cannot be read or written (998, which usp10
  answers with `E_INVALIDARG`); counts are `int`s, at most 2^24
  (`E_OUTOFMEMORY` above). Selectors (`nt_types::window::uniscribe`; a
  pointer of 0 is NULL where marked):
  - 0 `FONT` `[hdc, LOGFONTW out*]`: the DC's current font, for a new
    cache; `E_INVALIDARG` for a handle that is not a DC;
  - 1 `ITEMIZE` `[chars*, count, max items, control* (0), state* (0),
    items out*, count out* (0)]`;
  - 2 `SHAPE` `[LOGFONTW*, chars*, count, max glyphs, analysis*, glyphs
    out*, clusters out*, visual attributes out*, count out*]`;
  - 3 `PLACE` `[LOGFONTW*, glyphs*, count, visual attributes*, analysis*,
    advances out*, offsets out* (0), ABC out* (0)]`;
  - 4 `BREAK` `[chars*, count, logical attributes out*]`;
  - 5 `LAYOUT` `[count, levels*, visual-to-logical out* (0),
    logical-to-visual out* (0)]`;
  - 6 `LOGICAL_WIDTHS` `[analysis*, chars, glyphs, glyph widths*,
    clusters*, widths out*]`: `S_OK` whatever is given.
  Another selector is ERROR_INVALID_PARAMETER (87). `E_PENDING` is the
  DLL's own (no cache and no DC): the host never answers it.
- **Placement** (D752 §6): the host keeps the last 64 shaping results
  (face, size, style, glyphs, `fRTL` and `fLogicalOrder`); `PLACE` answers
  a match's positions, else each glyph's metric. Values are whole pixels.
  `GOFFSET.du` is in the item's reading direction and `dv` upwards
  (inferred, as HarfBuzz's Uniscribe backend reads them).

## M9 comdlg32.dll and winspool.drv (D753)

- **The DLLs.** `comdlg32.dll` is a guest DLL at `0x3FF8_2900_0000`
  importing ntdll, kernelbase, user32, gdi32, combase, shell32 and
  winspool; it exports the fourteen functions of
  `guest-dlls/comdlg32/exports.def` by name. `winspool.drv` is a guest DLL
  at `0x3FF8_2A00_0000` importing ntdll alone; its seven exports carry
  Windows' ordinals (10.0.26100.9818), as SumatraPDF imports
  GetDefaultPrinterW by ordinal 203. Neither is on `docs/absent-dlls.txt`.
- **Structures** (`nt_types::abi`, `crates/nt-types/src/abi/commdlg.rs`,
  checked by the `abi_struct!` layouts): `OPENFILENAMEW`/`A` (152 bytes;
  136, `OPENFILENAME_SIZE_VERSION_400`, is accepted too), `OFNOTIFYW` (an
  `NMHDR`, the `OPENFILENAME`, the file), `CHOOSECOLORW` (72),
  `CHOOSEFONTW` (104), `PRINTDLGW` (120), `PRINTDLGEXW` (136),
  `COMDLG_FILTERSPEC` (16), and the vtables of `IFileOpenDialog`,
  `IFileSaveDialog`, `IFileDialogCustomize`, `IFileDialogEvents`,
  `IFileDialogControlEvents`, `IOleWindow`, `IShellItemArray` and
  `IEnumShellItems`. The A structures share the W layouts; their strings
  go through the ANSI code page.
- **CommDlgExtendedError** keeps its value in a TLS slot of comdlg32's
  own, so each thread has its own; the functions set it to 0 when they
  succeed or the user cancels.
- **The dialog object.** A FileOpenDialog or FileSaveDialog is a
  process-heap block whose first three words are the vtables of
  `IFileOpenDialog`/`IFileSaveDialog`, `IFileDialogCustomize` (the
  object's address + 8) and `IOleWindow` (+ 16). DllCanUnloadNow answers
  S_FALSE always (D760). Show returns `HRESULT_FROM_WIN32(ERROR_CANCELLED)`
  (0x800704C7) on Cancel. The result items are comdlg32's own
  `IShellItem`s over a path (a save's file may not exist): `GetDisplayName`
  gives the path for `SIGDN_FILESYSPATH`, `SIGDN_DESKTOPABSOLUTEPARSING`
  and `SIGDN_DESKTOPABSOLUTEEDITING`, a `file:///` URL for `SIGDN_URL` and
  the last component otherwise; `GetAttributes`, `GetParent` and
  `Compare` answer from the path.
- **Registry seed level 12** registers `CLSID_FileOpenDialog`
  `{DC1C5A9C-E88A-4DDE-A5A1-60F82A20AEF7}` and `CLSID_FileSaveDialog`
  `{C0B4E2F3-BA21-4773-8DBA-335EC946EB8B}` under `HKLM\Software\Classes\CLSID`:
  the class name as the default value, `InprocServer32` =
  `%SystemRoot%\System32\comdlg32.dll` (`REG_EXPAND_SZ`) with
  `ThreadingModel` `Apartment`. An older store gains them on load.
- **shell32 items** (amends D348's notes above): an ID list item may now
  be a file (type byte `0x32`) as well as a folder; `SFGAO_FOLDER`,
  `SFGAO_FILESYSTEM` and `SFGAO_READONLY` come from the file's attributes.
  `SHCreateItemFromParsingName` takes drive paths of existing files and
  folders.
- **No printer** (D753 §8, D756): GetDefaultPrinterW fails with
  `ERROR_FILE_NOT_FOUND`; EnumPrintersW succeeds with none at levels 1, 2,
  4 and 5; OpenPrinterW and DeviceCapabilitiesW fail with
  `ERROR_INVALID_PRINTER_NAME`; ClosePrinter, GetPrinterW and
  DocumentPropertiesW with `ERROR_INVALID_HANDLE` (the codes Windows gives
  for a missing printer name and a NULL handle, native run 48380222015).

## M10 vulkan-1.dll's command table (D754)

- **The table** is `nt_types::vulkan::COMMANDS`, generated by `cargo xtask
  vk-gen` from the pinned registry (`vk.xml` 1.4.363, D763) into
  `crates/nt-types/src/vulkan/table.rs`. It has 842 commands: those that
  Vulkan 1.0 to 1.4 or a `vulkan` extension requires, and their aliases.
  The first 677 keep the indexes the 1.3.275 registry gave them (D754).
  An alias has its own entry and origin, with its target's shape.
- **A command's index** is its position in the table, and the
  `command` argument of `MinwineVulkan`. It never changes: the
  generator keeps the committed order and appends a newer registry's new
  commands, and refuses a registry that drops one.
- **A command's shape** is its number of parameters (at most 15) and a
  mask of its `float` parameters (at most 3), its return kind and its
  dispatch kind (from its first parameter). The block the guest passes
  holds `nt_types::vulkan::BLOCK_SLOTS` (16) `u64` slots, one per
  parameter in order: integers and pointers zero-extended, a `float`'s
  bits in the low 32 bits.
- **Syscall 159** `MinwineVulkan(command, block, result)` (Local, slice
  2) runs one command:
  - `command` is the table index: one past the table is
    `STATUS_INVALID_PARAMETER_1`;
  - `block` points to the 16 slots, which the decode copies in: NULL or
    unreadable is `STATUS_ACCESS_VIOLATION`;
  - `result` is a writable `u64` that receives the command's `rax`
    (a `VkResult` sign-extended from 32 bits, a `VkBool32`, a
    `VkDeviceAddress`, a function's answer; 0 for `void`);
  - `STATUS_SUCCESS` means the command ran, whatever its `VkResult`. A
    pointer the host reads or writes for minwine's own rules (a create
    info, a count, an output handle, a copied `pNext` node) that faults
    is `STATUS_ACCESS_VIOLATION`; a dispatchable handle the host never
    returned, or a command the host's loader lacks, is
    `STATUS_INVALID_HANDLE`. On either, `result` is unwritten and the
    DLL's thunk answers the failure value of the command's return kind
    (D761, minwine's rule: Vulkan leaves an invalid handle undefined):
    `VK_ERROR_UNKNOWN` for a `VkResult`, `VK_FALSE` for a `VkBool32`, 0
    for a `uint64_t` or device address, NULL for a function pointer. A
    `void` command's failure is logged once per command.
  - Pointers passed through to the driver unread (every `vkCmd*`
    pointer, `pPhysicalDevices`, `ppData`, the `pNext` tail past the
    copied nodes) are not checked. A bad one faults in the driver, in
    host code, and ends the process; the fault handler first writes a
    line naming the command (D761, an exception to invariant 2).
  - The command runs on the calling thread's host gate stack, 8 MiB
    above a 1 MiB guard region (D761): the driver may compile pipelines
    with LLVM there.
- **The guest DLL** `vulkan-1.dll` (image base `0x3FF8_2B00_0000`; it
  imports from ntdll and kernelbase only, for the shader cache folder per
  GPU of D948) is `guest-dlls/vulkan-1`. Each command is a thunk generated
  into `src/thunks.rs` (`extern "system"`, one typed parameter per
  argument): it fills a block on its stack and makes the call. It
  exports the core commands of Vulkan 1.0 to 1.4 and those of
  `VK_KHR_surface`, `VK_KHR_swapchain`, `VK_KHR_display`,
  `VK_KHR_display_swapchain` and `VK_KHR_win32_surface` (258 names,
  `exports.def`, also generated). `vkGetInstanceProcAddr` and
  `vkGetDeviceProcAddr` ask the host, which answers a command's index
  plus 1 or 0; the DLL returns that command's thunk (the exported
  function for an exported name) or NULL.
- **`vkCreateDevice`** (D948) is the generated thunk wrapped by `lib.rs`:
  after a device is created, a set `VKD3D_SHADER_CACHE_PATH` is pointed
  at `<base>\<vendor>-<device>` (the GPU's Vulkan ids in lowercase hex, at
  least 4 digits each), a folder created if needed, so vkd3d-proton keeps
  one cache file per GPU. `<base>` is the value found before the first
  device, or one the program set since; the value set is `<base>`
  itself when the folder cannot be made or the path would pass 259
  characters. An unset or empty variable stays as it is.
- **The host's rules** are the `vulkan` crate's `engine`, over
  `sys::vulkan`:
  - the procedure addresses: with a NULL instance, the five global
    commands only; through an instance, a command whose extension is not
    hidden and that the host has; through a device, a device-level
    command the host has;
  - the version (`vkEnumerateInstanceVersion`,
    `VkPhysicalDeviceProperties.apiVersion` and its `2` form) at most
    1.4.363;
  - the extensions: the host's, filtered (D754 "Filtering"), and
    `VK_EXT_debug_utils` whatever the host has (D1086); no layers
    (an enumeration with a layer name is `VK_ERROR_LAYER_NOT_PRESENT`);
  - `vkCreateInstance` and `vkCreateDevice` refuse a layer
    (`VK_ERROR_LAYER_NOT_PRESENT`) or an extension not offered
    (`VK_ERROR_EXTENSION_NOT_PRESENT`) and pass the host a copy of the
    create info: the extension names rewritten, the callback structures
    taken out of the `pNext` chain (nodes up to the last one removed are
    copied by the generated sizes; an unknown structure before a removed
    one is `VK_ERROR_INITIALIZATION_FAILED`), no layers, no allocator;
  - every other command's `pAllocator` slot is passed as NULL;
  - `VK_EXT_debug_utils` (D1086): names, tags and labels go to the host
    when it has the extension, else succeed without effect. A messenger is
    a number minwine gives out; it never fires, and it never reaches the
    host. The commands exist for an instance that enabled the extension;
  - the physical devices and their groups: the display's card (D825)
    first, the others in the host's order (D1086);
  - the handles that lead to a table are recorded when the host returns
    them (instances, physical devices from either enumeration, devices,
    queues, command buffers) and dropped with their owner;
  - Win32 surfaces (slice 3, D754 §1): see the next item.
- **Win32 surfaces** are Wayland surfaces on the SDL window's own
  `wl_surface` (D754 §1):
  - `VK_KHR_win32_surface` is offered when the host has `VK_KHR_surface`
    and `VK_KHR_wayland_surface`; enabling it enables the Wayland one on
    the host. Its two commands are reached through an instance that
    enabled it; otherwise `vkCreateWin32SurfaceKHR` is
    `VK_ERROR_EXTENSION_NOT_PRESENT` and the presentation query
    `VK_FALSE`.
  - `vkCreateWin32SurfaceKHR` reads `hwnd` and asks the runtime to
    acquire the window (`runtime::wsi`): a live top-level window of this
    process with a native window of its own (not message-only, not a
    popup), else `VK_ERROR_INITIALIZATION_FAILED`. The SDL owner thread
    destroys the window's framebuffer, stops presenting GDI's frame and
    answers its `wl_display`, `wl_surface`, pixel size, scale and
    minimized state (`video::Command::WsiAcquire`, six `u64`s). The host
    then calls its `vkCreateWaylandSurfaceKHR` and records the surface
    with the window's token; a failure releases the window.
  - `vkDestroySurfaceKHR` is forwarded, then releases the token. The last
    release gives the window back to GDI (`WsiRelease`, its frame marked
    whole and presented) or, for a window `DestroyWindow` destroyed
    meanwhile, destroys the native window, which `DestroyWindow` only hid.
  - A window's acquisition, its release and `DestroyWindow` take turns
    (D761): each decides and makes its round trip to the owner thread
    before the next starts. The owner thread only hides a window WSI
    holds when asked to destroy it, and destroys it at its release.
  - Destroy and free commands forget their handles before the driver
    frees them; `vkDestroyInstance` and `vkDestroyDevice` forget the
    surfaces (releasing their windows) and swapchains under them (D761).
  - The owner thread's size, state and display events move the window's
    snapshot (`Wsi::observe`, before the events reach the queues). A
    stale token (the window destroyed) makes the capability, format,
    present-mode, support, present-rectangle and device-group queries,
    `vkCreateSwapchainKHR`, `vkCreateSharedSwapchainsKHR`, both acquires
    and `vkQueuePresentKHR` `VK_ERROR_SURFACE_LOST_KHR`, before the
    driver (the present too since D761: nothing is presented, and the
    stale swapchains' `pResults` entries say so).
  - The capabilities' `currentExtent`, `minImageExtent` and
    `maxImageExtent` (in `VkSurfaceCapabilitiesKHR` and its `2KHR` and
    `2EXT` forms) are the snapshot's pixel size, (0, 0) while minimized.
  - `VK_PRESENT_MODE_IMMEDIATE_KHR` is always among the present modes
    (D1086). When the host's surface lacks it, the host gets `MAILBOX`,
    else `FIFO`, in copies of the program's structures, wherever one names
    a mode; the lists of compatible and low-latency modes have `IMMEDIATE`
    where they have that stand-in.
  - A swapchain whose `imageExtent` is not that size is made, and every
    acquire on it is `VK_ERROR_OUT_OF_DATE_KHR` before the driver; with a
    side of 0, or over 16384, the creation is that error (D1096).
  - A swapchain is recorded with the snapshot's size generation. Acquiring
    on it once the generation moved
    is `VK_ERROR_OUT_OF_DATE_KHR` before the driver; `vkQueuePresentKHR`
    presents, then turns each moved swapchain's result (and the call's,
    when the host's is not an error) into `VK_ERROR_OUT_OF_DATE_KHR`.
  - On a compositor without `wp_fifo_v1`, a FIFO present to a window that
    the compositor does not draw is `VK_ERROR_OUT_OF_DATE_KHR` before the
    driver, and the host gets `MAILBOX`, else `IMMEDIATE`, for the FIFO
    modes of the next swapchain, until the window is drawn (D1090).
    `vkWaitForPresentKHR` and `vkWaitForPresent2KHR` end when that is found.
  - A present that the engine refuses still waits for its semaphores and
    signals its fences (D1090).
  - `vkGetPhysicalDeviceWin32PresentationSupportKHR` is the host's
    `vkGetPhysicalDeviceWaylandPresentationSupportKHR` on SDL's global
    `wl_display` (fetched when an instance enables the extension, kept
    once known), `VK_FALSE` without one.
- **Without a host loader** `vkCreateInstance` is
  `VK_ERROR_INCOMPATIBLE_DRIVER`, the enumerations are empty and
  `vkEnumerateInstanceVersion` answers 1.4.363.

## M11 Vulkan Win32 external handles (D938)

`vulkan-1.dll` serves `VK_KHR_external_memory_win32`,
`VK_KHR_external_semaphore_win32` and `VK_KHR_external_fence_win32` (spec
version 1 each) over the host driver's `VK_KHR_external_memory_fd`,
`VK_KHR_external_semaphore_fd` and `VK_KHR_external_fence_fd`. No new NT
call: the gate's `MinwineVulkan` (syscall 159) serves them.

- **Offered** in `vkEnumerateDeviceExtensionProperties` when the host
  driver lists the fd counterpart; `vkCreateDevice` enables the fd one in
  its place. The fd extensions, dma-buf and `SYNC_FD` stay hidden.
- **Handle types**: memory's `OPAQUE_WIN32` (0x2), `OPAQUE_WIN32_KMT`
  (0x4), `D3D11_TEXTURE` (0x8), `D3D11_TEXTURE_KMT` (0x10), `D3D12_HEAP`
  (0x20) and `D3D12_RESOURCE` (0x40) are the host's `OPAQUE_FD` (0x1);
  `HOST_ALLOCATION` and `HOST_MAPPED_FOREIGN_MEMORY` pass. A semaphore's
  `OPAQUE_WIN32`, `KMT` and `D3D12_FENCE` (0x8), and a fence's
  `OPAQUE_WIN32` and `KMT`, are `OPAQUE_FD`. Answers (the external
  properties queries, `VkExternalImageFormatProperties`) give the guest
  every type served over `OPAQUE_FD`; a type it was not offered is
  unsupported (zero properties, `VK_ERROR_FORMAT_NOT_SUPPORTED` for an
  image format).
- **Rewritten structures**: `VkExportMemoryAllocateInfo`,
  `VkExternalMemory{Buffer,Image}CreateInfo`,
  `VkExport{Semaphore,Fence}CreateInfo`,
  `VkPhysicalDeviceExternalImageFormatInfo` (handle types);
  `VkExport*Win32HandleInfoKHR` (recorded, taken out of the chain);
  `VkImportMemoryWin32HandleInfoKHR` (becomes `VkImportMemoryFdInfoKHR`
  with a copy of the object's descriptor); `VkD3D12FenceSubmitInfoKHR`
  (becomes `VkTimelineSemaphoreSubmitInfo`, the same layout). A semaphore
  exported as a D3D12 fence is created as a timeline semaphore.
- **An NT handle** (`vkGet*Win32HandleKHR` for a non-KMT type) is a
  handle-table object of type `DxgkSharedResource` (memory) or
  `DxgkSharedSyncObject` (semaphores, fences), made on the first request
  from the host's `vkGet*FdKHR` and owning that descriptor; later requests
  open more handles to it. Access: the `dwAccess` asked, `GENERIC_ALL`
  when none; generic rights map to `READ_CONTROL | SYNCHRONIZE` (read),
  `READ_CONTROL | 1` (write), `READ_CONTROL` (execute), all of
  `STANDARD_RIGHTS_REQUIRED | SYNCHRONIZE | 1`. Inheritable when
  `SECURITY_ATTRIBUTES.bInheritHandle` is set: a child process gets the
  descriptor, the description and the name (bootstrap record 23, D1661),
  also as a duplicate made at its creation. One that is shared with a keyed
  mutex, and a keyed mutex itself, stay in the process: a child created with
  one inheritable fails with `STATUS_NOT_SUPPORTED`, and a duplicate for it
  is NULL. A name goes to
  `\BaseNamedObjects\` with `Global\`, else the session's directory. The
  object lives while a handle refers to it or the exporting Vulkan object
  lives; not waitable.
- **A KMT handle** is `0x4000_0000 + 4n` (bit 30 set, which vkd3d-proton
  takes for a KMT handle), one per object, valid in the process while the
  object lives, and never used again. Not an NT handle. The NT layer gives
  them out, so gdi32's are the same (D1661).
- **Imports** of a handle that names no object of the class, of another
  object type, or a name of nothing, are
  `VK_ERROR_INVALID_EXTERNAL_HANDLE`; a `vkGet*Win32HandleKHR` of a type
  not exported is `VK_ERROR_UNKNOWN`; a name already in use is
  `VK_ERROR_OUT_OF_HOST_MEMORY`.

## M11 D3DKMT's shared objects: MinwineGpuShare (D1661)

`MinwineGpuShare(ULONG Operation, PVOID Block)` (syscall 290) is gdi32's way to
the shared GPU objects of D938. `Block` is eight 64-bit values in both widths
(`nt_types::gpushare`), arguments in and results out from the first one on. An
object is named by two of them: 0 and a handle of the process, or 1 and a global
number (a KMT handle). A kind is 0 for a resource, 1 for a synchronization
object, 2 for a keyed mutex.

| operation | arguments | results |
|---|---|---|
| 0 open | by, value, kind | a new handle; for a resource also its keyed mutex's and its synchronization object's, 0 for none |
| 1 description | by, value, buffer, length | its size; `STATUS_BUFFER_TOO_SMALL` with the size |
| 2 set the description | handle, data, length (at most 4096) | |
| 3 share | address of the handles, count (1, or 3: resource, keyed mutex, synchronization object), root, name, its bytes, attributes, access | an NT handle |
| 4 close | handle, kind | |
| 5 create a keyed mutex | key | handle, global number |
| 6 acquire | handle, key, event or 0 | the fence value of the last release; `STATUS_PENDING` when it is not free, and the event is set at its next release |
| 7 release | handle, key, fence value | |

- A handle to another object is `STATUS_OBJECT_TYPE_MISMATCH`, a global number
  of nothing `STATUS_INVALID_PARAMETER`, a name in use
  `STATUS_OBJECT_NAME_COLLISION`.
- **A keyed mutex** is a handle-table object of type
  `DxgkSharedKeyedMutexObject` (recalled, not observed).
- **gdi32's D3DKMT handles** of resources, synchronization objects and keyed
  mutexes are `0x8000_0000 |` the process's handle. Those of adapters and devices
  stay in gdi32's own table.
- **`D3DKMTEscape`** with type `0x8000_0000` and a resource in `hContext` sets the
  resource's description to the private driver data. It is an agreement of the
  pinned DXVK and vkd3d-proton with what stands in for the kernel, and not
  Windows'.

## M10 direct Vulkan calls (D827, D830)

`vulkan-1.dll` calls a device command's host driver function itself, on
the guest thread's stack and without the gate, when the host has published
that function. Everything else takes syscall 159 as above.

- **The directory** is the host's `nt_types::vulkan::FastDevices`: four
  slots (`FAST_SLOTS`), each a dispatch key and the address of a table of
  `COMMANDS.len()` words, one host function address per command index (0:
  take the gate). `MinwineVulkan(FAST_DEVICES = 0xFFFF, block, result)`
  writes its address to `result` (0 when there is none); the DLL asks once
  per process. The host writes a table before its key (release) and keeps
  every table for the process's life; a fifth live device keeps the gate
  for everything.
- **A dispatch key** is the first word of a device, queue or command
  buffer handle: the Vulkan loader's pointer to the device's dispatch
  table, which the loader-driver interface puts there. `vkCreateDevice`
  publishes the device's key; `vkDestroyDevice` and `vkDestroyInstance`
  withdraw it before the driver destroys the device.
- **What is published**, decided from the command table alone
  (`vulkan::engine::path`): every command whose first parameter is a
  device, a queue or a command buffer and that the gate would forward
  unchanged: not one the engine serves itself (its intercepts:
  `vkGetDeviceProcAddr`, `vkGetDeviceQueue(2)`, `vkDestroyDevice`, the
  command pool and command buffer allocation commands, the swapchain
  commands, `vkQueuePresentKHR`), not one that returns a function pointer,
  not one routed other than to the host as it is (`extensions::route`:
  debug markers, external memory and semaphore handles, CUDA,
  AMDX), not a window-system command (swapchain, surface, display,
  present, low latency, HDR metadata), and not one that may run a
  compiler or similar deep driver work on the calling thread
  (`engine::driver_work`: every `vkCreate*Pipelines*`,
  `vkCreateShaderModule`, `vkCreateShadersEXT`,
  `vkCreatePipelineBinariesKHR`, `vkCreateCuModuleNVX`,
  `vkCompileDeferredNV`, `vkDeferredOperationJoinKHR`, the shader
  disassembly queries `vkGetPipelineExecutableInternalRepresentationsKHR`
  and `vkGetShaderInfoAMD`, and the host builds and copies of
  acceleration structures and micromaps). Those keep the gate's 8 MiB
  host stack (D761 §1): a direct call runs on the guest thread's stack,
  whose reserve the program chooses. The device's own
  `vkGetDeviceProcAddr` answers the address, for the commands the device
  enabled; a NULL answer leaves the word 0. The six debug_utils label
  commands are published too: without a host function the gate serves them
  (D1086), while object names and tags always take it. On a pinned 1.4.363
  registry 597 of the 842 commands may be published; the 245 others always take
  the gate, among them every global, instance and physical-device command.
- **A thunk** of a device-level command reads its first argument's first
  word and looks for that key in the directory's slots; a hit and a
  nonzero word make the direct call. A command with a
  `const VkAllocationCallbacks*` parameter calls directly only when every
  such argument is NULL; a non-NULL one takes the gate, which passes the
  host NULL (above). A NULL handle takes the gate. A handle that is not a
  readable pointer faults in the thunk, in guest code, as a guest access
  violation (inferred to match Windows' loader trampolines, which read
  the same word; not observed). A readable handle whose key is not
  published takes the gate (D761's failure values).
- **The TEB block** words `vulkan_call` (`0x1908`) and `vulkan_park`
  (`0x1910`): while a direct call runs, `vulkan_call` is its command index
  plus 1. A park request that arrives meanwhile is deferred: the host sets
  `vulkan_park`, and the thunk, after the call, clears both words and
  makes an `NtYieldExecution` gate call, which parks on its way out. A
  fault while `vulkan_call` is set first writes a line naming the command
  (D761). A thread blocked in a driver wait (`vkWaitForFences`,
  `vkWaitSemaphores`, `vkDeviceWaitIdle`, `vkQueueWaitIdle`) parks when
  the driver returns, the same as one blocked in a gated call, whose park
  is flagged in host code and taken at the gate's exit.
- **Win32 external handles (D938)**: a device that enables
  `VK_KHR_external_memory_win32`, `VK_KHR_external_semaphore_win32` or
  `VK_KHR_external_fence_win32` gets no direct call for `vkQueueSubmit`,
  `vkCreateBuffer`, `vkCreateImage`, `vkAllocateMemory`, `vkFreeMemory`,
  `vkCreateSemaphore`, `vkDestroySemaphore`, `vkCreateFence`,
  `vkDestroyFence` and `vkGetDevice{Buffer,Image,ImageSparse}MemoryRequirements`
  (their words stay 0): those take the gate, which rewrites their handle
  types. A device without those extensions keeps them direct.
- **`MINWINE_VULKAN_GATE_COUNTS`** (minwine's host environment): set, not
  empty and not `0` or `off`, it counts each command that takes the gate
  (`FAST_DEVICES` excluded) and writes, through the runtime's log when the
  process ends (`NtTerminateProcess` of the current process), one line
  with the total and one per command, most used first:
  `vulkan: gate <count> <name>`. Unset, the gate pays one load per call.

## M11 steamclient64.dll's call (D787, D788, D837)

- **The guest DLL** `steamclient64.dll` (image base `0x3FF8_3300_0000`,
  imports from ntdll only) is `guest-dlls/steamclient64`, installed by
  `minwine run --steam` at `C:\Program Files (x86)\Steam\steamclient64.dll`
  and named there by `HKCU\Software\Valve\Steam\ActiveProcess\SteamClientDll64`,
  which the `steam.exe` helper writes (D837, "Host extensions" above).
  It exports the 41 names of Valve's Windows `steamclient64.dll`
  (`exports.def`, generated) and minwine's own `minwine_dos_file_name`:
  `WCHAR *__cdecl (const char *unix_path)`, the path's DOS name in a block of
  the process heap that the caller frees, or NULL (D1611). Its interface objects are 16 bytes, the
  vtable then the host object, in a fixed pool of 256; each vtable slot is
  a thunk generated from `api/steam/interfaces.txt` (`cargo xtask
  steam-gen`) that fills a block and makes one Steam extension call.
- **The table** is `steam_abi::INTERFACES` (generated): per
  interface version its vtable length and its named slots, each with its
  Linux slot, conversion (`Forward`, `Refuse`, `CallbackCheck`,
  `Unbridged`, `WarningHook`, `ActionEvent` and those below), return kind and argument kinds (`Int`,
  `Ptr`, `Str`, `FnPtr`, `PathIn`, `PathOut` and those below). An interface's index is
  its position; versions are appended. A slot that is not named, or is
  `Unbridged`, never reaches the host: its thunk logs once and returns 0.
- **The call** is `MinwineExtension(1, op, block, 128, result)` (syscall
  172, D837; syscall 162 `MinwineSteam` until then): `op` one of
  `steam_abi::op`, `block` 16 `u64` slots copied in by the decode (NULL or
  unreadable: `STATUS_ACCESS_VIOLATION`; another size:
  `STATUS_INVALID_PARAMETER`), `result` a writable `u64`; an operation
  past the last is `STATUS_NOT_IMPLEMENTED`.
  - `INIT` (0): slot 0 is 1 when slot 1 holds an app ID. The host sets
    `SteamAppId` in its environment (or removes it), then loads
    `$STEAM_COMPAT_CLIENT_INSTALL_PATH/linux64/steamclient.so`, else
    `~/.steam/sdk64/steamclient.so`, once per process; the first call's
    ID wins. The result is 1. No library: `STATUS_DLL_NOT_FOUND`, and
    every later call too.
  - `CREATE_INTERFACE` (1): slot 0 a version string (at most 63 bytes).
    The result is an object: the interface index in the high 32 bits and
    the host's object number plus 1 in the low 32; 0 when the table lacks
    the version (logged once; the client is not asked) or the client
    answers NULL.
  - `METHOD` (2): slot 0 an object, slot 1 the Windows slot, slots 2 and
    up the arguments after `this`, passed as they are (the guest's
    pointers are host pointers, D89). An object the host never returned,
    or of another interface, is `STATUS_INVALID_HANDLE`; a slot the table
    does not convert `STATUS_NOT_IMPLEMENTED`. `Forward` calls the Linux
    vtable slot (System V); the result is masked by the return kind (`al`
    for `bool`, 32 bits for `i32`/`u32`). An interface return reads the
    version argument first: a version the table lacks is 0 without a call.
    `sret-u64` (MSVC's hidden return pointer, `CSteamID`): the host
    answers the value, the thunk writes it through the pointer and returns
    the pointer. `sret-<n>` (D817, a struct of `n` bytes, at most 64,
    which MSVC returns from an instance method through the hidden
    pointer): the thunk puts the pointer in the block slot after the
    arguments; the host calls the Linux method by the struct's size class
    (`rax` up to 8 bytes, `rax:rdx` up to 16, a host buffer passed before
    `this` above that), writes the `n` bytes, the struct's exact size (13 for
    `GetAnalogActionData`, D1045), at the pointer and answers it; a
    NULL or unwritable pointer is `STATUS_ACCESS_VIOLATION` and the thunk
    zeroes the struct. `Refuse` is logged once and answers 0, without a call:
    only for a technical reason, a deprecated method or one that would destroy
    objects the bridge holds (D1051).
    A forwarded method in `steam_abi::SOCIAL` reaches other people: its first
    call is logged by its name alone (D1046, D1051). `CallbackCheck`
    keeps the guest's function in the guest DLL and passes the host's own in its
    place (NULL stays NULL, D1057). The host's answers what
    `CALLBACKS_HANDLED` said for the callbacks in `steam_abi::ASKED_FOR` (4503,
    4514, 4515, 4516, 4521), and "registered" for any other. `WarningHook`
    (D788) passes one of the host's hook functions, one per such slot, in place
    of the guest's (NULL stays NULL); each message the client sends it is queued
    for `NEXT_CLIENT_CALL`.
    D1043 converts file names. A `PathIn` argument is the guest's `const
    char *` name in UTF-8. The thunk makes it absolute with
    `RtlGetFullPathName_U` on the calling thread, and the block slot holds the
    address of that name in UTF-16, NUL-terminated, at most 32766 units; the
    client gets the host path it names. NULL stays NULL and an empty name
    empty. A name with no host path (a drive that is not mapped, UNC, a
    device, too long) is logged once and the method answers 0 without a call.
    A `PathInArray` argument (D1057, `ISteamHTMLSurface::FileLoadDialogResponse`)
    is a NULL-terminated array of such names. The block slot holds the address of a
    NULL-terminated array of UTF-16 names, and the client gets an array of host
    paths that lives for the call. NULL stays NULL and an empty array empty. Past
    1024 names the method answers 0 without a call.
    A `PathOut(n)` argument is the guest's buffer, whose size in bytes is
    argument `n`. The client writes a host buffer of 4096 bytes, and the guest
    gets the DOS path in UTF-8, cut and NUL-terminated when its buffer is
    short. A `u32` result is the bytes the whole DOS path takes with its NUL,
    whatever fitted, also for a NULL buffer or a size of 0; a `bool` is the
    client's, which is asked with size 0 when the guest gives no room. A call
    that fails leaves the buffer as it was. An `i32` result counts as a `u32`
    does, but a negative one is the client's and stays, and the guest gets the
    string the client left (D1047). A `HostPath` return is the
    client's string: the guest gets its DOS path in UTF-8, in host memory that
    is kept per string and never moves or goes. NULL, and a string that is no
    absolute path, stay as they are. At most 4096 are kept; past that the
    method answers NULL (logged once).
    D915 adds argument kinds and conversions. A `Bool` argument reaches
    the client as 0 or 1, `U8` and `U16` zero-extended. A `Mem(n)`
    argument (a struct of 17 to 64 bytes by value; the guest passes the
    address of its copy, as MSVC does) is read from the guest (NULL or
    unreadable: `STATUS_ACCESS_VIOLATION`, no call) and passed as System V
    passes it: the first five integers after `this` in registers, then
    the struct's eight-byte words and the later integers on the stack in
    argument order. A `MemStruct` argument (D1058,
    `ISteamParties::GetBeaconLocationData`) is the same for a struct of
    `steam_abi::STRUCTS` whose two layouts differ: the client gets its bytes in
    the Linux layout (`SteamPartyBeaconLocation_t`: 16 bytes on Windows with its
    last member, a u64, at 8, and 12 on Linux with it at 4).
    A `Response(kind)` argument (a guest
    `ISteamMatchmaking*Response` object) is replaced by a host object of
    that kind, whose methods queue each call the client makes for
    `NEXT_CLIENT_CALL`; NULL stays NULL. The host object of a server-list
    request lives until `ReleaseRequest` (conversion `ReleaseRequest`),
    a query's until its last call or `CancelServerQuery` (`CancelQuery`);
    either release drops the calls still queued for it, and a request
    that fails (0, or `HSERVERQUERY_INVALID`) frees it at once. At most
    1024 live host objects; past that the method answers 0 without a
    call. `LocalFileChange` (`GetLocalFileChange`) answers the
    client's name; when the path type the client wrote is absolute (1), that
    name is a host path and is given as a `HostPath` return is.
    `ApiCallResult` (D1041, `ISteamUtils::GetAPICallResult`) takes the call
    handle, the guest's buffer, its size, the expected callback id and the
    guest's `bool *pbFailed` in slots 2 to 6, and follows
    `GET_API_CALL_RESULT`'s rules, asking the object's own method.
    D1042 adds floats. An `F32` or `F64` argument is its bits in the block
    slot (an `F32`'s in the low half; the upper is not read); the thunk's
    parameter is a `float` or a `double`, so it is read where MSVC passes it.
    A method with one is called by register class: integers in the registers
    after `this`, floats in `xmm0` to `xmm7`, and what is left of either, with
    a `Mem(n)`'s words, on the stack in argument order (at most nine words).
    An `F32` return is the bits of `xmm0`, and the thunk returns a `float`.
    D1045 adds structs in memory. A `Struct` argument is a pointer to one struct
    of `steam_abi::STRUCTS`, or to as many as the `int` argument `count` says.
    When its two layouts agree the pointer goes to the client as it is.
    Otherwise the client gets an 8-byte aligned host copy in the Linux layout,
    made from the guest's bytes. An `out` struct the client changed is written
    back after the call, whatever the method returned (D1049), with the guest's
    own padding and whatever the client left unwritten. NULL stays NULL, and a
    count of 0 keeps the guest's pointer. Memory the guest cannot read, or a count above
    4096, is `STATUS_ACCESS_VIOLATION` without a call; memory it cannot write is
    the same status after it. `GetDownloadedLeaderboardEntry` is the first
    method with one: `LeaderboardEntry_t` has 32 bytes on Windows and 28 on
    Linux, its last member (u64) at 24 and at 20. `ISteamUGC::GetQueryUGCResult`
    has one whose size follows the interface version (D1049): 9776 bytes
    on Windows and 9764 on Linux up to 016, 9784 and 9772 in 020 and 021.
    A `Key` argument (D1057, the key code of `ISteamHTMLSurface::KeyDown` and
    `KeyUp`) is a Windows virtual-key code; the client gets the X11 keysym that
    the Linux client's browser turns back into it, or 0 when there is none.
    `ActionEvent` (D1044, `ISteamInput::EnableActionEventCallbacks`) keeps the
    guest's function, one per process for every version and object, and passes
    the host's in its place; NULL clears both. Each event is queued for
    `NEXT_CLIENT_CALL`. After a method the description marks `pump` the thunk
    drains that queue: `ISteamUtils::RunFrame` and `ISteamClient::RunFrame`, one
    function of the client (D1054), every kind,
    `ISteamInput::RunFrame` only the action events, and
    `ISteamNetworkingSockets::RunCallbacks`, marked `pump=net-callbacks`, kinds 4
    and 5 (D1052, D1053).
    `NetDebug` (D1052, `ISteamNetworkingUtils::SetDebugOutputFunction`) does the
    same with its second argument, one function per process. `NetConfigSet` and
    `NetConfigGet` (D1052, `SetConfigValue` and `GetConfigValue`) forward, but a
    function in the data goes in as a host function and comes back as the
    guest's own pointer. There is one host function for each pair of a config
    value and a guest function, at most 256 in a process. `SetConfigValue`
    returns 0 uncalled, logged once, for value 206, for a function in a value
    outside `steam_abi::net_config::callback`, past the 256 and for scope 2 (a
    sockets interface). `GetConfigValue` returns -2 for scope 2. Data that
    cannot be read or written is `STATUS_ACCESS_VIOLATION`.
    A `NetOptions(n)` argument (D1053) is an array of `SteamNetworkingConfigValue_t`,
    as many as argument `n` (i32) says: 16 bytes each, the value (i32), its type
    (i32) and 8 bytes of data. With a function (type 5) in it the client gets a copy
    with host functions, by the rules above; a function it may not have makes the
    method answer 0 uncalled. Otherwise the client gets the guest's pointer. More
    than 1024 options, or an array that cannot be read, is
    `STATUS_ACCESS_VIOLATION` without a call.
    An `Object(i)` return (D1053) is an object of interface `i`, which has no
    version string of its own: `CreateFakeUDPPort`'s. `Destroy`
    (`DestroyFakeUDPPort`) forgets the object, then calls the client: the object is
    `STATUS_INVALID_HANDLE` from then on, and its number is given out again.
    `ReleasePipe` (D1054, `ISteamClient::BReleaseSteamPipe`) does so with every
    object asked for on the pipe in its argument, and drops the pipe's current
    callback, then calls the client and gives its `bool`. An object's pipe is the
    argument before the version string of the method that gave it
    (`steam_abi::pipe_of`); SteamClient itself, from `CREATE_INTERFACE`, has none
    and stays. The users of each pipe are numbered from 1, so a game server's
    `HSteamUser` may be the client's number: only the pipe tells them apart.
    Networking messages (D1053) are the client's own, at the client's address.
    `SteamNetworkingMessage_t` has the same offsets on both sides. While the game
    has one, `m_pfnFreeData` (0xB0, unless NULL) and `m_pfnRelease` (0xB8) are
    functions of the guest DLL, `void (SteamNetworkingMessage_t *)`; the host
    methods read and write the client's. The thunks of the receive methods, of
    `SendMessages` and of `AllocateMessage` exchange them, and call the host with
    arrays of their own of at most 64 messages to receive and 16 to send.
  - `RELEASE_THREAD_LOCAL_MEMORY` (3), `IS_KNOWN_INTERFACE` (4),
    `NOTIFY_MISSING_INTERFACE` (5): the client's exports of those names
    (`Steam_IsKnownInterface` is the client's answer, not the table's:
    `SteamAPI_Init` checks every version its SDK lists).
  - `BGET_CALLBACK` (6, D788): slot 0 the pipe, slot 1 the guest's
    `CallbackMsg_t` (`steam_abi::CallbackMsg`, 24 bytes:
    `m_hSteamUser` i32 at 0, `m_iCallback` i32 at 4, `m_pubParam` at 8,
    `m_cubParam` i32 at 16; Linux's, `LinuxCallbackMsg`, is 20 bytes with
    4-byte packing). The result is 0 when the pipe has none, else 1 with
    the message written: its payload is a host buffer, 8-byte
    aligned and writable, in the Windows layout, that stays until
    `FREE_LAST_CALLBACK` of the pipe or its next callback. The payload is
    converted by `m_iCallback` through `steam_abi::CALLBACKS`
    (generated: each struct's members with 8-byte packing for Windows and
    4-byte for Linux); a `callback-size` member is rewritten to the
    Windows size of the callback its `callback-id` member names. An id the
    table lacks, or a size the table does not expect, is passed as the
    client laid it out, logged once per id. A message that cannot be
    written is released on the host and the call is
    `STATUS_ACCESS_VIOLATION`.
  - `FREE_LAST_CALLBACK` (7): slot 0 the pipe; the client's `bool`.
  - `GET_API_CALL_RESULT` (8): slots 0 to 5 the pipe, the call handle,
    the guest's buffer, its size (i32), the expected callback id (i32)
    and the guest's `bool *pbFailed`. When the table has the id and the
    layouts differ, the client writes a host buffer of the Linux size and
    the host writes the Windows bytes to the guest's buffer, in the size it
    asked for (D1049): the first bytes when that is less than the struct's,
    and zeros behind the struct, up to 1024 bytes in all, when it is more. A
    negative size is `STATUS_ACCESS_VIOLATION` without a call. Otherwise the
    client writes the guest's buffer directly (an unknown id logged once),
    and cuts or grows its result by the same rule. The result is
    the client's `bool`. The host buffer's bytes that cannot be written to
    the guest are `STATUS_ACCESS_VIOLATION`; the client has given the result
    by then and gives it only once (D1041).
  - `NEXT_CLIENT_CALL` (9, D788, D915, D1044): slot 0 a guest buffer, slot 1
    its size (more than 24), slot 2 the kinds asked for (bit `1 << kind` each,
    0 for every kind), slot 3 is 1 in a pump's first call and 0 in the ones that
    continue it. A pump makes these calls with one buffer on its stack until
    the result is 0. The result is 1 with the oldest queued call of those kinds
    written: a `steam_abi::ClientCall` header, then `len` bytes at 24 and a
    NUL. The calls of every kind are in one queue, in the order the client made
    them. A record holds at most 1023 bytes.

    | offset | field | what it holds |
    |---:|---|---|
    | 0 | `kind` (u32) | 1 warning hook, 2 response call, 3 action event, 4 networking debug message, 5 networking callback (D1052) |
    | 4 | `arg` (i32) | the severity (1), the method's vtable slot (2), the message's type (4), 0 (3, 5) |
    | 8 | `function` (u64) | the guest function, or the guest's response object (2) |
    | 16 | `len` (u32) | the bytes at 24, without the NUL |
    | 20 | `object` (u32) | 0, or the kind of response object (2): 1 the server list, 2 ping, 3 players, 4 rules, 5 friends (D1058) |

    - Kind 1: the text, cut to the record and to the buffer. Called as `void
      __cdecl (int, const char *)`.
    - Kind 2: a list call's request (u64) and int; the ping answer's 372-byte
      `gameserveritem_t`, passed by reference into the 8-byte aligned buffer;
      a player's score (i32), time (f32, in `xmm3`) and name; a rule and its
      value, each NUL-terminated; a friend's ID (u64 at 0), flag (i32 at 8, 0 or 1)
      and name (at 12, NUL-terminated), called as `void (this, u64, const char *,
      bool)`; nothing for the other methods. Called through
      the object's vtable.
    - Kind 3: `SteamInputActionEvent_t`, 33 bytes, packed to one byte and the
      same on both sides: the controller (u64) at 0, the type (i32, 0 digital,
      1 analog) at 8, the action (u64) at 12; then at 20 the source mode (i32),
      x, y (f32) and `bActive` of an analog action, or `bState` and `bActive`
      of a digital one. Called as `void __cdecl (SteamInputActionEvent_t *)`.
    - Kind 4: the text, cut as kind 1's. Called as `void __cdecl (int, const
      char *)`.
    - Kind 5: the struct of the config value's callback in the Windows layout.
      Called as `void __cdecl (struct *)`.

    Kinds 2, 3 and 5 are written whole or not at all (`STATUS_ACCESS_VIOLATION`
    when the buffer is short). A call of kinds 1, 3 and 4 whose guest function
    was cleared since is skipped; one of kind 5 goes to the function the client
    called. An action event or a networking callback raised inside a bridge call
    is given only to the thread that made that call. The host keeps at most 4096
    calls of each kind and 16384 of kind 2; later ones are dropped and counted in a log
    line. The result is also 0 for a pump that ran 256 calls, those of pumps
    nested in it included, and for a fifth pump nested on a thread.
    `Steam_BGetCallback` drains every kind but 2 on its own thread before it asks
    for a callback and again after (`client_call::WITH_A_CALLBACK`, D1054). Kind 2
    is run by the `RunFrame` methods alone, as in the client: a game server's thread
    asks for callbacks too and never runs the game's response objects.
  - `CLIENT` (10, D837): the `steam.exe` helper's question ("Host
    extensions" above). The library is not loaded for it.
  - `MESSAGE_FUNCTION` (11, D1053): slot 0 a host function that a message came
    with, or that `MESSAGE_BUFFER` gave, slot 1 the message. The function is called
    with the message; the result is 0. Either slot 0 is `STATUS_ACCESS_VIOLATION`.
    Nothing else happens in this call: it may come from any thread at any time.
  - `MESSAGE_BUFFER` (12, D1053): slot 0 a size from 1 to 524288, slot 1 the
    address of a `u64`. The result is a zeroed host buffer of that size for a
    message's `m_pData`, with the function for its `m_pfnFreeData` written at slot
    1, or 0 without memory. Another size, or an address that cannot be written, is
    `STATUS_ACCESS_VIOLATION`.
  - `CALLBACKS_HANDLED` (13, D1057): slot 0 a bit for each callback of
    `steam_abi::ASKED_FOR`, in its order, set when the game's own function says it
    has a handler. The result is 0. The guest DLL sends it before a `RunFrame`
    (`pump` with every kind), when an answer changed since the last one, in a
    process that has asked for an ISteamHTMLSurface.
  - Pointers passed to the client unread are not checked: a bad one faults
    in host code and ends the process after a line naming the library and
    the method (`sys::signals::in_host_call`; D787, D761's exception to
    invariant 2).
- **The app ID** the guest DLL sends is `SteamAppId` from its own
  environment, else the number at the start of `steam_appid.txt` in its
  current directory (`steam_abi::parse_app_id`).
- **The Steam client process** (D837): `ActiveProcess\pid` names the
  `steam.exe` helper, a guest process that runs as long as the game's last
  process (D1638), when the host's Steam client runs (`~/.steam/steam.pid`,
  its executable inside `~/.steam/root`). Until D837 it named a query-only process object
  over the host client's pidfd, which the NT layer no longer has.

## M10 what DXVK's DLLs import (D764)

DXVK 3.2.1's DLLs (D762) import functions minwine answers in its guest
DLLs, from what it has. The values two DLLs share, and the handles each
hands out:

- **The adapter LUID** `nt_types::window::ADAPTER_LUID` (`LowPart` 0x1000,
  `HighPart` 0) is minwine's display adapter (D825 adds the other cards'
  LUIDs after it): every path, mode and
  device-info packet of user32's `QueryDisplayConfig` and
  `DisplayConfigGetDeviceInfo` names it, and gdi32's
  `D3DKMTOpenAdapterFromLuid` opens only it.
- **Display configuration** (user32 `display_config.rs`, from
  `EnumDisplayDevicesW` and `EnumDisplaySettingsW`): per display
  `\\.\DISPLAYn`, path *i* has source id `n - 1` and target id
  `0x100 + n - 1`, modes `2i` (the target's) and `2i + 1` (the
  source's), `DISPLAYCONFIG_PATH_ACTIVE`, and no virtual-mode paths.
- **LUIDs** (`NtAllocateLocallyUniqueId`, in ntdll): `HighPart` the
  process id, `LowPart` a per-process counter from 1, so never
  `ADAPTER_LUID`.
- **D3DKMT handles** (gdi32 `d3dkmt.rs`): adapters and devices in one
  table of 64, handle `0x4000_0000 | (slot + 1) << 6`.
- **Device information sets** (setupapi, image base
  `0x3FF8_2C00_0000`; it imports ntdll only): an `HDEVINFO` is the set's
  place plus 1, up to 65,535, and above bit 16 a count from 1 of the sets
  that were there (D1359). A set of the
  monitor interface class, the monitor setup class or all classes holds
  the monitors there were when it was made (D825); HID collections: D942;
  any other set is empty. In
  `SP_DEVICE_INTERFACE_DATA.Reserved` and `SP_DEVINFO_DATA.DevInst` a
  monitor is a number from 1, in the order the monitors were first listed
  (operation 118's at first), which it keeps while the process runs.

## Monitor devices and adapter LUIDs (D825)

- **The adapter LUIDs**: `ADAPTER_LUID` is the display adapter's, the
  host card that drives the primary monitor (else the boot VGA card,
  else the first); each other card has the next one, in DRM minor order,
  up to `ADAPTER_LUIDS` (16) in all (`nt_types::window::is_adapter_luid`).
  minwine's `vulkan-1.dll` writes a card's LUID, `deviceNodeMask` 1 and
  `deviceLUIDValid` into `VkPhysicalDeviceIDProperties` and
  `VkPhysicalDeviceVulkan11Properties` when the host driver left them
  invalid, finding the card through `VK_EXT_physical_device_drm`'s primary
  node. gdi32's `D3DKMTOpenAdapterFromLuid` opens any of them.
- **Operation 118** (`nt_types::window::MONITOR_DEVICE`, `[index,
  out*]`): the `index`th monitor in display device order as a 404-byte
  record (`nt_types::window::monitor_device`): device number, output
  technology, target name flags, EDID manufacturer and product ids,
  connector instance, the EDID's monitor name (64 units) and the device
  instance id (128 units). The value is 1, or 0 past the last monitor.
  Like the power operation it does not make the thread a GUI thread's.
- **Device instance ids**: `DISPLAY\<model>\4&<card's PCI vendor and
  device ids, hex>&0&UID<4352 + the connector's index on its card>` for a
  host monitor (`<model>` the EDID's PnP id and product code,
  `ABC1234`), `DISPLAY\Default_Monitor\4&0&0&UID<256 + n>` for an output
  minwine cannot match to a host connector. The interface's device path
  is `\\?\` and the instance id with `#` for `\`, then
  `#{e6f07b5f-ee97-4a90-b076-33f57bf4eaa7}`.
- **The `EDID` value**: `\REGISTRY\MACHINE\SYSTEM\CurrentControlSet`
  (or `ControlSetNNN`) `\Enum\<instance id>\Device Parameters` is an
  in-memory key of the NT layer (`Node::Device`): read-only, its one
  value `EDID` (`REG_BINARY`) the host's bytes. It is never written to
  the prefix nor logged.

## M10 wait trace (D820)

A diagnostic, off unless minwine's host environment names a file; it
changes no number, layout or answer the guest sees.

- `MINWINE_TRACE_WAITS=<file>` traces, per gate call, how long a guest
  thread asked to wait and how long it waited: `NtDelayExecution`
  (`delay`, `delay-0` for an interval of 0), `NtYieldExecution`,
  `NtWaitForSingleObject`, `NtWaitForMultipleObjects`,
  `NtSignalAndWaitForSingleObject`, `NtWaitForAlertByThreadId`,
  `NtRemoveIoCompletion(Ex)` and a wait on a timer the trace saw armed
  (`wait-timer`), each timed on the monotonic clock from the gate's entry
  to its return. It also notes `NtSetTimer`, `NtSetTimerEx`,
  `NtSetTimer2` (due time and period), `NtCancelTimer(2)`,
  `NtSetTimerResolution` (the request and the answer),
  `NtQueryTimerResolution`, the alerts (`NtAlertThreadByThreadId`) and
  signals (`NtSetEvent`, `NtPulseEvent`, `NtReleaseSemaphore`) that end
  other threads' waits, and the scheduling hints and names
  `NtSetInformationThread` sets (priority, base priority, ideal
  processor, priority boost, affinity, description).
- Lateness: a delay's or timed-out wait's elapsed time less its request;
  a timer-ended wait's elapsed time less the time to the timer's expiry at
  its start; a wait another thread ended (`woken`): from that thread's
  alert or signal to the return; a yield or `delay-0`: its elapsed time.
- The summary, `<file>.<host pid>`, is rewritten every 5 s by the host
  thread `minwine-wtrace` (a run ended by a signal still leaves one) and
  once after the window: one row per (kind, guest thread, request rounded
  to 10 µs below 1 ms, 100 µs below 100 ms, 1 ms above) with the outcome
  counts and the lateness's mean, deviation, p50, p90, p99, min and max;
  then each row's lateness histogram in 5 µs bins from 1 ms early to 20 ms
  late; then the timer waits' time to expiry; then the thread hints set
  (time, caller, target, information class, value, status) and the guest
  thread ids with their host thread ids.
- `MINWINE_TRACE_WAITS_FROM=<s>` and `MINWINE_TRACE_WAITS_FOR=<s>` bound
  the window, in seconds after the trace opened (the first traced call);
  hints and names count over the whole process life.
- `MINWINE_TRACE_WAITS_RAW=<n>` writes the first `n` records of the window
  (at most 1,000,000) to `<file>.<host pid>.raw`, one line each: start (µs
  from the window's start), thread, kind, request, due-in, by-timer,
  woken, elapsed, status, value.
- Unset or empty, the gate pays one load per call. Set, every traced call
  takes one process-wide lock; a raw log of hundreds of thousands of
  records adds its own pauses when it is rewritten. Use it to find which
  waits pace a program, not to measure its frame times.

## Window trace and output connectors (D824, D825)

Two diagnostics, off unless minwine's host environment sets them.

- `MINWINE_TRACE_WINDOWS=<file>` writes `<file>.<host pid>`, one line per
  event, each stamped in milliseconds from the trace's opening: a
  top-level window's creation (thread, style, extended style, the
  position and size asked and the rectangle given, owner), the native
  window made for it, each placement minwine commits for a top-level
  window (style, rectangle, `SWP_*` flags, visibility, show state,
  compositor fullscreen, monitor, and what is sent to the compositor),
  the display settings changes asked, and what the compositor reports
  (the outputs' positions, sizes, pixels, refresh, SDL's primary flag and
  the compositor's from KDE's output order (D947) or XWayland's RandR
  primary (D950), a window's size,
  output, state and focus). Output names are not written:
  a compositor's description can carry a monitor's serial number. It
  changes nothing the guest sees.
- `MINWINE_OUTPUT_CONNECTORS=<output>=<connector>,...` matches an output
  whose name contains `<output>` to the host's DRM connector
  `<connector>` (`DP-1`), before the usual matching by connector name and
  EDID monitor name. A headless compositor's outputs then stand for the
  host's monitors: their EDID, device ids and refresh rates. It changes
  what the guest sees, as the host's own layout would.

## Who makes the windows (D1647, D1648, D1650)

`MINWINE_WINDOWS=own` in minwine's host environment asks for minwine's own
Wayland windows instead of SDL's (`sdl`, the default). They are being built:
minwine connects, logs what the compositor offers and lacks, and shows windows
that GDI, Vulkan and OpenGL draw and that hear the mouse, fingers and pens, and
the keyboard, whose keymap libxkbcommon reads (D1650). What the compositor lacks is
missing, and the log names it. Gamepads and sound work as always. There is
no fallback, and any other value is an error at the start.

A cursor of the desktop's is asked for by name (`wp_cursor_shape_manager_v1`).
Where the compositor has no names it comes from the cursor theme that
`XCURSOR_THEME` and `XCURSOR_SIZE` say, and without one it is minwine's own
image. `MINWINE_WAYLAND_WITHOUT=<protocol>,...` makes minwine's own windows do
without the named Wayland protocols, as if the compositor lacked them; it is
for tests and for a compositor whose protocol does not work.

## M11 reopened files and symbolic links (D833)

- **A reopen.** `NtCreateFile`/`NtOpenFile` with `RootDirectory` a file
  handle (not a directory or a pipe end) and no name (a NULL or empty
  `ObjectName`) opens that handle's file again. The open's sharing checks
  are a new open's. A file renamed or replaced since the handle's open is
  `STATUS_INVALID_HANDLE`. A NULL root with a NULL name is
  `STATUS_OBJECT_PATH_SYNTAX_BAD`. A pipe end whose client end is taken is
  `STATUS_PIPE_NOT_AVAILABLE`.
- **`FSCTL_SET_REPARSE_POINT` (0x900A4)** on an empty file or directory
  opened with `FILE_WRITE_DATA` or `FILE_WRITE_ATTRIBUTES` takes an
  `IO_REPARSE_TAG_SYMLINK` (0xA000000C) `REPARSE_DATA_BUFFER` of at most
  16 KiB. The answers:
  - `STATUS_IO_REPARSE_TAG_INVALID` (0xC0000276) for a tag of 0 or 1;
  - `STATUS_IO_REPARSE_DATA_INVALID` (0xC0000278, 4392) for a malformed
    buffer or an empty substitute name;
  - `STATUS_NOT_SUPPORTED` for another tag, a file with data, or an
    absolute substitute that is not on a drive.

  The file becomes the link. Its host form is a symlink whose text starts
  with `/./././` (an absolute target's host path) or `./././` (a relative
  substitute, `\` as `/` and `/` as U+2215), and ends in `/.` for a
  directory link.
- **`FSCTL_GET_REPARSE_POINT` (0x900A8)** on such a link (opened with
  `FILE_OPEN_REPARSE_POINT`) answers the buffer, print name first, the
  substitute right after it. Less than 8 bytes of output is
  `STATUS_BUFFER_TOO_SMALL`; a cut buffer is `STATUS_BUFFER_OVERFLOW`.
- **Metadata of a link.** The link has `FILE_ATTRIBUTE_REPARSE_POINT` and
  size 0. `FileAttributeTagInformation` gives the tag. Directory listings
  give the tag in `EaSize`, for the classes that have that field.
- **Ordinary host symlinks.** One whose text has no marker stays
  transparent (D97).

## M11 security descriptors of files (D844)

- **`NtQuerySecurityObject` = 174** (`Broker`, argc 5: Handle,
  SecurityInformation, SecurityDescriptor, Length, LengthNeeded) and
  **`NtSetSecurityObject` = 175** (`Broker`, argc 3: Handle,
  SecurityInformation, SecurityDescriptor). ntdll exports both and their
  `Zw*` aliases. They decode as 137 and 138 (the same request): a key handle
  goes to the key's descriptor (D307), a file or directory handle to the
  file's; any other handle is `STATUS_OBJECT_TYPE_MISMATCH`.
- **Access.** A query of the owner, group or DACL needs `READ_CONTROL`, a
  set of the DACL `WRITE_DAC`, of the owner or group `WRITE_OWNER`; the SACL
  needs `ACCESS_SYSTEM_SECURITY`, which no handle is granted (the token
  holds no `SeSecurityPrivilege`, D798): `STATUS_ACCESS_DENIED`. A query
  that does not fit is `STATUS_BUFFER_TOO_SMALL` with the size in
  `LengthNeeded`.
- **A file's descriptor.** A set stores the merged self-relative
  descriptor in the xattr `user.minwine.sd` of the host inode, so it
  follows renames and hard links. A filesystem without user xattrs is
  `STATUS_NOT_SUPPORTED`: nothing is stored. A file without one has the
  descriptor it would have been created with: the nearest host ancestor's
  stored descriptor, or above every directory a synthesized one (owner the
  token's user, group the user's domain `-513`, DACL SYSTEM, Administrators
  and the user `FILE_ALL_ACCESS` inherited by files and folders), passed
  down level by level by Learn's ACE inheritance rules
  (`rtl::secdesc::inherit`); an inherited descriptor's control is
  `SE_SELF_RELATIVE | SE_DACL_AUTO_INHERITED | SE_DACL_PRESENT` (0x8404).
- **Owner.** A set's owner may be the token's user only; another is
  `STATUS_INVALID_OWNER` (0xC000005A, `ERROR_INVALID_OWNER` 1307).
- **DACL control.** A set of the DACL takes `SE_DACL_AUTO_INHERITED` and
  `SE_DACL_PROTECTED` from the new descriptor; then
  `PROTECTED_DACL_SECURITY_INFORMATION` (0x80000000) sets the protection
  and `UNPROTECTED_DACL_SECURITY_INFORMATION` (0x20000000) clears it, for
  keys too.
- **Not access control.** The descriptors are records: nothing checks an
  open against them (D89).

## M11 display driver identity (D845 to D849)

- **Display class keys** (D845): `\REGISTRY\MACHINE\SYSTEM\CurrentControlSet`
  (or `ControlSetNNN`) `\Control\Class\{4d36e968-e325-11ce-bfc1-08002be10318}\NNNN`
  is an in-memory, read-only key of the NT layer, like the monitors'
  `Device Parameters` keys: one per host card with a driver identity (an
  AMD card; an NVIDIA card under NVIDIA's own driver), numbered `0000`
  upwards in adapter LUID order, so `0000` drives the display. Values:
  `DriverDesc`, `ProviderName`, `DriverVersion`, `MatchingDeviceId`
  (`REG_SZ`); `HardwareInformation.qwMemorySize` (`REG_QWORD`, only when
  the host knows the size); `HardwareInformation.AdapterString`
  (`REG_BINARY`, UTF-16, no NUL); `HardwareID` (`REG_MULTI_SZ`) and
  `LocationInformation` (`REG_SZ`, "PCI bus B, device D, function F");
  for AMD also `RadeonSoftwareVersion` and `ReleaseVersion`. A write or
  a create below it is `STATUS_ACCESS_DENIED`; the parent key is not
  enumerable. Nothing is written to the prefix. The guest crate
  `guest-dlls/display-class` reads them for `atiadlxx.dll` and gdi32.
- **Versions**: AMD answers as Adrenalin 26.11.2 (`DriverVersion`
  32.0.32029.2010, driver 26.20.29.02; D846, chosen); NVIDIA as the host
  driver, 565.77 being `32.0.15.6577` (D847).
- **Override**: the values of the prefix key
  `HKLM\SOFTWARE\minwine\DisplayDriver\VEN_1002` (or `VEN_10DE`) replace
  the class keys' values of the same name for that vendor's cards, or are
  added (D846); read at the process's first open of a device key (D1062).
- **Hidden System32 files** (D848): `atiadlxx.dll` without an AMD card,
  `nvapi64.dll` without an NVIDIA card under NVIDIA's driver. In
  `System32` such a name opens and stats as `STATUS_OBJECT_NAME_NOT_FOUND`,
  is `STATUS_ACCESS_DENIED` to create, and is left out of directory
  listings, so `LoadLibrary` fails with `ERROR_MOD_NOT_FOUND` (126).
- **`DXVK_ENABLE_NVAPI`** (D856): where `nvapi64.dll` is present, the
  first process's environment block holds `DXVK_ENABLE_NVAPI=1`, so
  DXVK's DXGI reports NVIDIA cards as NVIDIA; elsewhere the variable is
  not set. A variable the run sets itself (`--env`) replaces it, and child
  processes inherit it with the block. Windows has no such variable.
- **Graphics variables of a Steam launch** (D1081): `steam-compat` gives the
  game `DXVK_LOG_PATH`, `DXVK_NVAPI_LOG_PATH` and `VKD3D_LOG_FILE` in the
  prefix's `logs`, and `DXVK_SHADER_CACHE_PATH` and
  `VKD3D_SHADER_CACHE_PATH` when Steam names a shader folder; then every
  non-empty `DXVK_*` and `VKD3D_*` variable of the launch, and since D1087
  `GALLIUM_*`, `MESA_*`, `LIBGL_*`, `ZINK_*` and `WGL_*`, which replaces
  minwine's of the same name. A value that starts with `/` is written as a
  Windows path.
- **`GALLIUM_DRIVER`** (D1087): the first process's environment block holds
  `GALLIUM_DRIVER=zink`, or `llvmpipe` on a host without a hardware Vulkan
  driver, for Mesa's `opengl32.dll`. A variable the run sets itself (`--env`,
  a Steam launch) replaces it, and child processes inherit it with the block.
  Windows has no such variable. `opengl32.dll` and `libgallium_wgl.dll` are
  Mesa's, unmodified; like DXVK's they have no fixed base here.
- **Test cards** (tests only): `MINWINE_TEST_GPUS` names a text file read
  instead of the host's sysfs: `card MINOR VENDOR DEVICE SUBSYS_VENDOR
  SUBSYS_DEVICE REVISION CLASS BUS SLOT FUNCTION DRIVER BOOT_VGA VRAM
  NAME...` lines (ids, class and PCI address in hex; `VRAM` bytes or `-`;
  `NAME` the rest of the line or `-`) and an optional `nvidia-version X`
  line (`platform::gpu::parse_test_file`).
- **`atiadlxx.dll`** (`0x3FF8_3A00_0000`, imports ntdll and user32): what
  it answers is in D848 and `api/status.txt`.
- **`nvapi64.dll`** (D1080) is DXVK-NVAPI's, unmodified; it has no fixed
  address. It takes the GPUs and the driver version from DXVK and the
  Vulkan driver, not from the class keys: a `DriverVersion` override below
  `DisplayDriver\VEN_10DE` does not change what NVAPI reports (its own
  `DXVK_NVAPI_DRIVER_VERSION` does), and its branch string is its own, for
  example `r61683_v0.9.3`.
- **Operation 119** (`nt_types::window::ADAPTER`, `LAST` is now 119,
  `[index, out*]`, D849): the `index`th host card in adapter LUID order
  as a 48-byte record (`nt_types::window::AdapterRecord`; 40 bytes before
  D1021): LUID (u64, offset 0),
  PCI bus, slot and function (u32 at 8, 12, 16), vendor and device id
  (u16 at 20, 22), PCI class (u32 at 24), flags (u32 at 28, `ADAPTER_BOOT_VGA` 1),
  video sources (u32 at 32: the monitor count for `ADAPTER_LUID`,
  else 0), and an AMD card's GPU family and external revision from the
  host's amdgpu driver (u32 at 36, 40; 0 when not known, D1021), then 4
  bytes of padding. The value is 1, or 0 past the last card. Like operation 118 it
  does not make the thread a GUI thread's.
- **D3DKMT adapters** (gdi32, D849): `D3DKMTEnumAdapters` and
  `D3DKMTEnumAdapters2` list the cards that have a display class key, in
  LUID order, each a new handle of the D3DKMT table (above);
  `D3DKMTQueryAdapterInfo` answers `KMTQAITYPE` 3, 6, 8, 13, 15, 18, 30,
  31, 42 and 49 from the card and its class key (`gpu_driver::kmt`), any
  other type `STATUS_NOT_SUPPORTED`.
- **AMD's D3D12 user-mode driver** (D857): `D3DKMTQueryAdapterInfo` type
  1 (`KMTQAITYPE_UMDRIVERNAME`, `D3DKMT_UMDFILENAMEINFO`, 524 bytes) with
  `Version` 3 (`KMTUMDVERSION_DX12`) on an AMD adapter answers
  `<NtSystemRoot>\System32\amdxc64.dll`, NUL-terminated, the rest of
  `UmdFileName` zeroed; any other version or vendor is
  `STATUS_NOT_SUPPORTED`. **`amdxc64.dll`** (`0x3FF8_3F00_0000`, imports
  ntdll) is hidden from `System32` without an AMD card, like
  `atiadlxx.dll`; it exports only `AmdExtD3DCreateInterface`, which
  answers `E_NOINTERFACE` with a NULL object for every interface id
  (`E_POINTER` for a NULL `ppvObject`, `E_INVALIDARG` for a NULL `riid`).
- **FSR through AMD's provider** (D1021, D1022; amends the item above):
  - `amdxc64.dll` now imports ntdll's `LdrLoadDll` and
    `LdrGetProcedureAddress`. `AmdExtD3DCreateInterface` answers
    `IAmdExtFfxApi` (`{b58d6601-7401-4234-8180-6febfc0e484c}`) with one
    static object (QueryInterface, AddRef, Release,
    `UpdateFfxApiProvider(void *, UINT)`) when
    `<NtSystemRoot>\System32\amdxcffx64.dll` loads and exports
    `UpdateFfxApiProvider`, which the method calls with its arguments;
    without it the id is `E_NOINTERFACE`, looked for again at the next
    call. `IAmdExtAntiLagApi` (`{44085fbe-e839-40c5-bf38-0ebc5ab4d0a6}`)
    is `pOuter`'s `QueryInterface` for that id (`E_NOINTERFACE` for a
    NULL `pOuter`).
  - `vulkan-1.dll` imports kernelbase's `LoadLibraryExW` and loads
    `amdxc64.dll` (`LOAD_LIBRARY_SEARCH_SYSTEM32`) once per process when
    `vkCreateDevice` succeeds on a physical device of vendor 0x1002; it
    is never freed.
  - `D3DKMTQueryAdapterInfo` type 0 (`KMTQAITYPE_UMDRIVERPRIVATE`) on an
    AMD adapter whose family the host reports takes a 0x4360-byte buffer
    and answers it zero but for the family (u32 at 0xa04) and the external
    revision (u32 at 0xa08), from operation 119's record; another size is
    `STATUS_INVALID_PARAMETER`, another vendor (any size) or an unknown
    family `STATUS_NOT_SUPPORTED`. Size and offsets are inferred (D1021).
  - `amdxcffx64.dll` is shown in `System32` (through the prefix's own
    `System32`, D859) only on a host with an AMD card, and hidden on any
    host when the run's environment has `MINWINE_FSR_UPGRADE=0` or `off`
    (`runtime::display_devices::FSR_UPGRADE_VAR`).
  - `D3DKMTQueryAdapterInfo` type 70 (`KMTQAITYPE_WDDM_2_7_CAPS`) on an
    NVIDIA adapter answers a u32 of 7 (hardware scheduling supported, enabled,
    enabled by default); on another vendor's it is `STATUS_NOT_SUPPORTED`
    (D1269).
  - `nvofapi64.dll`, `_nvngx.dll` and `nvngx.dll` are shown in `System32`, and
    `HKLM\SYSTEM\CurrentControlSet\Services\nvlddmkm\NGXCore` exists
    (`NGXPath` and `FullPath`, `REG_SZ`, `C:\Windows\System32`), only with an
    NVIDIA card under NVIDIA's own driver, and not when the run's environment
    has `MINWINE_DLSS=0` or `off` (`runtime::display_devices::DLSS_VAR`, D1269).
  - The test file of `MINWINE_TEST_GPUS` takes `amdgpu-info MINOR FAMILY
    EXTERNAL_REV` (hex) after a card's line.

## M11 atom tables and the thread locale (D862)

- **Operation 120** (`nt_types::window::ATOM`, `LAST` is now 120,
  `[selector, table, a, b]`), kernel32's; like `POWER` (D436) it does not
  make the thread a GUI thread's. `table` is `atom::LOCAL` (0, the
  process's local table) or `atom::GLOBAL` (1, the window atom table of
  D378, so window property names are global atoms). Selectors
  (`nt_types::window::atom`):
  - `ADD` (0) and `FIND` (1), `[name, units]`: `name` at most 0xFFFF is an
    atom (`MAKEINTATOM`); otherwise it points at `units` UTF-16 units
    without a NUL (kernel32 copies the string and converts ANSI names
    first; at most `NAME_UNITS`, 256, are read). The value is the atom.
  - `DELETE` (2), `[atom]`: one reference less; the value is 0.
  - `NAME` (3), `[atom, buffer*]`: the atom's name and a NUL into a
    buffer of `NAME_UNITS` units (`#n` for an integer atom); the value is
    its length.
  - Failures are Win32 errors: 87 (bad integer name, name over 255, atom
    0), 123 (empty name), 2 (not found), 6 (stale atom), 8 (table full).
- **`TEB.CurrentLocale`** (x64 offset 0x108, the phnt name): the thread
  locale `GetThreadLocale` reads and `SetThreadLocale` writes. The loader
  sets it to 0x409 in every new TEB (`Teb::DEFAULT_LOCALE`).

## M10 the pace of SwapBuffers (D1089)

- **Operation 121** (`nt_types::window::PACE_SWAP`, `LAST` is now 121,
  `[hdc, what]`), gdi32's `SwapBuffers`; it does not make the thread a GUI
  thread's and has no error. `what` (`nt_types::window::swap`):
  - `WAIT` (0), before a swap at a swap interval of 1: the value is 1 once the
    compositor drew the last frame of the window of `hdc`, or, for a window
    that is not drawn or was just shown, when the display would show the next
    one (D1091), after 50 ms at most. It is 0 at once when no Vulkan swapchain
    presents the window, or one of a device that is not paced.
  - `PRESENTED` (1), after a swap that got the 0 and succeeded: the Vulkan
    device whose swapchain presents the window is paced from now on. The value
    is 0 when there is none.
  - `OFF` (2), `hdc` unused, at the first swap at interval 0 after that: no
    device of the process is paced any more. The value is 1.
  - Any other `what` and a handle that is not a window's device context: 0.
  - `KIND` (3, D1092), what the handle is, for gdi32's pixel-format functions
    and a swap that failed: `NO_DC` (0) for NULL, no device context, or one that
    was deleted, released or of a destroyed window; `MEMORY_DC` (1);
    `WINDOW_DC` (2), a window's or the screen's.
- **A paced device** has `VK_PRESENT_MODE_MAILBOX_KHR` for
  `VK_PRESENT_MODE_IMMEDIATE_KHR` where the host has both. When a device becomes
  paced or stops, a swapchain asked for in `IMMEDIATE` before that is
  `VK_ERROR_OUT_OF_DATE_KHR`. What `vulkan-1.dll` says a surface can do stays
  as it is.

## M11 msi.dll's package reads (D921, D923, D924)

Installer slice 3 (D874, D920, D921): msi.dll runs an install in the
guest, and the host only reads the package, through `crates/msi-package`.
The wire format is `nt_types::msi`; its values are minwine's own, and no
Windows layout crosses. ntdll does not export the call: msi.dll enters
the gate directly, as winhttp does with `MinwineHttp`.

- **`176 MinwineMsi(Handle, Operation, Input, InputLength, Output,
  OutputLength, ReturnLength)`**, Broker class, the shape and checks of
  `MinwineHttp`. `Handle` is a host package id (never reused, the first
  1), not an NT handle, or 0 for OPEN. Input and output are each at most
  `MAX_TRANSFER` (1 MiB); more is `STATUS_INVALID_PARAMETER`, and a NULL
  or unmapped buffer `STATUS_ACCESS_VIOLATION`. The upper halves of
  `Operation` and the two lengths are ignored.
- **Operations** (`nt_types::msi::op`). Every answer of an operation that
  ran starts with an `Outcome` (8 bytes: a `reason`, then 0). Strings are
  UTF-8, each after its `u32` length.
  - 1 OPEN: input the `u64` NT handle of the package file; output the
    `u64` id after an OK outcome.
  - 2 SUMMARY: a `SummaryHeader` (8: the package type, 1 installer, 2
    patch, 3 transform; the count), then a `SummaryEntry` (16: `PID_*`, the
    `VT_*` of 2 I2, 3 I4, 30 LPSTR or 64 FILETIME, the value or the
    string's length) per property, each LPSTR followed by its bytes.
  - 3 TABLES: a `u32` count, then the table names.
  - 4 COLUMNS: input a table name; a `u32` count, then a `ColumnRecord`
    (16: kind 1 INT16, 2 INT32, 3 STRING, 4 BINARY; flags 1 NULLABLE, 2
    PRIMARY_KEY, 4 LOCALIZABLE; a string's width; the name's length) per
    column, each followed by its name.
  - 5 ROWS: input a `RowsRequest` (8: the first row, the most rows, 0
    for as many as fit) then a table name; a `RowsHeader` (8: the table's
    rows, the rows that follow), then per value a `ValueHeader` (8: tag 0
    NULL, 1 INT with its bits, 2 STRING or 3 STREAM with the length of the
    bytes that follow). A stream column's value is the stream's name: the
    table name and the row's primary keys, joined by `.`.
  - 6 STREAM: input a `Chunk` (8: the offset) then a stream name; a
    `ChunkHeader` (8: the whole size), then the bytes from the offset, as
    many as fit.
  - 7 FILE: input a `FileRequest` (24: the offset; the NT handle of an
    external cabinet, or 0 for the package's stream of that name; the
    lengths of the cabinet name and of the File key), the cabinet name,
    the key; the answer is STREAM's, for that file of the cabinet.
  - 8 CLOSE: the outcome alone. The package's views go with it.
  - 9 PREPARE (D923): input the SQL of a view as the only string; a
    `ViewHeader` (16: the view id, from 1 per package and never reused;
    the number of `?` markers; the column count; 0), then a
    `ColumnRecord` and name per selected column. A query outside the
    documented SELECT form answers BAD_QUERY with a detail (1 SYNTAX, 2
    NO_COLUMN, 3 AMBIGUOUS, 4 TYPE, 5 TOO_MANY_OPERATIONS); a table the
    package lacks NO_TABLE. A refused query takes no id.
  - 10 EXECUTE: input an `ExecuteRequest` (8: the view id; the value
    count, exactly the markers), then that many `ValueHeader` values (tag
    0 NULL, 1 INT or 2 STRING with its bytes), in the markers' order; a
    `u32` row count. It runs the view afresh each time. A result past
    2^22 rows answers UNSUPPORTED.
  - 11 FETCH: input a `FetchRequest` (16: the view id, the first row, the
    most rows, 0); ROWS' answer, over the view's rows and selected
    columns. A view not executed is `STATUS_INVALID_PARAMETER`.
  - 12 FINISH: input the `u32` view id; the outcome alone.
- **Reasons** (`nt_types::msi::reason`) are what the package lacks, for
  msi.dll to turn into its API's error: 0 OK, 1 NOT_PACKAGE, 2 NO_TABLE,
  3 NO_STREAM, 4 NO_FILE, 5 CORRUPT, 6 UNSUPPORTED (a spanned cabinet, or
  a compression other than none or MSZIP, D885; a view past the row
  limit), 7 BAD_QUERY (with its detail in the outcome's second word).
- **NT statuses** mean the call was wrong: an unknown operation, a
  handle other than 0 for OPEN, or malformed input
  `STATUS_INVALID_PARAMETER`; an unknown or closed id, package or view,
  `STATUS_INVALID_HANDLE`; an output too short for the answer, or for one
  row of ROWS, `STATUS_BUFFER_TOO_SMALL` with the length needed in
  `ReturnLength` and nothing else written (OPEN then takes no id).
  `ReturnLength` otherwise gets the answer's length.
- **Files through the guest's handles.** A package or external cabinet is
  read whole through an NT file handle the guest opened, so its open
  decides what can be read. The handle is checked as `NtReadFile` checks
  it: NULL, closed or unknown `STATUS_INVALID_HANDLE`, a pseudo-handle
  `STATUS_OBJECT_TYPE_MISMATCH`, a std stream or device
  `STATUS_INVALID_DEVICE_REQUEST`, no `FILE_READ_DATA`
  `STATUS_ACCESS_DENIED`, a directory `STATUS_FILE_IS_A_DIRECTORY`. The
  guest may close its handle once OPEN answers. The host keeps the
  package's bytes, the last stream read and the files of the last
  cabinet, decompressed whole at its first FILE.

## M11 process and memory calls of kernel32 (D1110 to D1113)

- **`NtWriteVirtualMemory(ProcessHandle, BaseAddress, Buffer,
  NumberOfBytesToWrite, NumberOfBytesWritten)`, 200.** `NtReadVirtualMemory`
  (191, D988) the other way, with its checks in its order: the current process
  only (another one `STATUS_NOT_SUPPORTED`). It writes what comes before the
  first page that is not writable and counts it, with `STATUS_PARTIAL_COPY`
  (D1156).
- **`NtLockVirtualMemory` (201) and `NtUnlockVirtualMemory` (202)
  `(ProcessHandle, *BaseAddress, *RegionSize, MapType)`.** `MapType` 1
  (`MAP_PROCESS`); 2 (`MAP_SYSTEM`) is `STATUS_PRIVILEGE_NOT_HELD`, 0 or
  another bit `STATUS_INVALID_PARAMETER`. The rounded range is written back.
  `STATUS_WAS_LOCKED` when all of it was locked already,
  `STATUS_ACCESS_VIOLATION` for a page not committed or not accessible,
  `STATUS_WORKING_SET_QUOTA` past the limit, `STATUS_NOT_LOCKED`.
- **`NtSetInformationVirtualMemory(ProcessHandle, Class, NumberOfEntries,
  VirtualAddresses, VmInformation, VmInformationLength)`, 203.** Class 0
  (`VmPrefetchInformation`) with a 4-byte flags word, whose value is not
  checked, and 16-byte ranges (address, size), an empty one
  `STATUS_INVALID_PARAMETER` (D1156); the other known classes
  `STATUS_NOT_SUPPORTED`.
- **`NtTerminateJobObject(JobHandle, ExitStatus)`, 204** (D1113).
- **`MinwineAdviseVirtualMemory(Operation, BaseAddress, Size)`, 205.**
  Private: kernelbase's `DiscardVirtualMemory` (1), `OfferVirtualMemory` (2)
  and `ReclaimVirtualMemory` (3), over whole committed pages (D1111). A
  discard of pages that are all locked is `STATUS_WAS_LOCKED`, a success.
  Offered pages are `PAGE_NOACCESS` until reclaimed, and a reclaim of pages
  not offered is `STATUS_INVALID_PARAMETER` (D1156).
- **`NtQueryVirtualMemory`** writes no return length on a length mismatch for
  class 1, and does for class 2; class 4 ignores what is left after the last
  whole entry (D1159).
- **`NtQueryInformationProcess` and `NtSetInformationProcess`** also take
  (D1112) `ProcessQuotaLimits` (1, 48 or 88 bytes), `ProcessPriorityBoost`
  (22), `ProcessPagePriority` (39) and `ProcessPowerThrottlingState` (77, 12
  bytes); the query also `ProcessIoCounters` (2, 48 bytes),
  `ProcessDebugPort` (7) and `ProcessBreakOnTermination` (29).
  `NtQuerySystemInformation` also answers
  `SystemProcessorPerformanceInformation` (8) and
  `SystemRegistryQuotaInformation` (37).

## M11 the DLL directory (D908)

- **`LdrLoadDll`'s `DllPath`** (call 15): bit 0 set still carries
  `LOAD_LIBRARY_SEARCH_*` flags (D445). Any other non-NULL value now
  points at a NUL-terminated UTF-16 search path string of `;`-separated
  directories (at most 32767 units; longer is `STATUS_NAME_TOO_LONG`, an
  unreadable one `STATUS_ACCESS_VIOLATION`). The loader keeps its
  drive-absolute entries (`C:\dir`, also with `\\?\` or `\??\`) and
  searches them after the application directory and before System32, for
  the DLL and its static imports, in that load only; other entries are
  left out. Before D908 a pointer was ignored.
- **ntdll** keeps the DLL directory of `SetDllDirectory` and passes it,
  made absolute against the current directory of the moment, as that
  string on every `LdrLoadDll` its caller gave no `DllPath` (kernelbase's
  `LoadLibraryEx` without search flags, the delay-load resolver, ntdll's
  own loads).
- **D912**: entries after the first empty entry of the string are
  searched after System32 instead. With no DLL directory set (never, or
  after `SetDllDirectory(NULL)`) ntdll passes `;<current directory>`; after
  `SetDllDirectory("")` it passes no string. `LdrSetDllDirectory(NULL)`
  restores the default, an empty string sets "". New ntdll exports, real Windows names with phnt's
  prototypes: `NTSTATUS LdrSetDllDirectory(PCUNICODE_STRING)` (NULL or an
  empty string sets none) and `NTSTATUS LdrGetDllDirectory(PUNICODE_STRING)`
  (the string and a NUL; `STATUS_BUFFER_TOO_SMALL` with `Length` the bytes
  needed without the NUL when they do not fit).
- **D1210**: the string now ends with the directories of `PATH`:
  `;<current directory>;<PATH>` with no DLL directory set,
  `<directory>;;<PATH>` with one, `;<PATH>` after `SetDllDirectory("")`.

## M11 HID collections (D940 to D944)

- **Syscall 182, `MinwineHidDevice(ULONG Index, PVOID Record, ULONG
  Length)`** (Broker, `nt_types::hid`): the record of the host's HID
  top-level collection number `Index`, from 0, in the NT layer's order;
  index 0 lists the host's devices again. `STATUS_NO_MORE_ENTRIES` past
  the last, `STATUS_BUFFER_TOO_SMALL` for `Length` under 1680,
  `STATUS_ACCESS_VIOLATION` for an unwritable record. The record
  (`nt_types::hid::record`, little endian): vendor 0, product 2, version 4,
  usage page 6, usage 8, Linux bus 10, collection number 12 (from 1 when
  the device has several, else 0), flags 14, then NUL-terminated UTF-16:
  the interface path at 16 (160 units), the instance id (160 units), the
  hardware ids as a `MULTI_SZ` (384 units), the compatible ids (128 units).
  setupapi.dll calls it directly through the gate.
- **The devices** (D940): every `/dev/hidraw*` node the user can open for
  reading is listed, one entry per top-level collection of its report
  descriptor (`hid-descriptor`, D941); a node opened with permission denied
  is not listed. With `MINWINE_TEST_HID` set, the script's devices replace
  them (below).
- **Names** (D942, inferred from published device listings): the interface
  path `\\?\hid#vid_vvvv&pid_pppp[&mi_ii][&colnn]#7&<hash>&0&<nnnn>#{4d1e55b2-f16f-11cf-88cb-001111000030}`
  in lower case, Bluetooth devices
  `{00001124-0000-1000-8000-00805f9b34fb}_vid&0002vvvv_pid&pppp` with `9&`;
  `&mi_ii` when the USB interface number is not 0, `&colnn` (from 01) when
  the device has several collections; `<hash>` a hash of the device's
  physical path and unique id, stable across runs. The instance id is the
  same in upper case, `HID\<base>\7&<hash>&0&<nnnn>`. The hardware ids:
  `HID\<base>&REV_rrrr[&MI_ii][&Colnn]`, `HID\<base>[&MI_ii][&Colnn]`,
  `HID\VID_vvvv&UP:pppp_U:uuuu`, `HID_DEVICE_SYSTEM_<GAME, KEYBOARD,
  MOUSE, CONTROL or CONSUMER>` for those usages, `HID_DEVICE_UP:pppp_U:uuuu`,
  `HID_DEVICE`. No compatible ids.
- **Opening**: `NtCreateFile` of `\??\<interface path>` (any case, any
  disposition) opens the collection: a file object whose reads and writes
  behave as a pipe end's (no offsets, D942). Keyboard and mouse collections
  refuse read or write access (`STATUS_ACCESS_DENIED`); access 0 opens any.
  A missing name is `STATUS_OBJECT_NAME_NOT_FOUND`, a vanished device
  `STATUS_DEVICE_NOT_CONNECTED`. The handle is not inherited by a child.
- **Reads**: one input report of the collection, the report ID first (0
  added for a device without IDs), padded to `InputReportByteLength`; a
  read waits for a report on the io_uring reactor and can be cancelled. A
  buffer shorter than the report is `STATUS_INVALID_BUFFER_SIZE`; a
  collection without input reports `STATUS_INVALID_DEVICE_REQUEST`.
  **Writes**: the output report its first byte names, cut to that
  report's length; an unknown ID `STATUS_INVALID_PARAMETER`.
- **`NtDeviceIoControlFile`** serves `hidclass.h`'s
  `IOCTL_HID_GET_COLLECTION_INFORMATION`, `_GET_COLLECTION_DESCRIPTOR`
  (minwine's preparsed blob: magic `MWHIDPD\0`, version 1, size, then
  `HIDP_CAPS`, the link nodes and the caps, D941), `IOCTL_HID_GET_FEATURE`,
  `_SET_FEATURE`, `_GET_INPUT_REPORT`, `_SET_OUTPUT_REPORT`, the
  manufacturer, product, serial and indexed strings,
  `_GET/_SET_NUM_DEVICE_INPUT_BUFFERS` (2 to 512, 32 by default) and
  `_FLUSH_QUEUE`. For the direct-method codes the output buffer's
  contents travel to the device (the report ID in byte 0). Another code
  is `STATUS_INVALID_DEVICE_REQUEST`.
- **The XInput twin** (D943): while a handle opened with read access to
  an SDL gamepad's HID collection is open, XInput reports that pad
  disconnected (`ERROR_DEVICE_NOT_CONNECTED`, its vibration stopped); it
  returns when the last such handle closes. DirectInput is unchanged. A
  pad and a device match by sysfs device, else vendor, product and serial,
  else vendor and product when that model is unique. One diagnostic line
  each way: `xinput: pad vvvv:pppp hidden while its HID collection is open
  for reading (D943)` and `... returned: its HID collection's reading
  handles closed (D943)`.
- **HID test script** (tests only, D944): `MINWINE_TEST_HID` names a text
  file read when the process starts; the host's hidraw nodes are then not
  listed. `#` starts a comment. `device` begins a device; its lines are
  `bus <decimal>`, `vendor`, `product`, `version` (hex), `interface
  <decimal>`, `manufacturer`, `product-string`, `serial <text>`, `phys
  <text>` (the identity the instance hash is taken from), `descriptor
  <hex bytes>` (appended), `feature <hex bytes>` (a feature report, its
  ID first), `input <hex bytes>` (queued for each open), `string <index>
  <text>` and `unplug` (the device is gone once its queue is read). A bad
  line is logged as `hid-test FAIL script: line N: ...`. The file is read
  again whenever the devices are listed, so that a test plugs them in and out;
  one that is then bad changes nothing (D1359).
- **setupapi.dll** lists the collections as `GUID_DEVINTERFACE_HID`
  interfaces and `GUID_DEVCLASS_HIDCLASS` (`{745a17a0-74d3-11d0-b6fe-00a0c90f57da}`)
  devices, and after the monitors under `DIGCF_ALLCLASSES`; their device
  node numbers start at `0x20000`, one for each collection seen while the
  process runs (D1359). `CM_Get_Device_IDW` gives their
  instance ids.


## M11 the host's TPM, `\Device\TPM` (D955)

minwine's own device name and codes (no Windows driver has them); tbs.dll
is their only user.

- **Opening**: `NtCreateFile` or `NtOpenFile` of `\Device\TPM` (any
  case, any disposition) opens the host's TPM 2.0 resource manager
  (`/dev/tpmrm0`) and reads the firmware's TCG event log
  (`/sys/kernel/security/tpm0/binary_bios_measurements`; a host without
  one gives a TPM with no log). Each handle has its own session space,
  flushed when it closes. A host without a TPM is
  `STATUS_OBJECT_NAME_NOT_FOUND`; a TPM or log this user may not open is
  `STATUS_ACCESS_DENIED`. Either is reported once a process, as
  information: programs see a PC without a TPM. Reads and writes are
  `STATUS_INVALID_DEVICE_REQUEST`. The handle is not inherited by a child.
- **`NtDeviceIoControlFile`** (`nt_types::tpm::ioctl`), on the blocking
  executor:
  - `0x22E800` (submit; read and write access): the input, 10 to 4096
    bytes, is one TPM command; the output receives the response.
    `STATUS_INVALID_PARAMETER` for another length, `STATUS_BUFFER_TOO_SMALL`
    for a response longer than the output, `STATUS_IO_DEVICE_ERROR` when the
    host refuses the command.
  - `0x222804` (information): 16 bytes, little endian: the TPM version
    (`TPM_VERSION_20` 2), the `TPM_IFTYPE_*` interface type from the Linux
    driver, a revision (0), the event log's length. `STATUS_BUFFER_TOO_SMALL`
    under 16.
  - `0x226808` (log; read access): the event log. `STATUS_NOT_FOUND` without
    one, `STATUS_BUFFER_TOO_SMALL` for an output shorter than it.
  - Any other code is `STATUS_INVALID_DEVICE_REQUEST`; a NULL output with
    a length `STATUS_INVALID_PARAMETER`; a code needing access the handle
    lacks `STATUS_ACCESS_DENIED`.

## M11 LOAD_WITH_ALTERED_SEARCH_PATH (D957)

- **`LdrLoadDll`'s `DllPath`** (call 15), flag-tagged (bit 0 set): bit 3,
  `LOAD_WITH_ALTERED_SEARCH_PATH` (0x8), alone among the bits, is the
  alternate search order: the directory of the DLL being loaded, in the
  application directory's place, then System32, for the DLL's static
  imports. With any `LOAD_LIBRARY_SEARCH_*` bit the search bits decide, as
  before. kernelbase's `LoadLibraryExW` passes `0x9` for
  `LOAD_WITH_ALTERED_SEARCH_PATH` and a name with a path separator; for a
  bare name it keeps the standard order (Learn leaves that case
  undefined). Before D957 kernelbase dropped the flag.

## M11 32-bit (WoW64) processes (D1124 to D1134)

An i386 (PE32) exe runs in the same host process and thread as minwine, with
its code under selector `0x23` (D1125). Slice 2 runs what the 32-bit ntdll,
kernelbase and kernel32 do: threads, exceptions, static TLS, child processes,
the registry's 32-bit view and System32 redirection (D1131, D1132); what is not
converted yet fails visibly.

**Limit.** Everything the guest's 32-bit code sees is placed below
`0x7FFF_0000`, or `0xFFFF_0000` for a large-address-aware image (D1124, D1128).
The exe and DLLs go at their preferred bases when free.

**Transition page** (D1128), mapped execute-read at the gate page's address
`0x7FFD_0000`, where an i386 process has no 64-bit gate page:

| offset | contents |
|---|---|
| `+0x00` | `ULONG`: the 32-bit entry's address (`page + 0x40`) |
| `+0x04` | `ULONG`: the Vulkan entry's address (`page + 0xC0`, D1169) |
| `+0x40` | 32-bit entry: `jmp far 0x33:page+0x50` |
| `+0x50` | 64-bit stub to the host's 32-bit gate |
| `+0x80` | "back to 64": `jmp far 0x33:page+0x90`, the return address of every host call into 32-bit code |
| `+0x90` | 64-bit stub to the host's return path |
| `+0xC0` | Vulkan entry: `jmp far 0x33:page+0xD0` (D1169) |
| `+0xD0` | 64-bit stub to the host's direct Vulkan call |

The rest of the page is `int3`. A 32-bit ntdll stub passes the address of
a `RawCall` (u64 arguments, handles sign-extended) in `ECX` and calls the
entry (D1125). FS holds a per-thread LDT selector whose base is the TEB32;
the transition restores the host's FS base from `TebBlock.wow64_host_fs`.

The Vulkan entry (D1169) is for `vulkan-1.dll`'s thunks only: ECX is the address
of the command's 64-bit argument slots, EDX its number. EDX:EAX is the result; ECX
has bit 0 when the driver ran the command (otherwise the thunk makes its
`MinwineVulkan` call) and bit 1 when the thread must enter the gate now. EBX, ESI,
EDI, EBP and FS are kept.

Where device memory is imported (a driver without `VK_EXT_map_memory_placed`,
D1167), a 32-bit program finds no sparse feature, queue or format, and a device or
resource that asks for one is refused (D1179).

**System calls from 32-bit code** (D1132): nt-abi's `wow64` thunks widen
each call's structures (`OBJECT_ATTRIBUTES32`, `UNICODE_STRING32`,
pointer-sized in/out values, handles) into the thread's
thunk area, call the x64 handler, and narrow its outputs back; information
classes with pointer-sized fields are converted one by one. File opens
under System32 are redirected to SysWOW64 unless the thread's
`TlsSlots[8]` (TEB64 `+0x14C0`) is nonzero, and key opens that name no view
get `KEY_WOW64_32KEY` when the name is absolute; a name relative to an open key
keeps that key's view (D1151). An `IO_STATUS_BLOCK32` is passed
on by its own address, marked in the upper half, and written in place in its
8-byte layout, by a request that pends too (D1135); `NtGetWriteWatch`'s
address array is marked the same way and gets 4-byte addresses (D1152). Every call has
its conversion (D1190, D1222); an information class that has none returns
`STATUS_NOT_IMPLEMENTED` with a log line, and one that no caller is served gets the
handler's own status, as 64-bit code does. Lists whose records point to strings behind them
(`NtQueryDirectoryObject`, `NtQueryOpenSubKeysEx`) are built in the thunk area, and as
many records as fit are given in their x86 form. `NtCreateUserProcess` takes the x86
process parameters, attribute list and `PS_CREATE_INFO` (0x48 bytes, inferred). `LdrLockLoaderLock`'s cookie has 32 bits in every process: the
low 16 bits of the thread id, then of the recursion level (D1143).

**Which processes are 32-bit** (D1152): `ProcessWow64Information` (class 26,
a `ULONG_PTR`) gives a process's PEB32, and 0 for a 64-bit process, for any
process handle and in both widths. The family arena's member record holds it
at offset 36. Its creator writes 1 there with the reservation of a 32-bit
child, which the child replaces once its PEB32 is built.

**Exceptions** (D1131): a fault in 32-bit code resumes in the 32-bit
`KiUserExceptionDispatcher` with ESP at the `EXCEPTION_POINTERS` words, then
the x86 `EXCEPTION_RECORD` and `CONTEXT` (`CONTEXT_ALL`, `CS 0x23`,
`DS`/`ES`/`SS`/`GS 0x2B`), below the faulting ESP. Threads start in the
32-bit `RtlUserThreadStart(start, argument)`, with the x87 control word 0x27F
(D1150). User APCs run in the 32-bit
ntdll under a registration at `fs:[0]` (D1143).

**Thread contexts** (D1190 to D1193, D1250, D1251): `NtGetContextThread` and
`NtSetContextThread` take the x86 `CONTEXT` (0x2CC bytes) for every 32-bit thread of
the process, in the same states as a 64-bit one (D1106). It is 4-byte aligned, and its flags need
no `CONTEXT_i386`; bits that name no part are dropped, and 0x40 is `STATUS_INVALID_PARAMETER`. In a call the registers are
those the call returns with: EIP the return address, EAX, ECX and EDX 0. A set takes
effect once, as the call leaves, for EBX, ESI, EDI, EBP, ESP, EIP and EFLAGS; EAX, ECX, EDX,
the x87 and the SSE state are the call's.
Selectors and the EFLAGS bits 32-bit code may not set are cut as they are set. A thread
that has not run is at the 32-bit `RtlUserThreadStart` with its routine in EAX, the
argument in EBX (the first thread: the exe's entry point and the PEB32) and ESP
`StackBase - 0x10` (inferred). A process instrumentation callback set by 32-bit code
(the first 4 bytes of any length from 4 on, D1253) is entered with EAX the status, ECX the address to
go on at and EDX its own address, which is minwine's own convention.

**Process blocks** (D1128, D1130):

| block | where | notes |
|---|---|---|
| TEB64 + TEB32 | one allocation of two TEB sizes; TEB32 = TEB64 + `0x2000` | TEB64 `WowTebOffset` (`+0x180C`) = `+0x2000`, TEB32 `WowTebOffset` (`+0xFDC`) = `-0x2000`; TEB32 `ExceptionList` = `0xFFFFFFFF`, `WOW32Reserved` (`+0xC0`) = the transition entry |
| `TebBlock.wow64_host_fs` | TEB64 `+0x1938` | `ULONG64`: the host's FS base, restored on every return to 64-bit code |
| thunk area | TEB64 `+0x4000`, `0x4_0000` bytes, in the same allocation (`TEB_BLOCK_SIZE`) | written only by the host's call thunks (D1132) |
| static TLS | TEB32 `ThreadLocalStoragePointer` (`+0x2C`) | the same per-thread array as the TEB64's, 4-byte elements (D1132) |
| PEB32, 32-bit process parameters, environment copy | below the limit | the exe's entry and every `DllMain` get the PEB32; its environment has `PROCESSOR_ARCHITECTURE=x86` and the `(x86)` program folders (D1128); a 64-bit child gets the 64-bit values back (D1149). `GALLIUM_DRIVER` is the same in both widths (D1173) |
| loader data | PEB32 `Ldr` | the i686 layout: 4-byte `LIST_ENTRY`s, `UNICODE_STRING32` names, SysWOW64 DLLs under their System32 names (D1132) |

**DLLs.** The 32-bit set (D1134, D1136, D1137, D1144, D1146,
D1147, D1148, D1150, D1151, D1165, D1171, D1175, D1180, D1185, D1186, D1189, D1621, D1624, D1627, D1628, D1630, D1632, D1634, D1637, D1639: ntdll, kernelbase, kernel32,
bcryptprimitives, advapi32, gdi32, user32, combase, ole32, oleaut32, shell32,
shfolder, comctl32, comdlg32, shcore, winspool, bcrypt, crypt32, wintrust,
wininet, uxtheme, imm32, dwmapi, shlwapi, sensapi, msimg32, version, dbghelp, faultrep,
mpr, riched20, msftedit, ws2_32, wsock32, iphlpapi, psapi, powrprof, userenv,
wtsapi32, secur32, ncrypt, imagehlp, cfgmgr32, cryptsp, winmm,
mmdevapi, usp10, setupapi, winhttp, gdiplus, rpcrt4, msvcrt, ucrtbase,
vcruntime140, avrt, tbs, ntdsapi, hid, xinput1_1 to xinput1_4, xinput9_1_0,
dinput, dinput8, dsound, msi, vulkan-1, d3dcompiler_47, msvcp140, msvcp140_2, xaudio2_9, msacm32, mfplat, mfreadwrite, mfmediaengine, wmadmod, mscoree, oleacc, cabinet, urlmon, advpack, sfc, fusion, msvcr80, msvcp80, pdh, uiautomationcore, steamclient64 (as `steamclient.dll`, installed by `--steam`),
and the programs `regsvr32.exe` and
`msiexec.exe`) is built for
`i686-pc-windows-gnu` into `target/guest/syswow64` (D1126, D1129) and
installed in the prefix's `Windows\SysWOW64`, the search directory after the
application's. Under
`--system32 DIR`, a `syswow64` beside `DIR` overlays that folder instead (D1140).
`cargo xtask mesa-stage` adds the pinned Mesa's x86 `opengl32.dll` and
`libgallium_wgl.dll` (D1149). A path under `System32` names `SysWOW64`'s file, for the loader
as for file calls (D1136), and for the program `CreateProcess` starts, where
System32's stands in for one SysWOW64 lacks (D1139). `exports32.def` in a DLL's crate lists the names
only its 32-bit build exports, as kernel32's Interlocked functions, with
forwarders and aliases where they are another function's (D1150). The DLLs'
preferred bases follow D1129's rule (16 MiB x64 slot k becomes `0x7000_0000 +
k × 4 MiB`): ntdll `0x7000_0000`, kernelbase `0x7040_0000`, kernel32
`0x7080_0000`, d3dcompiler_47 `0x7D40_0000`, vulkan-1 `0x7AC0_0000`, msvcp140 `0x71C0_0000`,
msvcp140_2 `0x6E40_0000`, xaudio2_9 `0x76C0_0000`, msacm32 `0x6980_0000`, faultrep `0x6900_0000`, gameux `0x68C0_0000`, mfplat `0x6D40_0000`,
mfreadwrite `0x6D00_0000`, mfmediaengine `0x65C0_0000`, wmadmod `0x6880_0000`. Synthesized modules (`d3d12.dll`) exist in 32-bit
processes too, and a vendor DLL such as `nvapi.dll` is hidden in SysWOW64 as
`nvapi64.dll` is in System32 (D1172). A missing export binds to a fail-closed thunk; a missing DLL
fails the load (D1135). The 32-bit ntdll adds `RtlWow64EnableFsRedirection`
and `RtlWow64EnableFsRedirectionEx`, which fail with `STATUS_NOT_IMPLEMENTED`
in a 64-bit process (D1132).

**Vulkan** (D1160 to D1164): a 32-bit caller's `MinwineVulkan` block has the same
16 slots, one per Vulkan parameter: a 64-bit parameter joined from its two stack
words, a `float` as its bits, anything narrower zero-extended. Structures behind
the pointers have the Windows x86 layout. A dispatchable handle is a value of
minwine's, `generation << 24 | (slot + 1) << 3`: a multiple of 8, never 0, below
2 GiB. All other Vulkan handles are the driver's 64-bit ones. Mapped device memory
lies below the program's limit, in ranges `VirtualQuery` shows as `MEM_MAPPED`,
committed, read and write (D1165 to D1169).

**The C++ library** (D1175, D1176): in a 32-bit program msvcp140's objects have
Microsoft's x86 layouts (offsets in `guest-dlls/msvcp140/src/layout.rs`). Sizes,
x64 then x86: `ios_base` 0x48, 0x38; `basic_ios` 0x60, 0x48; `basic_streambuf`
0x68, 0x38; `basic_filebuf` 0x98, 0x58; `basic_ostream` 0x70, 0x50;
`basic_istream` 0x78, 0x60; `basic_iostream` 0x80, 0x68; `locale` 0x10, 8;
`_Locimp` 0x38, 0x20; `_Locinfo` 0x68, 0x34; `std::string` 0x20, 0x18;
`_Mtx_internal_imp_t` 0x50, 0x30; `_Cnd_internal_imp_t` 0x48, 0x28;
`std::function` 0x40, 0x28; `system_error` 0x28, 0x14. Members are `__thiscall`;
the x86 names are computed from the x64 ones.

**Window system** (D1134): `MinwineWindow`'s structures are x86's in 32-bit
code and converted per operation, but for `GetRawInputBuffer`'s records, which
are x64's as on Windows. Menu, cursor, accelerator and input context handles
have a narrow form there: kind in bits 28 to 30 (menu 1, cursor 2, accelerator
3, input context 4), generation in bits 16 to 27, slot + 1 below.

## M11 opens by file id, and paths without reparse points (D1120)

No new call.

- **`FILE_OPEN_BY_FILE_ID`** (`NtCreateFile`, `NtOpenFile`): the object name
  is the id's 8 bytes (`FILE_INTERNAL_INFORMATION`) or 16
  (`FILE_ID_INFORMATION`), the root directory a handle to any file of the
  volume (or NULL, and the id after `\??\C:\`), the disposition `FILE_OPEN`. Only an id this process was given is
  found, else `STATUS_INVALID_PARAMETER`; 16 bytes that are no file id are
  `STATUS_OBJECT_NAME_NOT_FOUND`.
- **`OBJ_DONT_REPARSE`** (0x1000): a path through a symbolic link reparse
  point is `STATUS_REPARSE_POINT_ENCOUNTERED` (0xC000050B, Win32 error
  4395). A drive letter is not one.

## M11 data-file module handles (D1119)

`LoadLibraryEx` gives a file mapped flat for its resources as its base with
bit 0 set (`LOAD_LIBRARY_AS_DATAFILE`, `_EXCLUSIVE`), and one mapped as an
image with bit 1 set (`LOAD_LIBRARY_AS_IMAGE_RESOURCE`). ntdll's resource
functions (`LdrFindResource_U`, `LdrAccessResource`,
`LdrpResGetMappingSize` ...) take both; no other `Ldr*` function does.

## M11 token and pipe additions (D1281)

No new call. The access check's treatment of entries it cannot evaluate, and
symbolic links in the security calls, are D1282's; conditional entries are
D1401's.

- **`TokenRestrictedSids`** (`NtQueryInformationToken` class 11):
  `TOKEN_GROUPS` with no entry, as no token here has restricting SIDs.
- **`FSCTL_PIPE_IMPERSONATE`** (0x0011001C, `NtFsControlFile`) on the server's
  end of a pipe: the calling thread impersonates the client with a token of the
  level `SecurityImpersonation`. Before the server has read from the pipe it is
  `STATUS_CANNOT_IMPERSONATE` (0xC000010D, Win32 error 1368).

## P01 (D1271, D1272): the thread's `errno` in ntdll

`TebBlock.crt_errno`, at 0x1948 from the TEB (0x1088 from a TEB32), is the
thread's `int` that `ntdll!_errno` returns the address of: 0 in a new thread,
and written by no function of ntdll. It takes no TLS index.

## M11 the containers of ntdll (P03, D1275)

No new call. The structures programs embed keep the layouts of `wdm.h`,
`ntddk.h` and phnt; sizes are for x64 / x86.

| structure | size | fields, in order |
|---|---|---|
| `RTL_BITMAP` | 16 / 8 | `ULONG SizeOfBitMap`, `PULONG Buffer` |
| `RTL_BITMAP_EX` | 16 / none | `ULONG64 SizeOfBitMap`, `PULONG64 Buffer` |
| `RTL_SPLAY_LINKS` | 24 / 12 | `Parent` (the root's is itself), `LeftChild`, `RightChild` |
| `RTL_BALANCED_NODE` | 24 / 12 | `Children[2]`, `ParentValue` (low bits: balance or red) |
| `RTL_RB_TREE` | 16 / 8 | `Root`, `Min` (bit 0: `Encoded`, refused) |
| `RTL_GENERIC_TABLE` | 72 / 40 | `TableRoot`, `InsertOrderList`, `OrderedPointer`, `WhichOrderedElement`, `NumberGenericTableElements`, the three routines, `TableContext` |
| `RTL_BALANCED_LINKS` | 32 / 16 | `Parent`, `LeftChild`, `RightChild`, `CHAR Balance`, `Reserved[3]` |
| `RTL_AVL_TABLE` | 104 / 56 | `BalancedRoot`, `OrderedPointer`, `WhichOrderedElement`, `NumberGenericTableElements`, `DepthOfTree`, `RestartKey`, `DeleteCount`, the three routines, `TableContext` |
| `PREFIX_TABLE` | 16 / 8 | `NodeTypeCode` (0x200), `NameLength`, `NextPrefixTree` |
| `PREFIX_TABLE_ENTRY` | 48 / 24 | `NodeTypeCode` (0x201, 0x202), `NameLength`, `NextPrefixTree`, `Links`, `Prefix` |
| `RTL_DYNAMIC_HASH_TABLE` | 40 / 36 | `Flags` (1: ntdll owns it), `Shift`, `TableSize`, `Pivot`, `DivisorMask`, `NumEntries`, `NonEmptyBuckets`, `NumEnumerators`, `Directory` (ours) |
| `RTL_DYNAMIC_HASH_TABLE_ENTRY` | 24 / 12 | `Linkage`, `Signature` (0: an enumerator) |
| `RTL_DYNAMIC_HASH_TABLE_CONTEXT` | 24 / 12 | `ChainHead`, `PrevLinkage`, `Signature` |
| `RTL_DYNAMIC_HASH_TABLE_ENUMERATOR` | 40 / 20 | `HashEntry` or `CurEntry`, `ChainHead`, `BucketIndex` |
| `RTL_HANDLE_TABLE` | 48 / 32 | `MaximumNumberOfHandles`, `SizeOfHandleTableEntry`, `HeapAllocated`, `CommittedHandleCount`, `FreeHandles`, `CommittedHandles`, `UnCommittedHandles`, `MaxReservedHandles` |
| `RTL_RESOURCE` | 96 / 56 | `CriticalSection`, `SharedSemaphore`, `NumberOfWaitingShared`, `ExclusiveSemaphore`, `NumberOfWaitingExclusive`, `LONG NumberOfActive` (below 0: exclusive), `ExclusiveOwnerThread`, `Flags`, `DebugInfo` (NULL) |
| `RTL_MEMORY_ZONE` | 56 / 28 | a segment (`NextSegment`, `Size`, `Next`, `Limit`), `Lock`, `LockCount`, `FirstSegment` |

An atom table starts with the signature `Atom`; the rest of it, and all of a
block lookaside, is private.

## M11 tokens and object names (P05, D1300)

Calls 220 to 237. Numbers 206 to 219 are kept for another package.

- **Tokens** (220 to 228): `NtDuplicateToken`, `NtSetInformationToken`,
  `NtFilterToken`, `NtAdjustGroupsToken`, `NtPrivilegeCheck`,
  `NtAccessCheckByType`, `NtAccessCheckByTypeResultList`, `NtCompareTokens` and
  `NtImpersonateAnonymousToken`, with `ntseapi.h`'s arguments. A 32-bit
  program's `TOKEN_GROUPS`, `TOKEN_OWNER` and the like are widened on the way
  in and narrowed on the way out, sizes included.
- **Names** (229 to 237): `NtCreateDirectoryObjectEx`,
  `NtCreateSymbolicLinkObject`, `NtMakeTemporaryObject`,
  `NtMakePermanentObject`, `NtSetInformationSymbolicLink`,
  `NtCreatePrivateNamespace`, `NtOpenPrivateNamespace`,
  `NtDeletePrivateNamespace` and `NtCompareObjects`.
  `NtCreateDirectoryObject` has no number: it is the `Ex` form with neither a
  shadow directory nor flags. The boundary descriptor has the same layout in
  both widths.
- **In the family region** (no layout change) a directory, link or namespace is
  an event whose first state word is not 0: 1 for a link, whose target follows
  its name in the catalog entry with its length in the second word, else the
  directory's instance number. What is in such a directory has the catalog name
  `\*<instance in hex>\<name>`.
- **`RootDirectory`** in the `OBJECT_ATTRIBUTES` of every named object may be
  a directory's handle, a private namespace's included.

## M11 processes suspended and more NT calls (P05, D1301)

- **Processes** (238 to 243): `NtSuspendProcess`, `NtResumeProcess`,
  `NtCreateProcessStateChange`, `NtChangeProcessState`,
  `NtCreateThreadStateChange` and `NtChangeThreadState`, with phnt's arguments.
- **Atoms** have no number: `NtAddAtom`, `NtAddAtomEx`, `NtFindAtom`,
  `NtDeleteAtom` and `NtQueryInformationAtom` go to the global atom table's
  operation of `MinwineWindow`.
- **Files** (244 to 246, 248): `NtQueryEaFile`, `NtSetEaFile`,
  `NtCreateMailslotFile` and `NtExtendSection`. `NtCreateFile` takes a
  `FILE_FULL_EA_INFORMATION` list in its last two arguments and opens a
  mailslot's client by `\??\MAILSLOT\<name>`. `FileMailslotQueryInformation`
  (26) and `FileMailslotSetInformation` (27) are answered for a mailslot.
- **Objects** (247, 249 to 251): `NtAllocateReserveObject`, whose handles
  `NtQueueApcThreadEx` and `NtSetIoCompletionEx` take, `NtOpenSession`,
  `NtNotifyChangeSession` and `NtAcquireProcessActivityReference`, which is
  always `STATUS_ACCESS_DENIED` (D1401).
- 37 more calls have no number: ntdll makes them of others
  (`guest-dlls/ntdll/src/ntbase`), or answers a refusal itself.

## M11 gdi32's regions, paths, palettes and fonts (P10, D1310)

No new NT call. `GDI_DC` (109) and `GDI_TEXT` (101) have more selectors
(`nt_types::window::gdi_ext`). A coordinate, count or flag is the low half of
its slot; FLOATs travel as their bits; `XFORM`, `RGNDATA`, `PALETTEENTRY`,
`POINT` and `COLORADJUSTMENT` in guest memory are Windows' own layouts. "OK"
marks a value that has `gdi_dc::OK` (bit 32) set on success.

| `GDI_DC` | arguments |
|---|---|
| 51 LP_TO_DP | `[hdc, points*, count]`, in place |
| 52 MODIFY_WORLD | `[hdc, mode, xform*]` |
| 53 GET_TRANSFORM | `[hdc, which, xform*]`: `which` is 0x203 world to page, 0x304 page to device, 0x204 world to device, 0x402 device to world |
| 54 COMBINE_XFORM | `[out*, a*, b*]`: `a`, then `b` |
| 55 POLY_RGN | `[points*, counts*, polygons, mode]`: the region |
| 56 SET_RECT_RGN | `[hrgn, l, t, r, b]` |
| 57 OFFSET_RGN | `[hrgn, x, y]`: the region's type |
| 58 EQUAL_RGN | `[a, b]` |
| 59 RECT_IN_RGN | `[hrgn, l, t, r, b]` |
| 60 RGN_DATA | `[hrgn, size, data*]`: the size, or the bytes written |
| 61 EXT_RGN | `[xform*, size, data*]`: the region |
| 62 OFFSET_CLIP | `[hdc, x, y]`: the clip's type |
| 63 RANDOM_RGN | `[hdc, hrgn, which]`: OK, 1 or 0 |
| 64 SET_META | `[hdc]`: the region's type |
| 65 NEAREST_COLOR | `[hdc, color]`: OK, the colour |
| 66 BOUNDS | `[hdc, set, rect*, flags]`: the flags |
| 67 COLOR_ADJUST | `[hdc, adjustment*, set]` |
| 68 VALUE | `[hdc, which, set, value]`: OK, the value before; `which` is 0 the arc direction, 1 the miter limit, 2 the character extra, 3 the mapper flags; 4 the justification, only set, whose number of breaks is one more argument |
| 69 PATH | `[hdc, op, mode]`: `op` is 0 begin, 1 end, 2 abort, 3 close the figure, 4 flatten, 5 widen, 6 stroke, 7 fill, 8 both, 9 to a region, 10 to the clip |
| 70 GET_PATH | `[hdc, points*, types*, count]`: OK, the points |
| 71 BEZIER | `[hdc, points*, count, to]` |
| 72 POLYLINE_TO | `[hdc, points*, count]` |
| 73 POLY_DRAW | `[hdc, points*, types*, count]` |
| 74 POLY_POLY | `[hdc, points*, counts*, polygons, closed]` |
| 75 ARC_TO | `[hdc, l, t, r, b, x1, y1, x2, y2]` |
| 76 ANGLE_ARC | `[hdc, x, y, radius, start, sweep]` |
| 77 SET_PALETTE | `[hpal, start, count, entries*, animate]`: the entries set |
| 78 RESIZE_PALETTE | `[hpal, count]` |
| 79 NEAREST_INDEX | `[hpal, color]`: OK, the index |
| 80 SET_BITMAP_BITS | `[hbitmap, count, bits*]`: the bytes used |
| 81 BITMAP_DIMENSION | `[hbitmap, set, w, h, size*]` |
| 82 DIB_PATTERN | `[info*, bits*, usage]`: the brush |
| 83 PLG_BLT | `[dst, points*, src, sx, sy, sw, sh, mask, mx, my]` |

| `GDI_TEXT` | arguments |
|---|---|
| 10 CHAR_WIDTHS | `[hdc, first, count, codes*, out*, kind]`: `count` numbers from `first` on, or at `codes`; `kind` has the bits 1 glyph indices, 2 `ABC` or `ABCFLOAT`, 4 FLOATs |
| 11 KERNING | `[hdc, count, pairs*]`: the number of pairs |
| 12 FONT_DATA | `[hdc, table, offset, buffer*, size]`: OK, the bytes |
| 13 UNICODE_RANGES | `[hdc, set*]`: the size of the GLYPHSET |
| 14 FACE | `[hdc, buffer*, capacity]`: UTF-16 units with the NUL |
| 15 CHARSET | `[hdc, signature*]`: OK, the character set |
| 16 ADD_MEMORY | `[data*, size, count*]`: the handle |
| 17 REMOVE_MEMORY | `[handle]` |
| 18 ADD_FILE | `[path*, units, flags, data*, size]`: the faces added |
| 19 REMOVE_FILE | `[path*, units, flags]` |
| 20 EXTENT_GLYPHS | `[hdc, glyphs*, count, max_extent, fit*, dx*, size*]` |
| 21 WIDTH_INFO | `[hdc, info*]`: GetCharWidthInfo, three LONGs (D1404) |

## M11 debugging (P18, D1326)

- **Calls 260 to 265** are phnt's debug object calls. `NtWaitForDebugEvent`
  answers the x64 `DBGUI_WAIT_STATE_CHANGE` (184 bytes) for either width; the
  32-bit ntdll gives its caller the x86 one.
- **`MinwineDebugReport` (266)** `(EXCEPTION_RECORD *, CONTEXT *, flags)`: ntdll's
  exception dispatcher tells the debugger of an exception and waits until it is
  continued. Flags: bit 0 the first chance; bit 1 the thread is past the `INT3`
  that raised it. `DBG_CONTINUE`: the thread goes on with the context, which the
  debugger may have changed; anything else: it was not dealt with. ntdll calls it
  only when bit `DEBUGGED` of `minwine_flags` in `KUSER_SHARED_DATA` is set.
- **`minwine_debug_string`** `(code, ULONG_PTR *parameters, count)`: a private
  export of ntdll for kernelbase's `OutputDebugString`: TRUE if a debugger took
  the string.
- **`ThreadWow64Context` (29)** of `NtQueryInformationThread` and
  `NtSetInformationThread`: a `WOW64_CONTEXT` of a 32-bit debuggee's thread. Any
  other thread is `STATUS_NOT_IMPLEMENTED`.
- **`TEB.DbgSsReserved`**: `[1]` is the thread's debug object, `[0]` kernelbase's
  list of the handles that came with events.
- **The connection** (`crates/nt-layer/src/debug/wire.rs`). The debugger listens
  on the abstract stream socket `minwine-debug-<its host pid>-<nonce, 16 hexadecimal
  digits>`, takes peers of its own user only, and has one connection for each
  debuggee. A frame is a 64-byte head (`u32` operation, `u32` thread id or status,
  `u32` data length, 4 unused bytes, six `u64` arguments) and at most 1 MiB of data.
- **The debuggers' table** of the family arena has an entry for each member: a bell
  its owner thread sleeps on, a state (0 none, 1 asked to come, 2 debugged and its
  children too, 3 debugged alone) and the debugger's Windows and host process ids
  and nonce.

## M11 metafiles, colour spaces and print jobs (P11, D1312)

No new NT call. `GDI_DC` (109) has more selectors (`nt_types::window::gdi_ext`):

| `GDI_DC` | arguments |
|---|---|
| 68 VALUE | two more `which`: 5 the ICM mode (1 off, 2 on), 6 the arc direction on the device while a metafile plays (0 none) |
| 84 META_DC | `[wmf]`: a DC that records an enhanced (0) or a Windows (1) metafile |
| 85 META_FILE | `[op, enh, a]`: `op` 0 makes a handle for the metafile kept at address `a`, 1 gives the address of handle `a`, 2 gives it and ends the handle |
| 86 META_COVER | `[hdc, points*, count, out*]`: the box around logical points joins what drawing on a metafile's DC covers; with `out` the device `RECT` covered since the last such call: 1, or 2 when nothing was |
| 87 BRUSH_PATTERN | `[hbrush, out*, capacity]`: a `PatternHead`, then a `u32` a pixel: the size of it all |
| 88 COLOR_SPACE | `[logcolorspacew*]`: the colour space |
| 89 SELECT_COLOR_SPACE | `[hdc, hcolorspace]`: the one before |
| 90 COLOR_SPACE_DATA | `[hcolorspace, out*, size]` |
| 91 DELETE_COLOR_SPACE | `[hcolorspace]` |

The host keeps a metafile DC's state, path, mapping and what drawing covered; it
has no surface. gdi32 writes the records, keeps a metafile's bytes on the
process heap, and plays them through its own functions: the host never parses a
metafile. A handle's type (bits 16 to 22) is `0x21` for an enhanced metafile's
DC, `0x66` for a Windows metafile's, `0x46` for an `HENHMETAFILE` and `0x26` for
an `HMETAFILE`. Stock object 20 is the colour space sRGB.

## M11 serial ports (D1305)

- **`NtCreateFile`** of a host terminal that is nobody's session's gives a
  serial port: a file object of device type `FILE_DEVICE_SERIAL_PORT` (0x1B).
  Any other character device is refused as before. A real port must be named in
  the prefix, by a value of `HKLM\SOFTWARE\minwine\SerialPorts` (`COM1` =
  `/dev/ttyUSB0`, `REG_SZ`), which also makes `\??\COM1` open it; one that is not
  is refused with `STATUS_ACCESS_DENIED` and not opened at all (D1412).
- **`NtDeviceIoControlFile`** (call 153) on it serves `ntddser.h`'s codes
  (`nt_types::serial::ioctl`), with the records of `nt_types::serial`, the
  same in both widths. `IOCTL_SERIAL_WAIT_ON_MASK` waits, as a pending
  request on an asynchronous file object. An unknown code, and one the device
  cannot carry out, is `STATUS_INVALID_DEVICE_REQUEST`; a short buffer
  `STATUS_BUFFER_TOO_SMALL`.

## user32: Dynamic Data Exchange between processes (M11, P13, D1316)

A WM_DDE_* message for a window of another process of the prefix is private message `0x7FFF_000E`
(`nt_types::window::private::DDE`), whose `lParam` is a COPYDATASTRUCT that the host copies as it does
WM_COPYDATA's (D540). `dwData` is what the record is (`nt_types::window::dde`): 0 a message to post, 1
one to send (WM_DDE_INITIATE and its answer), 2 and 3 the notice of a service name that was registered
or unregistered. `lpData` is `crates/dde`'s `wire::Record`: atoms and registered formats as names,
global memory as bytes. The receiving user32 makes atoms and blocks of its own from it.

The window table's style bits have bit 3 (`WS_PUB_UNICODE`): the window's character set, which
IsWindowUnicode answers for another process's window. A process's windows leave the table when another
process asks for windows after its end, not at the next sweep.

## user32: WinEvents between processes, the mouse's history and BlockInput (M11, P13, D1316, D1317, D1410)

Each thread with a WinEvent hook or a shell hook window has a message-only window of class
`MinwineWinEvents`. Private message `0x7FFF_000F` (`private::WIN_EVENT`) brings it an event
(`nt_types::winevent::Event`). Within the process, `wParam` is the hook and `lParam` a heap block the
receiver frees; from another process `wParam` is 0 and `lParam` a COPYDATASTRUCT the host copies (D540),
and the event's time is the low 32 bits of the system time in milliseconds, since each process's tick
count starts with it (D53). The section `MinwineWinEvents` in the prefix's named objects, one page, has at
offset 0 a 32-bit count of the times a process made its first such window for a thread (D1410): a process looks
for listeners again when it changed.

Two more selectors of operation MOUSE (`nt_types::window::mouse`):

| selector | arguments and answer |
|---|---|
| 20 HISTORY | `[point*, out*, count, high_resolution]`: the points written; `MovePoint` is 24 bytes in either width |
| 21 BLOCK | `[on]`: the calling thread blocks or unblocks the process's input |

## M11 user32's windows, menus and settings (P12, D1314)

There is no new NT call. Existing window operations have new selectors, all
answered in the caller's process. A selector is the operation's first argument
unless the table says otherwise.

| operation | selector | arguments and answer |
|---|---|---|
| MESSAGE_INFO | 3 | `[3, value]`: SetMessageExtraInfo, the value before |
| | 4 | `[4, convert]`: does the caller have a message queue? With `convert` it gets one |
| | 5 | `[5, thread]`: 1 when a thread of this process with a queue has not looked for messages for five seconds |
| | 6 | `[6]`: the last message's INPUT_MESSAGE_DEVICE_TYPE and, from bit 32, its INPUT_MESSAGE_ORIGIN_ID |
| | 7 | `[7, thread]`: the window whose answer the thread's SendMessage waits for, or 0 |
| | 8 | `[8, hwnd, setting]`: the window's thread gets the private message POWER |
| GDI_STOCK | second argument 2 | `[index, 2, color]`: SetSysColors for one element |
| | second argument 3 | `[what, 3]`: how many objects the process has: 0 GDI, 1 USER, 2 and 4 the most of each so far |
| shape | 7 UPDATE | `[hwnd, bitmap, key, alpha, flags, left \| top << 32, right \| bottom << 32]`: UpdateLayeredWindow. `flags`: 1 the key counts, 2 the bitmap's alpha counts, 4 only the rectangle is new, 8 change nothing and say whether it may be updated, 16 `alpha` is new |
| mouse | 19 SWAP | `[set, on]`: SwapMouseButton, the setting before |
| focus | 19 THREAD_INPUT | `[thread, out*]`: a `ThreadInput` |
| | 20 ATTACHED | `[thread]`: does it share its input state with the caller? 0 asks whether any thread does |
| | 21 MOVE_SIZE | `[hwnd or 0]`: the caller moves or sizes this window, or none any more |
| relation | 11 DESTROYING | is the window being destroyed? |
| | 12 NOTE | `[which, mask, value]`: a number kept for a window of this process; the one before. `which`: 0 the system control it is, 1 DDC_* flags, 2 DCDC_* flags, 3 its DPI_HOSTING_BEHAVIOR, 4 feedback settings, 5 FlashWindow's state |
| menu | LOAD | `[template*, 0, 1]`: LoadMenuIndirect, of a template whose size nobody gives |
| clipboard | 31 FORMATS | `[formats*, capacity]`: GetUpdatedClipboardFormats, how many there are |
| cursor | 21 ORIGIN | `[handle, 0, module, name]` sets where an image was loaded from; `[handle, 1, units*]` answers the module and writes the name (260 units); `[handle, 2]` answers the resource id, with bit 32 for a system image |
| | 22 REPLACE | `[id, handle]`: SetSystemCursor |
| dpi | 18 HOSTING | `[set, value]`: the thread's DPI_HOSTING_BEHAVIOR, the one before |
| | 19 PROCESS_CONTEXT | the process's own DPI_AWARENESS_CONTEXT |
| | 20 PROCESS_DPI | the system DPI at that context |

`ThreadInput` is 72 bytes in both widths: the GUI_* flags (8 bytes), then the
active window, the focus, the capture, the menu's owner, the window being moved
or sized and the caret's window (8 bytes each), and the caret's RECT at 56.

Private message `0x7FFF_000D` (POWER) goes to a window's thread, with the place
of a registered power setting in user32's list as wParam; user32 takes it and
sends the setting's value in a WM_POWERBROADCAST. The fifth
word of POST is 1 for the LB_DIR or CB_DIR that DlgDirList posts, whose path is
a copy that user32 keeps until the list box has read it; nothing in the message
says so (D1315).

## M11 volumes and DOS devices (P07, D1304)

NT calls 280 and 281; the child bootstrap does not change.

- `NtSetVolumeInformationFile(FileHandle, IoStatusBlock, FsInformation, Length,
  FsInformationClass)` takes `FileFsLabelInformation` (2) of the root directory
  of C: or Z:, and keeps the label in the prefix.
- `MinwineDosDevices(Operation, Name, Target, Buffer, Length, ReturnLength)` is
  private to minwine's DLLs, through ntdll's private export
  `minwine_dos_devices`. `Name` and `Target` are `PUNICODE_STRING`s, lengths are
  in bytes, and the operations are `nt_types::volume::op`: 0 define, 1 remove by
  the target's beginning, 2 remove the exact target, 3 the targets of a name
  (newest first), 4 the names, 5 the mounted folders, each list with a NUL after
  each string. At most 1024 names, 32766 units of mappings for one and 4 MiB for
  all are kept: more is `STATUS_INSUFFICIENT_RESOURCES` (D1413).
- The registry has the state, below `HKLM\SECURITY\minwine`: `DosDevices`
  (volatile; a `REG_MULTI_SZ` per name), `MountPoints` (a value per folder, its
  data the volume's drive letter) and `VolumeLabels` (a value per drive letter).
- `\??\Volume{GUID}` and `\??\GLOBALROOT\...` are names of NT paths. A name that
  is not there is looked up among the defined ones, through at most 32.
- `FSCTL_SET_REPARSE_POINT` and `FSCTL_GET_REPARSE_POINT` know
  `IO_REPARSE_TAG_MOUNT_POINT` with a volume's name, and
  `FSCTL_DELETE_REPARSE_POINT` (`0x900AC`) takes such a point away again. In the
  host such a folder is a symbolic link; `crates/nt-layer/src/reparse.rs` has the
  markers its target begins with.
- `FSCTL_MINWINE_LINK_NAMES` (`0x93408`), private: the names of the open file
  as UTF-16, each from its volume's root (`\dir\file`) with a NUL, the one it is
  open by first. `STATUS_BUFFER_OVERFLOW` when they do not all fit.

## combase's data (D1481)

This replaces what "M9 COM" says of two things:

- **The free-threaded marshaler's data** is 76 bytes: the 48 of an `OBJREF_CUSTOM` with
  `CLSID_InProcFreeMarshaler`, then the 28 that the marshaler itself writes and reads: the `MSHLFLAGS`, the
  interface pointer in 8 bytes, and a GUID of the process's own. In bytes without that GUID the pointer is not
  used (`crates/com/src/objref.rs`).
- **The thread state** has no fixed offsets that another DLL reads.

## msvcrt's descriptor table (D1464)

This replaces what "msvcrt's descriptor table (M11, D1230)" says of two things:

- **`lockinitflag`** is 1 from the first file on that a descriptor has, and its CRITICAL_SECTION is initialized
  then. msvcrt holds it while it uses the descriptor.
- **`__badioinfo`** has 0x80 (text) in `osfile`.

`_fmode` is 0 until the program writes it, which means text.

## user32's core (D1499)

- **FORWARD** is `[thread, number, record*]`. The number, `HOOK_FORWARD`'s (`0x7FFF_000C`) wParam, is one that only
  user32 knows, not the address of the caller's block, as "Window hooks" has it: the thread that waits for a low-level
  hook may have gone on when it is served.
- Private message **`0x7FFF_0010`** (`private::STYLE`): user32 changes a style of a window in the window's thread.
  `wParam` is `GWL_STYLE` or `GWL_EXSTYLE`, `lParam` the new style; the answer is the one before.
- A message number above `0x1FFFF` that a program gives is refused before it reaches the bridge.
- `DESTROY_DONE` is asked for each child, before the parent gets its WM_NCDESTROY.
