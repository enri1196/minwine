# D911. M11: Clair Obscur's second msvcp140 gaps: the Concurrency task helpers, math helpers and stream members

- **Status:** active
- **Recorded:** 2026-12-16
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

minwine's msvcp140 now exports the 39 `msvcp140.dll` names that Clair
Obscur: Expedition 33 still lacked once D906's batch was in
(`target/clair-work/gap/msvcp140-2.txt`). The game stopped at
`??0task_continuation_context@Concurrency@@AEAA@XZ`, which `libxess.dll`,
`libxess_fg.dll` and `OVRLipSync.dll` import. All 39 are implemented and
tested by the self-checking case `m11_msvcp_clair_gaps2`; none is a
success stub. A Concurrency chore is a Windows thread-pool work object,
as in the STL. msvcp140 now also imports the thread-pool calls and
`GetLogicalProcessorInformationEx` from kernelbase, and `_beginthreadex`,
`exp` and `sinh` from ucrtbase. This amends D906, which left the
Concurrency names unexported.

## What is implemented

- **The Concurrency runtime** (`ppl.rs`):
  - `_Schedule_chore` makes a thread-pool work object for the chore
    (`CreateThreadpoolWork`), stores it in the chore, takes a reference on
    the module that holds the chore's callback, and submits the work. It
    returns 0, or the last error when no work object could be made.
  - The pool callback releases that module reference when it returns
    (`FreeLibraryWhenCallbackReturns`), then calls the chore's callback
    with its data. It does not touch the chore after the call, because
    the callback may free it.
  - `_Release_chore` closes the work object and clears the field.
  - `task_continuation_context()` stores no context and `_M_RunInline`
    false.
  - `_ContextCallback::_CallInContext` calls the `std::function` in
    place, then destroys it, since the callee owns a class argument passed
    by value. An empty function throws `bad_function_call`.
  - `platform::GetCurrentThreadId` returns the thread id.
  - `_ReportUnobservedException` ends the process with
    `__fastfail(FAST_FAIL_INVALID_ARG)`. The case checks this in a child
    process: it exits with `0xC0000409`.
  - `_ContextCallback::_Capture` and `_Reset`, the six `_TaskEventLogger`
    events and `_ExceptionHolder::ReportUnhandledError` do nothing. In the
    STL these do work only in the Windows Runtime build (`_CRT_APP`,
    `msvcp140_app.dll`). There they capture a COM context, write ETW
    events and report through `RoReportUnhandledError`. The desktop
    `msvcp140.dll` that games load is not that build, and in its source
    the bodies of these functions are empty. So doing nothing is the
    desktop behaviour, not fake success.
- **The `ymath.h` helpers** (`xmath.rs`): `_Exp`, `_Cosh`, `_Sinh`,
  `_Dtest` and their `float` forms.
  - The results, codes, special values and `ERANGE` rules are the STL's.
  - The arithmetic is minwine's own. The argument is reduced to
    `x = k ln 2 + r`; `y * exp(r)` uses ucrtbase's `exp`, and the result
    is scaled by `2^(k + eoff)` with one rounding (the CRT core's exact
    `ldexp`).
  - The `float` forms are computed in `double` and rounded once.
  - `_FDtest` classifies the `float` itself, because a subnormal `float`
    is a normal `double`.
- **Stream and locale members:**
  - `basic_ios(streambuf *)` and `rdbuf(streambuf *)`, which ends with
    `clear()`;
  - `basic_ios::copyfmt` copies the tie and fill character, then
    `ios_base::copyfmt`:
    - the erase callbacks run and the storage is freed;
    - the locale, flags, precision and width are copied;
    - the nonzero `iword`/`pword` entries and the callbacks are copied,
      each list rebuilt by inserting at its head;
    - `copyfmt_event` runs;
    - the exception mask comes last and may throw;
  - `ios_base::Init` counts its live objects, and the last destructor
    flushes `cerr`, `clog` and `cout`;
  - `_Locimp::_Addfac` is the member form of `_Locimp_Addfac`;
  - `ctype<char>::widen` and `codecvt<wchar_t>::out` call through the
    vftable;
  - `codecvt<wchar_t>::_Getcat` makes a facet for the locale's name
    (`_Locinfo(ploc->_C_str())`).
- **Threads:**
  - `_Mtx_init`, `_Mtx_destroy`, `_Cnd_init` and `_Cnd_destroy` work on
    zeroed heap objects built in place, with `_Nomem` when there is no
    memory;
  - `_Thrd_start` is `_beginthreadex` into the `_Thrd_t`;
  - `_Thrd_hardware_concurrency` adds up the group-mask bits of every
    processor package that `GetLogicalProcessorInformationEx` reports.
- **`_Xoverflow_error`** throws `overflow_error`, a `runtime_error`, with
  its own vftable, ThrowInfo and TypeDescriptor.

## Observed, inferred, and where it came from

Observed in the game's own machine code, Clair Obscur's
`Engine/Plugins/Marketplace/XeSS/Binaries/ThirdParty/Win64/libxess.dll`,
disassembled at its call sites:

- The `_Threadpool_chore` layout. Before calling `_Schedule_chore`, the
  code writes 0 at offset 0 (the work object), the callback at 8 and the
  data at 0x10.
- The `std::function` layout and convention. The `_Func_base *` is at
  0x38 of a 0x40-byte object. The caller passes a pointer to its own copy
  and does not destroy that copy after `_CallInContext` returns, so the
  callee destroys it. `_Delete_this(bool)` is slot 4, called with
  `impl != &storage`.

Read from the STL sources for behaviour, at the pinned commit of D166
(`ppltasks.cpp`, `pplerror.cpp`, `taskscheduler.cpp`, `cthread.cpp`,
`cond.cpp`, `mutex.cpp`, `iostream.cpp`, `xexp.cpp`, `xcosh.cpp`,
`xsinh.cpp`, `xdtest.cpp`, `xthrow.cpp`, and the headers). No code was
copied. Nothing here has been observed on Windows.

Inferred and not observed:

- the empty desktop bodies listed above;
- `_Schedule_chore`'s reference on the callback's module. This is the
  STL's DLL build (`CRTDLL2`), which always counts itself a DLL host;
- the results of `_Exp`, `_Cosh` and `_Sinh` in their last bits. The STL
  uses its own rational approximation. minwine's results are within an
  ulp or two of the exact values, and Microsoft's are not compared;
- `_Thrd_hardware_concurrency` equalling `GetSystemInfo`'s processor
  count. The case prints this as an `observe` line.

## Known limits

- If the function that `_CallInContext` calls throws, the `std::function`
  temporary is not destroyed, so its target leaks. msvcp140's Rust frame
  runs no C++ unwind actions.

## What this rules out

- Success stubs for any of the 39. The empty desktop bodies are
  Microsoft's own behaviour.
- Any copy of the STL's code. That needs a licence decision first.
