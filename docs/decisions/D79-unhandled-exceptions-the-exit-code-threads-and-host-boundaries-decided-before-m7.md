# D79. Unhandled exceptions, the exit code, threads and host boundaries (decided before M7)

- **Status:** active
- **Recorded:** —
- **Milestone:** —
- **Amended by:** D1326, D1642
- **Superseded by:** —

Answered by the user.

- **The Windows layout.** `RtlUserThreadStart` is rewritten in assembly with an exception handler (`.seh_handler`). This is the `__except` that ends every thread, the main one included. Its filter calls the routine registered with `RtlSetUnhandledExceptionFilter`, which kernelbase sets to `UnhandledExceptionFilter` in its `DLL_PROCESS_ATTACH`. `UnhandledExceptionFilter` calls the program's own filter, set with `SetUnhandledExceptionFilter`, which returns the previous filter and keeps it encoded as Windows does.
  - `EXCEPTION_CONTINUE_EXECUTION` resumes the faulting context.
  - `EXCEPTION_EXECUTE_HANDLER`, `EXCEPTION_CONTINUE_SEARCH` (the default action, since there is no debugger and no error reporting) or no filter at all, as in a program without kernelbase, all end the process.
- **The exit.** The handler's body logs `unhandled exception 0x… at 0x…` through `MinwineLog` (so stderr comparisons drop it) and calls `NtTerminateProcess(-1, code)`. The exit code is the exception code (plan M7). As on Windows, the process gets no `DLL_PROCESS_DETACH`, and since nothing is detached, D72's parking is not needed: the broker records the status and the process ends (D67).
- **Other threads.** Each thread already has its own alternate stack, TEB and guest stack (D71), and the handler's per-thread state lives in `sys` thread-locals. An unhandled exception in any thread ends the whole process with its code. If two threads fault at once, the first recorded status wins (D67).
- **Host boundaries.** The runtime calls some guest code from inside a gate call: `DllMain`, TLS callbacks and FLS callbacks (D52). Above those frames lies host code, which has no unwind data. A walk that reaches a return address outside the guest range ends there, and the exception is unhandled at that point: the second chance ends the process with its code. A `longjmp` or `RtlUnwindEx` to a frame beyond a boundary finds no target and raises `STATUS_INVALID_UNWIND_TARGET`. Windows' loader may instead catch an exception raised in `DllMain`; if the oracle shows that it does, this rule is refined then.
