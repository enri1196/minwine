# D1460. The C++ exception runtime is typed, and an exception object lives until its last handler ends

- **Status:** active
- **Recorded:** 2026-12-27
- **Milestone:** M11
- **Amended by:** D1462
- **Superseded by:** —

**Decision.** vcruntime-eh, vcruntime140 and vcruntime140_1 are converted as
`docs/plans/typed-guest-dlls.md` says: their exports, imports and own functions say in
their types what an address points at. The conversion found four defects, which are
repaired. It amends D168 (when a catch block destroys the exception object), D796 (when
`__uncaught_exceptions` counts) and D690 (the glue's `Runtime` gives typed pointers).

**Types.**
- `Raised` is an exception record that was raised, `Throw` what a C++ one says: object,
  `ThrowInfo` and image. `Dispatch` is what a frame's handler is called with. `StackFrame`
  and `Code` are pointee types: a frame and a funclet no longer trade places.
- `ThreadState` is the thread's block, for x64 and x86. `Unwinding` counts a frame whose
  unwind actions run, and ends the count when it is dropped.
- `Catching` is the running catch block, with the record of the frame it belongs to.
- guest-common's `FnPtr<F>` is a function pointer that may be NULL, as wide as a pointer:
  the handlers of `set_unexpected` and `_set_purecall_handler`, which one could be stored
  for the other before.

**The exception object.** `try { throw; } catch (...) {}` inside a catch block makes a
second handler active for the same object. The C++ standard ([except.throw]/4) destroys
the object when the last active handler exits. The inner handler destroyed it, the outer
one then read a destroyed object and destroyed it again. A handler now leaves the object
alone if an outer catch block that is still running handles the same one. ucrtbase and
msvcrt share the code and the repair.

**The unloaded DLL.** vcruntime140 kept its fiber-local slot when it was unloaded. A
thread that had used it and ended later called the slot's callback where the DLL no
longer was (0xC0000005), and every load and unload lost a slot. The slot is freed at
`DLL_PROCESS_DETACH`, but not at the end of the process, when `reserved` is not NULL.

**The count.** A structured exception that leaves a destructor during a C++ unwind, and is
handled further out, left `__uncaught_exceptions()` one too high for the rest of the
thread. The frame that guards the call has an unwind handler, which ends the count. On x86
the guard's registration does the same.

**The catch record.** On x64 the record's status was written after the copy constructor of
the catch parameter. A structured exception out of the constructor had the unwind handler
read what the stack held before. The status is written first. Found by reading; no test
shows it, since the stack usually held zero there.

**Inferred.** That Windows destroys the object once and counts so follows from the C++
standard and Learn, and is not observed yet. The programs `m11_cxxeh_probe` and
`m11_wow64_cxxeh_probe` print it, for a native run.

**Consequences.** `m11_cxxeh_edges` and `m11_vcrt_unload` and their 32-bit forms fail with
the DLLs from before. Old and new DLLs answer alike in 1.2 million random calls and 75,000
random throws in each width. `memchr` is written as a plain loop: over an iterator's `find`
it was a quarter slower. ucrtbase loses its own slot in the same way when it is unloaded;
that is repaired with its own conversion.
