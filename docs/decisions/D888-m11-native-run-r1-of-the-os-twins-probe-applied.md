# D888. M11: native run r1 of the OS-twins probe applied (amends D674, D886, D887)

- **Status:** active
- **Recorded:** 2026-12-15
- **Milestone:** M11
- **Amended by:** D889, D890, D891
- **Superseded by:** —

**Decision.** Run r1 of `tests/guest-progs/m11_os_twins_probe.c` settles
which OS-mode state is a copy of its own and which is shared. The OS CRT
state has its own locale (starting at "C"), mbcs code page, `rand` state,
`strtok` context, static result buffers, `mbstate_t` objects, new handler
and new mode, terminate handler, signal handlers, `_fmode`, time zone and
CRT environment tables. The command line and `argv`, `_commode`, the heap
handle, the app type, `_umask`, the stream table, the on-exit tables that
`exit` runs and the `_set_printf_count_output` setting are one copy that
both states use. D887's classes change accordingly (below), and the twins
are built in that order. The OS invalid-parameter default handler returns:
D154 holds and D674 item 4 does not.

**The run.** GitHub run 49624938243, `m9-inherit-windows.yml` with
`programs=m11_os_twins_probe`, windows-2025 (Windows Server 2025
Datacenter, 10.0.26100.34034), built from da470b9a. Exit 0, 197 lines. Its
output is filed unedited in
`docs/m11-evidence/os-twins/run-49624938243/m11_os_twins_probe/`. The user
authorized probe runs for this task on 2026-12-15.

## What r1 shows

Each item names the probe lines it rests on. "Inferred" marks what the
lines do not show directly.

**Separate copies (the OS state's own).**
- **Locale** (`locale-*`). Both start "C". The application's
  `setlocale("de-DE")` leaves `_o_setlocale(LC_ALL, NULL)` at "C", and
  `_o_setlocale("fr-FR")` leaves the application at "C". Under the
  application's de-DE and the OS's "C": `isalpha(0xE4)` 1/0,
  `toupper(0xE4)` 196/228, the decimal point `,`/`.`, `strtod("1,5")`
  1.5/1, `_stricmp("\xE4", "\xC4")` 0/1, and `towlower(0xC4)` 228/196.
  `___lc_codepage_func` is 0 in "C", 1252 in de-DE; `___mb_cur_max_func`
  is 1 in both.
- **The wide case mapping reads the locale.** In "C", `towlower(0xC4)` is
  196 (unmapped) from both the plain function and the twin, and
  `iswalpha(0xE4)` is 1. Our plain `towlower` maps 0xC4 to 228 in "C":
  a defect of the plain function, not of the twin.
- **mbcs code page** (`settings-*mbcp*`, `settings-*ismbblead*`). Both
  start 0. `_setmbcp(932)` makes the application's `_ismbblead(0x81)` 1
  and leaves the OS's 0 and its code page 0; `_o__setmbcp(932)` leaves the
  application's code page alone.
- **`rand`** (`rand-*`). Both start with seed 1 (first value 41). `srand`
  and `_o_srand` do not reach the other copy.
- **`strtok`** (`token-*`). After a plain `strtok` scan, `_o_strtok(NULL)`
  faults (0xC0000005): the OS context has no saved position. The twin's
  own continuation is inferred from the fault, not observed.
- **Static buffers** (`buffers-*`). `_o__gmtime64`, `_o_asctime`,
  `_o__wasctime` and `_o_strerror` return buffers other than the plain
  functions'; the plain `_gmtime64` result is not overwritten by the
  twin's. The text is the same.
- **`mbstate_t`** (`locale-mbrtowc-split`, `locale-mbrlen-split`). A
  sequence the plain `mbrtowc`/`mbrlen` left incomplete (-2) is not
  continued by the twin, which decodes the next byte on its own (1, 0xE4)
  in its "C" locale.
- **New handler and new mode** (`newh-*`). The OS copy starts at mode 0
  and no handler. The application's `_set_new_mode(1)` and handler do not
  reach `_o_malloc`, which calls only the OS handler under the OS mode 1;
  `_o__callnewh` does not call the application's handler, and `_callnewh`
  does not call the OS one.
- **Terminate handler** (`terminate-*`). Both `_get_terminate` start
  non-NULL; `set_terminate` and `_o_set_terminate` do not reach the other.
  Our plain `_get_terminate` starts NULL (D790's reading of Learn): a
  defect of the plain function, recorded here and left for its own fix.
- **Signal handlers** (`child-abort`, `child-raise`). With an application
  SIGABRT/SIGTERM handler installed, `_o_abort` and `_o_raise(SIGTERM)`
  run no handler and end the process with code 3.
- **Terminate** (`child-terminate`). `_o_terminate` does not run the
  application's terminate handler; code 3.
- **`_fmode`** (`fmode-*`). Both start `_O_TEXT` (0x4000), at different
  addresses, and `_set_fmode` and `_o__set_fmode` do not reach the other.
- **Time zone** (`tz-*`). Both start from the system zone with the same
  values. The application's `_tzset` does not change the OS copy. The OS
  `_tzset` reads `TZ` from the OS environment table: it ignores a `TZ` the
  application's `_putenv` set and takes one `_o__putenv` set, which the
  application's `_tzset` does not see.
- **CRT environment tables** (`env-*`, `process-p-environ`,
  `process-p-wenviron`). The `environ` pointers differ. `_putenv` updates
  the application table and the process environment; `_o__putenv` updates
  the OS table and the process environment; neither reaches the other
  table, and `SetEnvironmentVariable` reaches neither table. The initial
  environment (`_get_initial_narrow_environment`) is one table. This
  agrees with D676's r3 lines.

**Shared (one copy).**
- **`argv`, `__argc`, `__wargv`, `_acmdln`, the WinMain command lines**
  (`process-*`): the same pointers. `_o__configure_narrow_argv` and
  `_o__configure_wide_argv` replace the table the application's
  `__p___argv` and `__p___wargv` return.
- **`_commode`, the heap handle** (the process heap), **the app type**
  (`_o__set_app_type` changes `_query_app_type`) and **`_umask`**
  (`_o__umask` changes the application's).
- **The stream table** (`streams-*`). `stdout` and `stdin` are the same
  FILE. `_o_fflush(NULL)` and `_o__flushall` flush application streams;
  `_flushall` counts a stream `_o__wfopen` opened, and the plain `fclose`
  closes it. `_o_puts` writes to the same `stdout`.
- **The on-exit tables** (`child-exit`, `child-cexit`, `child-crtatexit`).
  `_o_exit(5)` and `_o__cexit` run the application's `atexit` functions
  and flush its streams; `_o__exit` runs neither; a function registered
  with `_o__crt_atexit` runs at the plain `exit`.
- **`_set_printf_count_output`** (`printf-*`). With the application's
  setting on, the twin `__stdio_common_vsprintf` accepts `%n`. With it
  off, a refused `%n` reaches the calling state's invalid-parameter
  handler (application for the plain function, OS for the twin).

**Invalid parameter** (`settings-*-invalid-handler`, `child-osdefault`,
`child-noreturn*`). The application handler starts NULL, the OS one set.
`_o__invalid_parameter_noinfo` with no handler installed returns: the OS
default handler returns, as D154 established from Microsoft's source, and
D674 item 4's "the OS state's default handler ends the process" is
wrong. `_o__invalid_parameter_noinfo_noreturn` calls the OS handler only
and then fails fast (0xC0000409).

**Unsettled.** Whether `_set_abort_behavior` has an OS copy (both read
0x2; the probe set neither). Why `_o__endthread` ends a `_beginthread`
thread without closing its handle, where the plain `_endthread` closes it
(`endthread-*`): observed, cause not known. `_o__fcloseall`'s count in a
child with one extra stream is 1; whether it also closes application
streams is not separated from the shared table.

## Consequences for D887's classes

- **K1 and K2 that read the locale move to K2L.** Observed: `towlower`,
  `_stricmp`, `strtod`. Inferred from those (same locale data):
  `towupper`, the twelve `isw*`, `_strnicmp`, `_wcsicmp`, `_wcsnicmp`,
  `_wcsicoll`, `wcscoll`, `_wcsupr`, `_wcslwr_s`, `_wcsupr_s`, `strtof`,
  `atof`, `wcstod`, `_wtof`. The K1/K2 batch leaves them out.
- **K3 names whose state r1 shows shared** become adapters like K2 (the
  shared state, plus the OS `errno` and handler): the argv and command-line
  family, `__p__commode`, `_set_app_type`, `_get_heap_handle`, `_umask`,
  the stream-table family, `exit`, `_exit`, `_cexit`, `_crt_atexit`, and
  the `__stdio_common_v*printf*` family (whose locale reads still make
  them K2L).
- **K3 names whose state r1 shows separate** join K2S: the environment
  family, `_tzset`, `_localtime64(_s)`, `_mktime64`, `strftime` (OS time
  zone from the OS environment), `_ismbblead` and the `_mbs*` (OS mbcs
  code page), `mbrlen`, `mbrtowc` (OS `mbstate_t`), `abort`, `raise`,
  `terminate` (OS signal and terminate handlers).
- **Still open:** `_set_abort_behavior`, `_endthread`, `_fcloseall`.
- **D886 changes.** `_o__register_onexit_function` grows its table with
  the application's new mode and handler. r1 shows the OS state has its
  own, so the twin's growth must use the OS new mode and handler once the
  OS copy exists (with the K2S heap family); until then its `partial`
  stays.
- **The OS copies start as r1 shows:** locale "C", mbcs code page 0, seed
  1, new mode 0 and no new handler, a non-NULL terminate handler, `_fmode`
  `_O_TEXT`, the time zone from the system, the environment table taken
  from the initial environment.

## Order of the remaining work

1. K1 and K2 without the names moved to K2L (in progress).
2. The shared-state twins above, as adapters.
3. The OS-state copies, one at a time with their twins: new handler and
   mode (with D886's growth), `rand`, `strtok`/buffers, `_fmode`,
   terminate and signal handlers, the environment tables, the time zone,
   the mbcs code page and `mbstate_t`, then the locale and every K2L twin.
4. The plain-function defects r1 exposed (`towlower` in "C", the initial
   `_get_terminate`) as their own fixes.

**Rules out.** Aliasing a twin whose plain function reads any state r1
shows separate; giving the OS state the application's current locale,
code page, new handler, time zone or environment table; and a
process-ending OS default invalid-parameter handler.
