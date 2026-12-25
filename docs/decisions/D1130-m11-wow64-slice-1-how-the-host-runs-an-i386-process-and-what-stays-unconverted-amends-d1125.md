# D1130. M11 WoW64 slice 1: how the host runs an i386 process, and what stays unconverted (amends D1125)

- **Status:** active
- **Recorded:** 2026-12-17
- **Milestone:** M11
- **Amended by:** D1131, D1132, D1135, D1140, D1172
- **Superseded by:** —

**Decision.** `minwine run` starts an i386 (PE32) exe in the same host process and thread as an x64 one. It follows D1124, D1125 and D1128, and slice 1 adds the rules below:
- the loader's WoW64 mode;
- the 32-bit process blocks next to the 64-bit ones;
- the system calls the host converts, and what it does with the rest.

Whatever is not converted fails visibly. That covers exceptions, static TLS, threads and asynchronous I/O. Slice 1's exit criterion is met: `tests/guest-progs/m11_wow64_hello.c`, the kernel32 `GetStdHandle`, `WriteFile` and `ExitProcess` program, runs to its own exit with code 42. Its golden comes from Wine 11.21 in Wine's own WoW64 mode (case `m11_wow64_hello`).

This was decided autonomously while the user was away, under their instruction of 2026-12-16 to keep going until WoW64 slice 1 is finished. It is flagged for review in the pull request.

## Which process is i386

The exe decides. The runtime reads the exe first, and the process is i386 when `pe::parse_x86` accepts the image. Then:
- **FSGSBASE.** The host must allow user FSGSBASE (D1125). If it does not, the run fails before the guest starts, with a message.
- **Limit.** The VA manager's 32-bit limit (D1124) is `0x7FFF_0000`, or `0xFFFF_0000` when the image is large-address aware (characteristic `0x20`). Those are D1128's 0x7FFEFFFF and 0xFFFEFFFF, rounded up to the allocation granularity, used as an exclusive end. Every placement the VA manager makes after that stays below the limit.
- **Transition page.** It is mapped execute-read at the gate page's address (D1128).

## The loader's WoW64 mode

`Modules` gets a WoW64 mode, set with the runtime's:
- **Parsing.** Images are parsed with `parse_x86`, so a PE32+ DLL in an i386 process is refused, as on Windows.
- **Search path.** DLLs are searched for in the application directory, then in `C:\Windows\SysWOW64`, not System32.
- **IAT slots.** These are 4 bytes wide (`write_iat_slot32`).
- **Missing exports.** A missing export fails the load. The x64 loader binds a missing export to a logging thunk (invariant 5). That thunk is 64-bit code, which a 32-bit caller cannot run, so failing the load is the visible failure. A 32-bit thunk is left to a later slice.
- **Synthesized DLLs.** These (D21's host-made images) are not made: none has a 32-bit build.
- **Static TLS.** A 32-bit image with a TLS directory is refused with `STATUS_NOT_SUPPORTED`, logged as "static TLS in a 32-bit image is not supported yet (D1130)".
- **Function table.** No inverted function table is written. x86 has no unwind tables, and SEH on x86 walks `fs:[0]`.

## Process blocks

- **64-bit blocks.** The PEB64, its loader data and the process parameters are built as for x64. The host's own code reads them: the module list, the image path, the standard handles.
- **32-bit blocks.** A 32-bit copy of each is placed below the limit:
  - the process parameters (`loader::process::x86`), with their own copy of the environment block;
  - the PEB32;
  - a TEB32 in the same allocation as the TEB64. That allocation is two TEB sizes, with the TEB32 at TEB64 + 0x2000 (D1124). The two `WowTebOffset` fields point at each other (D1128).
- **TEB32.** Its exception list is `0xFFFFFFFF`, and `WOW32Reserved` (+0xC0) holds the transition entry (D1128).
- **TebBlock fields.** Two new fields sit past Windows' TEB64, in minwine's `TebBlock`:
  - `wow64_host_fs` at 0x1918 holds the host's FS base, which the transition restores with `wrfsbase` (D1125);
  - `wow64_io_status` at 0x1920 is the scratch `IO_STATUS_BLOCK` (below).
- **Exe entry.** The exe's entry is called with the PEB32's address, on a stack placed below the limit.

## The system calls converted in slice 1

ntdll's 32-bit stubs pass the address of a `RawCall` whose arguments are u64, with handles sign-extended (D1125). The host classes each number in nt-abi's `wow64` module:
- **Same.** These are `NtClose`, `NtTerminateProcess`, `NtTerminateThread`, `NtYieldExecution`, `LdrShutdownProcess` and `MinwineLog`. None of their arguments points at a structure whose layout differs, so the call goes through unchanged.
- **Native32.** These are `NtWriteFile` and `NtReadFile`, when synchronous. The 32-bit `IO_STATUS_BLOCK` is 8 bytes; the x64 handler writes 16. The host checks the IOSB the guest gave:
  - NULL gives `STATUS_ACCESS_VIOLATION`;
  - a block that is not 4-aligned gives `STATUS_DATATYPE_MISALIGNMENT`.

  The host passes the calling thread's TEB64 scratch block instead, marked unwritten with `u64::MAX`. When the handler writes it, the host copies the status and the information, truncated to 32 bits, to the guest's block. An event, an APC routine or an APC context makes the call asynchronous, which slice 1 does not convert: such a call returns `STATUS_NOT_IMPLEMENTED`, and the host logs that it "is not converted yet (D1130)". A `STATUS_PENDING` result is logged the same way.
- **None yet.** Every other number returns `STATUS_NOT_IMPLEMENTED`, with the same log line. Its arguments may hold 32-bit structures, and sending them to the x64 handler would misread them.

This changes D1125 in one respect. D1125 described a 32-bit decode of the raw arguments, with nt-abi's decoders reading 32-bit structure layouts. Slice 1 instead translates a known call into the x64 one before the usual decode, and converts the results back after it. A 32-bit decoder per argument type is still the plan where translation cannot work.

## What stays fatal or absent in slice 1

- **Exceptions.** No 32-bit `KiUserExceptionDispatcher` exists, so an exception is not delivered to 32-bit code, and no handler of its `fs:[0]` chain runs. Slice 1 has no test of a fault in 32-bit code. D1128's rules for raw system-call instructions wait for that dispatcher.
- **Threads.** No 32-bit thread start (`RtlUserThreadStart`) exists. The runtime does not run the x64 thread-start path for the main thread of an i386 process, and only that thread exists.
- **Initialization.** It runs as on x64. The runtime calls the 32-bit ntdll's entry with `DLL_PROCESS_ATTACH` and the PEB32. Then the loader calls each DLL's `DllMain`, and the exe's entry runs, all with 32-bit arguments through the transition page. No `LdrInitializeThunk`-style path exists for later threads.
- **GS.** It is not set to the 32-bit data selector `0x2B`. 32-bit code does not read GS, and the host's GS base stays the TEB64.
- **Syscall User Dispatch.** It is not used: 32-bit code reaches the host only through the transition page.

## The prefix

`minwine run` installs the 32-bit DLLs in the prefix's `Windows\SysWOW64` when a `syswow64` directory sits next to the System32 source (`target/guest/syswow64` beside `target/guest/system32`, D1129). It uses the same equal-content rule as System32. Nothing is installed in an overlay, and a prefix without the directory runs x64 programs as before.

## What this rules out

- Sending an untranslated 32-bit call to an x64 handler.
- A success stub for a call that is not converted.
- A 64-bit logging thunk bound into a 32-bit IAT.
- Faking `STATUS_SUCCESS` for asynchronous I/O from 32-bit code.
