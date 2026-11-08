# D84. Unhandled exceptions end the process from the search phase (M7)

- **Status:** active
- **Recorded:** —
- **Milestone:** M7
- **Amended by:** —
- **Superseded by:** —

Answered by the user while M7 was built; refines D79. `RtlUserThreadStart`'s handler calls the registered filter during the search phase, as D79 says. If the filter does not return `EXCEPTION_CONTINUE_EXECUTION`, the handler logs the exception and calls `NtTerminateProcess(-1, code)` right there. It does not return `EXCEPTION_EXECUTE_HANDLER` and unwind to an `__except` block, so no `__finally` block between the fault and the thread's start runs.

This is Windows' behaviour: its default filter ends the process before anything is unwound, so an unhandled exception runs no `__finally` block. Unwinding first, which was planned, would run program code that Windows never runs at that point. The oracle happens to agree (`k32_seh`), but the reason is Windows. `RtlUserThreadStart` therefore no longer has an `__except` block of its own.
