# D913. M11: ucrtbase's C++ exception and undecorator exports, nexttoward, tmpfile, and vcruntime140's telemetry triggers

- **Status:** active
- **Recorded:** 2026-12-16
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

**Decision.** minwine's ucrtbase exports the eight functions Clair
Obscur: Expedition 33's DLLs import from it that it lacked, and
vcruntime140 the two telemetry hooks its Vorbis DLLs import:

- `_CxxThrowException`, `__CxxFrameHandler3` and `__uncaught_exception`
  are ucrtbase's own instances of the C++ exception glue vcruntime140 uses
  (the `vcruntime-eh` crate over `crt::cxxeh`, D165, D168), not
  forwarders to vcruntime140. ucrtbase links `vcruntime-eh` and gives it
  its own runtime: the thread's exception block (vcruntime140's 40-byte
  `ThreadExceptionBlock` layout) is a new field of ucrtbase's per-thread
  data (`Ptd.cxx`, the block growing from 4792 to 4832 bytes), and
  `terminate` is ucrtbase's own.
- `__unDName` and `__unDNameEx` undecorate whole Microsoft decorated
  names with a new `crt::cxxeh::undname::symbol`, built on D897's type
  undecorator.
- `nexttoward`, `nexttowardf` and `tmpfile` are ucrtbase's math and stdio.
- vcruntime140's `__telemetry_main_invoke_trigger` and
  `__telemetry_main_return_trigger` do nothing.

## Why ucrtbase has its own copies

The game ships its own `dbghelp.dll`. It imports `__CxxFrameHandler3`,
`_CxxThrowException`, `__uncaught_exception`, `__unDName` and
`__unDNameEx` through `api-ms-win-crt-private-l1-1-0`, which is ucrtbase
(`api/apiset.txt`). Windows' ucrtbase exports these names beside
vcruntime140, and so does its msvcrt (`api/reference/exports-x64.tsv`).
Windows' ucrtbase imports no vcruntime140. vcruntime140 imports ucrtbase,
and so does minwine's (D103, D166). Forwarders would make ucrtbase's
exports resolve into a DLL that depends on it. So ucrtbase keeps its own
instance, as Windows' does, and the instance keeps its own per-thread
state.

The two DLLs share the ABI: the exception record, `_ThrowInfo` and the
FH3 function tables. So either DLL's handler catches the other's throw. A
`throw;` finds the current exception of the handler that caught it, and
`__uncaught_exception` counts the unwinds its own DLL's handler runs.
That Windows' two DLLs keep their state apart is inferred, not observed:
each has its own per-thread data. No decision forbids ucrtbase depending
on `vcruntime-eh`; D682 item 5 made it a crate so that DLLs share it.

## What each does

- **`__unDName(buffer, mangled, buflen, memget, memfree, flags)`** and
  **`__unDNameEx(..., GetParameter, flags)`**:
  - **Output.** The undecorated text goes into `buffer`, at most
    `buflen - 1` bytes and a NUL. A NULL buffer gets a block of the text's
    length plus one from `memget`. The return value is the buffer.
  - **The grammar read** (`symbol`):
    - functions: access, `static` or `virtual`, `this`'s cv and
      `__ptr64` after the parameters, the calling convention and the
      return type;
    - constructors, destructors and the operator and special names
      `??<code>` and `??_<code>`;
    - static data and globals;
    - vftables and vbtables (`{for ...}`);
    - template names, and back references shared between the name and
      the signature.
  - **Flags honoured:**
    - `UNDNAME_NAME_ONLY`;
    - `UNDNAME_NO_MS_KEYWORDS`: no calling conventions and no `__ptr64`;
    - `UNDNAME_NO_FUNCTION_RETURNS`;
    - `UNDNAME_NO_ALLOCATION_LANGUAGE`: no calling convention;
    - `UNDNAME_NO_MS_THISTYPE`, `UNDNAME_NO_CV_THISTYPE` and their union
      `NO_THISTYPE`;
    - `UNDNAME_NO_ACCESS_SPECIFIERS`, `UNDNAME_NO_MEMBER_TYPE`,
      `UNDNAME_NO_ARGUMENTS`;
    - `UNDNAME_NO_ALLOCATION_MODEL`, `UNDNAME_NO_RETURN_UDT_MODEL` and
      `UNDNAME_32_BIT_DECODE`, which change nothing for x64 names.
  - **Spelling.** Types are spelled as D897's run r3 shows. The symbol
    forms around them are Microsoft's documented undecorated forms
    (`public: virtual char const * __ptr64 __cdecl
    std::exception::what(void)const __ptr64`); they are inferred, not
    observed.
  - **NULL answers** (inferred):
    - a name outside that grammar: thunks, RTTI descriptors (`??_R`),
      local-scope names, conversion operators (`??B`), and names not
      starting with `?`;
    - any other flag (`UNDNAME_NO_LEADING_UNDERSCORES`,
      `UNDNAME_NO_SPECIAL_SYMS`, ...);
    - a NULL name or `memget`, a failed allocation, or a text longer than
      512 bytes.
  - `__unDNameEx`'s `GetParameter` is never called: the grammar read has
    no template-parameter placeholders. `memfree` is not called either,
    since nothing temporary is allocated through it.
- **`nexttoward(double, long double)`**: MSVC's `long double` is
  `double`, so this is `nextafter`'s core under its own name for the error
  report.
- **`nexttowardf(float, long double)`** (C17 7.12.11.4): `y` stays a
  double.
  - `x` equal to `y` gives `y` converted, which is exact, and keeps the
    sign of zero.
  - A NaN gives `nextafterf`'s NaN.
  - Otherwise the result is `nextafterf` from `x` toward the infinity on
    `y`'s side, compared in double precision, with `nextafterf`'s overflow
    and underflow.
- **`tmpfile`** is `tmpfile_s`'s stream (D893), or NULL with `errno` set.
  No `_o_tmpfile` exists in the reference list, so none is added.
- **vcruntime140's `__telemetry_main_invoke_trigger(HINSTANCE)` and
  `__telemetry_main_return_trigger(HINSTANCE)`**: the static CRT of
  Visual Studio 2015 and later calls them around `main` and `DllMain`.
  Microsoft's vcruntime140 does nothing in them since its telemetry was
  taken out (inferred, not observed). minwine's do nothing, record nothing
  and send nothing.

## Observed and inferred

The names, and the DLLs they are imported from, are observed: they are in
the import tables of the game's DLLs (`target/clair-work/gap/win32-2.txt`).
No native run was made.

Inferred, for a later native run:
- every undecorated symbol form beyond D897's types;
- `__unDName`'s NULL answers and the truncation to `buflen - 1`;
- the error name `nexttoward`/`nexttowardf` passes to a math error
  handler;
- that Windows' ucrtbase keeps its C++ exception state apart from
  vcruntime140's;
- the telemetry hooks doing nothing.

No Wine or ReactOS code was read.

## Limits

- `limit undname-grammar`: thunks (`G`, `H`, `O`, `P`, `W`, `X` access
  codes), RTTI descriptor names, local-scope (`?1??f@@...`) names,
  conversion operators, `$1`/`$H`-style template parameters other than
  integers, and `UNDNAME_NO_LEADING_UNDERSCORES` and
  `UNDNAME_NO_SPECIAL_SYMS` all give NULL.
- The exception functions have vcruntime140's limits (D165): no `/clr`,
  no WinRT, no `_set_se_translator`.

## What this rules out

- Forwarding ucrtbase's C++ exception exports to vcruntime140.
- Returning the decorated name for a name the undecorator cannot read.
  The caller (dbghelp's `UnDecorateSymbolName`) sees NULL and keeps what
  it has.

## Evidence

- Unit tests: `crt::cxxeh::undname::tests`: `whole_names`,
  `whole_names_under_flags`, `unreadable_whole_names`, and D897's three.
- Self-checking case `m11_ucrt_cxx_gaps` (`oracle = no`): 33 checks, all
  `yes`. The program is `tests/guest-progs/m11_ucrt_cxx_gaps.cpp`, built
  for the Microsoft C++ ABI against `ucrtbase_cxx.def` and
  `vcruntime140_telemetry.def`.
