# D1256. M11: msvcrt's descriptor table and three native calls stay until a run shows more (amends D1143, D1222, D1230)

- **Status:** active
- **Recorded:** 2026-12-25
- **Milestone:** M11
- **Amended by:** D1464
- **Superseded by:** —

Native run 51756426351 (Windows Server 2025, `docs/m11-evidence/wow64-games/run-51756426351/`) showed that five rules are
not Windows', without showing what is. minwine keeps them, and the programs now
print what is needed.

| program | rule | seen |
|---|---|---|
| `m11_msvcrt_exception` | an `ioinfo` has the size of its heap block over 32: 56 and 36 bytes (D1230) | `HeapSize` over 32 ends in 86 (x64) and 23 (x86), the two digits the program printed. 23 is less than a handle and a critical section need, so the block's size does not tell the entry's |
| the same | `__badioinfo` is a free entry | at least one of its fields is not (-1, 0, line feed) |
| `m11_native_calls` | `MemoryRegionInformation` needs 32 bytes on x64 (D997) | 28 succeed |
| `m11_wow64_native_calls` | `NtQueryOpenSubKeysEx` succeeds with the length it asked for (D1222) | `STATUS_BUFFER_TOO_SMALL` again. The 64-bit call was `STATUS_PRIVILEGE_NOT_HELD` |
| `m11_wow64_process_calls` | `SetThreadIdealProcessor(33)` is `ERROR_INVALID_PARAMETER` where `MAXIMUM_PROCESSORS` is 32 | it is not, or has another error |

A program that computes an entry's size as those of its time did, from the
block, gets a right one on minwine. d3dx9_43.dll and d3dx11_43.dll, the reason
for D1230, only import the table.

## Faults of the programs

- `m11_wow64_process_calls` kept the frame's address in a register across
  `RtlUnwind`. The crash there is taken for that register being lost
  (inferred). It is now on the stack.
- `m11_native_calls` read a list the call had not written.
- `m11_msvcrt_exception` wrote a handle to the place a wrong entry size gave.
  It now finds the size from where two descriptors have their handles.
