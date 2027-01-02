# D1326. A process debugs another of its prefix

- **Status:** active
- **Recorded:** 2026-12-27
- **Milestone:** M11
- **Amended by:** D1411, D1417, D1655, D1656
- **Superseded by:** —

Package P18 of the base API plan: the Windows debugging API works between the
minwine processes of one prefix, in both widths. `CreateProcess` takes
`DEBUG_PROCESS` and `DEBUG_ONLY_THIS_PROCESS`, `DebugActiveProcess` attaches to a
running process, and the debugger gets every event, reads and changes the
debuggee's memory and threads, and decides on its exceptions. NT calls 260 to
266 and the connection are in `docs/abi.md`, "M11 debugging". Decided by the
agent building the package, and flagged for review in the pull request.

It amends D278 (the two creation flags, and a child's memory and threads are in
reach of a debugger), D771, D988, D1118 and D1191 (another process's memory,
mapped file names and threads: a debuggee's now), D79 and D1112 (there can be a
debugger), D1010 (the debug information calls exist), D1301 (`NtSuspendProcess`
reaches a debuggee) and D1327 (the last section).

Sources: Microsoft Learn's pages of the functions, the public headers
(`processsnapshot.h`, `ntstatus.h`) and the published phnt headers for the NT calls. No Wine or ReactOS source was opened. No native run has covered this yet:
what is marked *inferred* below is a reasoned choice, not an observation.

## How it works

- **A socket for each debuggee.** The debug object listens on an abstract stream
  socket whose name holds a random number; the debuggee comes to it. A child
  learns of it from its creator (bootstrap section 13); a running process finds
  it in the family arena, where one debugger can claim it, and is woken by the
  bell its otherwise idle owner thread sleeps on. A thread of the debuggee's
  runtime answers the requests there; nothing is done through `ptrace`, so a host
  debugger or a hardened `yama` setting changes nothing.
- **One event at a time.** The thread that causes an event sends it and waits;
  the others are held (`sys::park`, apart from the program's suspend counts) until
  `ContinueDebugEvent`. `DBG_REPLY_LATER` gives the event again when the thread is
  resumed.
- **Exceptions** go to the debugger before the program's handlers (first chance)
  and when none took them (second chance). `UnhandledExceptionFilter` continues
  the search in a debugged process (Learn). A 64-bit debugger gets a 32-bit
  debuggee's breakpoints and single steps as `STATUS_WX86_BREAKPOINT` and
  `STATUS_WX86_SINGLE_STEP`.
- **The first breakpoint** comes when the DLLs are mapped and none has run;
  attaching reports the process, its threads and its modules, then a thread that
  the debugger starts there breaks.
- **The debugger's end** is the end of the connection. The debuggee ends with it
  unless `DebugSetProcessKillOnExit(FALSE)` was called, with
  `STATUS_DEBUGGER_INACTIVE` (0xC0000354, inferred).
- **What tells a program it is debugged** is true: `IsDebuggerPresent`,
  `CheckRemoteDebuggerPresent` and `ProcessDebugPort`. A software exception is reported only while `PEB.BeingDebugged` is set,
  which a program can clear (inferred from published descriptions); a thread hidden
  with `ThreadHideFromDebugger` reports nothing.

## `DbgPrint` and the calls beside it

- `DbgPrint` and its family give their text to a debugger, as
  `DBG_PRINTEXCEPTION_C`, and to nobody else. The text ends after 512 bytes.
  `DbgPrintEx` asks the filter of its component; components are 155, and only
  errors pass at first (all inferred). `DbgPrompt` gives 0 characters.
- `NtSetDebugFilterState` and `NtSystemDebugControl` are `STATUS_ACCESS_DENIED`:
  they need `SeDebugPrivilege`, which no process has (D798). `NtSetIntervalProfile`
  is `STATUS_PRIVILEGE_NOT_HELD`. `NtCreateProfile` and `NtCreateProfileEx` check
  their arguments and are then `STATUS_NOT_SUPPORTED`: nothing samples the
  processor, and a profile that counts nothing would be a silent failure.
- `RtlQueryProcessDebugInformation`, `RtlQueryModuleInformation` and their family
  answer for the calling process, `STATUS_NOT_SUPPORTED` for another. No critical
  section list, stack back traces or heap tags exist, so these are empty.

## Process snapshots

`PssCaptureSnapshot` keeps the handles, threads and contexts, the address space and
the counters of the calling process, or of a debuggee without its handles. The
clone of the address space, handle and processor traces, and extended contexts are
`ERROR_NOT_SUPPORTED`; unknown flags, and a detail flag without the flag it belongs
to, are `ERROR_INVALID_PARAMETER` (inferred). Free regions are listed (inferred).
Threads are read one after another, not at one moment. The last system call,
virtual sizes, page faults and execute flags are 0, and so are the memory counters
of another process. kernel32's `PssWalkMarkerRewind`, `Seek` and `Tell` are
kernelbase's `SeekToBeginning`, `SetPosition` and `GetPosition` (native run
49113584341). `NtPssCaptureVaSpaceBulk` answers for the calling process; its
statuses are inferred.

## What it does not do

- Debugging a process of another prefix, or a host process.
- A 32-bit debugger with a 64-bit debuggee: `STATUS_NOT_SUPPORTED`, as Learn has it.
- Named debug objects: `STATUS_NOT_SUPPORTED`. Another process could open one, which
  a connection does not serve.
- A stack overflow and `__fastfail` end the process without a second chance event.
- Hardware breakpoints: a debug register set by `SetThreadContext` stops nothing.
- `NtGlobalFlag` stays as it is; Windows sets 0x70 for a process created debugged.
- `OutputDebugString` without a debugger goes nowhere (no `DBWIN_BUFFER`). With one that
  does not take it, the program's own handlers do not see the exception, as they
  would on Windows.
- A 32-bit debuggee of a 64-bit debugger has one first breakpoint
  (`STATUS_WX86_BREAKPOINT`), not two, and `LOAD_DLL_DEBUG_INFO.lpImageName` is NULL.
  `CREATE_PROCESS_DEBUG_INFO.lpImageName` is NULL always (inferred).
- The debug object of a thread ended by `TerminateThread` stays until its process
  ends.
- `ReadProcessMemory`, `WriteProcessMemory`, `VirtualAllocEx`, `CreateRemoteThread` and
  `DebugBreakProcess` reach the own process or a debuggee; another process stays
  `ERROR_NOT_SUPPORTED`. `K32EnumProcessModules` and its family stay with the own
  process.

## What a program without a debugger pays

One load and one branch for each exception, nothing for a thread, a DLL or a
process, and no thread or socket. Measured with 80 runs each of the branch, its
base, and the branch without the check, in turn, under load (nanoseconds, minimum;
`RaiseException` with a vectored handler, a caught access fault, `CreateThread`
with its end, `LoadLibrary` with `FreeLibrary`):

| | base | without the check | this decision |
|---|---|---|---|
| raise | 231.7 | 232.2 | 239.5 (+3.4%) |
| access fault | 1971 | 1991 | 1983 (+0.6%) |
| thread | 33733 | 33885 | 33467 (-0.8%) |
| DLL | 20143 | 20117 | 20241 (+0.5%) |

The 7 ns of the raise are the added branch's place in the code and not the load:
the same branch on a byte of the stack that is never set costs as much (238.6
against 238.4), and so does asking `PEB.BeingDebugged` first (239.0 against 238.3).
The other differences change sign from run to run.

## Three rules of the token functions

Native run 51923981536 (`docs/m11-evidence/base-api-waves/r1`) corrects what D1327
had only from Wine, and two gaps beside it:

- `AccessCheck` and the checks by type with a NULL `PRIVILEGE_SET` and a length of 0
  fail with `STATUS_BUFFER_TOO_SMALL` and ask for 20 bytes. A NULL one with a length
  is `STATUS_ACCESS_VIOLATION`, as D1327 says, and so is `PrivilegeCheck` with none.
- `TokenLinkedToken` takes a buffer of exactly its size, else
  `STATUS_INFO_LENGTH_MISMATCH`, and always writes the size. A 32-bit caller's 8-byte
  buffer is accepted too.
- `CreateRestrictedToken` with a count and a NULL list is `ERROR_INVALID_PARAMETER`,
  not a fault. A list that is not NULL and cannot be read faults (inferred).
