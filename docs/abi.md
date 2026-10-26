# Guest ABI

Everything the guest can observe and depend on. Changing any of it is an
ABI break: update this file and `docs/decisions.md` in the same change.
`crates/nt-types` is the source of truth for the values; this file explains
them.

**M8a migration:** the host `broker` crate/state have been renamed to
`nt-layer` / `NtLayer` (D90). This mechanical checkpoint does not change
the guest ABI below: `Broker` is still an internal syscall routing label,
and the ring/bootstrap remain until their replacement checkpoint passes.
Guarded local memory copies (D92) also leave syscall numbers, layouts and
completions unchanged. They return access-violation errors for failed copies;
partial writes are not transactional.
The typed-startup checkpoint (D93) removes bootstrap serialization, private
setup calls and thread slots from the in-process path. NT-layer IDs and
allocated standard handles are passed as host types; PEB publication, thread
registration, rollback and suspended start gates use host methods. The
temporary ring path retains the wire layouts below until transport deletion;
public syscall numbers and guest-observable thread behavior do not change.
The optional full-status descriptor is implemented on the in-process path
(D94); the migration ring record is retained for its separate deletion.

## Launcher terminal-status channel (M8a, D94)

`minwine run --gateway=inproc --status-fd N ...` optionally writes one record
on an inherited writable nonblocking pipe/FIFO, N >= 3. The CLI retains a
CLOEXEC duplicate and leaves the original descriptor and its flags alone.
Keep that shared open-file description nonblocking until the child exits.
Close launcher write ends after spawn to allow EOF. The option with the
legacy ring gateway is an explicit usage error during migration.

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
verifies that every `Nt*` name is a real syscall of 10.0.19045, that
every `Ldr*` name (the loader's `Local` calls, D47) is an ntdll export, and
that a `Minwine*` name (a runtime-private call with no Windows counterpart,
D54, D65) is not exported by our ntdll; it may be `Local` or `Broker`.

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
| 39 | MinwineProcessStarted | Broker | 1 |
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
| 60 | MinwineCreateThread | Broker | 6 |
| 61 | MinwineThreadStart | Broker | 1 |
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

`MinwineFailClosedThunk(id)` is what a fail-closed thunk calls: the runtime
logs the function's name and terminates the process with
`STATUS_NOT_IMPLEMENTED` (D54). It never returns.

`MinwineLog(Message, Length)` is the runtime's diagnostic line: at most
512 bytes (`Length` is a `ULONG`; more is `STATUS_INVALID_PARAMETER`),
printed by the broker as `minwine[guest]: ...` with control characters
escaped, at most 64 per process (D66, D67).
`MinwineProcessStarted(Peb)` tells the broker where the PEB is, for
`ProcessBasicInformation`; it is accepted once, then
`STATUS_ACCESS_DENIED` (D65). Guest code can make both calls; neither
gives it anything it could not do already.

`MinwineCreateThread(Handle*, Access, Attributes, Flags, StartAddress,
Info*)` is the broker's half of `NtCreateThreadEx` (D71, D75): it returns
the new thread's handle and writes `{ThreadId: u64, Slot: u32, 0: u32}` at
`Info`. `MinwineThreadStart(Teb)` is the first call of every thread, the
main one included: the broker records the TEB and holds a suspended thread
there until `NtResumeThread`; a thread terminated before it ran gets the
exit-thread reply instead. It is accepted once per thread, then
`STATUS_ACCESS_DENIED`. Guest code can make either call; neither gives it
anything `NtCreateThreadEx` does not.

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

## Fixed addresses

| what | address | notes |
|---|---|---|
| guest range | `0x1_0000` to `0x4000_0000_0000` (exclusive) | every guest mapping lies here (D26) |
| `KUSER_SHARED_DATA` | `0x7FFE_0000` | one page, read-only to the guest; the time fields are live, rewritten every 15.625 ms (D31, D53) |
| gate page | `0x7FFD_0000` | read-only; first 8 bytes = address of `sys::gate::gate_entry` (D32, D39) |

Everything else is placed by the VA manager at run time, bottom-up from the
start of the range: the stack, the environment, the process parameters, the
PEB and the TEB. The exe and the DLLs go at their preferred bases if those
are free (D36). `NtQueryVirtualMemory` refuses addresses at or above the end
of the guest range, which `SystemBasicInformation` reports as the highest
user address (D42).

## Process entry (M2 to M7)

- GS base = the TEB. `gs:[0x30]` is `NtTib.Self`, and `gs:[0x60]` is the
  PEB.
- `ClientId` is synthetic and assigned by the broker: process 8, main
  thread 12, passed to the runtime in the bootstrap (D65). Ids are
  multiples of 4 in one namespace for processes and threads, never 0 or
  4, and never host pids or tids (D37, D40). `NtQueryInformationProcess`
  reports the same process id.
- ntdll.dll is always loaded. The exe's static imports are bound against
  DLLs from `C:\app`, then `C:\Windows\System32`; API set hosts come
  from System32 (D55). A missing export binds to a fail-closed thunk, and
  a missing DLL listed in `docs/known-dlls.txt` is synthesized (D54).
- Before the exe, ntdll's entry point is called as `DllMain(ntdll base,
  DLL_PROCESS_ATTACH, PEB)`. It creates the process heap
  (`PEB.ProcessHeap`) and the PEB lock and TLS bitmaps. Then each DLL, in
  dependency order, gets its TLS callbacks (`reserved` NULL) and
  `DllMain(base, DLL_PROCESS_ATTACH, PEB)`; then the exe's TLS callbacks
  run (D55).
- The main thread enters `ntdll!RtlUserThreadStart(entry, PEB)` on the
  guest stack (RSP 16-byte aligned before the `call`, with 32 bytes of
  shadow space), which calls the exe's entry point as
  `extern "win64" fn(peb: *mut PEB) -> u32` (D75). Before that it makes
  `MinwineThreadStart(Teb)`.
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
  calls `MinwineCreateThread`, builds the stack (the requested reserve or
  commit, else the exe's `SizeOfStackReserve`, committed but the guard
  page) and the TEB, and starts a host thread. Its `PS_ATTRIBUTE_LIST`
  may ask for the client id (`0x10003`) and the TEB address (`0x10004`);
  any other attribute is `STATUS_INVALID_PARAMETER`.
- A new thread makes `MinwineThreadStart(Teb)`, gets its static TLS, runs
  every module's TLS callbacks and `DllMain(DLL_THREAD_ATTACH)` in
  initialization order under the loader lock (unless created with
  `THREAD_CREATE_FLAGS_SKIP_THREAD_ATTACH`, or the module disabled thread
  calls), then enters `ntdll!RtlUserThreadStart(start, argument)`.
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
  lock, the PEB lock and the process heap's lock first.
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
         image in FltSave (its last 96 bytes zero), no debug registers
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
  context.
- **Fatal, no dispatch** (exit with the code, the exit record or stderr
  says why): a fault on a thread that is not armed, in host code, sent
  with `kill`, in the guard page or with no room above it
  (`STATUS_STACK_OVERFLOW`), a frame outside the guest range, a fault
  while writing the frame (the first fault's code), and `int 0x29`
  (`__fastfail`: `STATUS_STACK_BUFFER_OVERRUN`). A thread asked to park
  (D72) parks instead. The exit record's message (0x80) holds the reason.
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

## The ring (M5, M6)

Under `--gateway=ring` (the default) the guest runs in a child process,
`minwine __guest`, which talks to the broker through a sealed memfd on
fd 3 (D63, D64, D67). It lies outside the guest range, so guest pointers
into it fail like any other non-guest address, but guest code can find
and write it: the broker trusts nothing in it. `sys::ring` is the source
of truth for the offsets.

```text
page 0, header      0x00 magic "MWRN"  0x04 version (1)  0x08 slot count (256)
                    0x0C slot size (4096)  0x10 bootstrap offset (u64)
                    0x18 bootstrap length
                    0x40 exit record: 0x40 state (1 = written, last)
                    0x44 kind (1 fault, 2 runtime error, 3 panic)
                    0x48 exit code  0x4C signal  0x50 RIP  0x58 fault address
                    0x60 message length  0x80 message (256 bytes;
                    for a fault, the reason, M7)
page 1 + i, slot i  0x00 req_seq  0x04 resp_seq (u32, shared futexes)
                    0x08 reply kind (0 return, 1 exit process,
                    2 exit thread)  0x0C status
                    0x40 RawCall (136 bytes)
page 257 ...        bootstrap: process id, main thread id, processor
                    count (u32 each), file name, arguments, environment
                    (u32-length-prefixed UTF-8; counts as u32)
```

A call on a slot: write the `RawCall`, set `req_seq` to the next number
(the first is 1), wait for `resp_seq` to reach it, read kind and status.
Any other change of `req_seq` is a protocol violation: the broker kills
the process, which exits with `STATUS_FAIL_FAST_EXCEPTION` (0xC0000602).

Each guest thread has its own slot (the main thread slot 0, the others
the lowest free one) and a broker worker serving it (D71, D75). After an
exit-thread reply the thread stores `RELEASED` (0xFFFFFFFF) in `req_seq`
and never touches the slot again; the broker hands a released slot to a
new thread with both counters reset to 0. Both sides spin for about 2 µs
before sleeping on the futex (D70).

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
each DLL's `build.rs`.

| DLL | preferred base |
|---|---|
| ntdll.dll | `0x3FF8_0000_0000` |
| kernelbase.dll | `0x3FF8_0100_0000` |
| kernel32.dll | `0x3FF8_0200_0000` |
| ucrtbase.dll (M8) | `0x3FF8_0300_0000` |
| vcruntime140.dll (M8) | `0x3FF8_0400_0000` |

They sit just below the end of the guest range. Windows uses
`0x7FF8_xxxx_xxxx`, but on Linux that is where host mappings live (D27).

## Std handles

| handle | value | access |
|---|---|---|
| stdin | 4 | read |
| stdout | 8 | write |
| stderr | 12 | write |

They are the broker's handles, created first, and stored in
`RTL_USER_PROCESS_PARAMETERS` (`nt_types::Handle::STD_INPUT` and so on).
The current directory's handle there is the broker's handle for
`C:\work` (16), opened before the guest runs (D40). Handle values are
multiples of 4, and the low two bits are ignored, as on Windows.

## TEB / PEB / structure offsets (x64)

See `crates/nt-types/src/layout.rs` and plan §7. Verify any new offset
against the `phnt` headers. The TEB, PEB, `RTL_USER_PROCESS_PARAMETERS`
and `KUSER_SHARED_DATA` offsets used so far were checked in M2 (D31).
`TEB.LastStatusValue` (0x1250) was checked under the oracle in M3, and the
loader structures, TLS fields and `KUSER_SHARED_DATA` time fields in M4.

The version a program sees (D59): `GetVersion(Ex)` and `VerifyVersionInfo`
report 6.2.9200, as for a program without a compatibility manifest;
`RtlGetVersion` and the PEB report 10.0.19045.

| structure | allocated | notes |
|---|---|---|
| TEB | 2 pages | 0x1838 bytes in 10.0.19045 |
| PEB | 1 page | 0x7C8 bytes in 10.0.19045; `Ldr` points at the runtime's `PEB_LDR_DATA` (M4, D55); `ProcessHeap` set by ntdll (M3) |
| `PEB_LDR_DATA`, `LDR_DATA_TABLE_ENTRY` | a runtime-owned region | 0x58 and 0x120 bytes; the three module lists, written by the runtime and never read back (D55) |
| `RTL_USER_PROCESS_PARAMETERS` | 0x440 + strings | normalized; the strings follow the structure (D37) |
| environment block | its size | separate allocation; UTF-16 `NAME=value\0`... `\0` (D37) |

## API sets

`api/apiset.txt` is the API set schema of 10.0.19045, generated from a real
`apisetschema.dll` by `cargo xtask api-ref import-apiset` (D18). One line
per contract:

```text
<contract> <host|-> [importer=host ...]
api-ms-win-core-file-l1-2-3     kernelbase.dll
api-ms-win-core-io-l1-1-1       kernel32.dll kernel32.dll=kernelbase.dll
```

- **Lookup:** drop `.dll` and the last `-N` component of the requested name,
  then compare the rest case-insensitively with the contract name minus its
  last `-N`. So `api-ms-win-core-file-l1-2-0.dll` resolves through
  `api-ms-win-core-file-l1-2-3`.
- **Host `-`:** the schema names no host, and loading the contract fails.
- **`importer=host`:** this host replaces the default when the importing
  module is `importer`. kernel32 importing `api-ms-win-core-io-*` gets
  kernelbase, which stops kernel32 from resolving to itself. For a
  forwarder that names an API set, the importer is the forwarding module.
- **Not in the schema:** only names starting with `api-` or `ext-` are
  looked up. One the schema doesn't list is treated as an ordinary DLL name.

The loader doesn't read `api/apiset.txt` at runtime. `cargo xtask
apiset-table` compiles it into `crates/loader/src/apiset_table.rs`, and CI
checks that the table is up to date (D21).
