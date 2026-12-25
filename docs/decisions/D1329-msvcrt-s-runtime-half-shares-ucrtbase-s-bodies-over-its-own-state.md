# D1329. msvcrt's runtime half shares ucrtbase's bodies over its own state

- **Status:** active
- **Recorded:** 2026-12-25
- **Milestone:** M11
- **Amended by:** —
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
Microsoft Learn, the C and C++ standards and the headers of mingw-w64, without a
native run, and is flagged for review in the pull request.

## Rules, and what they amend

- **Mathematics.** The results are `crates/crt`'s, bit for bit ucrtbase's (D123).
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
  `_wsystem`. A child inherits msvcrt's descriptors 0 to 2 only, until the stream
  half of P19 gives msvcrt a descriptor table. In ucrtbase the `_o_` spawn twins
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
  tables. It takes the pages whose lead bytes ucrtbase has. `_getmbcp` is 0 for a
  single-byte page (Learn).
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

## Partial

- `_heapset` checks the heap and does not fill free entries: they belong to the
  process heap, which every DLL shares.
- `__RTDynamicCast` and `__RTtypeid` end the process where C++ throws `bad_cast`
  or `bad_typeid` (D772).
- `_set_controlfp` is `_control87` without its result; no page describes it.
- `signal` does not connect `SIGINT` and `SIGBREAK` to the console, and
  `_beginthreadex` holds no reference to the caller's module (both as D178).

## Inferred, for a native run to settle

- the text and the opaque blocks of `_Getdays`, `_Getmonths`, `_Gettnames` and
  the wide ones, and what `_Strftime` and `_Wcsftime` read of them;
- `_getsystime` and `_setsystime` as a whole, by their names;
- `__lc_handle[LC_ALL]` is 0; `_getmbcp` is 65001 for UTF-8; `_setmbcp` sets
  `EINVAL` for a page it refuses;
- letters have the bit 0x100 in `_pctype`, as in ucrtbase's table (Wine's
  `_pctype` has not);
- `__CppXcptFilter` handles C++ exceptions and passes on every other;
- `_putenv_s` of an empty name or one with `=` is `EINVAL`;
- `_wsetlocale` of a name beyond ASCII is NULL;
- `_ecvt`, `_fcvt` and `_gcvt` of an infinity or a NaN, and `ERANGE` from their
  `_s` forms for a buffer too short;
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

No Wine or ReactOS file was opened: Wine was the test oracle only.
