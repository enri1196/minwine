# D843. A fatal guest fault logs the guest call stack

- **Status:** active
- **Recorded:** 2026-12-12
- **Milestone:** M11
- **Amended by:** D1642
- **Superseded by:** —

When a guest fault ends the process, minwine logs the faulting thread's
registers and its guest call stack on stderr, after the line it already
prints. Two paths do this: the host's fatal fault path (`sys::signals::fatal`
for a fast fail, a stack overflow or a bad stack) and ntdll's unhandled
exception path (`log_unhandled`, reached from the second chance and from the
thread-start handler). The report is always on; no variable gates it. The
exit status does not change.

## What is printed

- `guest context and call stack (D843):`, then the sixteen general registers
  in the `CONTEXT`'s order, then RIP and EFLAGS.
- One line per frame, at most 64: ` #N module+0xOFFSET (0xADDRESS)`, or
  `? (0xADDRESS)` outside every module. Frame 0 is the faulting PC; the
  others are return addresses.
- ` walk ended: <reason>`: host code (the thread's start), a zero return
  address, the stack's base, the 64-frame cap, or a failure (unreadable
  memory, bad unwind data, a stack that did not grow).
- When the walk failed, a heuristic scan: at most 512 stack words from the
  last frame's RSP, and each word that points into an executable section of a
  loaded module is printed as ` scan rsp+0xOFF: module+0x... (0x...)`, at
  most 64. The scan's header says these are words, not frames.

The host path prefixes each line with `minwine: `, ntdll's with
`minwine[guest]: ` (D66). Conformance strips both prefixes from stderr, so
no golden sees the report; addresses never reach a golden.

## How

- The walk, the scan and the line format are one no_std module,
  `rtl::stackwalk`, tested on the host with synthetic images and stacks: bad
  RSP, an unmapped stack, bad unwind data, a corrupt or looping module list.
- Frames unwind with the existing x64 unwinder (`rtl::unwind::virtual_unwind`)
  and each module's exception directory; a PC without unwind data unwinds as
  a leaf.
- Modules come from the PEB's load-order list (`PEB.Ldr`), found through the
  TEB (GS base). The runtime's own module table is not used: it is behind a
  lock that the faulting thread may hold.
- On the host path every guest read is a guarded copy
  (`sys::guest_copy::GuestAccess`); a fault in the report ends the read, never
  the host. The report runs once per thread, on the signal alternate stack,
  without allocating, a broker call or a runtime lock (the guarded copies
  take only the memory lease's read lock, which a thread running guest code
  never holds); it writes
  straight to the diagnostic terminal, not through `Runtime::log`, which needs
  a broker call and a scratch reservation.
- In ntdll the stack and the images are read through the dispatcher's checked
  `Walk` memory. The module list and its names are ntdll's own and are read
  raw. Only the process's first report runs; an exception the report itself
  raises ends the process with the reported exception's code, unfiltered.

## Limits

- On the host path, code in dynamic function tables (`RtlAddFunctionTable`,
  JITs) has no unwind data in the module list and unwinds as a leaf; the scan
  covers the rest. ntdll's path uses its own lookup, which includes them.
- A run without `--system32` uses the prefix's System32, which keeps the
  ntdll it was installed with; the ntdll report needs the built one. The host
  path's report is in the runtime and needs nothing.

## Context

The Last of Us Part I ends with
`unhandled SIGSEGV ... (fast fail); exiting with 0xC0000409` (an `int 0x29`
with `ecx = 5` in the CRT's `_invoke_watson`), and nothing said which code
called it. The report names that caller without a debugger.

This rules out a debug-only or opt-in report: a crash that cannot be
repeated must have its stack in the first log.
