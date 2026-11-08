# D80. setjmp and longjmp (decided before M7)

- **Status:** active
- **Recorded:** —
- **Milestone:** —
- **Amended by:** —
- **Superseded by:** —

Answered by the user.

- ntdll exports `_setjmp`, `_setjmpex` and `longjmp`, as Windows' x64 ntdll does. The buffer is Windows' x64 `_JUMP_BUFFER`: `Frame`, the non-volatile registers, RSP, RIP, MXCSR, the x87 control word and XMM6 to XMM15. `_setjmp(buffer, frame)` stores the frame argument, which mingw passes as `__builtin_frame_address(0)`.
- `longjmp` with a `Frame` of zero restores the buffer directly. Otherwise it calls `RtlUnwindEx(Frame, Rip, record, value)` with a `STATUS_LONGJUMP` record whose first parameter is the buffer. Every `__finally` block and unwind handler in between runs, and `RtlRestoreContext` (D78) takes the registers from the buffer at the end.
- M8's ucrt and vcruntime exports forward to these.
