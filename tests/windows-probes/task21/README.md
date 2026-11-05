# Task 21 native Windows observation probes (D183, D184)

These probes record how Windows behaves for the M8b Task 21 items that
D183 and D184 record as unverified on Windows. They **record observations only**:
they hold no expected values, make no verdicts and are not conformance
goldens. A successful build or a successful workflow run is not a verdict
either. A zero exit code means only that the probe reached its `END` line.
Someone still has to read the output against D183 or D184 before any
`api/status.txt` row can move to `tested`, and that is a separate step.

No Windows results were available when the probes were written. They were
cross-built with llvm-mingw and their imports checked. They were also run
under Wine 11.21, as a smoke test of the probe logic only. That Wine run is
not Windows evidence. (Wine's `_dnorm`, `_fdnorm` and `_o__dnorm` are
unimplemented stubs, so under Wine every `NORM` line shows only Wine's stub
exception.)

## Probes

Each probe is one C file with no CRT. Output goes to stdout through
`WriteFile`, one line per call, and every probe ends with an `END` line.
The probes link Kernel32 and ntdll's `__C_specific_handler` SEH helper;
they resolve the probed ucrtbase and ntdll entry points at run time with
`GetProcAddress`. Each call to a probed API runs under SEH
(`__try`/`__except`). If an exception is caught, its code shows in
the `exception=` field and the result field keeps the sentinel it started
with: `ret=2147483647` (`_seh_filter_*`), `status=7fffffff` (`Rtl*`),
`ret=32767` (`_dnorm` family), `ret=5a5a5a5a5a5a5a5a` (`_except1` family) or
`ret=0`.

| File | Family | Inputs taken from |
|---|---|---|
| `probe_seh_filter.c` | `_seh_filter_dll` (ucrtbase) | `tests/guest-progs/crt_seh_filter_dll.c`, D183 continuation |
| `probe_rtlmessage.c` | `RtlFormatMessage`, `RtlFormatMessageEx` (ntdll) | `tests/guest-progs/ntdll_rtlmessage21.c`, `ntdll_rtlmessage21_windows.c` |
| `probe_nls.c` | `GetLocaleInfoA/W/Ex`, `CompareStringW`, `GetDateFormatW`, `GetTimeFormatW` (kernel32) | `tests/guest-progs/k32_nls_basics21.c`, `k32_nls_basics21_windows.c`, `crates/crt/src/nls.rs` tests |
| `probe_math.c` | `_dnorm`, `_o__dnorm`, `_fdnorm`, `_except1`, `_o__except1` (ucrtbase) | `tests/guest-progs/math_dexp_dnorm.c`, `math_except1.c`, `math_except1_windows.c`, D184 |

### `probe_seh_filter.c`

- Loads `ucrtbase.dll` by name and prints the path it loaded from.
- `FILTER dll` lines call `_seh_filter_dll` in three modes. In each mode,
  SIGSEGV, SIGFPE and SIGILL are set through ucrtbase's own `signal` to
  `SIG_DFL`, to a probe handler, or to `SIG_IGN`.
- Codes used: the nine D183 oracle codes (C0000005, E06D7363, C0000094,
  C000008E, C000001D, C0000096, 80000003, C00000FD, 40010005). Also the
  other STATUS_FLOAT_* codes, STATUS_INTEGER_OVERFLOW, 0 and E0000001.
- Extra calls: the oracle's NULL `EXCEPTION_POINTERS` call, and two calls
  whose code argument differs from the record's `ExceptionCode`.
- Each line records:
  - the return value;
  - any exception caught;
  - how many times the handler ran, and the last signal it received;
  - each signal's handler after the call (`dfl`/`ign`/`probe`/`other`), to
    show whether the filter reset it.
- `FILTER exe` lines run `_seh_filter_exe` on the same inputs as a control.
  `_seh_filter_exe` is the filter that does call handlers, so these lines
  show that the probe can detect a handler call. They run in a child
  process (`--exe-control`), and the parent prints the child's exit code in
  a `CHILD` line.

### `probe_rtlmessage.c`

- Signature: D183's, which is the one the Wine oracle uses. Microsoft does
  not document either function. The probe prints whether ntdll exports
  `RtlFormatMessage`, `RtlFormatMessageEx` and `RtlLoadString`.
  In the original run, `RtlLoadString` was only looked up, never called.
  D188 adds candidate fixture calls below; they remain unverified.
- Oracle and `_windows` cases: every call from `ntdll_rtlmessage21.c`, with
  the same format strings, widths, flags, argument arrays, `va_list`s and
  buffer sizes. Also the `RtlFormatMessage` calls from
  `ntdll_rtlmessage21_windows.c`: wrapping at widths 7, 5 and 20, and
  floating-point inserts.
- Each line records:
  - the status;
  - the returned length (set to 12345 before the call);
  - the text, when the status is success;
  - otherwise the first buffer units, from a buffer pre-filled with 0x2a2a.
- Overflow (`SIZE` lines): buffer sizes 0..16 bytes for `abcdef` and 0..14
  bytes for `x%1y`. Each line dumps the whole buffer and the returned length
  (set to 77 before the call). This shows the partial write and whether a
  terminator is written.
- `*` widths: Learn's two examples, plus further shapes. With an argument
  array and with a `va_list`, they show whether the following inserts keep
  their numbers or shift.
- `%n` inside an insert: the probe passes a valid pointer and prints it
  afterwards.
- Line wrapping: nine source strings at widths 0, 1..8, 10, 12, 20, 0xFE and
  0xFF. The `FMW` lines run `FormatMessageW` (documented) on the same
  strings and widths as a control.
- NULL returned-length pointer: this runs last. Each case runs in its own
  child process (`--null-length N`): success, overflow, and the Ex form. A
  `NULLLEN` line records the status and any SEH exception. The parent's
  `CHILD` line records the child's exit code, so a crash that SEH does not
  catch still shows up as that exit code.

### `probe_nls.c`

- `ENV` lines: user and system LCIDs and locale names, UI languages, ACP,
  OEMCP, and `LocaleNameToLCID("en-US")`.
- Locales used: explicit English (United States), with LCID 0x409 for the
  LCID functions and `"en-US"` for `GetLocaleInfoEx`. Also the user
  default, with `LOCALE_USER_DEFAULT` (0x400) for the LCID functions and
  `LOCALE_NAME_USER_DEFAULT` (NULL) for `GetLocaleInfoEx`. The LCID
  functions take no locale names.
- `GLIW`/`GLIEX`/`GLIA` lines: every LCTYPE in D183's retained table, in six
  forms:
  - W with 0x409;
  - W with 0x409 and `LOCALE_NOUSEROVERRIDE`;
  - W with the user default;
  - Ex with "en-US";
  - Ex with the user default;
  - A with 0x409.
  Each line gives the return value, the error, the text without its
  terminator, and whether a terminator was written. The oracle's argument
  cases follow (`LOCALE_RETURN_NUMBER` with raw bytes, sizes, NULL or
  negative buffers, bad LCTYPEs), then the LCID and name identity cases,
  including `LOCALE_INVARIANT`, `""`, 0x407 and `de-DE`.
- `DATE`/`TIME` lines:
  - every `GetDateFormatW`/`GetTimeFormatW` call from both oracle programs,
    for both locales;
  - `y`/`yy`/`yyy`/`yyyyy` pictures for years whose last digit and last two
    digits differ visibly (2009, 2010, 2000, ...);
  - `g`/`gg` era pictures for 2024, 1601 and 30827, with
    `GetCalendarInfoW` `CAL_SERASTRING`/`CAL_SABBREVERASTRING` as context
    for D183's "A.D.";
  - 21 time pictures under 9 `TIME_*` flag sets, for the separators next to
    dropped seconds, minutes and markers;
  - each single flag bit 0..31, with and without a picture.
- `CMP` lines: every `CompareStringW` call from both oracle programs, for
  both locales. Then every ordered pair (i < j) of a fixed list of 40
  strings, under 0, `SORT_STRINGSORT`, `NORM_IGNORECASE`,
  `NORM_IGNORESYMBOLS`, `SORT_DIGITSASNUMBERS` and
  `SORT_STRINGSORT | SORT_DIGITSASNUMBERS`. The list is the
  k32_nls_basics21 strings, the `crt::nls` word/string sort strings, and
  digit runs with leading zeros. An `ORDER` line gives the stable
  insertion-sort order for each flag set.

### `probe_math.c`

- Each probed export runs in its own child process (`--part N`: `_dnorm`,
  `_o__dnorm`, `_fdnorm`, `_except1`, `_o__except1`). The parent's `CHILD`
  line records each child's exit code and whether it timed out (60 s), so a
  crash that SEH does not catch shows up there. The parent itself calls no
  probed export.
- `STATE` lines (one per child): whether ucrtbase exports `_errno`,
  `_o__errno`, `_clearfp` and `_statusfp`, whether `_errno` and `_o__errno`
  return the same location, and the MXCSR at the start.
- Before every probed call the child calls ucrtbase's `_clearfp`, sets the
  case's MXCSR with `_mm_setcsr`, and writes the errno sentinels 71 (through
  `_errno`) and 74 (through `_o__errno`; skipped when both return the same
  location, and the line then says `o_errno=same`). After the call it records
  MXCSR (`_mm_getcsr`), then ucrtbase's `_statusfp` (which also covers the
  x87 status), then both errno values, and then sets MXCSR back to 0x1f80.
  `_mm_getcsr`/`_mm_setcsr` from `<xmmintrin.h>` are MSVC intrinsics; no
  inline assembly is used.
- `NORM` lines (`_dnorm`, `_o__dnorm`, `_fdnorm`):
  - Signatures from Microsoft's `corecrt_math.h`, as mirrored at
    <https://raw.githubusercontent.com/huangqinjin/ucrt/master/include/corecrt_math.h>
    (fetched 2026-11-05, SHA-256
    `7e913a3340ee933359a79ecfc5a873c836fb9b859d5525f77d48d89ed2a2fb63`):
    `short __cdecl _dnorm(unsigned short *)` over 4 words and
    `short __cdecl _fdnorm(unsigned short *)` over 2 words, little-endian
    (`_D0_C = 3`: the high word last). `_o__dnorm` is called with the
    `_dnorm` signature; Microsoft's header does not declare the `_o_` name.
  - The value sits between 0xa5a5 guard words (`cells=` lists all six
    words), so a write outside the 4 or 2 words shows up.
  - Values: the specials of `math_dexp_dnorm.c` (zeros, the smallest normal,
    1.0, the largest normal, both infinities, a quiet and a signalling NaN),
    plus more normals, the smallest and largest subnormal of each sign,
    interior subnormals, and NaNs with sign and payload. Each runs under three
    MXCSR starts: 0x1f80, 0x1fbf (all sticky flags set) and 0x9fc0 (DAZ and
    FTZ). Then every single-bit subnormal and every 2^(k+1)-1 subnormal, of
    both signs, under 0x1f80. Subnormals are the values a dnorm-style
    adjustment would move.
  - Each line records the input, the return value, the words after the call,
    the guard words, MXCSR after, `_statusfp`, both errno values and any
    exception.
- `ADDR`/`CODE` lines (in the parent, for `_except1` and `_o__except1`):
  - the export address, ucrtbase's base, the RVA, the module that contains
    the address (`GetModuleHandleExW`) and the offset into it, the ucrtbase
    section that holds the RVA (read from the loaded PE headers), how many of
    the 256 bytes lie inside that section, and the page protection;
  - the first 256 bytes at the export, read directly from the process's own
    memory (checked with `VirtualQuery`, read under SEH, no
    `ReadProcessMemory`), as hex, 32 bytes per `CODE` line.
- `EXC1` lines (`_except1`, `_o__except1`):
  - Signature: D184's, `double __cdecl _except1(unsigned long flags, int op,
    double arg, double result, unsigned long cw, void *unknown)`. It was
    taken from Wine's export description and is **unverified on Windows**.
    Microsoft does not document either name.
  - Inputs: exactly the calls of `math_except1.c` (masked flags, one unmasked
    exception per call, two masked pairs, the sticky-flag rows, and the rows
    continued by a vectored handler), with its `__setusermatherr` handler
    installed, and then the calls of `math_except1_windows.c` (rows, raises,
    the record case) with the handler removed. `arg` is 2.5 and `unknown` is
    NULL throughout, as in those programs. `SETMATHERR` lines record the
    install and the removal.
  - Each line records `flags`, `op`, `arg`, `result` and `cw` as passed, the
    MXCSR before and after, the return value bits, `_statusfp`, both errno
    values, any exception, the vectored handler's hit count, and how many
    times the matherr handler ran.
  - `EXC1_RAISE` (caught by `__except`) and `EXC1_VEH` (seen by the vectored
    handler) lines record the code, flags, parameter count, the first four
    parameters, the exception address with its owning module and offset, and
    the context's MXCSR. When the first parameter points at readable memory,
    an `_PARAM0` line dumps 112 bytes from it (the size of the record that
    D184 assumes). Whether those bytes are a record is not established.
  - The vectored handler continues only STATUS_FLOAT_* codes, as
    `math_except1.c` does. It stops continuing after three hits in one call,
    so an exception that is raised again cannot loop.
  - `EXC1_MATHERR` lines record what the matherr handler received: the type,
    the name pointer and up to 32 characters of the name, arg1, arg2 and
    retval.

## Build and run

The real run is the `task21-windows-probe` GitHub Actions workflow
(`.github/workflows/task21-windows-probe.yml`). It is manual only
(`workflow_dispatch`) and runs on the pinned `windows-2025` runner. It does
the following:

- records the environment: Windows build, culture, system locale, user
  languages, time zone, the `HKCU\Control Panel\International` user
  overrides, and the versions and SHA256 hashes of ntdll, kernelbase,
  kernel32, ucrtbase and the NLS data files;
- builds each probe with the runner's MSVC:

  ```bat
  lib /nologo /machine:x64 /def:seh-handler.def /out:seh-handler.lib
  cl /nologo /c /W4 /O1 /GS- /std:c11 /Fo:<probe>.obj <probe>.c
  link /nologo /nodefaultlib /entry:probe_entry /subsystem:console /map:<probe>.map /out:<probe>.exe <probe>.obj kernel32.lib seh-handler.lib
  dumpbin /nologo /imports /out:<probe>-imports.txt <probe>.exe
  ```

  `seh-handler.def` imports just `__C_specific_handler` from the OS's
  ntdll.dll, satisfying MSVC's x64 `__try`/`__except` support without
  linking a CRT. [Run 42084647629](https://github.com/enri1196/minwine/actions/runs/42084647629)
  compiled all four probes but failed to
  link each with LNK2001 for this helper; `/nodefaultlib` had excluded
  the compiler's default support libraries. Build failures are recorded
  in the artifact's `build-log.txt`.

- runs each probe once in its own step, with a 5-minute timeout (10 minutes
  for `probe_math`, whose five children may each take up to 70 s), capturing
  `<probe>-stdout.txt`, `<probe>-stderr.txt` and `<probe>-exit.txt`;
- hashes everything in the capture directory into `SHA256SUMS`;
- uploads the artifact `task21-windows-probe-windows-2025-<run_id>`;
- fails its last step if any probe was not built, timed out, or exited
  non-zero.

Nothing is committed by that run. The user starts it from the Actions tab:
**task21-windows-probe**, then **Run workflow**.

A non-zero exit, or a missing exit file, means the probe did not reach
`END`. It is not a Windows verdict, and the stdout up to that point is
still evidence. Crashes that the probes isolate in child processes show
only in the `CHILD` lines and do not make the probe's own exit code
non-zero.

The local cross-check (not Windows evidence) builds each probe with
llvm-mingw:

```sh
timeout 60s x86_64-w64-mingw32-clang -std=c11 -O1 -Wall -Wextra -Werror \
  -ffreestanding -fno-builtin -fno-stack-protector -fms-extensions \
  -fasynchronous-unwind-tables -nostdlib -Wl,--entry,probe_entry \
  -Wl,--subsystem,console tests/windows-probes/task21/probe_nls.c \
  -lkernel32 -o target/m8b/task21/probe_nls.exe
x86_64-w64-mingw32-objdump -p target/m8b/task21/probe_nls.exe   # KERNEL32.dll only
```

llvm-mingw's Kernel32 import library also supplies `__C_specific_handler`;
this cross-build therefore does not detect the missing SEH helper in an
MSVC link. The MSVC workflow imports the helper explicitly from ntdll.

## Evidence limits

- **One machine.** Each run is one Windows Server 2025 runner image. Client
  Windows (10/11) builds, other server builds, and later updates to ucrtbase
  or ntdll are not covered. Compare `environment.txt` before you combine
  runs.
- **Locale.** The locale data are those of the runner's installed NLS
  files. User-default results depend on the runner's user locale and on any
  user overrides; both are recorded in `environment.txt` and `ENV`. Results
  for an explicit 0x409 also reflect user overrides when en-US is the user
  locale. The `LOCALE_NOUSEROVERRIDE` rows separate the two.
- **Live time.** The "today" and "now" lines use the live clock and differ
  from run to run.
- **Undocumented signatures.** `RtlFormatMessage(Ex)` are called with
  D183's signature. If Windows uses a different one, the results only show
  what that call did; they do not show what the function is meant to do.
  `_seh_filter_dll` is undocumented too. So are `_except1` and
  `_o__except1`: their signature is D184's, taken from Wine's export
  description, and is unverified on Windows. With a different ABI the
  `EXC1` lines show only what that call did. Neither the return value, nor
  MXCSR, nor the exception parameter can then be read as the function's
  contract.
- **The code dump is not a specification.** The `CODE` bytes show what was
  in the ucrtbase.dll installed on that runner, at that load. They are
  evidence of that binary only. They say nothing about other builds, they
  are not a contract, and nothing in this repository disassembles or
  interprets them. Compare the ucrtbase version and hash in
  `environment.txt` before you compare dumps from two runs.
- **`_dnorm` family.** Only the listed values are probed; the seeded random
  patterns of `math_dexp_dnorm.c` are not. `_o__dnorm` is called with the
  `_dnorm` prototype, which Microsoft's header gives only for `_dnorm`.
  The FP status comes from MXCSR and `_statusfp` after `_clearfp`, so a
  call that clears flags it did not raise is seen only under the 0x1fbf
  start.
- **Synthetic calls.** The filters are called directly with synthetic
  `EXCEPTION_POINTERS`, not during a real exception dispatch. A
  dispatch-time difference was not observed in run42085711142. D188 adds
  actual-instruction observations that always unwind after recording the
  CRT decision (see NEXT_PRIVILEGED below).
- **Scope.**
  - These probes do not cover the D179 and D182 unverified items. That
    includes the `PathCchSkipRoot`, sparse-file, `AddDllDirectory` and
    `rand_s` choices, and the CRT export choices.
  - The original capture does not cover scanf or `RtlLoadString` behavior.
    D188 adds candidate `RtlLoadString` calls, still awaiting Windows.
  - They do not cover locales other than en-US, or `CompareStringW` beyond
    the fixed list.
  - They do not cover D184's other names: `_dexp`, `_ldexp`, `_fdexp`, their
    `_o_` forms and `_fpieee_flt`.
- **No comparison.** The probes compare nothing with minwine. Reading the
  results against D183, D184 and the conformance goldens is a separate step.

## Run 42085711142 follow-up (D187)

The verified Windows Server 2025 26100.33674 capture is retained locally in
`target/m8b/task21/windows-run/`, with a per-line findings table and report in
`target/m8b/task21/windows-findings/`. These paths are ignored evidence.
The starting source hashes agree after Windows CRLF checkout conversion.
The follow-up fixes the signed-char sentinel warning without changing its
byte and supplies the missing fourth slot in `* va_list then %3`.
Neither change has been rerun on native Windows.

Keep `_o__dnorm`: its separately captured results agree with `_dnorm`,
including state preservation, but Microsoft's header does not declare it.
The four Thai/Hangul/kana D185 choices were absent from this run and remain
unverified. All four Ex insert calls faulted even with flags 0; Ex's plain
NULL-length success does not establish its final-argument or insert ABI.

## Next run after D188 (prepared locally; unverified on Windows)

The preceding run remains immutable evidence. Original observations retain
inputs/labels; the additions below use `NEXT_*` groups or explicit D185 labels.
No new file or workflow step is needed and job/child timeouts are unchanged.
The local builds also pass `-Wall -Wextra -Werror`; MSVC `/W4` and native
execution still need the user's next workflow run. Imports remain KERNEL32
plus the existing ntdll `__C_specific_handler`, not a CRT.

- Math: all32 low flag combinations crossed with all64 mask combinations for
  both exports (`NEXT_flag_mask`), op-1..64 mapping, callback retval42 with
  handler return0/1, continued callback changes, parameter-record Result.Value
  mutation and Cause clearing, both zero signs under all rounding modes, and
  the old host cw0xffc0 tuple. Existing record dumps preserve pre-mutation
  bytes; `NEXT_RECORD_WRITE` reports write exceptions and the EXC1 return
  reports whether mutation affected continuation. Only the captured masks
  were corrected locally; other masks, mutations and builds remain unverified.
  The uncaptured normalization inputs0x000c000000000000,
  0x7ff8000000000001,0x00600000,0x80000005 are appended after the old sweeps.
- SEH: `NEXT_PRIVILEGED` repeats direct calls without reinstalling SIGILL,
  then faults on actual user-mode `__readcr0` twice. The observing SEH filter
  calls the CRT filter and records its decision, then ALWAYS unwinds the
  faulting instruction rather than retrying it. Only this new control runs
  in the existing EXE child; the original DLL matrix is unchanged.
- Messages: `NEXT_EX_CONTEXT` compares NULL and writable zero/size-initialized
  contexts for array and va_list inserts, then isolates plain/ignore paths.
  NEXT_EX_FAULT also records the faulting module/RVA, access/target and
  whether the target lies in the writable context/output.
  The final argument is explicitly a candidate machine-word pointer; success
  does not establish the full ABI. Context bytes are dumped after each call.
  Longer/precision inserts extend overflow sweeps. A generated PE DLL fixture
  has RT_STRING blocks1/2 and RT_MESSAGETABLE11/name1/lang0409 with Unicode
  ID42 and ANSI ID43. `NEXT_FIND_MESSAGE` checks IDs42/43/44, languages0409/0/0407,
  missing type and NULL out. `NEXT_LOAD_STRING` calls the old candidate
  eight-argument signature for strings1/3/17/2/40, optional length, language,
  flags and language outputs. Results, exceptions, lengths and readable raw
  bytes are observations, not assertions. Fixture creation/loading failures
  are explicit; the file is deleted after use. No helper DLL binary is stored
  in the repository and no additional link input is needed.
- NLS: D185 Thai prevowel order, Hangul/jamo, hiragana/katakana,
  halfwidth/fullwidth kana and fullwidth B versus b, in both directions and
  relevant ignore/string-sort combinations. `NEXT_TIME_HEX` sweeps hour0/1/
  11/12/13/23, marker runs1..4, quoted separator variants and nine flag sets,
  dumping NUL and guards to distinguish text from truncation. The captured
  odd PM `ttt` and quoted-seconds behavior is pinned only for the observed
  inputs; AM/other hours and analogous pictures remain unverified.
  Additional-locale, reading-layout and binary font-signature rows retain
  their explicit partial scope; new queries dump their raw inputs/results.
  NULL-time/date calls are bracketed by `NEXT_CLOCK` local-time snapshots,
  which permit a bounded live-clock comparison rather than freezing today.

Original `END`, `CHILD`, and workflow exit records are retained. These sources
have **not** been run on Windows from this workspace. Cross-build success is
neither MSVC evidence nor a Windows behavior observation. Cross-build imports
were checked with `x86_64-w64-mingw32-objdump -p` for every executable.
