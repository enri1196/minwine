# D854. MINWINE_EXIT_STACK also logs an exception that reaches UnhandledExceptionFilter, before the program's filter

- **Status:** active
- **Recorded:** 2026-12-13
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

With `MINWINE_EXIT_STACK=1` (D853), an exception that reaches kernelbase's
`UnhandledExceptionFilter` is logged on stderr, through `MinwineLog`, before
the program's top-level filter (`SetUnhandledExceptionFilter`'s) runs and
before anything else the function does: the exception record (code, flags,
address, parameters, a chained record), then D843's registers and call stack
of the exception's context. Once per process; off by default. It is
minwine's own diagnostic, not a Windows behaviour, and changes nothing the
program sees: the filter runs afterwards as before, and so does D853's exit
report if the filter then ends the process.

## Context

D853's exit report showed that The Last of Us Part I (`tlou-i.exe`, M11)
does not quit on its own: an `int3` after its `AssertHResultSuccess` ("create
dx12 device") raises `EXCEPTION_BREAKPOINT`, the exception reaches
`UnhandledExceptionFilter`, the game's top-level filter calls its crash
reporter (`crs-client.dll`), and that calls `TerminateProcess(-1,
0xFFFF7001)`. D843's unhandled-exception report never runs, because the
program's filter ends the process first. The assert's HRESULT and the
operation string are in registers at the `int3` (ebx, r12), so the faulting
context is the evidence needed, and only the exception's own context holds
it.

## What is printed

```
exception 0x80000003 reaches UnhandledExceptionFilter (MINWINE_EXIT_STACK, D854):
 flags=0x00000000 address=module+0xOFFSET (0xADDRESS) [module!Export+0xN]
 parameters: N [(the first 15 shown, all a record holds)]
 [0]=0x................ [1]=... (four per line)
 chained record at 0x...            (only when ExceptionRecord is not NULL)
guest context and call stack (D843):
 rax=... (D843's sixteen registers, rip and eflags, then its frames)
```

The address gets D853's nearest export (not a return address, so it is not
looked up one byte back). The context's lines are D843's `report`
unchanged: no export names on its frames. An `EXCEPTION_POINTERS`, record
or context that cannot be read ends the report with a line saying which
(`... not readable at 0x...`); a NULL context prints ` no context record`.

## How

- `rtl::stackwalk::filter_report` builds the lines from the
  `EXCEPTION_POINTERS` address through the walk's `Memory`, so it is
  host-tested with D843's synthetic process; `filter_report_wanted` is the
  gate (the `EXIT_STACK` bit), host-tested too.
- ntdll's private export `VOID minwine_report_unhandled(PEXCEPTION_POINTERS)`
  (like D687's `minwine_call_init_routine`: no Windows API, a status line,
  no coverage count) checks the bit in the `KUSER_SHARED_DATA` page,
  returns if D843's report has started or this report already ran, and
  otherwise reads through D843's checked `Walk` memory (the thread's stack
  and the images) with ntdll's inverted-table lookup and module list, as
  `log_stack` and `log_exit_stack` do. kernelbase cannot reach the walker,
  which needs ntdll's function table, without such an export.
- kernelbase's `UnhandledExceptionFilter` calls it first, so a program that
  calls `UnhandledExceptionFilter` itself (an `__except` of its own, the
  CRT's security-failure report) is reported too, not only the outermost
  frame of `RtlUserThreadStart`.

## Why the same variable

The report answers the same question as D853's (why did the process end
without a crash report?) and is read in the same run: under the variable a
program whose filter ends it prints this report, then D853's exit report
with the filter's own stack. A second variable would make the user set two
for one investigation. Off by default for D853's reason: a program may
route ordinary, handled-by-design exceptions through its top-level filter,
and every such exception would add dozens of lines.

## Rules out

- A report at first chance (every raised exception): far too many lines for
  a game, and the unhandled filter is where the TLOU end goes through.
- Running the report from ntdll's thread-start handler instead: it would
  miss direct calls of `UnhandledExceptionFilter`.

## Limits

- Once per process: a second exception reaching the filter, in another
  thread or a nested one, is not reported.
- A record or context outside the thread's stack and the loaded images (a
  program's heap copy passed to `UnhandledExceptionFilter`) is not readable
  through `Walk` and is reported as such.
- Tests: `m11_exit_stack_filter` (RaiseException 0xE0001234 with two
  parameters), `m11_exit_stack_break` (`int3` with r12 = 0x0123456789ABCDEF)
  and `m11_exit_stack_filter_off` (no variable, no report), all
  `oracle = no`; no native run, since nothing here is Windows behaviour.
