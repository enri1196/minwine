# D887. M11: the OS-mode twins of existing ucrtbase functions in five classes

- **Status:** active
- **Recorded:** 2026-12-15
- **Milestone:** M11
- **Amended by:** D888, D897
- **Superseded by:** —

**Decision.** This entry sorts the 343 `_o_` twins that ucrtbase lacks,
where ucrtbase already exports the plain function, into five classes. A
twin's class is the strictest kind of CRT state its plain function
touches. K1 twins become `exports.def` aliases. K2 twins become adapters
over a shared core that takes `errno::State` (D154). Both are built now,
one family at a time. K2L, K2S and K3 twins wait for a native run of
`tests/guest-progs/m11_os_twins_probe.c` and for the user's decision on
each question below. Every twin is one row of `docs/m11-os-twins.tsv`,
with its class, the state it touches, its family and its open question.
This entry repeats only the counts and the families.

**Source.** Microsoft Learn's
[Global state in the CRT](https://learn.microsoft.com/en-us/cpp/c-runtime-library/global-state)
says that a twin differs from its plain function only in which copy of the
global CRT state it reads and writes: the OS copy or the application's
copy. It lists the state that has two copies:
- locale data;
- signal handlers;
- termination routines (`set_terminate`);
- `errno` and `_doserrno`;
- the `rand`/`srand` state;
- buffers the caller does not free: `strtok`, `wcstok`, `_mbstok`,
  `tmpnam`, `asctime`, `gmtime`, `_fcvt`, `_ecvt`, `strerror`;
- the `_putch` buffer;
- the invalid-parameter handlers;
- `_set_new_handler` and `_set_new_mode`;
- `_fmode`;
- time zone information.

The page names no other state. Whether the environment, `argv`, the
on-exit tables, the stream table, the descriptor table, `_umask`,
`_commode`, the app type, the mbcs code page, `_set_printf_count_output`
and the internal `mbstate_t` objects have an OS copy is therefore open.

## The classes

| class | rule | twins |
|---|---|---|
| K1 | the plain function touches no CRT state: it is pure, or it uses Win32 or the TEB only. The twin is an `exports.def` alias. | 27 |
| K2 | the plain function touches only `errno`, `_doserrno` and the invalid-parameter handler, plus the descriptor table, which the native evidence shows is shared, and ucrtbase's own allocations (D886's precedent). The twin is an adapter: the core takes `errno::State` and the plain name passes `App`, the twin `Os` (D154). | 137 |
| K2L | it also reads or writes the locale (page-listed). | 49 |
| K2S | it also touches other state the page lists: the new handler and new mode, `rand`, the `strtok`/`wcstok`, `asctime`/`gmtime` and `strerror` buffers, the terminate handler, the signal handlers, `_fmode` or the time zone. | 42 |
| K3 | it touches state the page does not mention (the list above). | 88 |

The 343 names were built as follows: the ucrtbase `_o_` exports of
`api/reference/exports-x64.tsv` that `guest-dlls/ucrtbase/exports.def`
lacks, keeping only those whose plain name `exports.def` exports. Each
plain function's state was read from our sources (`guest-dlls/ucrtbase/src`).

## Families

| class | family | n | twins |
|---|---|---|---|
| K1 | pure-string | 5 | memset, wcscpy, `_tolower`, `_toupper`, `_ismbcspace` |
| K1 | heap-free, heap-misc | 5 | free, `_free_base`, `_aligned_free`, `_heapmin`, `_resetstkoflw` |
| K1 | thread-exit, seh-filter | 2 | `_endthreadex`, `_seh_filter_dll` |
| K1 | wide-ctype | 14 | the 12 `isw*`, towlower, towupper |
| K1 | command-line | 1 | `_get_wide_winmain_command_line` |
| K2 | convert | 35 | strto*, wcsto*, ato*, `_wto*`, `_itoa` and its relatives, with their `_s` forms |
| K2 | secure-string, string-dup, string-compare | 23 | the `_s` copies, strtok_s, wcstok_s, strerror_s, `_strdup`, `_wcsdup`, `_stricmp`, `_strnicmp`, `_wcsicmp`, `_wcsnicmp`, `_wcsicoll`, wcscoll, `_wcsupr`, `_wcslwr_s`, `_wcsupr_s` |
| K2 | sort-search, path-split, time-pure, heap-query | 17 | qsort, qsort_s, bsearch, rand_s, the `_splitpath` family, `_wmakepath_s`, `_gmtime64_s`, asctime_s, `_wasctime_s`, `_mkgmtime64`, `_difftime64`, `_msize`, `_expand`, `_aligned_msize` |
| K2 | invalid-parameter, thread-start | 4 | `_invalid_parameter_noinfo`, `_invalid_parameter_noinfo_noreturn`, `_beginthread`, `_beginthreadex` |
| K2 | lowio, wide-files | 30 | the descriptor calls (`_read`, `_write`, `_lseek*`, `_close`, `_dup*`, `_setmode`, …) and the wide-name file calls |
| K2 | stream-op | 28 | calls on the FILE passed in (fread, fwrite, fputs, fgetc, fseek, setvbuf, …), fclose excepted |
| K2L | ctype, case-map, locale-api | 24 | narrow ctype, tolower, toupper, `__pctype_func`, `_strlwr`, `_strupr`, setlocale, localeconv, `_configthreadlocale`, `___lc_*`, `___mb_cur_max_func` |
| K2L | multibyte, wide-stream, scanf, narrow-files | 25 | mbtowc, wctomb, mbstowcs(_s), wcstombs(_s), wcrtomb, wcsrtombs, fputws, fgetws, the four `__stdio_common_v*scanf`, the narrow-name file calls |
| K2S | heap-alloc, new-handler | 16 | malloc, calloc, realloc and their `_base` and `_aligned_*` forms, `_recalloc`, `_callnewh`, `_set_new_handler`, `_set_new_mode` |
| K2S | rand, token-buffer, time-buffer, strerror | 8 | rand, srand, strtok, wcstok, asctime, `_wasctime`, `_gmtime64`, strerror |
| K2S | terminate, seh-filter, fmode, timezone | 18 | set_terminate, `_get_terminate`, `_seh_filter_exe`, `__p__fmode`, `_get_fmode`, `_set_fmode`, `_open_osfhandle`, freopen, freopen_s, `_wfreopen`, the time zone variables and getters |
| K3 | environment | 16 | getenv and its forms, `_putenv` and its forms, `__p__environ`, `__p__wenviron`, the initial-environment calls |
| K3 | timezone-env | 5 | `_tzset`, `_localtime64`, `_localtime64_s`, `_mktime64`, strftime |
| K3 | argv, process-settings, thread-end | 12 | `_configure_*_argv`, `__p___argc`, `__p___argv`, `__p___wargv`, `__p__acmdln`, `_get_narrow_winmain_command_line`, `__p__commode`, `_set_app_type`, `_get_heap_handle`, `_umask`, `_endthread` |
| K3 | exit | 8 | exit, `_exit`, `_cexit`, `_crt_atexit`, abort, terminate, raise, `_set_abort_behavior` |
| K3 | stream-table, lowio-open | 15 | `__acrt_iob_func`, puts, putchar, getchar, fflush, fclose, `_flushall`, `_fcloseall`, fopen, fopen_s, `_fsopen`, `_wfopen`, `_fdopen`, `_sopen_s`, `_wsopen_s` |
| K3 | printf | 14 | every `__stdio_common_v*printf*` in the list (`_set_printf_count_output`) |
| K3 | mbcs, mbstate | 18 | `_ismbblead`, the 15 `_mbs*`, mbrlen, mbrtowc |

No name is held back under D161. All 343 twins have their plain
function's prototype, which the page establishes for every twin.

## What is established and what is inferred

Established on native Windows: run r3 of `m9_crtproc_probe`,
`docs/m9-evidence/task42-crtproc-r3-windows/`, applied in D675 item 8 and
D676 item 3.
- A failing twin sets only the OS `errno`.
- The descriptor table is shared. `_o__pipe` failed with `EMFILE` on the
  table the application's `_dup` had filled.
- The OS state has its own environment tables.
  - `_o_getenv` misses variables set by `_putenv` and by
    `SetEnvironmentVariableW`: it reads a narrow table taken at startup.
  - `_o__wgetenv` sees both: it reads a wide table built from the process
    environment on first use.
  - `_o_system` reads the OS `ComSpec`.

Established by Learn: the list of separated state above.

Inferred:
- Every class assignment comes from our sources, not from Microsoft's.
  Microsoft's functions may touch more state than ours do. Each case
  where that seems likely is flagged in the TSV and remains open:
  - the convert family: the `LC_NUMERIC` decimal point and `LC_CTYPE`
    spaces;
  - `_stricmp` and the other comparisons: `LC_CTYPE` and `LC_COLLATE`;
  - towlower, towupper and `isw*`, which UCRT ties to `LC_CTYPE`;
  - `_get_wide_winmain_command_line`, which UCRT builds from `_wcmdln`.

  These K1 and K2 assignments stay right while ours read no locale,
  because then the twin and its plain function agree.
- The initial values of the OS copies are not observed.
  - D154 has the OS invalid-parameter handler start as a default that
    returns (`os_default`).
  - D674 item 4 says the OS state's default handler ends the process.

  The two disagree, and the probe's `child-osdefault` line settles which
  one holds.
- `strerror` is in K2S because the page lists its buffer. Ours returns an
  entry of a constant table, so an alias would be correct unless Windows
  gives the twin its own buffer.

## Existing aliases that do not follow D154

These `_o_` names in `exports.def` are aliases (`=`), but their plain
function touches `errno` or the invalid-parameter handler. They are only
listed here; changing them is a later slice:
- `_o_strcoll`: invalid parameter, `errno`;
- `_o_mbsrtowcs`: `EILSEQ`, invalid parameter, locale, internal state;
- `_o_wcsftime`: `errno`, invalid parameter, locale, time zone;
- `_o__wfopen_s` and `_o__wfsopen`: `errno`, invalid parameter, `_fmode`,
  stream table;
- `_o_fputwc`, `_o_putwc`, `_o_getwc`, `_o_fgetwc`, `_o_ungetwc`:
  `EILSEQ`, invalid parameter, locale.

The conio and module aliases rest on D656 and D678 and are not affected.
D886 keeps the application's new mode and new handler for the growth in
`_o__register_onexit_function`. The page lists both as separated state, so
that choice is open until the `newh` lines are in.

## Open questions (the probe asks each one)

Initial values of the OS copy, and whether it follows the application's:
- locale: `_o_setlocale(LC_ALL, NULL)`, its code page, isalpha and
  toupper of 0xE4, the decimal point, and `strtod("1,5")`, after the
  application's `setlocale("de-DE")` and the other way round;
- towlower(0xC4) and iswalpha(0xE4) in the "C" locale;
- `_configthreadlocale`;
- `rand`: the first value, and whether `srand` reaches the other copy;
- the new mode and new handler, and which handler `_o_malloc` calls under
  the application's mode 1 and under the OS mode 1 (this also settles
  D886's choice);
- `_get_terminate` against `set_terminate`;
- `_fmode` against `_set_fmode`, and whether the two `__p__fmode` are
  the same pointer;
- the time zone variables before and after the application's `_tzset`,
  and which environment `_o__tzset` reads TZ from;
- `_set_abort_behavior`, `_umask`, the mbcs code page and
  `_ismbblead(0x81)` after `_setmbcp(932)`;
- whether the invalid-parameter handler starts NULL or set.

K3 questions, about state that may be one copy or two:
- the argv, wargv, argc, acmdln, commode, environ and wenviron pointers,
  and whether `_o__configure_narrow_argv` replaces the application's argv;
- the winmain command lines, the heap handle, and whether
  `_o__set_app_type` changes `_query_app_type`;
- whether `_o__putenv` reaches getenv, `_o_getenv` and the process
  environment, and whether the initial environment tables differ;
- the stream table:
  - is stdout the same FILE?
  - does `_o_fflush(NULL)` or `_o__flushall` flush an application stream?
  - does `_flushall` count an `_o__wfopen` stream?
  - does plain fclose accept an `_o__wfopen` stream?
  - what does `_o__fcloseall` count and close?
  - where does `_o_puts` write?
- `%n` under the application's `_set_printf_count_output(1)`, and which
  handler a refused `%n` reaches;
- the token buffers (`_o_strtok(NULL)` after a plain scan), the
  `gmtime`/`asctime`/`_wasctime`/`strerror` buffers, and the internal
  `mbstate_t` of mbrtowc and mbrlen split across plain and twin;
- termination, each in a child process, after a `control` child that
  ends through ExitProcess:
  - `_o_exit`, `_o__cexit` and `_o__exit`: do the application's atexit
    routines run, and are its streams flushed?
  - `_o_abort`: does the application's SIGABRT handler run?
  - `_o_raise(SIGTERM)` with an application handler installed;
  - `_o_terminate` with an application terminate handler installed;
  - `_o__crt_atexit` followed by plain exit;
  - `_o__invalid_parameter_noinfo_noreturn` with only the application
    handler, and with both handlers;
  - `_o__invalid_parameter_noinfo` with no handler;
- does `_o__endthread` close a `_beginthread` thread's handle?

## Plan and consequences

- **K1 and K2 now.** Each family is one slice:
  - K1 names go into `exports.def` as aliases;
  - each K2 core gains a `State` parameter, as in D154 and D886, with
    the plain export on `App` and the twin on `Os`.

  Each slice updates `api/status.txt` and runs `api-status --write`.
- **K2L, K2S and K3 wait.** They need a native run of the probe, which
  needs the user's yes. Then the user decides, question by question,
  whether each piece of state gets an OS copy and what that copy starts
  with. Each answer becomes its own decision. Until then those twins
  stay missing: an import of one is a logging thunk and `GetProcAddress`
  returns NULL, as invariant 5 requires.
- **Ruled out:**
  - aliasing a K2L, K2S or K3 twin before its question is answered;
  - switching global state to run a twin, which D154 forbids;
  - holding back any of the 343 under D161.

Evidence for this entry: the classification is `docs/m11-os-twins.tsv`.
The probe is `tests/guest-progs/m11_os_twins_probe.c`, built but not yet
run natively. It has no conformance case.
