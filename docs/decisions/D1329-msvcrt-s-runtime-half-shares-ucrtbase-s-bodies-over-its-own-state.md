# D1329. msvcrt's runtime half shares ucrtbase's bodies over its own state

- **Status:** active
- **Recorded:** 2026-12-25
- **Milestone:** M11
- **Amended by:** D1418, D1461, D1463, D1464
- **Superseded by:** —

msvcrt.dll exports 259 of the 268 functions and variables of its mathematics,
time, environment, processes, heap, locale tables, exceptions and runtime data,
in both widths; 30 of them it had, 7 more in the 32-bit DLL only. A body that
both C runtimes need is in `guest-dlls/crt-text`, generic over the trait
`crt_text::runtime::Runtime`, which extends D1322's `Crt` by the runtime's
errno, zone, tables, handlers and buffers; what needs no guest memory is in
`crates/crt`. msvcrt keeps its own state of all of it, apart from ucrtbase's. A
function without such state is a forward, to ucrtbase or, for `setjmp` and its
kin, ntdll (35 names). The forwards of D1189 and D1196 that do have such state,
as the float mathematics and `_aligned_malloc`, are msvcrt's own now.

It was decided by the agent that built the second half of package P19, from
Microsoft Learn, the C and C++ standards and the headers of mingw-w64, and is
flagged for review in the pull request. A native run then corrected it (below).

## Rules, and what they amend

- **Mathematics.** The results are `crates/crt`'s, bit for bit ucrtbase's (D123)
  but for NaNs and the 32-bit `pow` and `fmod` named below.
  Errors go to msvcrt's own `errno` and `__setusermatherr`. `_HUGE` is data.
- **Time** (D177, D178). msvcrt has its own zone: `_timezone`, `_daylight`,
  `_dstbias` and `_tzname` are data a program may write. A name without a width
  has a 32-bit `time_t` in the 32-bit DLL and a 64-bit one in the 64-bit DLL.
  `asctime` and `ctime` write the day with a leading zero (Learn, "asctime", for
  Visual Studio 2012). `_setsystime` fails with `ERROR_PRIVILEGE_NOT_HELD`: the
  PC's clock is never the program's.
- **Environment and arguments** (D178, D119). `_environ` and `_wenviron` are
  msvcrt's own tables. `__getmainargs` and `__wgetmainargs` expand wildcards when
  asked to, which D178 left out.
- **Child processes.** All spawn and exec forms, `_cwait`, `system` and
  `_wsystem`. A child gets msvcrt's open descriptors in `lpReserved2`
  (`crt::fdinherit`), but for those opened `_O_NOINHERIT`. In ucrtbase the `_o_` spawn twins
  now read narrow names in the OS state's code page (D890).
- **Heap** (D1271). `_heapwalk`, `_msize` and `_expand` follow ucrtbase's
  rules. `_callnewh`, and `malloc` under mode 1, call the handler that the C++
  names `_set_new_handler` and `_set_new_mode` set; they are exported for that.
- **Arrays.** Sorting and searching refuse an array whose end lies past the
  address space (`crt::allocation::addressable`), in both runtimes.
- **Signals** (D188, D1271). `crt::signals` maps an exception to its signal. A
  `SIGFPE` handler gets Learn's `_FPE_*` code, in ucrtbase too, where it got the
  NT status.
- **The multibyte page** (D1322). `_setmbcp` sets msvcrt's own page and its two
  tables. It takes the pages whose lead bytes ucrtbase has, and 28591.
  `_getmbcp` is 0 for a single-byte page (Learn).
- **Tables.** `_ctype` and `_wctype` are "C"'s. `_pctype`, `_pwctype`,
  `__lc_handle`, `__lc_codepage` and `__lc_collate_cp` follow `setlocale`.
- **C++ exceptions** (D1150, D165). msvcrt instantiates `vcruntime-eh` with its
  own per-thread data. The 32-bit DLL's handlers no longer go to ucrtbase.
  `set_terminate`, `terminate`, `set_unexpected`, `unexpected` and
  `_set_se_translator` are exported by their C++ names, since nothing else can
  set what `_get_terminate` and `_get_unexpected` return.
- **Two IP-to-state entries may share an address**, and the last counts, for all
  x64 FH3 frames. clang writes such pairs with `-fasync-exceptions`; D165's
  "ascending" was read as strictly so, which ended the program.

## What native run 51923981536 shows

The run (Windows Server 2025,
[`m11-evidence/base-api-waves/r1`](../m11-evidence/base-api-waves/r1),
`m11_waves_crt_probe` in both widths) settled what was known only from Wine, and
corrected ucrtbase where the two share a body. `Runtime::LEGACY` marks what holds
for msvcrt alone. `m11_b_p19_native` checks these answers for both runtimes.

- **`_ecvt`, `_fcvt`, `_gcvt`** are one algorithm in both runtimes. It amends D894.
  msvcrt has 17 significant digits and then zeros, ucrtbase the exact ones. The
  point is the value's, and one more if rounding carries. No digits are `""`,
  never NULL. An infinity or a NaN is `1#INF`, `1#QNAN` or `1#IND`, rounded as
  digits. `_gcvt` keeps the point after dropping zeros (`10.`), needs the exponent
  below 0.1 or beyond its digits, gives `e+000` for 0 digits and NULL for -1. For
  less, Windows writes in front of the buffer; here only the part inside it is
  written. ucrtbase's `_gcvt` writes `inf` and `nan`. That -1 sets `ERANGE` is
  inferred.
- **`errno` of the mathematics.** It amends D123. In msvcrt every function of one
  argument sets `EDOM` for a NaN. ucrtbase's `exp` never sets it for a NaN or an
  infinity, and its logarithms and `sqrt` do not for a NaN. A result too small sets
  nothing, but for ucrtbase's 64-bit `pow`. The 32-bit msvcrt's `pow(1, NaN)` and
  `pow(NaN, 0)` are NaN, and its `fmod` by an infinity is an error
  (`crt::math::report`). That the `float` forms do as the `double` ones is inferred.
- **`_tzset`** does nothing when `TZ` is what it was the last time, so what a
  program stored in `_daylight` and `_dstbias` stays and counts. Another `TZ`
  leaves `_dstbias` alone. The standard name is the first three characters,
  whatever they are. msvcrt stores the first character of the daylight name in
  `_daylight`, ucrtbase 1. This is both runtimes. A `TZ` of 128 bytes or more is
  read each time, a limit of ours.
- **`asctime`** refuses a day its month has not and writes the year 10000 as
  `:000`, in both. ucrtbase takes second 60, msvcrt does not.
- **`_Gettnames`.** msvcrt's block is 967 bytes on x64 and 619 on x86: 43 narrow
  pointers, three 32-bit numbers (0x409, 1, 1; their names are inferred), 43 wide
  pointers, then the narrow texts, each short name before its long one. The wide
  pointers go to the runtime's own tables. ucrtbase's block (D897) differs.
- **`_Strftime` and `_Wcsftime`** use the names and the three pictures of the block
  they are given, in ucrtbase too.
- **Heap.** More than `_HEAP_MAXREQ` is refused before the heap is asked: `ENOMEM`,
  and the last error stays. The new handler is called as for any failure (D211);
  the run set none. `_aligned_malloc(0, 16)` gives a block (it amends D181). Both runtimes.
  An alignment of 0 is taken as 1 by msvcrt only.
- **`_setmbcp`** refuses 65001, as any page it does not know: `EINVAL`, and the
  page stays. In `_mbcasemap` a letter of page 437 or 28591 whose other case the
  page lacks has a byte near it (`ÿ` has `Y`), else `?`. The run printed a checksum
  of each map; the 437 bytes are the only likely ones that give it. ucrtbase
  shares the table.
- **`swprintf_s` and `_snprintf_s`** leave the cut text, its terminator and then a
  NUL in the first character when the text does not fit; without a format
  they leave the buffer alone (it amends D1328's shared bodies, so ucrtbase does
  the same, inferred). msvcrt's `_snprintf_s` sets `ERANGE` for `_TRUNCATE` too.
- **Signals.** The handlers of a raised `SIGSEGV` or `SIGILL` stay installed; the
  others are reset first. `_pxcptinfoptrs` is NULL in all of them. Both runtimes.
- **`lpReserved2`** (it amends D674). The count is not held against the size. What
  is missing counts as zero, which is what lay behind the block in the run, and a
  handle whose file type is unknown is not taken, unless its flags have `FPIPE`.
  For a negative count Windows ends the child with `c0000409`; here the table is
  ignored.
- **`__getmainargs` and `__wgetmainargs`** may be called again, with wildcards or
  without.

Still known only from Wine: `strftime` and `wcsftime` need no `tm` for a format
without a conversion; a picture's run longer than any form has its excess letters
first; `_pxcptinfoptrs` inside another handler; `__initenv` is set at process
attach, `__winitenv` by the first `__wgetmainargs`.

`qsort` leaves equal elements in another order than the old DLL. Learn promises
none, and the C standard says it is unspecified (C99 7.20.5.2), so it stays.

## Partial

- The forwards take the status of their target, and seven rest on functions that
  are partial in ucrtbase: `_abs64`, `abs`, `labs`, `div`, `ldiv` and `_fpclassf`
  (D130's acceptance is open; so is that of `_fpclass`, forwarded before), and
  `_resetstkoflw` (D865, limit `stack-guard-page`).

- `_heapset` checks the heap and does not fill free entries: they belong to the
  process heap, which every DLL shares.
- `__RTDynamicCast` and `__RTtypeid` end the process where C++ throws `bad_cast`
  or `bad_typeid` (D772).
- `_set_controlfp` is `_control87` without its result; no page describes it.
- `signal` does not connect `SIGINT` and `SIGBREAK` to the console, and
  `_beginthreadex` holds no reference to the caller's module (both as D178).

## Inferred, for a native run to settle

- what is "known only from Wine" or inferred above; signals from real faults;
- the text of `_Getdays`, `_Getmonths` and the wide ones, `_W_Gettnames`' block,
  and that `_Wcsftime` reads the narrow names;
- `_getsystime` and `_setsystime` as a whole, by their names;
- `__lc_handle[LC_ALL]` is 0;
- letters have the bit 0x100 in `_pctype`, as in ucrtbase's table (Wine's
  `_pctype` has not);
- `__CppXcptFilter` handles C++ exceptions and passes on every other;
- `_putenv_s` of an empty name or one with `=` is `EINVAL`;
- `_wsetlocale` of a name beyond ASCII is NULL;
- `ERANGE` from `_ecvt_s`, `_fcvt_s` and `_gcvt_s` for a buffer too short, and
  that these forms have the digits of the plain ones;
- a time past 2038 is -1 from the 32-bit clock functions;
- that the system's msvcrt.dll has the rules Learn gives for the compiler's
  runtime of its time, as in D1323.

## Tests

Six self-checking programs (`m11_b_p19_math`, `_time`, `_environ`, `_process`,
`_heap`, `_threads`) and two more for the tables and C++ (`_locale`, `_cxx`), each
in both widths. They have no golden: Wine lacks some of the functions and answers
others against Learn. Each scenario was written from Learn or a standard. The
`_beginthread` family, `spawn`, `exec` and `system` start only the test itself.

## Left out

No page or header gives a signature or a rule for these nine, so a program that
imports one gets the logging thunk: `__crtCompareStringA`, `__crtCompareStringW`,
`__crtGetLocaleInfoW`, `__crtGetStringTypeW`, `__crtLCMapStringA` (Learn's
"Internal CRT globals and functions" only names them), `__STRINGTOLD`,
`_aexit_rtn`, `_freea_s` and `_freefls`.

No Wine or ReactOS file was opened: Wine was only run.
