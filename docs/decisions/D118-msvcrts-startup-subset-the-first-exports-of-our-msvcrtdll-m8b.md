# D118. msvcrt's startup subset: the first exports of our msvcrt.dll (M8b)

- **Status:** active
- **Recorded:** —
- **Milestone:** M8b
- **Amended by:** —
- **Superseded by:** —

Approved by the user on 2026-10-28. It
covers the nine names `docs/m8b-msvcrt-subset.md` gives Task 07, and nothing
else of msvcrt.

- **The DLL.** `guest-dlls/msvcrt` at the preferred base `0x3FF8_0500_0000`
  (D107), importing ntdll and kernelbase only. Its state is its own statics,
  independent of ucrtbase's; its allocations are process-heap blocks (D115).
  `DLL_PROCESS_ATTACH` builds the narrow environment copy (the OS block
  without its `=` entries, converted with the ANSI code page, as ucrtbase
  does, D104) and initializes the lock table; if either fails, what was done
  is undone and the load fails. The runtime-error text is the stateless part
  and lives in `crates/crt` (`rterr`). The DLL needs no `ptr.rs`: it has no
  unsafe code beyond its imports.
- **`__getmainargs`** builds argv once from `GetCommandLineA` with
  `crt::argv`, the documented rules of "Parsing C command-line arguments"; it
  returns 0, or -1 when argv cannot be allocated, and keeps
  `_startupinfo.newmode` for `malloc`. `doWildCard` is accepted, but
  wildcard expansion is Task 19's, so it has no effect yet. Whether
  Windows' msvcrt keeps the older treatment of `""` inside quotes is not
  checked.
- **`__initenv`** (data, `char **`) stays NULL in msvcrt; a program's startup
  code stores `envp` there after `__getmainargs`, as mingw's and MSVC's
  executable startup code do. **`_commode`** (data, `int`) is 0.
  **`__set_app_type`** stores the type.
- **`__dllonexit(func, &begin, &end)`** appends `func` at `*end` under the
  exit lock (`_EXIT_LOCK1`), growing the process-heap block (doubling,
  between 32 and 512 entries a step), and returns `func`; it returns NULL
  and leaves the table alone when `*end` is before `*begin`, a pointer or
  `*begin` is NULL, the block is not a heap block, or it cannot grow. The
  oracle agrees on refusing `end < begin` (`msvcrt_state`). The pinned Wine
  refuses every table that is a process-heap block its own `malloc` did not
  return, and its grown block is not one `HeapSize` finds in the process
  heap; on Windows the two are the same heap (D115), so the registrations
  are checked in the self-checking case `msvcrt_selfcheck` (D49).
- **`_amsg_exit(n)`** writes `\r\nruntime error R6nnn\r\n`, then
  `- description\r\n` for the numbers Microsoft Learn's "C Runtime errors"
  pages describe (R6002 to R6032), to stderr, and ends the process with exit
  code 255 without the C termination. The oracle agrees on 255; this corrects
  the subset table's "terminates with the given code". Windows shows a GUI
  program's report in a message box; that needs user32 (M9), so the report
  always goes to stderr. Its text is not compared with Windows (the oracle
  writes to the console, and the case compares exit and stdout only).
- **`_lock(n)`, `_unlock(n)`**: 48 recursive critical sections, made at
  attach, one per lock number. The count assumes msvcrt's numbering of 28
  named locks and 20 stream locks; it is not observed. A number outside the
  table is runtime error R6017 ("unexpected multithread lock error") through
  `_amsg_exit`, never an access past the table.
- **`__lconv_init`** returns 0 and sets the "C" locale `lconv`'s eight
  `char` fields from `CHAR_MAX` to `UCHAR_MAX`, which is what startup code
  of a program built with unsigned `char` asks for. The `lconv` itself
  (`"."` and empty strings) is msvcrt's; `localeconv` and the rest of the
  locale work are Task 18's.
- **Shipping.** `msvcrt.dll` stays in `docs/known-dlls.txt` and out of the
  DLLs the CLI installs into a persistent prefix (`crates/cli/src/prefix.rs`)
  until Task 08 ships the declared subset. Conformance passes the built
  System32 (`--system32 target/guest/system32`), so its cases, and corpus
  cases run by name, load this partial msvcrt: an import it lacks binds to
  the loader's fail-closed thunk, as every import of the synthesized
  stand-in did.
