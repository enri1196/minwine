# D771. M10: ETW's provider side, the process status functions and ReadProcessMemory, for the calling process

- **Status:** active
- **Recorded:** 2026-12-10
- **Milestone:** M10
- **Amended by:** D778, D1220, D1326, D1400, D1416, D1417
- **Superseded by:** —

**Decision.** The Witcher 3's start-up, run under minwine one missing
function at a time, called `advapi32!EventRegister` (launch 2),
`kernel32!K32EnumProcesses` (launch 5), `K32GetProcessMemoryInfo`
(launch 6) and `ReadProcessMemory` (launch 7) before anything else that
minwine lacked in these families. Each family is now answered for the
calling process, following Learn where it speaks; what Learn leaves open
is marked inferred and printed by `m10_witcher_imports` as an "observe"
line (`.github/workflows/m10-witcher-windows.yml`). The PEB's load-order
and memory-order lists now start with the program.

## 1. ETW, provider side (ntdll `etw.rs`)

On Windows `EventRegister` and its family are ntdll's `EtwEvent*`, which
advapi32 and `api-ms-win-eventing-provider` (hosted by kernelbase)
forward to. minwine does the same. minwine has no ETW sessions, so no
controller ever enables a provider:

- `EtwEventRegister` hands out a handle (never 0, never reused) and never
  calls the enable callback; a NULL provider or out pointer is
  `ERROR_INVALID_PARAMETER` (Learn).
- `EtwEventEnabled` and `EtwEventProviderEnabled` are FALSE.
- `EtwEventWrite` and `EtwEventWriteTransfer` on a live handle are
  `ERROR_SUCCESS` with nothing written (Learn: an event is written only
  when a session has enabled the provider); a NULL descriptor is
  `ERROR_INVALID_PARAMETER`.
- `EtwEventSetInformation` accepts the documented classes and answers
  `ERROR_NOT_SUPPORTED` for others.
- A handle that was never registered, or was unregistered, is
  `ERROR_INVALID_HANDLE` (inferred).

## 2. The process status functions (kernelbase `psapi.rs`)

`api-ms-win-core-psapi` is hosted by kernelbase; kernel32 forwards. The
module functions read the calling process's loader list under the loader
lock. minwine has no list of the system's processes and does not read
another process's loader list (the `toolhelp-system` limit, D738), so:

- `K32EnumProcesses` lists the calling process only (partial).
- `K32EnumProcessModules` writes the handles that fit and the bytes all
  need (Learn); another process's handle is `ERROR_NOT_SUPPORTED`, as
  is every module function's.
- `K32GetModuleBaseNameW/A` and `K32GetModuleFileNameExW` copy the
  loader entry's name, truncated to the buffer and terminated (Learn);
  the A form through the ANSI code page.
- `K32GetModuleInformation` fills `MODULEINFO` (typed in
  `nt_types::abi`); a `cb` short of it is `ERROR_INSUFFICIENT_BUFFER`
  (inferred).
- `K32GetProcessMemoryInfo` fills `PROCESS_MEMORY_COUNTERS` (72 bytes) or
  `_EX` (80) from a walk of the address space through
  `NtQueryVirtualMemory`. minwine has no residency or fault counts:
  `WorkingSetSize` is every committed byte, `PagefileUsage` and
  `PrivateUsage` the committed private bytes, the peaks the largest
  values a query has seen, the other counts 0 (partial).

## 3. ReadProcessMemory (kernelbase)

For the calling process only (another process's handle is
`ERROR_NOT_SUPPORTED`). Bytes are copied up to the first page that is not
committed or is `PAGE_NOACCESS` or `PAGE_GUARD`, and
`*lpNumberOfBytesRead` is the count copied. A short copy is
`ERROR_PARTIAL_COPY` and none at all `ERROR_NOACCESS` (inferred).

## 4. The program first in the loader lists

Windows' `InLoadOrderModuleList` and `InMemoryOrderModuleList` start
with the program's entry (inferred: not documented; `t46_step2`'s
comments already noted it, and the program now prints the first module
of `EnumProcessModules`). minwine's started with ntdll, which the runtime
loads before the program. `write_lists` now chains the program first and
the rest in load order; the initialization-order list is unchanged.
Toolhelp's `Module32First` follows.

## Under minwine (2026-12-10)

Every check of `m10_witcher_imports` passes. Observed: a stale ETW
handle is 6 for `EventUnregister` and `EventWrite`; a short `cb` is 122;
address 0x10 is `ERROR_NOACCESS` with 0 bytes; a read across a committed
page's end is `ERROR_PARTIAL_COPY` with the 16 bytes before it.

## Rules out

- Listing the host's processes in `K32EnumProcesses`: their ids would
  not open, and a Linux process list is not Windows'.
- An empty answer from the module functions: crash reporters walk the
  list to name the faulting module.
