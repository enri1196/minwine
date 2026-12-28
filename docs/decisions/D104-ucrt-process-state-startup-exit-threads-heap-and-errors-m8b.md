# D104. UCRT process state: startup, exit, threads, heap and errors (M8b)

- **Status:** active
- **Recorded:** —
- **Milestone:** M8b
- **Amended by:** D891, D1461, D1463
- **Superseded by:** —

Behaviour follows Microsoft's documentation of the UCRT. Where it is
silent, a guest program under the oracle settles it, and where Wine
disagrees with documented Windows behaviour the case is a self-check
(`oracle = no`, D49).

- **Initialization.** ucrtbase's `DLL_PROCESS_ATTACH` sets up the heap
  handle, the FLS slot for per-thread data, the low-level descriptors 0 to
  2 from the standard handles, the stream table and the "C" locale. argv
  and the environment are built when the image's startup code asks for
  them (`_configure_narrow_argv`, `_initialize_narrow_environment` and their
  wide forms), as in UCRT.
- **argv.** The rules of "Parsing C command-line arguments" (Microsoft
  Learn), applied to `GetCommandLineA`/`W`. `_crt_argv_unexpanded` is what
  programs ask for by default. With `_crt_argv_expanded_arguments` (mingw's
  `_dowildcard`, MSVC's `setargv.obj`; xz uses it) each argument after the
  program name that holds `*` or `?` becomes the files it matches, with
  the pattern's directory part, or stays as it is if none match
  ("Expanding wildcard arguments", Microsoft Learn). Matches are sorted
  without ASCII case so the order does not depend on the host directory.
  A failed `_configure_*_argv` cannot be relied on to stop startup: mingw's
  startup ignores its result.
- **Environment.** The CRT keeps its own narrow and wide copies, made from
  `GetEnvironmentStringsW` (narrow with the ANSI code page). `getenv`
  searches the copy case-insensitively, and `_putenv` updates both copies
  and the OS environment.
- **Exit.** `exit` runs the `atexit`/`_onexit` table (filled through
  `_crt_atexit`) last-in first-out, then ucrtbase's terminators, flushes
  every stream and calls `ExitProcess`. `_cexit` does the same cleanup
  without exiting, and `_c_exit` neither. `_exit`/`_Exit` skip the cleanup.
  `quick_exit` runs the `at_quick_exit` table only. DLLs run their own
  tables (`_initialize_onexit_table`, `_register_onexit_function`,
  `_execute_onexit_table`) from their static CRT code. `abort` raises
  `SIGABRT`; without a handler it takes `_set_abort_behavior`'s report-fault
  path, which on Windows 8 and later is a fast fail. Exact exit codes are
  checked by self-check cases.
- **Threads.** `_beginthreadex` and `_beginthread` create the thread through
  a CRT start routine that sets up the per-thread data, calls the user
  function and ends with `_endthreadex`/`_endthread`. `_beginthread`'s
  handle is closed when the thread ends.
- **Per-thread data** lives in an FLS slot whose callback frees it, so
  threads not created by the CRT are covered. It holds `errno`,
  `_doserrno`, the `strtok`/`wcstok` contexts, the `rand` state (per thread
  in UCRT), the `gmtime`/`localtime`/`asctime` buffers, the `strerror`
  buffer and, with `_configthreadlocale(_ENABLE_PER_THREAD_LOCALE)`, the
  thread's locale.
- **Heap.** `malloc` and friends use the process heap, which
  `_get_heap_handle` returns, as in UCRT. A zero-byte request becomes one
  byte. Failure sets `ENOMEM` and, with `_set_new_mode(1)`, calls the new
  handler first. `_aligned_*` keep their own header in front of the block.
- **Errors.** `errno` values are Windows' (`EINVAL` 22, `ERANGE` 34,
  `EILSEQ` 42…). OS errors map to `errno` with Windows' table, checked under
  the oracle. An invalid parameter calls the thread's handler, else the
  global one (`_set_invalid_parameter_handler`). The default ends the
  process with `__fastfail(FAST_FAIL_INVALID_ARG)`, as UCRT's does: fail
  visibly, never a silent return.
