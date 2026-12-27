# D1462. Exceptions leave the program's code as on Windows

- **Status:** active
- **Recorded:** 2026-12-27
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

**Decision.** The C++ exception code of vcruntime140, vcruntime140_1, ucrtbase and msvcrt
(vcruntime-eh) does what native runs L1, C1, C2, C3 and C4 show
(`docs/m11-evidence/typed/`): which destructors run when an exception leaves the program's
code, what the thread's state says meanwhile, and what ends the process.

**What L1 shows of D1460.** All of `m11_cxxeh_edges` holds on Windows, in 64 and 32 bits. An
object that is rethrown and caught again inside its catch block is destroyed once, by the
last handler, and `__uncaught_exceptions()` is back at its value after a structured
exception leaves a destructor. Nothing of D1460 is inferred any longer. The -1 that
`m11_cxxeh_probe` prints for `uncaught.in-destructor-structured` is not a count below zero: it
is what the probe writes there first. The destructor does not run, which is point 1.

**What differed, and is repaired.**
1. A function compiled with `/EHs` runs its destructors for a C++ exception, by the code
   0xE06D7363 alone, for `longjmp` in 64 bits, and on the way to a catch block. For any
   other exception it runs none; the compiler promises nothing about its objects there.
   Ours ran them for all, so a program saw destructors that Windows skips. On x86 not even
   a C++ exception counts when an `__except` takes it, whose `RtlUnwind` is given no record.
   A function compiled without `/EHs` runs them always.
2. `__uncaught_exceptions()` counts every frame whose destructors run, for a structured
   exception and a `longjmp` too. D796 said that it does not count those.
3. An exception out of the copy constructor of a `catch (T t)` ends the process with
   `abort()`, a structured one as well, and no handler further out is asked; the
   constructor's own objects are destroyed first. msvcrt calls `terminate()`, and on x86
   before those destructors. Ours called `terminate()` for a C++ exception and let the
   others pass. vcruntime140_1 imports ucrtbase's `abort` for it, besides the exports of
   ntdll and vcruntime140 that D166 gave it; ucrtbase imports neither of the two runtimes.
4. A C++ exception out of the destructor of a caught object calls `terminate()` in 64 bits. On
   x86 it goes on to the next handler. Ours terminated in both.
5. In 64 bits the caught exception is still the current one in its object's destructor, on
   x86 it no longer is. Ours was the other way round in 64 bits.
6. When a C++ exception leaves a destructor during an unwind, it is the current exception
   by the time of `terminate()`. msvcrt counts no uncaught exception there.
7. A `throw;` with no current exception is one that no C++ frame catches: it goes on to
   the program's unhandled-exception filter, which the C runtime's startup makes call
   `terminate()`. D1418 had this for msvcrt and kept `terminate()` in the frame handler for
   the others, as D165 read it in Learn. All of them pass it on now. The `rethrow` cases of
   `cxxeh_term` expected `terminate()` without such a filter; they now ask for the filter.

**What stays different.** In 64 bits, a `STATUS_LONGJUMP` that leaves a catch block ends the
process with 0xC0000409 on Windows, and with `terminate()` in msvcrt. `longjmp` may not do
that (Learn, "longjmp"). Ours destroys the objects and goes on, as before: a program that
did it would only lose by the change.

**Tests.** `m11_cxxeh_unwinds` and `m11_wow64_cxxeh_unwinds` run the four probes of their
width and compare every line with run C4. `m11_cxxeh_unwinds.awk` makes their table from the
filed output.
