# D88. M7 scope as built, and M7 done (M7)

- **Status:** active
- **Recorded:** —
- **Milestone:** M7
- **Amended by:** —
- **Superseded by:** —

Answered by the user while M7 was built.
- **Scope moves.**
  - `RtlKnownExceptionFilter` is undocumented and moves to later.
  - kernel32's `__misaligned_access`, an IA-64 leftover that x64 code never calls, is wontfix.
  - kernel32's `Wer(Un)RegisterRuntimeExceptionModule(Worker)` join ntdll's error-reporting functions as wontfix (D83).
  - ntdll's `RtlCaptureStackBackTrace` is planned for M7, since kernel32's M7 forwarder needs it.
- **Kernelbase.**
  - `RaiseException` keeps at most 15 parameters and only `EXCEPTION_NONCONTINUABLE`.
  - `SetUnhandledExceptionFilter` keeps the filter encoded and returns the previous one.
  - `UnhandledExceptionFilter` turns the program filter's `EXCEPTION_CONTINUE_SEARCH`, or no filter, into `EXCEPTION_EXECUTE_HANDLER`; kernelbase registers it with `RtlSetUnhandledExceptionFilter` at process attach.
  - `RaiseFailFastException` ends the process at once with the record's code, or `STATUS_FAIL_FAST_EXCEPTION` without one.
  - The XState functions report x87 and SSE (`LocateXStateFeature`: `FltSave` with 0xA0 bytes, `Xmm0` with 0x100).
  - kernel32 forwards the vectored handlers and the `Rtl*` names to ntdll, and the Win7-era `*ExtendedContext`/`*ExtendedFeature*` names to ntdll's `Rtl*`, as Windows 10 does.
- **Left for later**, each a place where minwine could match Windows more closely:
  - dispatching stack overflow (D76);
  - AVX state (`CONTEXT_XSTATE`, D83);
  - catching exceptions in `DllMain` (D79);
  - another thread's context (a non-goal, D78).
- **Exit.** The exit criterion is met: C programs with `__try`/`__except`/`__finally` and `setjmp`/`longjmp`, and llvm-mingw C++ programs that throw and catch in two threads, match the oracle (D87). Every gate passes, and conformance runs the M7 cases (`IMPLEMENTED` = 7):
  - `cargo xtask ci`;
  - guest clippy;
  - `cargo xtask guest-dlls --release` and `check-guest-binaries`;
  - `cargo xtask guest-progs`;
  - `cargo xtask conformance --gateway both`, 32 cases, with debug and with release guest DLLs.
