# D36. VA manager semantics, stacks (M2)

- **Status:** active
- **Recorded:** —
- **Milestone:** M2
- **Amended by:** D98, D1106
- **Superseded by:** —

- **Granularity.** Reservations start on 64 KiB boundaries and are page-rounded. The rest of the last granule cannot be reserved by anything else, as on Windows. An address passed to `reserve` is rounded down to 64 KiB, as `NtAllocateVirtualMemory` does. Without an address, placement is first fit from the bottom of the range. A candidate the host has already mapped (`EEXIST`) is skipped, at most 1024 times.
- **States.** Pages are reserved (host `PROT_NONE`) or committed with a `Protect`. Decommit is `PROT_NONE` plus `MADV_DONTNEED`, so the pages read as zero when committed again. Release unmaps the whole reservation and must be given its base. Queries report `MEMORY_BASIC_INFORMATION` fields, including free ranges up to the next reservation.
- **Protections.** `Protect` has no W+X value. `PAGE_EXECUTE_READWRITE` and `PAGE_EXECUTE_WRITECOPY` are refused (`STATUS_INVALID_PAGE_PROTECTION` from M3). So are `PAGE_GUARD`, `PAGE_NOCACHE` and `PAGE_WRITECOMBINE`, which are not emulated. Committing pages that are already committed applies the new protection; M3 should check this against the oracle. Image regions report `PAGE_EXECUTE_WRITECOPY` as their allocation protection, and writable sections report `PAGE_WRITECOPY`, as Windows does. Both are only reported values: the host mapping is never W+X.
- **Images.** An image is reserved at its preferred base, or anywhere with `pe::relocate` if that base is taken or outside the range. It is committed read-write, written, and then each run of pages gets its final protection: headers and gaps read-only, sections per their characteristics.
- **Guest stack.** The reservation is `SizeOfStackReserve` rounded up to 64 KiB, with a minimum of 64 KiB and a maximum of 1 GiB (refused above that). The lowest page stays reserved (`PROT_NONE`) as the guard page, and everything above it is committed read-write. `StackBase` is the reservation's end, `StackLimit` its base plus a page, and `DeallocationStack` its base. Windows marks a guard page `PAGE_GUARD`, which M7 can emulate when stack growth matters.
- **Host stacks** (`sys::mm::HostStack`) are `mmap(NULL)` with a `PROT_NONE` guard page below: 256 KiB for the gate, 64 KiB for the signal stack.
