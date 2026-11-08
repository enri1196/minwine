# D81. Unwinding through our own Rust frames (decided before M7)

- **Status:** active
- **Recorded:** —
- **Milestone:** —
- **Amended by:** —
- **Superseded by:** —

Answered by the user. An exception can unwind through a guest DLL's frames to a handler above them: a C++ exception thrown from an `InitOnce` callback, a pool work item, an FLS callback or a vectored handler, caught by user code. Windows lets that happen to its own DLLs' frames, and so does minwine.

- Guest DLLs keep their unwind tables. rustc emits them for Windows targets, panic=abort included, and the dispatcher needs them to unwind through ntdll's own frames.
- Unwinding through a Rust frame skips it like a `longjmp`. **The rule:** a guest DLL holds nothing across a call into user code that must be dropped or released for correctness. A lock that a frame holds stays held, as on Windows. The callers into user code are listed in the code where they happen, and the dispatcher itself follows the rule.
