# D1135. M11 WoW64: I/O that pends, missing exports and the exe's range (amends D1130 and D1132)

- **Status:** active
- **Recorded:** 2026-12-23
- **Milestone:** M11
- **Amended by:** D1143, D1172, D1222
- **Superseded by:** —

**Decision.** Three rules that running real 32-bit installers needs, and the calls slice 2 left unconverted:
- A 32-bit caller's `IO_STATUS_BLOCK` is written in place, in its x86 layout, whenever its request completes. This replaces D1132's x64 block in the thunk area.
- A 32-bit image's import of a missing export binds to a fail-closed thunk, as in a 64-bit process (D54). This replaces D1130's rule that it fails the load.
- The exe's preferred range is held before any DLL is loaded, in processes of both widths.

These were decided while continuing the WoW64 work the user asked for on 2026-12-23. They are flagged for review with it.

## The status block

- **Why.** D1132 pointed the handler at an x64 block in the thread's thunk area and copied it back when the call returned. A request that pends writes its block after that, into an area the next call has reused. `CancelIoEx` compares block addresses, so it matched nothing.
- **The rule.** The thunk passes the caller's own address, marked in its upper half (`nt_abi::IOSB32`, `0xF032_0000_0000_0000`). No user address has those bits, so a marked address reaches nothing but the code that knows it. `nt_abi::io_status_ptr` accepts it with 4-byte alignment, and `IosbImage` gives the bytes to write: 8 for a marked address (`Status`, then the low 32 bits of `Information`), 16 for any other.
- **Who writes it.** Every handler that writes a status block goes through those two: the calls that finish at once, a request that pends (`Information` first, then `Status`), and console reads, whose header carries the address.
- **Cancelling.** `NtCancelIoFileEx` and `NtCancelSynchronousIoFile` mark the address they are given in the same way, so it equals the request's.
- **When APCs come.** An APC's `IoStatusBlock` argument must lose the mark before 32-bit code gets it.

## Missing exports

`loader::thunks::stub32` builds the `MinwineFailClosedThunk` call for the transition page's 32-bit entry (D1128). The thunks themselves are the same bytes in both widths. A call reports `dll!Function` and ends the process with `STATUS_NOT_IMPLEMENTED`. A missing DLL still fails a 32-bit load: synthesized modules (D54) have a 64-bit header.

## The exe's range

NSIS stubs and Inno Setup loaders have no relocations and ask for `0x40_0000`. The debug builds of our 32-bit DLLs are larger than D1129's 4 MiB slots, so most of them move, to the lowest free range. The process start loads ntdll and kernel32 before the exe (D952), so kernelbase landed on the exe's range and the program could not start. Windows maps the exe before any DLL. `Modules::hold_exe_range` now does the same, and `load_exe` takes the range. The loader lists keep D952's order.

## Calls converted

- **Jobs:** `NtSetInformationJobObject` and `NtQueryInformationJobObject` (the limit and accounting structures), `NtIsProcessInJob`.
- **Processors:** `NtQuerySystemInformationEx`. Its records shrink one by one (core 44 bytes, cache 52, group 76). A buffer too small for all of them gets `STATUS_INFO_LENGTH_MISMATCH` and the x86 length.
- **Tokens:** `NtOpenThreadToken`, `NtOpenThreadTokenEx`, `NtImpersonateThread`, `NtAccessCheck`.
- **Objects:** the keyed event calls, `NtOpenDirectoryObject`, `NtOpenSymbolicLinkObject`, `NtQuerySymbolicLinkObject`.
- **Processes:** `NtReadVirtualMemory`, `NtGetNextThread`.
- **Console:** `MinwineConsole` reads.

These still return `STATUS_NOT_IMPLEMENTED` to 32-bit code: APCs, x86 `CONTEXT` calls, `NtSetTimerEx`, `NtGetWriteWatch`, `NtQueryMultipleValueKey`, `NtQueryOpenSubKeysEx`, `NtQueryDirectoryObject`, `NtSetInformationProcess`, `NtCreateUserProcess`, `MinwineVulkan`, `MinwineExtension` and `MinwineHidDevice`.

## Coverage

- Case `m11_wow64_async` (self-checking): overlapped pipe reads that pend, complete, are cancelled one of two, and come back through a completion port; job limits; the processor records.
- Unit tests in `nt-abi`, `loader` and `runtime`.
- The Notepad++ 8.9.9 installer starts and runs to its first missing API.

## Rules out

- Keeping a table of pending x64 blocks to copy back at completion. It needs a lifetime and a lookup for each request, and a cancel would have to translate through it.
- Loading the exe before ntdll, which would change the loader lists D952 fixed.
