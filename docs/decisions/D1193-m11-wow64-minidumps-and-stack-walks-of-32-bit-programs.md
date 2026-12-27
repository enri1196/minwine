# D1193. M11 WoW64: minidumps and stack walks of 32-bit programs (amends D774, D782, D1137)

- **Status:** active
- **Recorded:** 2026-12-24
- **Milestone:** M11
- **Amended by:** D1254, D1358
- **Superseded by:** —

`MiniDumpWriteDump` works in the 32-bit dbghelp.dll. It is the x64 writer of
D782 and D786 with the x86 structures, so both widths write the same streams
and leave out the same ones. `StackWalk64` reads other 32-bit threads, stopped
anywhere (D1190).

## The x86 minidump

- **System information.** `ProcessorArchitecture` 0 (`INTEL`): the dump
  describes the 32-bit process, as its CONTEXTs do [inferred].
  `CPU_INFORMATION` has what the SDK's `minidumpapiset.h` says for x86: the
  vendor of CPUID 0, the version and features of CPUID 1, and EBX of CPUID
  0x80000001 on an AMD processor. `ProcessorLevel` is the family,
  `ProcessorRevision` the model and stepping. The x64 form still has zeros.
- **Contexts.** The 0x2CC-byte x86 `CONTEXT`. The exception record is widened
  to `MINIDUMP_EXCEPTION`; addresses are zero-extended [inferred].
- **The stack** runs from ESP, the TEB is the TEB32, and the modules are those
  of the 32-bit loader list.
- `MINIDUMP_EXCEPTION_INFORMATION` has a 4-byte pointer.
- As in the x64 form: one thread, the calling process only, no callback, no
  user streams, every `DumpType` accepted.

## Stack walks

- **`ContextRecord` may be NULL** for `IMAGE_FILE_MACHINE_I386`, as Learn says.
  The walk then runs on the `STACKFRAME64` alone. It failed with
  `ERROR_INVALID_PARAMETER` before.
- **The first frame.** A thread that was stopped while it runs may be in a
  prologue or at a `ret`, where EBP is its caller's. The chain of EBPs then
  skips the function's caller. So the instruction at EIP is read: before
  `push ebp` (also after `mov edi, edi`), before the `mov ebp, esp` that
  follows it, and at `ret`, the return address is taken from the stack, if it
  lies in a module. Windows takes this from the PDB or its own analysis of the
  code. Later frames are at a call, and need none of it.
- The rest is D1137's: a function without a frame pointer hides its caller.
- **`EnumerateLoadedModules64`'s callback** has a `DWORD64` base, two stack
  slots in 32-bit code. It was called with one, so it read its size and context
  from the wrong slots and left ESP four bytes off.

## Checks

`m11_wow64_dbghelp` (self-checking): 6000 walks of a thread that runs through a
function whose every instruction is known, with the right caller at each; a
thread in `WaitForSingleObject`; the dump of an access violation read back
through `dbghelp.h`'s structures, its stack compared with the live one.
`m10_witcher_imports` keeps the x64 form.
