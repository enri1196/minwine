# D1191. M11 WoW64: the context a 32-bit thread starts with, and Wow64GetThreadContext (amends D792, D1131)

- **Status:** active
- **Recorded:** 2026-12-24
- **Milestone:** M11
- **Amended by:** D1250, D1326
- **Superseded by:** —

`GetThreadContext` and `SetThreadContext` work on a 32-bit thread that was
created suspended and has not run, as D792 has it for 64-bit threads, and the
thread starts with exactly the registers it was left. `Wow64GetThreadContext`
and `Wow64SetThreadContext` are exported by kernel32 and kernelbase.

## The initial registers

| Register | Value | Basis |
|---|---|---|
| EIP | the 32-bit ntdll's `RtlUserThreadStart` | widely described |
| EAX | the start routine; the exe's entry point for the first thread | widely described |
| EBX | its argument; the PEB32 for the first thread | widely described |
| ESP | `StackBase - 0x10` | inferred from published debugger listings, where the outermost frame's EBP is `StackBase - 0x14` |
| EBP, ECX, EDX, ESI, EDI | 0 | inferred |
| EFLAGS | 0x202 | inferred |
| x87 | control word 0x27F, all registers empty | as before (D1125) |
| MXCSR | 0x1F80 | documented default |

`_RtlUserThreadStart` takes the routine and the argument from EAX and EBX,
where it took them from the stack before. So a program that changes EAX or EBX
starts another routine, which is what launchers and packers do. The 0x770
bytes D799 leaves above a 64-bit thread's first frame are not left above a
32-bit one's. The probe `m11_wow64_context_probe` prints the inferred values.

## How the thread starts

- The host loads all registers with one `iretq` (`sys::wow64::enter_start32`,
  D1190). Nothing is written to the guest's stack for it, where a 64-bit
  thread needs a `CONTEXT` below its RSP and `RtlRestoreContext`.
- The thread's `DLL_THREAD_ATTACH` calls and the APCs queued before it ran
  use the stack below the new ESP, so data a program placed above ESP stays.
  If nothing can be written below ESP, the thread ends and a log line says so,
  as in D792.
- A change that arrives while the thread is between its start gate and its
  first own instruction is merged into the start context, and the thread
  starts with it. One that arrives during a `DLL_THREAD_ATTACH` call belongs
  to that call (D1190, states 9 and 11).

## The Wow64 names

- In a 32-bit program they are `GetThreadContext` and `SetThreadContext`:
  `WOW64_CONTEXT` is the x86 `CONTEXT`.
- In a 64-bit program they fail. Its own threads have no 32-bit registers, and
  the registers of another process's threads are out of reach (D278). The error
  is what `GetThreadContext` gives for a bad handle or missing access, else
  `ERROR_INVALID_PARAMETER` (inferred).
- `Wow64SuspendThread`, `Wow64GetThreadSelectorEntry` and ntdll's `RtlWow64*`
  forms are not exported: nothing that was looked at imports them.
