# D48. ntdll v0 (M3)

- **Status:** active
- **Recorded:** —
- **Milestone:** M3
- **Amended by:** D314, D826, D1079, D1426
- **Superseded by:** —

**Scope.** 115 functions plus 14 `Zw*` aliases:

- the 14 syscall stubs and the 3 `Ldr*` stubs;
- memory helpers;
- `STRING`/`UNICODE_STRING` functions;
- ANSI and UTF-8 conversions;
- integer conversions;
- errors and last-error/last-status;
- heaps and critical sections.

Every M3 target not implemented was moved explicitly (the block at the top of the M3 rules in `api/scope.txt`): file and memory calls M3 does not need to M4, `Rtlp*CriticalSection` waits to M6, `RtlCopyMappedMemory` (it catches faults) to M7, the OEM code page to M8, and the rest to `later` or `wontfix`. Functions that cover only part of their Windows surface in M3 are `partial` in `api/status.txt`, with what is missing.

**The `rtl` crate.** The logic is in `crates/rtl`, which is `no_std` with no `unsafe`, shared with the guest workspace as `nt-types` is, and unit-tested on the host. ntdll wraps it with guest-pointer access confined to its `ptr.rs`. UTF-16 input is read through iterators, because guest buffers may be unaligned.

**Behaviour, checked under the oracle (`ntdll_rtl`):**

- **ANSI code page.** The ANSI code page is 1252, as under the oracle (`RtlUnicodeToMultiByteN` maps U+20AC to 0x80). Best-fit mappings and the OEM code page come with NLS in M8.
- **Case.** Case mapping is the Unicode simple mapping on single UTF-16 units. `RtlUpperChar`, and so `RtlUpperString` and case-insensitive `RtlCompareString`, change only `a` to `z`. That was a first guess corrected by the oracle; Wine's tests assert it against Windows.
- **Errors.** `RtlNtStatusToDosError` was compared entry by entry. The oracle corrected three entries (`STATUS_TIMEOUT` 1460, `STATUS_OBJECT_NAME_EXISTS` 698, `STATUS_NO_SUCH_DEVICE` 433). Customer statuses (bit 29) pass through unchanged, `FACILITY_WIN32` statuses give their low word, and unknown ones give `ERROR_MR_MID_NOT_FOUND`.
- **UTF-8.** Invalid input becomes U+FFFD with `STATUS_SOME_NOT_MAPPED`. A short buffer gets the whole characters that fit and `STATUS_BUFFER_TOO_SMALL`.

**Heap** (`rtl::heap`):

- Segregated size classes with 16-byte headers and 16-byte aligned blocks: multiples of 16 up to 1 KiB, then four classes per power of two up to 512 KiB.
- 4 MiB segments, committed 64 KiB at a time. Larger blocks get their own reservation.
- Free lists per class, with no coalescing.
- A bad or freed pointer makes `RtlFreeHeap` return FALSE instead of corrupting anything, and `RtlSizeHeap` `(SIZE_T)-1`.
- Heaps in caller-supplied memory are refused, and so is `HEAP_CREATE_ENABLE_EXECUTE` (W+X).
- The process's heaps are listed in a fixed table of 64 for `RtlGetProcessHeaps`.
- Nothing is serialized until M6 adds threads.

**Critical sections** use the classic layout: `LockCount` is -1 when free, then `OwningThread` and `RecursionCount`. With one thread a contended `Enter` can only mean corruption, so it terminates with `STATUS_NOT_IMPLEMENTED` instead of hanging. M6 adds waiting.

**`Zw*` aliases** are `ZwX = NtX` lines in `exports.def`. `guest-build` emits them as `.drectve` `-export:` directives, like forwarders (D12).
