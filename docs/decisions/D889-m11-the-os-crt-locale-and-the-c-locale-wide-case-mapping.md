# D889. M11: the OS CRT state's locale, and the "C" locale's wide case mapping (amends D888)

- **Status:** active
- **Recorded:** 2026-12-15
- **Milestone:** M11
- **Amended by:** D891
- **Superseded by:** —

**Decision.** In "C" (`LC_CTYPE`), `towlower` and `towupper` map only A to
Z and a to z; every other unit is returned unchanged. In the other
locales ours has (the English code page 1252 and UTF-8 ones) they keep
the Unicode simple mapping. The rule is in one core, `string::wide_case`,
which reads the locale of the CRT state it is given, so the plain
functions, their OS-mode twins, `_wcsupr`, `_wcslwr_s`, `_wcsupr_s` and
the narrow `toupper`/`tolower` of a 1252 locale all follow it. The OS CRT
state's locale is one process-wide copy of its own (D888), "C" at start,
changed only by `_o_setlocale`, which accepts exactly the names
`setlocale` accepts. `_o__configthreadlocale` stays absent.

**What run r1 shows** (GitHub run 49624938243, filed in
`docs/m11-evidence/os-twins/run-49624938243/`, D888):
`locale-c-towlower-c4 196` and `locale-c-o-towlower-c4 196`: in "C",
`towlower(0xC4)` is unmapped from the plain function and the twin.
`locale-de-towlower-c4 228`: in de-DE it maps. `locale-c-iswalpha-e4 1`
and `locale-c-o-iswalpha-e4 1`: the wide classes are not cut to ASCII in
"C", so `iswalpha` and the other `isw*` keep their Unicode classes in
every locale. Ours mapped 0xC4 to 228 in "C" too: a defect of the plain
function, which D888 recorded and this entry fixes.

**Inferred, not observed.** r1 has no `towupper` line and no unit above
U+00FF; that `towupper` is ASCII-only in "C", and that both functions
leave every non-ASCII unit alone there, is inferred from the `towlower`
line (the same `LC_CTYPE` data).

**The OS locale.** r1 `locale-os-initial C`, `locale-os-after-app-set C`,
`locale-app-after-os-set C` and the `locale-os-*`/`locale-app-*` pairs
(code page 0 against 1252, `isalpha(0xE4)` 0 against 1, `toupper(0xE4)`
228 against 196, the decimal point) settle that each state reads its own
locale. Ours keeps the OS copy beside the application's global one
(`locale::state_in`), with its own `lconv` object and
`setlocale(LC_ALL, NULL)` text in the thread's block, its own
`___lc_locale_name_func` array, its own lconv generation, and its own
internal `mbstate_t` for `wcrtomb` and `wcsrtombs` (D888's
`mbstate_t` item). The twins of the ctype, case, compare, floating and
multibyte families read it and report through the OS `errno` and
invalid-parameter handler; `_o_strcoll` stops being an alias of
`strcoll` (D154).

**Rules r1 does not show, chosen here.**
- **Per-thread mode.** r1's `locale-configthreadlocale 2` and
  `locale-o-configthreadlocale 2` only query: they do not show whether the
  OS state has a per-thread mode of its own. So `_o__configthreadlocale`
  is not exported, and the OS locale is process-wide: the application's
  `_configthreadlocale(_ENABLE_PER_THREAD_LOCALE)` does not reach it.
- **Same reach.** r1 sets de-DE and fr-FR, which ours refuses (D107,
  D203). The OS copy accepts exactly the names the application's accepts
  ("C", "", ".1252", "English_United States.1252", "en-US" and the UTF-8
  names), no more and no fewer; the test stands en-US and ".1252" in for
  r1's names.
- **Readers that read no locale.** Ours folds A to Z only in `_stricmp`,
  `_strnicmp`, `_wcsicmp`, `_wcsnicmp` and `_wcsicoll`, collates by code
  unit in `strcoll` and `wcscoll`, and has '.' as the decimal point of
  every locale it has, so `strtod`, `strtof`, `atof`, `wcstod` and `_wtof`
  read no locale. Their twins differ from the plain functions only in the
  `errno` and handler they use. r1's `locale-app-stricmp-e4-c4 0` (de-DE
  folds 0xE4 and 0xC4) is a gap of the plain function that its twin shares.

**Left for the next batch.** The mbcs code page (`_setmbcp`,
`_ismbblead`, the `_mbs*`), `mbrtowc`/`mbrlen`/`_o_mbsrtowcs` and their
internal `mbstate_t`, printf and scanf, the wide streams, the narrow-name
file functions and the `fopen` family, `strftime`/`_o_wcsftime` and
`_o__configure_narrow_argv`.

**Rules out.** A wide case mapping that ignores the locale; an OS locale
that follows the application's `setlocale` or accepts names the
application's refuses; an alias for a twin whose plain function reads the
locale.
