# D183. Task 21 phase 4: scanf, locale basics, NT message functions and `_seh_filter_dll` (M8b)

- **Status:** active
- **Recorded:** 2026-11-05
- **Milestone:** M8b
- **Amended by:** D185, D670, D838, D1279, D1448, D1451, D1646
- **Superseded by:** —

Recorded 2026-11-05 before phase-4 implementation, by the Claude Code
phase-4 session. It changes no scope, milestone or status vocabulary. It
designs the 25 non-math M8 exposure rows still missing after D182
(`cargo xtask api-status --list '*' --target M8 --status missing`, minus the
22 math rows deferred to the math review). The math names (`_dexp`,
`_dnorm`, `_except1`, `_fdexp`, `_fdnorm`, `_fpieee_flt`, `_ldexp`,
`_o__dnorm`, `_o__except1`, `_o__fdexp`, `_o__ldexp`) are not touched.

| Family | Direct exports (host) | Exposure rows |
|---|---|---:|
| UCRT scanf | `__stdio_common_vsscanf`, `_vswscanf`, `_vfscanf`, `_vfwscanf` (ucrtbase) | 8 |
| Locale basics | `GetLocaleInfoA`, `GetLocaleInfoW`, `GetLocaleInfoEx`, `CompareStringW`, `GetDateFormatW`, `GetTimeFormatW` (kernelbase, kernel32 forwarders) | 12 |
| NT messages | `RtlFormatMessage`, `RtlFormatMessageEx`, `RtlLoadString` (ntdll) | 3 |
| SEH helper | `_seh_filter_dll` (ucrtbase) | 2 |

Pure logic goes in safe `no_std` host-tested crates (`crt::scanf`,
`crt::nls`, `rtl::message`); guest memory access stays in the DLLs.

**scanf.** `crt::scanf` (D106) becomes generic over the unit (narrow
bytes, UTF-16 units) and takes UCRT's options word: `SECURECRT` (1),
`LEGACY_WIDE_SPECIFIERS` (2), `LEGACY_MSVCRT_COMPATIBILITY` (4, accepted,
no effect here). Learn's tables decide the conversions: `c`, `s`, `[` take
the function's width, `C`, `S` the other, `h` narrow, `l`/`w` wide; in the
wide functions the natural width is wide under `LEGACY_WIDE_SPECIFIERS`
(mingw's default) and narrow without it, as D106 already records for both
families. Narrow input stored wide goes through the locale's multibyte
conversion (D177), wide input stored narrow through the code page; an
unconvertible character is a matching failure (unverified choice). The
secure forms read an `unsigned` size slot after each `c`/`C`/`s`/`S`/`[`
destination that is assigned; a field that does not fit with its
terminator (or, for `%Nc`, N units) writes nothing, ends the scan and is
not counted, as the scanf_s page states ("nothing is written to the
buffer"); errno is left unchanged (unverified choice). `a`/`A` read
hexadecimal floats (Learn). An unknown conversion character is matched as
an ordinary character (Learn: "treated as an ordinary sequence of
characters"). The result is the assignment count, or EOF when the input
ends before the first conversion, including input that is only white
space (Learn, C). The string functions read `count` units, or to the NUL
when the count is `(size_t)-1`; a NUL inside the count ends the input
(oracle agrees). NULL input or format, NULL stream, and a zero count
(Learn's `_snscanf`) invoke the handler and give EOF with `EINVAL`. The
stream functions lock the stream, read through its buffer, and return
every character read but not consumed (the character that stopped a field)
to it. `fwscanf` on an ANSI-mode stream converts the locale's multibyte
characters (Learn: "behave identically if the stream is opened in ANSI
mode"); Unicode stream modes stay a named gap (partial). Positional
parameters do not exist for scanf; `crt::printf`'s positional work is
unchanged.

**Locale basics (D107's English (United States) only).** `GetLocaleInfoW/A`
accept the LCIDs D178 knows except the invariant locale (0, 0x400, 0x800,
0x409), `GetLocaleInfoEx` NULL, `LOCALE_NAME_SYSTEM_DEFAULT` and "en-US"
(ASCII case-insensitive). The invariant locale's different data is not
retained: LOCALE_INVARIANT and "" fail with `ERROR_CALL_NOT_IMPLEMENTED`;
other LCIDs and names fail with `ERROR_INVALID_PARAMETER`, as D178. A
declared table of LCTYPE values holds strings fixed by documented facts
(LCID 0409, ISO 639/3166 codes, English names, code pages 1252/437,
D177's lconv separators, the en-US day and month names Learn's format
picture page uses, the en-US date/time pictures). Their exact Windows text
for every field is unverified on Windows and checked against the oracle;
a field where they differ goes to a D49 case. An LCTYPE outside the table
fails with `ERROR_CALL_NOT_IMPLEMENTED` (never a guessed value).
`LOCALE_NOUSEROVERRIDE` and `LOCALE_USE_CP_ACP` are accepted (no user
overrides exist); `LOCALE_RETURN_NUMBER` returns the number for the `I`
fields (2 units for W/Ex, 4 bytes for A, Learn) and `ERROR_INVALID_FLAGS`
on a string field (unverified choice). `cchData` 0 returns the size with
the terminator; too small gives `ERROR_INSUFFICIENT_BUFFER` (Learn); a
negative size or a NULL buffer with a size gives `ERROR_INVALID_PARAMETER`
(unverified choice). The A form converts with the ACP (all retained data
is ASCII).

`GetDateFormatW`/`GetTimeFormatW` implement Learn's format pictures and
flags: `d dd ddd dddd M MM MMM MMMM y yy yyyy yyyyy g gg` and `h hh H HH m
mm s ss t tt`, quoted text with `''` as a quote, more than four (date) or
two (time) letters clamped, `y` as `yy` and `yyy` as `yyyy` (GetDateFormatEx's
remarks; the picture page's "last digit" for `y` conflicts, the oracle
follows the remarks). DATE_SHORTDATE (default), DATE_LONGDATE,
DATE_YEARMONTH with no format; a flag with a format (LOCALE_NOUSEROVERRIDE
included, oracle agrees), or two format flags together, is
`ERROR_INVALID_FLAGS` (Learn's "cannot be used with" rows), and so are
undocumented bits; DATE_USE_ALT_CALENDAR formats normally ("if one
exists": en-US has none, unverified); DATE_MONTHDAY, DATE_LTRREADING,
DATE_RTLREADING and DATE_AUTOLAYOUT fail with `ERROR_CALL_NOT_IMPLEMENTED`
(no reading marks or month/day pattern retained). The day of week is computed,
the time members of a date ignored and vice versa, years 1601..30827
(Learn: earliest date January 1, 1601); out-of-range members give
`ERROR_INVALID_PARAMETER`. The era string for `g` is "A.D." (unverified).
TIME_NOMINUTESORSECONDS / TIME_NOSECONDS drop those pictures and the
non-white-space separators next to them (the oracle's reading of Learn's
"removes the separators following the minutes and/or seconds", which
literally applied would also remove the space before "PM"; unverified),
TIME_NOTIMEMARKER drops the marker and the separators before and after it
(Learn; Wine keeps the one after, D49), TIME_FORCE24HOURFORMAT uses 24-hour
hours and keeps the marker (Learn). NULL date/time uses `GetLocalTime`. English genitive month names
equal the nominative ones.

D188 correction (native run42085711142): the old statements "`y` as `yy`"
and "drop those pictures and the non-white-space separators next to them"
were incomplete. D187 corrected the year; D188 pins quoted separators and
PM `ttt` against probe_nls-stdout.txt:806,815,1003-1166. Quoted literals
before removed fields survive; subsequent literal deletion and whitespace
follow the captured matrix. The odd single-P truncation is bounded to the
captured picture/hour, with broader behavior explicitly unverified. Reading
layout, other locales and font data remain named partial subsets.

`CompareStringW` implements the documented word sort for the strings it
can order without a weight table: ASCII letters, digits, hyphen and
apostrophe. Alphanumerics compare case-insensitively first (digits before
letters, letters alphabetical), then lowercase before uppercase at the first
case difference (oracle agrees; unverified on Windows); in word sort the
hyphen and apostrophe are ignored until everything else is equal, then the
string without them sorts first (Learn's coop/co-op table); SORT_STRINGSORT
makes them symbols that sort before alphanumerics, apostrophe before
hyphen (unverified). NORM_IGNORECASE, LINGUISTIC_IGNORECASE drop the case
level; NORM_IGNORESYMBOLS drops hyphen and apostrophe; NORM_IGNORENONSPACE,
LINGUISTIC_IGNOREDIACRITIC, NORM_IGNOREKANATYPE, NORM_IGNOREWIDTH,
NORM_LINGUISTIC_CASING and LOCALE_USE_CP_ACP have no effect on these
characters; SORT_DIGITSASNUMBERS compares digit runs by value (Learn's "2
before 10"; leading zeros do not count, unverified). In word sort the
string without a hyphen or apostrophe sorts first, then the one whose
first such character comes later, then the apostrophe before the hyphen
(oracle; unverified). Any other unit (including a NUL inside a counted
string) fails with `ERROR_CALL_NOT_IMPLEMENTED`; unknown flags with
`ERROR_INVALID_FLAGS`;
NULL strings with `ERROR_INVALID_PARAMETER`. Negative counts are
NUL-terminated (Learn). Partial: no Unicode collation table.

**NT message functions (undocumented NT interface).** No Microsoft
documentation of `RtlFormatMessage`, `RtlFormatMessageEx` or
`RtlLoadString` exists. The signatures used are the ones the Windows SDK's
user-mode callers would need to share with FormatMessage, observed through
the Wine oracle for the two it exports:
`NTSTATUS RtlFormatMessage(PCWSTR format, ULONG width, BOOLEAN
ignore_inserts, BOOLEAN ansi_args, BOOLEAN args_are_array, va_list *args,
PWSTR buffer, ULONG bytes, ULONG *returned)` and `RtlFormatMessageEx` with
a final `ULONG flags`. The text rules are FormatMessage's (Learn): `%1`..
`%99` with optional `!printf!`, `%0`, `%n`, `%t`, `%r`, `%%` and other
escaped characters, ignore-inserts copies inserts as written and keeps
`%n`. Choices observed with the oracle (Wine 11.21) and unverified on
Windows: sizes and the returned length are bytes including the
terminator; too small gives STATUS_BUFFER_OVERFLOW with the units that
fit written and the length untouched; a missing argument list, a trailing
`%` or an unterminated `!` gives STATUS_INVALID_PARAMETER; width 0 writes
a lone CR or LF as CR LF; width 0xFF turns source line breaks into spaces;
`ansi_args` makes `%s` inserts ANSI and `%S` wide; a NULL string insert is
"(null)"; `RtlFormatMessageEx`'s flags are ignored. A NULL returned-length
pointer is allowed (unverified; Wine faults). Other widths follow Learn's
FormatMessage rule: lines of at most `width` characters broken at white
space, source line breaks as spaces, a word never split; Wine splits long
words and breaks earlier, so wrapping is a D49 case. `*` widths and
precisions follow Learn's FormatMessage examples: they come from the
insert's own slots; with an argument array the next inserts keep their
numbers, with a `va_list` each extra slot shifts the following ones.
Floating-point conversions (Learn: not supported) and `%n` in an insert
are STATUS_INVALID_PARAMETER (unverified choice; Wine prints the letter).
Wine does not export `RtlLoadString`;
its subset is built over D181's resource reader and the documented
RT_STRING layout (16 counted strings per block, block `id / 16 + 1`):
`NTSTATUS RtlLoadString(PVOID module, ULONG id, PCWSTR language, ULONG
flags, PCWSTR *string, PUSHORT length, PWSTR language_name, PULONG
language_length)` returns a pointer to the counted, unterminated string in
the image and its length in characters. A NULL language and flags 0 only;
a language, language-name output or nonzero flags give
STATUS_NOT_IMPLEMENTED; a missing block gives the resource lookup's status,
an empty entry STATUS_RESOURCE_NAME_NOT_FOUND. All unverified; partial,
self-checking case (oracle = no, D49: Wine lacks the function).

D188 correction: the old "`RtlFormatMessageEx`'s flags are ignored" is
still an unverified ABI candidate: four native insert calls faulted. New
pointer-context probes must establish it. The old "too small gives
STATUS_BUFFER_OVERFLOW with the units that fit written" omitted insert-local
termination (probe_rtlmessage-stdout.txt:81-86). D188 fixes that bounded path
and public FormatMessageW width integration, with126 native control replays.
RtlFindMessage and RtlLoadString remain unverified; new fixture calls observe
them rather than treating export presence as a behavior test.

**`_seh_filter_dll`.** Undocumented. The oracle returns
EXCEPTION_CONTINUE_SEARCH (0) for every code, with or without a signal
handler installed, without calling the handler (unlike `_seh_filter_exe`).
minwine implements that decision; unverified on Windows.

D188 correction: D187 verified the66 captured DLL calls on this build. The
EXE control's privileged-instruction handler remains installed, unlike the
shared one-shot delivery assumption (probe_seh_filter-stdout.txt:115). D188
pins this synthetic call and adds repeated direct/real-instruction probes;
real dispatch and other builds remain unverified.

**Oracle cases.** `crt_scanf21`, `k32_nls_basics21`, `ntdll_rtlmessage21`
and `crt_seh_filter_dll` get goldens from `cargo xtask oracle` only (run
twice, compared). Documented behaviour Wine does not share goes in
`crt_scanf21_windows`, `k32_nls_basics21_windows` and
`ntdll_rtlmessage21_windows` (oracle = no, D49); RtlLoadString is in the
latter. Statuses are `tested` only where a passing case covers the whole
declared contract; every unverified choice or named gap keeps `partial`.

Sources read 2026-11-05 (Microsoft Learn):
- https://learn.microsoft.com/en-us/cpp/c-runtime-library/format-specification-fields-scanf-and-wscanf-functions?view=msvc-170
- https://learn.microsoft.com/en-us/cpp/c-runtime-library/scanf-type-field-characters?view=msvc-170
- https://learn.microsoft.com/en-us/cpp/c-runtime-library/scanf-width-specification?view=msvc-170
- https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/sscanf-sscanf-l-swscanf-swscanf-l?view=msvc-170
- https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/sscanf-s-sscanf-s-l-swscanf-s-swscanf-s-l?view=msvc-170
- https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/scanf-s-scanf-s-l-wscanf-s-wscanf-s-l?view=msvc-170
- https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/snscanf-snscanf-l-snwscanf-snwscanf-l?view=msvc-170
- https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/fscanf-fscanf-l-fwscanf-fwscanf-l?view=msvc-170
- https://learn.microsoft.com/en-us/windows/win32/api/winnls/nf-winnls-getlocaleinfow
- https://learn.microsoft.com/en-us/windows/win32/api/winnls/nf-winnls-getlocaleinfoex
- https://learn.microsoft.com/en-us/windows/win32/intl/locale-information-constants
- https://learn.microsoft.com/en-us/windows/win32/api/datetimeapi/nf-datetimeapi-getdateformatw
- https://learn.microsoft.com/en-us/windows/win32/api/datetimeapi/nf-datetimeapi-getdateformatex
- https://learn.microsoft.com/en-us/windows/win32/api/datetimeapi/nf-datetimeapi-gettimeformatw
- https://learn.microsoft.com/en-us/windows/win32/api/datetimeapi/nf-datetimeapi-gettimeformatex
- https://learn.microsoft.com/en-us/windows/win32/intl/day--month--year--and-era-format-pictures
- https://learn.microsoft.com/en-us/windows/win32/intl/hour--minute--and-second-format-pictures
- https://learn.microsoft.com/en-us/windows/win32/api/stringapiset/nf-stringapiset-comparestringw
- https://learn.microsoft.com/en-us/windows/win32/api/stringapiset/nf-stringapiset-comparestringex
- https://learn.microsoft.com/en-us/windows/win32/intl/handling-sorting-in-your-applications

D183 continuation (2026-11-05, same session, after implementation). The
paragraphs above were amended in place where the implementation settled a
choice (`y`, DATE_USE_ALT_CALENDAR, flags with a picture, time separators,
SORT_DIGITSASNUMBERS, `*` inserts); the initial draft said
`ERROR_CALL_NOT_IMPLEMENTED` for DATE_USE_ALT_CALENDAR and
SORT_DIGITSASNUMBERS and STATUS_NOT_IMPLEMENTED for `*`.

- **Oracle observations** (Wine 11.21, probes and the four oracle cases):
  `_seh_filter_dll` returns 0 for codes C0000005, E06D7363, C0000094,
  C000008E, C000001D, C0000096, 80000003, C00000FD and 40010005 in every
  signal mode, calling no handler. RtlFormatMessage: lengths in bytes with
  the terminator, STATUS_BUFFER_OVERFLOW leaves the length and writes the
  units that fit, STATUS_INVALID_PARAMETER for a trailing `%`, an
  unterminated `!` and inserts without arguments, Learn's two `*` examples
  give "  Bi Bob   Bill", RtlFormatMessageEx ignores its flags; a NULL
  length pointer faults (minwine allows it). Wine's width wrapping: lines
  end before the width is reached when they contain a space, and words
  longer than the width are split; Learn says neither. Wine's locale data
  agree with every retained LCTYPE text; Wine's GetDateFormatW accepts
  February 29, 2023 (March 1), ignores undocumented flags and DATE_LTRREADING,
  and prints the era as "AD" (`gg` as "ADAD"), so the era is not tested.
  Wine's scanf returns 0, not EOF, when the input ends after white space or
  a literal, fails `%la`, clears the first element of a secure buffer that
  is too small, ignores the scanf options word in the wide functions,
  skips the handler for a zero `_snscanf` length and faults on a NULL
  input. None of these is a Windows observation.
- **Evidence.** Host tests: `crt::scanf::tests` 6, `crt::nls::tests` 4,
  `rtl::message::tests` 4. Oracle cases (two identical captures each):
  `crt_scanf21`, `crt_seh_filter_dll`, `k32_nls_basics21`,
  `ntdll_rtlmessage21`. Self-checking cases (oracle = no, D49):
  `crt_scanf21_windows`, `k32_nls_basics21_windows`,
  `ntdll_rtlmessage21_windows` (RtlLoadString over the generated
  `tests/fixtures/task21/string_fixture.h` DLL). All 14 direct exports are
  `partial`: each declared contract contains unverified choices or named
  gaps (status comments in api/status.txt).
