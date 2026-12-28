# D890. M11: the rest of slice 2 of the OS twins: the multibyte code page, one internal mbstate_t, and the readers of the OS locale (amends D435, D888)

- **Status:** active
- **Recorded:** 2026-12-15
- **Milestone:** M11
- **Amended by:** D891, D1329, D1463
- **Superseded by:** —

**Decision.** The OS CRT state has its own multibyte code page, 0
(single-byte) at start in both states, set only by its own `_setmbcp`;
`_ismbblead` and the `_mbs*` functions take their lead bytes from the
calling state's page. `mbrtowc`, `mbrlen` and `mbsrtowcs` keep one internal
`mbstate_t` each, which the plain function and its twin share; each call
converts in its own state's locale. printf, scanf, the wide stream calls,
the narrow-name file calls and opens, `strftime`, `wcsftime` and
`_configure_narrow_argv` read the calling state's locale (code page, file
code page, `LC_TIME`), `_fmode` and time zone, and report through its
`errno`, `_doserrno` and invalid-parameter handler; `_set_printf_count_output`
and the argv table stay shared (D888). 59 twins are added and seven aliases
become twins (exports.def's D890 block).

**What native run r1 (GitHub run 49624938243,
`docs/m11-evidence/os-twins/run-49624938243/`) shows.**

- `settings-app-mbcp 0`, `settings-os-mbcp 0`, `settings-*-ismbblead-81 0`:
  both pages start at 0, so 0x81 is no lead byte. `settings-app-setmbcp-932
  0` with `settings-os-mbcp-after-app-932 0`,
  `settings-app-ismbblead-81-932 1` and
  `settings-os-ismbblead-81-after-app-932 0`; `settings-os-setmbcp-932 0`
  with `settings-app-mbcp-after-os-932 0`: neither `_setmbcp` reaches the
  other state.
- `locale-mbrtowc-split plain=-2 twin=1 char=0xe4`. The probe set both
  states to `.UTF8`, gave the plain `mbrtowc` the byte C3 (incomplete, -2)
  and then `_o_mbrtowc` the byte A4 alone. The twin returned 1 and stored
  U+00E4, which is C3 A4: it completed the sequence the plain call left in
  the internal state. A twin with an internal state of its own would have
  had A4 alone, which is no character in UTF-8 (and U+00A4 in "C"), never
  U+00E4. `locale-mbrlen-split plain=-2 twin=1` is the same for E2 82, then
  AC. D888 read these lines as the twin not continuing the sequence; this
  entry corrects that reading. `mbsrtowcs`'s shared state is inferred from
  them.
- `printf-plain-count-off` and `printf-twin-count-off`: a refused `%n`
  calls the calling state's handler; `printf-*-app-count-on`: the
  application's `_set_printf_count_output(1)` serves the twin too.
- `process-o-configure-narrow-argv 0`, `process-app-argv-after-twin other`:
  the twin replaces the one table.

**What r1 does not show, and minwine's choice.**

- `_setmbcp` accepts `_MB_CP_SBCS` (0), `_MB_CP_OEM` (-2, `GetOEMCP`),
  `_MB_CP_ANSI` (-3, `GetACP`), `_MB_CP_LOCALE` (-4, the state's
  `LC_CTYPE` page, 0 in "C") and a page above 3 whose lead bytes minwine
  has (D210's double-byte pages and its single-byte and UTF-8 pages). Any
  other value is -1 with `EINVAL` in the calling state, no handler, the
  page unchanged (Learn "_setmbcp": "returns -1 if an invalid code page
  value is supplied"). `setlocale` does not change the page. This replaces
  D435's "the ANSI code page from startup": r1 shows 0; with minwine's ANSI
  code page, which has no lead bytes, `_ismbblead` and the `_mbs*` results
  are the same as before.
- The plain `_setmbcp` and `_getmbcp` are exported (they were absent) so
  that both states can be set; `__p__mbctype`, `__p__mbcasemap` and the
  other `_ismbb*` tests stay absent, as their plain functions are.
- The conversions in the calling state's locale: `%ls`, `%hs`, `%lc` in
  printf and scanf, a text stream's characters in `fputwc`/`fgetwc` and
  their forms, `ungetwc`, a narrow file name (UTF-8 in a UTF-8 locale, the
  ANSI code page otherwise; the names `_findfirst64i32` returns), `strftime`
  and `wcsftime`'s `LC_TIME` and zone names, and the expansion of
  `_configure_narrow_argv(2)`'s patterns. A twin's heap blocks come from
  the OS state's heap calls (its new handler). The narrow names an
  expansion gives back stay in the ANSI code page, as the plain function's.
- `_o_wcrtomb` and `_o_wcsrtombs` keep the per-state internal `mbstate_t`
  D889 gave them, which rests on D888's reading of the split lines; r1 has
  no line for them. Whether they share the plain functions' state, as
  `mbrtowc` does, is left for its own change.

**Left absent.** `_o__set_abort_behavior` (D888: the OS state's abort
behaviour is not shown), `_o__endthread` and `_o__configthreadlocale`
(D889). With this entry no other slice 2 row of `docs/m11-os-twins.tsv` is
absent.

**Tests.** `tests/guest-progs/m11_os_twins.c` (conformance case
`m11_os_twins`, oracle = no) checks each r1 line above, each inferred rule
both ways (named "inferred" in its comment), each twin's success against
the plain function's and its errors in the OS state, and restores every
setting.
