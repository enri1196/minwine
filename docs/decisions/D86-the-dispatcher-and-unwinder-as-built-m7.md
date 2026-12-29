# D86. The dispatcher and unwinder as built (M7)

- **Status:** active
- **Recorded:** —
- **Milestone:** M7
- **Amended by:** D1431
- **Superseded by:** —

Refines D77, D78, D80 and D81.
- **Checked reads.** The dispatcher, the unwinder and the scope walk read guest memory only through `Walk`. `Walk` admits the thread's stack (TEB limits), images in the inverted table, the dynamic tables, and the record, context and dispatcher context it was given. Anything else reads as a failure, which ends the walk as a bad table, so a hostile table cannot make the dispatcher fault again. A dynamic table covers its code range, its entry array, and the span of its entries' unwind information, computed when the table is added or grown. JITs put unwind data outside the code range (`k32_dyntable`). `RtlVirtualUnwind` on a bad table returns NULL and leaves the context unchanged.
- **Nested exceptions follow the Windows x64 model:** `NESTED_CALL` marks the frames up to the establisher of the handler that raised, and no frame is skipped. A filter that raises is therefore called again for its own exception: one that always raises recurses until the stack overflows, as on Windows (the WRK's `RtlDispatchException`). `k32_seh` covers a filter that raises once.
- **Smaller choices:**
  - `RtlUnwindEx` ignores its `ContextRecord` argument and unwinds a context of its own;
  - the `UNWIND_CONSOLIDATE` callback is called directly;
  - vectored handlers are at most 64 per list and are called outside the list's lock;
  - `STATUS_NONCONTINUABLE_EXCEPTION` chains the record that was continued, as Windows does.
- **Assembly exports.** Functions written in `global_asm!` (`KiUserExceptionDispatcher`, `RtlCaptureContext`, `_setjmp`, `RtlUserThreadStart`, ...) are exported through a `.drectve` section, since rustc exports only Rust items (D12).
- **Our Rust frames (D81).** `rust_eh_personality` in guest-common returns `ExceptionContinueSearch` instead of trapping, so an exception unwinds through guest DLL frames. `___chkstk_ms` lives there too. `k32_cxx` throws from an `InitOnceExecuteOnce` callback through kernelbase and ntdll frames to user code.
