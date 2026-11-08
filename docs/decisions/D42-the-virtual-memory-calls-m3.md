# D42. The virtual-memory calls (M3)

- **Status:** active
- **Recorded:** —
- **Milestone:** M3
- **Amended by:** —
- **Superseded by:** —

`Nt{Allocate,Free,Protect,Query}VirtualMemory` are `Local` calls on the VA manager (`runtime::local`). Where Windows documents nothing, the status values were taken from the oracle, measured with throwaway ntdll-only programs during M3:

| situation | status |
|---|---|
| commit in free memory, or running past the reservation | `STATUS_NOT_MAPPED_VIEW` |
| protect free memory or past the reservation, free or decommit an image view | `STATUS_INVALID_PARAMETER` |
| protect reserved pages | `STATUS_NOT_COMMITTED` |
| release not at the base / of free memory | `STATUS_FREE_VM_NOT_AT_BASE` / `STATUS_MEMORY_NOT_ALLOCATED` |
| `ZeroBits` 22 to 31 | `STATUS_INVALID_PARAMETER_3` |
| `PAGE_WRITECOPY` on private memory, protection 0 | `STATUS_INVALID_PAGE_PROTECTION` |
| a process handle other than -1 | `STATUS_INVALID_HANDLE` |

Other rules:

- **Committing committed pages with a different protection** applies the new protection. The oracle agrees, and Windows documents only that the call does not fail, so D36 stands and `Vm::commit` is unchanged (the decided check).
- **Partial `MEM_RELEASE`** works under the oracle and splits the reservation, so `Vm::release_range` splits too. The upper piece becomes its own allocation, with its first page as `AllocationBase`.
- `NtProtectVirtualMemory` with size 0 protects one page.
- `MEM_RESET` and `MEM_RESET_UNDO` are accepted alone on committed pages, as no-ops (keeping the contents is a valid way to discard them). Combined with other flags they are `STATUS_INVALID_PARAMETER`, as Windows documents (Wine accepts the combination). `MEM_WRITE_WATCH`, `MEM_PHYSICAL` and `MEM_LARGE_PAGES` are `STATUS_NOT_SUPPORTED`.
- `ZeroBits` 1 to 21 limits the address to `2^(32-ZeroBits)-1`, and 32 or more is a mask, as under the oracle. Placement is bottom-up first fit, so a limit fails only when nothing fits below it.
- **Queries.** Below the guest range the answer is free and `PAGE_NOACCESS` up to `0x10000`, as Windows reports the first 64 KiB. At or above `GUEST_END` it is `STATUS_INVALID_PARAMETER`. `SystemBasicInformation` reports `GUEST_END - 1` as `MaximumUserModeAddress`, so the two agree. Classes 1 to 15 are `STATUS_NOT_IMPLEMENTED`, larger ones `STATUS_INVALID_INFO_CLASS`.
- **Known differences from Wine.** `PAGE_EXECUTE_READWRITE` and `PAGE_EXECUTE_WRITECOPY` are refused (plan §8). `PAGE_GUARD`, `PAGE_NOCACHE` and `PAGE_WRITECOMBINE` are refused too (D36), where Wine accepts `PAGE_GUARD`. Neither case is in a golden; unit tests cover them.
