# D997. NtQueryVirtualMemory MemoryRegionInformation describes the whole allocation

- **Status:** active
- **Recorded:** 2026-12-19
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

`NtQueryVirtualMemory` answers class 3, `MemoryRegionInformation`, for
the current process. The answer describes the whole allocation that holds
the address, not the run of pages with the same state:

| offset | field | value |
|---|---|---|
| 0 | `AllocationBase` | the allocation's base |
| 8 | `AllocationProtect` | the protection given at reservation (`PAGE_EXECUTE_WRITECOPY` for an image) |
| 12 | `RegionType` | `Private` 0x1, `MappedDataFile` 0x2, `MappedImage` 0x4 or `MappedPageFile` 0x8 |
| 16 | `RegionSize` | the allocation's size |
| 24 | `CommitSize` | its committed bytes |
| 32 | `PartitionId` | 0 |
| 40 | `NodePreference` | 0 |

- A buffer of 32 to 47 bytes gets the first 32 bytes, and `ReturnLength`
  is 32. A buffer of 48 bytes or more gets all 48, and `ReturnLength` is 48.
- Less than 32 bytes is `STATUS_INFO_LENGTH_MISMATCH`, and a buffer that
  is not 8-byte aligned is `STATUS_DATATYPE_MISALIGNMENT`, as for class 0.
- An address in no allocation (free memory, or below the guest range) is
  `STATUS_INVALID_ADDRESS`. An address at or above the end of the guest
  range is `STATUS_INVALID_PARAMETER`, as for class 0.
- The other classes below 16 stay `STATUS_NOT_IMPLEMENTED`.

## Context

- **Observed under minwine (2026-12-19).** In `PsPcSdkAppMgr.exe`, God of
  War Ragnarok's PS PC SDK packer calls
  `NtQueryVirtualMemory(-1, <an address inside ntdll>, 3, buffer, 0x30, ...)`
  right after its raw `syscall 0xFFF` probe (D953). That was the first
  `STATUS_NOT_IMPLEMENTED` on its path. The packer then jumped to the base
  of its own `runtime.dll` view and faulted. To reach this call, all the
  ntdll exports the packer reads had to be present (D998).
- **Documented.** Learn documents the first 32 bytes as
  `WIN32_MEMORY_REGION_INFORMATION` (`QueryVirtualMemoryInformation`,
  `MemoryRegionInfo`): `AllocationBase`, `AllocationProtect`, the flags
  `Private`, `MappedDataFile`, `MappedImage`, `MappedPageFile`,
  `MappedPhysical` and `DirectMapped`, `RegionSize` and `CommitSize`.
- **Inferred, not observed.**
  - The class number 3 and the 48-byte layout with `PartitionId` and
    `NodePreference` come from phnt.
  - The 32-byte minimum, the status for a free address and the value of
    `NodePreference` are not probed.
  - That the size and the commit count cover the whole allocation follows
    Learn's wording ("the allocation"). For an image, Windows might count
    the commit charge differently (copy-on-write pages). minwine reports
    the committed pages.
- **Probe to settle it:** one native run that queries class 3 on a
  private allocation with part committed, an image, a file view and a
  pagefile view. It would pass buffer lengths 0x1F, 0x20, 0x2F, 0x30 and
  0x40, a free address and a kernel address, and print each status, each
  return length and each field. That run is not done; it needs the user's
  yes.

## Consequences

- `crates/runtime/src/vm.rs` `Vm::region_info` returns the allocation's
  base, size, kind, allocation protection, committed bytes and, for a
  view, whether its section is pagefile-backed.
- `crates/runtime/src/local.rs` `region_information` writes the answer.
  `nt_types::abi::MemoryRegionInformation` and the `REGION_*` bits in
  `nt_types::memory` define the layout.
- There is no new system call and no ABI change. Class 3 goes through the
  existing `NtQueryVirtualMemory` Local call.
