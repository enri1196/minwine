# Guest ABI

Everything the guest can observe and depend on. Changing any of it is an
ABI break: update this file and `docs/decisions.md` in the same change.
`crates/nt-types` is the source of truth for the values; this file explains
them.

## Syscall numbers

Our own numbers (`nt_types::SYSCALLS`), unrelated to Windows' per-build
numbers. Never renumber or reuse a number. `cargo xtask api-status --check`
verifies that every name is a real syscall of 10.0.19045.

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
| `KUSER_SHARED_DATA` | `0x7FFE_0000` | one page, read-only |
| gate page | `0x7FFD_0000` | read-only; first 8 bytes = address of the `extern "win64"` gate entry |

## Gate calling convention

`extern "win64" fn(call: *const RawCall) -> u32 /* NTSTATUS */`.

- Callee-saved: RBX, RBP, RDI, RSI, R12 to R15, XMM6 to XMM15.
- The caller provides 32 bytes of shadow space, and RSP is 16-byte aligned
  before the `call`.
- The gate switches to a per-thread host stack.

## Guest DLL preferred bases

All guest DLLs are relocatable; these are only preferences. They are set in
each DLL's `build.rs`.

| DLL | preferred base |
|---|---|
| ntdll.dll | `0x7FF8_0000_0000` |
| kernelbase.dll | `0x7FF8_0100_0000` |
| kernel32.dll | `0x7FF8_0200_0000` |
| ucrtbase.dll (M8) | `0x7FF8_0300_0000` |
| vcruntime140.dll (M8) | `0x7FF8_0400_0000` |

## Std handles

| handle | value | access |
|---|---|---|
| stdin | 4 | read |
| stdout | 8 | write |
| stderr | 12 | write |

They are stored in `RTL_USER_PROCESS_PARAMETERS` from M2. Handle values
are multiples of 4, and the low two bits are ignored, as on Windows.

## TEB / PEB / structure offsets (x64)

See `crates/nt-types/src/layout.rs` and plan §7. Verify any new offset
against the `phnt` headers.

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
