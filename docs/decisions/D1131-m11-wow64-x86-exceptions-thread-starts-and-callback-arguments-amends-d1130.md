# D1131. M11 WoW64: x86 exceptions, thread starts and callback arguments (amends D1130)

- **Status:** active
- **Recorded:** 2026-12-17
- **Milestone:** M11
- **Amended by:** D1143, D1150, D1190, D1191, D1227, D1425
- **Superseded by:** —

**Decision.** 32-bit code gets Windows' x86 exception model:
- frame-based SEH through `fs:[0]`, run by the 32-bit ntdll;
- vectored handlers in front of it;
- a host that delivers a fault in 32-bit code as an x86 `EXCEPTION_RECORD` and `CONTEXT` on the faulting stack.

32-bit threads start in the 32-bit `RtlUserThreadStart(start, argument)`, the main thread included. Every callback a guest DLL makes or takes is typed with pointer-width arguments. This replaces D1130's "exceptions" and "threads" items, which said both were absent.

This was decided autonomously while the user was away, under their instruction of 2026-12-17 to carry WoW64 through to real 32-bit installers. It is flagged for review in the pull request.

## Delivery from the host

- **Frame.** A fault while CS is `0x23` (D1125) is delivered by sys `signals` as an x86 frame below the faulting ESP, 16-byte aligned and below 4 GiB:
  1. the two `EXCEPTION_POINTERS` words;
  2. the x86 `EXCEPTION_RECORD` (`ExceptionRecord32`);
  3. the x86 `CONTEXT` (`Context32`, `CONTEXT_ALL`).

  The thread then resumes in the 32-bit `KiUserExceptionDispatcher` with ESP at the two words.
- **Context.** It holds the faulting registers' low halves, and the segments 32-bit code runs with: `CS 0x23` and `DS`/`ES`/`SS`/`GS` `0x2B`, as native run 49924811442 shows (`seh.veh_segments`); `FS` is the thread's LDT selector. `ExtendedRegisters` is the FXSAVE image, and `FloatSave` is its x87 half.
- **No room.** When the frame does not fit, the fault stays fatal, with D843's report.

## Dispatch in the 32-bit ntdll (`except32.rs`)

- **Order.** The vectored exception handlers come first. Then each registration's handler from `fs:[0]` outwards, until `0xFFFFFFFF`. Each handler is called behind a registration of ntdll's own, whose handler reports a nested exception or a collided unwind, as Windows' does. Then the vectored continue handlers. What nothing handles ends the process as on x64 (D78, D79).
- **Entry points.** `RtlRaiseException`, `NtRaiseException`, `NtContinue`, `RtlCaptureContext` and `RtlUnwind` have x86 forms. `RtlUserThreadStart` puts the last registration in place, whose handler is the unhandled-exception filter.
- **Not on x86 yet:**
  - the floating-point state of a `CONTEXT` given to `NtContinue`;
  - the stack walks of the unhandled-exception and exit reports (D843, D853), where one line is logged instead;
  - `NtGetContextThread` and `NtSetContextThread`;
  - APCs.

  Each is a call the host does not convert, so it fails with `STATUS_NOT_IMPLEMENTED` and a log line (D1132).

## Pointer encoding

`RtlEncodePointer` and `RtlDecodePointer` rotate within the pointer's width: by `cookie & 0x1F` on x86 and by `cookie & 0x3F` on x64. Rotating a 32-bit pointer within 64 bits leaves bits in the upper half, which the 4-byte stored value loses. The first build did that, and every vectored handler call jumped to a garbage address. x64 results are unchanged.

## Thread starts

- **Main thread.** For an i386 process, the thread-start export the runtime records is the 32-bit `RtlUserThreadStart`. The main thread enters the exe's entry through it.
- **Other threads.** Each `NtCreateThreadEx` thread from 32-bit code gets:
  - its TEB32 next to its TEB64 (D1130);
  - an LDT FS selector based on the TEB32;
  - the host FS base saved in `TebBlock.wow64_host_fs`;
  - entry through `enter_guest32(RtlUserThreadStart, start, argument)` on its own stack.
- **Start contexts.** A start context set by `NtSetContextThread` before the thread runs is not converted for 32-bit threads (D1132).

## Callback arguments

An `extern "system" fn(u64, ...)` is a different function on i686: each `u64` takes 8 bytes of stack, and the callee pops twice what a 32-bit caller pushed. Every callback the guest DLLs hand to ntdll, or receive from it, takes `Ptr` (`u32` on x86) and widens inside. That covers:
- ntdll's pool workers and its timer, wait and I/O threads;
- the timer queue;
- kernelbase's work-item, wait, I/O and APC trampolines;
- the console control routine;
- kernel32's enumeration thunks.

A callback that takes a genuine 64-bit value by value, like `LPPROGRESS_ROUTINE`'s four `LARGE_INTEGER`s, types it as `Arg64`. guest-common's `Signature` bound (D1127) refuses a plain `u64` argument on i686, so a call to guest code with a wrong signature fails to compile there. A DLL's own callback passed by address has no such check: the review found those by their `as *const () as u64` casts.

The TEB accessors use `fs:` on x86. `gs:` still points at the TEB64 in a WoW64 thread, so a write through it corrupted another block.

## What this rules out

- Running a 32-bit handler on an x64 `CONTEXT`.
- Delivering a 32-bit fault to the 64-bit dispatcher.
- A callback signature whose stack size differs between the caller and the callee.
- Pointer encodings that differ between x86 and Windows.
