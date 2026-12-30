# D1645. M11: the information classes answer as a native run shows, from one table

- **Status:** active
- **Recorded:** 2026-12-30
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

**Decision.** `crates/nt-types/src/classes.rs` has a row for every class of
`NtQuerySystemInformation`, `NtQuerySystemInformationEx`, `NtQueryInformationProcess` and
`NtQueryInformationThread` that Windows 10.0.26100 has, for 64-bit and for 32-bit code: the
buffer's alignment, the lengths taken, the status and `ReturnLength` of another length, whether the
length or the handle is looked at first, the right the handle needs, the `Ex` call's input, and
what comes after the checks. A class without a row is `STATUS_INVALID_INFO_CLASS`. What comes
after the checks is one of three:

- **Answers**: minwine has the value.
- **Refuses**: Windows refuses a normal user; the same status.
- **Lacks**: Windows answers and minwine has no true value. The call is
  `STATUS_NOT_IMPLEMENTED` after the row's checks, and the log names the class once.

No class succeeds with a value that minwine does not have.

**Evidence.** Native run 52788880156 of `m11_ntclasses_probe` and `m11_wow64_ntclasses_probe`
(`docs/m11-evidence/ntclasses/run-52788880156/`), its lines for a normal user. The test
`crates/nt-types/tests/ntclasses.rs` reads the filed output and compares every row with it; the few
classes whose checks depend on the buffer's content are named in the test's `UNSAID`. Lengths that
follow the machine (processors, processes) are computed from ours. No value was taken from the run:
the probe prints none.

**Where the values come from.** One place each, so that two calls agree:

- memory: what `GlobalMemoryStatusEx` says, all of it available and nothing committed;
- processors, NUMA nodes, caches: the topology (D777); the brand string is the host processor's;
- the boot time is the start of the process, where minwine's clocks start; the time zone is UTC;
  the clock's rate is `GetSystemTimeAdjustment`'s;
- no kernel debugger; no global flags; I/O priority and page priority normal unless set;
- the command line and the image's headers: what the runtime started the program with;
- `SystemHandleCountInformation`: the counts of the process list.

**Also changed, from the run.** A process's basic information has its 64-byte form (32 bytes for
32-bit code). The records of processor times are whole ones only, except for 32-bit code. CPU sets
and cycle times too short for one record are `STATUS_BUFFER_TOO_SMALL`; the CPU sets' input is
always a handle, NULL allowed. An unknown firmware table provider is `STATUS_NOT_IMPLEMENTED`,
which gives the `ERROR_INVALID_FUNCTION` that D806 saw. The handle count's `ReturnLength` is 4 in
its 8-byte form too. `ThreadDynamicCodePolicyInfo` and `ThreadPagePriority` need the limited right
only. `ProcessGroupInformation` needs a `ReturnLength`.

**Inferred.** The classes' names and the structures' fields are phnt's. So are the meaning of the
zeros (no protection, Win32 subsystem, no child process restriction), the start of the
kernel's half as `MmSystemRangeStart`, the architecture bits of classes 181 and 230, and x86 as the
emulated processor. The run's normal user still had an elevated token (`elevated=1`, medium
integrity, no administrators group): a class that looks at the elevation may refuse a real
normal user another way. Suspects are system 148 and 194 and process 85, all refused in the run.

**Not as Windows.**

- 32-bit code: a length or a refusal that only the x86 row has is answered without a look at the
  handle; the return lengths below zero that WOW64 leaves for some short buffers are not copied;
  a misaligned buffer of megabytes is refused where WOW64 copies it.
- System classes 31 and 139 below 4 bytes, and 150 without a buffer, have the status of the other
  short lengths. The content of the buffer is not looked at in classes 53, 103, 210, 211 and 222,
  thread class 49 and process class 52, which minwine lacks.

**Replaces** the two class bounds of D597 for these query calls (the bounds of the set calls
stay), the short statuses and optional input of D777 and D1107, D806's status for an unknown
provider, D832's `ReturnLength` of the 8-byte handle count, and D1132's refusal to convert the
classes that have an x86 row here.

Cases `m11_ntclasses`, `m11_wow64_ntclasses`.
