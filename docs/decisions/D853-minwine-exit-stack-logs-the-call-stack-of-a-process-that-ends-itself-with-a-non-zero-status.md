# D853. MINWINE_EXIT_STACK logs the call stack of a process that ends itself with a non-zero status

- **Status:** active
- **Recorded:** 2026-12-13
- **Milestone:** M11
- **Amended by:** D854
- **Superseded by:** —

With the host variable `MINWINE_EXIT_STACK=1`, a process that ends itself
with a non-zero status logs the exiting thread's guest call stack on stderr,
through `MinwineLog`, before anything is torn down: the header line
`process exits with status 0x........ (MINWINE_EXIT_STACK, D853):`, then
D843's frame lines from the exit's caller on, how the walk ended and, when
unwinding failed, D843's heuristic scan. The report is off by default. An
exit with status 0, the end of another process, and an exit another thread
causes are not reported. It is minwine's own diagnostic, not a Windows
behaviour, and changes no exit status.

## What counts as ending itself

- `RtlExitUserProcess` (ExitProcess, the CRT's `exit`, the last thread's
  `RtlExitUserThread`): reported on entry, before the loader lock is taken
  and before any `DLL_PROCESS_DETACH`, so the stack is the caller's.
- `NtTerminateProcess` (TerminateProcess) of the process itself: its pseudo
  handle `-1`, or a handle whose process id (`ProcessBasicInformation`) is
  the caller's own. A NULL handle (every other thread, a step of
  `RtlExitUserProcess`) and another process's handle are not.
- Once per process. Not after D843's unhandled-exception report has
  started: that path already printed the stack and ends the process with
  the exception's code.

## What is printed

The frames skip the report's own and the exiting export's, so frame 0 is a
return address in the export's caller (kernelbase's `ExitProcess` shim, the
program when it calls ntdll directly). Each frame line is D843's
` #N module+0xOFFSET (0xADDRESS)`, then ` module!Export+0xN` when the
module has a named export at or below the address, in the same executable
section and not below the start of the function holding the address (from
its unwind entry, past chained entries). A return address is looked up one
byte back, inside its call. Without unwind data (a leaf) the nearest export
in the section is used and may name an earlier function. At most 65,536
names are read per address. A program without exports, as
The Last of Us Part I's `tlou-i.exe` likely is, gets `module+offset` only.
D843's crash report is unchanged: it prints no export names.

## How

- The runtime reads `MINWINE_EXIT_STACK` once, at process start (`runtime`
  `crash.rs` `minwine_flags`: only the value `1` turns it on), and writes the
  `EXIT_STACK` bit into a new `ULONG` of minwine flags at `+0xF18` of the
  `KUSER_SHARED_DATA` page, after D109's counter mapping
  (`KuserSharedDataPage::minwine_flags`, `docs/abi.md`). Every process,
  children too, sets it from its own host environment. ntdll reads the bit
  without a gate call. The variable never enters the guest's environment
  block, where the program would see it; the page is minwine's region past
  Windows' structure, which no Windows program reads.
- ntdll's `log_exit_stack` captures the context, reads the stack and the
  images through D843's checked `Walk` memory and the module list from
  `PEB.Ldr`, and builds the lines with `rtl::stackwalk::exit_report`. The
  walk, the scan and the line format are D843's (`rtl::stackwalk::frames`,
  shared with `report`); export names are `rtl::stackwalk::nearest_export`
  and `function_start`, host-tested with a synthetic image.

## Why off by default

D843's report is always on because a crash may not repeat and its first log
must hold the stack. A non-zero exit is different: it is an ordinary,
deliberate act for many programs (a launcher handing over, a game quitting
with an error code, a test's failure count), and a program that quits this
way usually does so again on the next run, when the variable can be set.
Logging every such exit would put up to 64 lines into every run of those
programs.

## Context

`tlou-i.exe` (M11) calls ExitProcess with 0xFFFF7001 about a second after
it starts, with no fault and no log line, and nothing says which code
decides to quit. The report names the caller's module and offset without a
debugger.

## Limits

- A self-exit caused by another thread (one thread asking another to quit)
  shows the exiting thread's stack only.
- A program that ends through a direct `syscall` or the gate, not through
  ntdll's exports, is not reported.
- The exiting thread's frames depend on what minwine's DLLs inline: the
  program's first frame is 1 or 2 frames below kernelbase's `ExitProcess`
  depending on the build. Case `m11_exit_stack_rtl` calls
  `RtlExitUserProcess` directly to check a fixed frame 0.
- A run without `--system32` uses the prefix's System32 ntdll, which must be
  a build with this report (as D843 notes).
