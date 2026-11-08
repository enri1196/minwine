# D87. The M7 test programs as built (M7)

- **Status:** active
- **Recorded:** —
- **Milestone:** M7
- **Amended by:** —
- **Superseded by:** —

Refines D82.
- **Unwind tables.** `-ffreestanding` makes clang drop the unwind tables of C code, and a non-leaf function without `.pdata` cannot be unwound through, on Windows too. The C SEH programs add `-fasynchronous-unwind-tables`.
- **The build.**
  - `cargo xtask guest-progs` builds `*.cpp` with `$MINGW_CXX` (`x86_64-w64-mingw32-clang++`).
  - It turns each `tests/guest-progs/<name>.def` into an import library `lib<name>.a` with dlltool first: `ntdll_jmp.def` gives ntdll's `_setjmp`, `_setjmpex` and `longjmp`.
  - `k32.h`'s TLS directory keeps C linkage in C++.
- **`cxxrt.h`** provides D82's list and what this libc++ build also needs: `realloc`, `memmove`, `memcmp`, `memchr` (under an assembler name, since C++ declares it as overloads), `strlen` and `__mingw_snprintf`. It also provides the `__imp_` pointers for `__acrt_iob_func`, `_aligned_malloc`/`_aligned_free`, `_assert` and `_beginthreadex`.
- **Cases:**
  - `k32_seh`, `k32_veh`, `k32_jmp`, `k32_cxx` (both threads), `k32_threadfault`, `k32_context`, `k32_dyntable` and three `k32_failfast_*` cases (`__fastfail`, `RaiseFailFastException` with and without a record) match the oracle;
  - `null_deref` keeps its golden.
- **Where the pinned Wine differs from Windows**, `m7_selfcheck` checks Windows' behaviour:
  - Wine never calls vectored continue handlers;
  - Wine does not chain the continued record to `STATUS_NONCONTINUABLE_EXCEPTION`;
  - Wine reports every divide error as `STATUS_INTEGER_DIVIDE_BY_ZERO`, where Windows reports `STATUS_INTEGER_OVERFLOW` for a nonzero divisor (D85). The self-check divides `INT_MIN` by -1 with the divisor in a register and in memory, overflows an unsigned quotient, and divides by a zero byte register (ECX = 0x100) and a zero in memory.

  The self-check also checks the non-goals: another thread's context fails closed with `ERROR_INVALID_FUNCTION`, debug registers read as zero, and setting one is `ERROR_NOT_SUPPORTED`.
- **Not covered by a case.** Stack overflow has no case: the pinned Wine exits with 1 and prints nothing, Windows would dispatch it, and minwine ends the process with `STATUS_STACK_OVERFLOW` (D76).
