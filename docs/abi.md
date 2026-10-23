# Guest ABI

Everything the guest can observe and depend on. Changing any of it is an
ABI break: update this file and `docs/decisions.md` in the same change.
`crates/nt-types` is the source of truth for the values; this file explains
them.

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

## Process entry (M2 to M5)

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
- The exe's entry point is called as `extern "win64" fn(peb: *mut PEB) -> u32`
  on the guest stack: RSP is 16-byte aligned before the `call`, with 32
  bytes of shadow space.
- Returning from the entry point exits the process with the returned
  value after `LdrShutdownProcess` (D55), and so does `ExitProcess`
  (`RtlExitUserProcess`). `NtTerminateProcess(-1, status)` exits with its
  status at once, with no detach. Every orderly exit reaches the broker as
  an `NtTerminateProcess`, which the runtime sends itself when the guest
  did not (D66).
- Guest stack: a `SizeOfStackReserve` reservation (rounded up to 64 KiB, at
  most 1 GiB), fully committed except the lowest page, which stays
  `PROT_NONE` as the guard page. `StackBase` is the top, `StackLimit` is the
  base plus a page, and `DeallocationStack` is the base.
- `ThreadLocalStoragePointer` points at the main thread's TLS array, one
  page in the guest range with a block per module that has a TLS
  directory; each module's `_tls_index` holds its index (D55).
- An unhandled fault exits with `0xC0000005` (SIGSEGV/SIGBUS), `0xC000001D`
  (SIGILL) or `0xC0000094` (SIGFPE), until M7 (D38).

## The ring (M5)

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
                    0x60 message length  0x80 message (256 bytes)
page 1 + i, slot i  0x00 req_seq  0x04 resp_seq (u32, shared futexes)
                    0x08 reply kind (0 return, 1 exit process)  0x0C status
                    0x40 RawCall (136 bytes)
page 257 ...        bootstrap: process id, main thread id, processor
                    count (u32 each), file name, arguments, environment
                    (u32-length-prefixed UTF-8; counts as u32)
```

A call on a slot: write the `RawCall`, set `req_seq` to the next number
(the first is 1), wait for `resp_seq` to reach it, read kind and status.
Any other change of `req_seq` is a protocol violation: the broker kills
the process, which exits with `STATUS_FAIL_FAST_EXCEPTION` (0xC0000602).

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
