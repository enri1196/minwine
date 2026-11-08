# D82. M7 test programs (decided before M7)

- **Status:** active
- **Recorded:** —
- **Milestone:** —
- **Amended by:** —
- **Superseded by:** —

Answered by the user. C++ exceptions with llvm-mingw need libc++, libc++abi and libunwind, which need about fifteen CRT symbols, and the CRT is M8.

- **C SEH:** `kernel32-only` programs with `// cflags: -fms-extensions`. `__try` lowers to `__C_specific_handler`, which mingw's `libkernel32.a` imports from kernel32, a forwarder to ntdll as on Windows. A fault meant for a `__try` happens in a `noinline` function called inside it: clang does not implement asynchronous exceptions (`/EHa`), and only call sites are reliably covered.
- **setjmp and longjmp:** mingw's import libraries carry them only for the ucrt. A checked-in `.def` for ntdll's three exports becomes an import library at `cargo xtask guest-progs` time, as the test DLLs' import libraries do.
- **C++:** `kernel32-only` programs linked statically against libc++, libc++abi and libunwind, with a test-side shim (`tests/guest-progs/cxxrt.h`) that provides what they import over kernel32:
  - `malloc`, `calloc` and `free` over the process heap;
  - `abort`, `getenv`, `strcmp`, `memcpy` and `memset`;
  - `fflush` and the `__mingw_*fprintf` functions over `WriteFile`;
  - `___chkstk_ms`, `__guard_dispatch_icall_fptr`, and `_tls_index` from `k32.h`'s TLS directory.

  This exercises the unwinder exactly as libunwind uses it (`RaiseException`, `RtlUnwindEx`, `RtlLookupFunctionEntry`, `RtlVirtualUnwind`). The programs are self-contained, so they run the same under the oracle. They move to the `crt` level when M8 brings the CRT.
- **Cases:**
  - `__try`/`__except`/`__finally`, including faults, `RaiseException`, nesting, filters and continued execution;
  - vectored handlers;
  - `setjmp`/`longjmp` through `__finally`;
  - C++ throw and catch, rethrow and destructors, in the main thread and in a second thread;
  - an unhandled fault in a second thread while the main thread waits, which exits with the code and runs no `DLL_PROCESS_DETACH`.

  Where the pinned Wine differs from Windows, an `oracle = no` self-check covers it (D49). The unwinder's unit tests run against the mock memory, malicious unwind codes included.
