# D177. Retained locale, classification and UTC clock subset (M8b Task 18)

- **Status:** active
- **Recorded:** 2026-11-05
- **Milestone:** M8b
- **Amended by:** D192, D206, D1329, D1402, D1463
- **Superseded by:** —

Recorded 2026-11-05 before implementation. D107 and the Task 18 assignment
supply the scope authorization. No external runtime dependency, Wine source,
DLL, specification or Wine-derived table is used. Reuse the existing safe
`crt` crate from kernelbase (already a guest-common dependency).

- **Code pages.** IsDBCSLeadByteEx retains the existing conversion subset:
  ACP/thread ACP = 1252, UTF-8 and US-ASCII, all single-byte for this API
  (UTF-8 continuation/initial bytes are not DBCS lead bytes). Other pages,
  including 932/936/949/950/1361, are visibly rejected with FALSE and error
  87; no DBCS table is retained. This is a partial supported-code-page
  contract, not a claim that Windows rejects installed DBCS pages. A
  successful non-lead result preserves LastError. Microsoft documents the
  BOOL result and the five DBCS pages, but not a specific invalid-page
  error: 87 is an implementation choice to verify through the oracle,
  not an observed Windows result.

DBCS lead bytes implemented for 932, 936, 949, 950 and 1361 by D210 (run 42215027991).
- **Unicode classification.** Retain CT_CTYPE1 only. Invalid information
  types fail with ERROR_INVALID_FLAGS; valid but unimplemented CTYPE2/3
  fail with ERROR_CALL_NOT_IMPLEMENTED.
  Superseded for kinds 2 and 4 by D206 (run 42221195630).
  Negative counts (including -1) include the terminating NUL; explicit counts
  include embedded NULs.
  NULL source/output, identical source/output and count 0 fail with error
  87. Non-NULL inaccessible guest memory still faults in guest code under
  the existing pointer contract; no host dereference is introduced.
  The declared table covers Latin-1, CP1252's additional Unicode characters,
  combining diacritics U+0300..036F, Greek/Cyrillic U+0370..04FF, general
  punctuation U+2000..206F, CJK U+4E00..9FFF, and UTF-16 surrogate units.
  Other units fail visibly with error 120, before writing any output.
  Generate category data from Unicode 16.0.0 UnicodeData.txt, a documented
  Unicode Consortium source, with our own script and pinned SHA-256.
  Map letters, decimal digits, separators, controls and punctuation/symbols
  to the documented C1 bits; ASCII hex digits get XDIGIT; assigned scalar
  values get DEFINED. Surrogates are classified individually as zero,
  including pairs; supplementary scalar classification is not promised.
  UCD-to-Windows equivalence outside the explicitly exercised characters
  is unverified; status remains partial. No full Unicode/NLS claim.
- **Locales.** Exactly D107's input names: C, empty, .1252, .UTF-8, .UTF8,
  .utf8. Empty/.1252 use English_United States.1252; UTF-8 aliases use
  English_United States.utf8. Other names return NULL without touching
  errno or calling a handler. Categories 0..5 are independent; LC_ALL
  query describes mixed categories. UCRT invalid categories use the
  existing invalid-parameter handler, then EINVAL/NULL if it returns.
  Implement the already promised _configthreadlocale enable/disable/query
  with a snapshot on enable, and global state while disabled. Retain its
  existing -1 reset extension without expanding thread-default modes.
  msvcrt has separate global locale state; per-thread locale configuration
  is not in its frozen export subset. Its invalid category returns
  NULL/EINVAL; no unestablished legacy invalid-handler ABI is introduced.
- **lconv ABI and lifetime.** Use the Windows public layout: ten pointers
  at 0..72, eight char fields at 80..87, eight wchar_t pointers at
  88..144, size 152/alignment 8 on x64. Correct D118's 88-byte-only
  internal storage: the installed Windows-target header explicitly gives
  the wide tail to Windows 7+ msvcrt as well as UCRT. Cross-check the
  Microsoft SDK locale.h field definitions and compiler static assertions.
  Each DLL owns its returned objects and static NUL-terminated strings;
  localeconv fills a per-thread object, so caller changes do not change
  locale settings. Numeric and monetary categories are independent. C has
  decimal '.', other strings empty, eight CHAR_MAX fields (msvcrt's
  __lconv_init retains the unsigned-char override). US locales use '.',
  comma/3-digit grouping, USD /$, '-' and US currency positioning; UTF-8
  changes the encoding, not those English-US conventions.
- **Conversions and filenames.** UCRT's existing printf multibyte hooks
  use identity bytes in C, CP1252 in .1252/default, strict UTF-8 in the
  UTF-8 aliases. Narrow file paths use ACP except in a UTF-8 locale;
  startup argv/environment keep their established ACP contract. Add the
  basic mbtowc/wctomb/mbstowcs/wcstombs surface to expose and test the same
  pure conversions. msvcrt filenames and locale accessors use its own
  state, including D107's UTF-8 extension; this is not a claim of legacy
  Microsoft's msvcrt UTF-8 support. Other locale-dependent functions retain
  their existing partial statuses; no linguistic collation expansion.
- **Enumeration.** D114's EnumSystemLocalesW subset enumerates one LCID,
  00000409 (the code-page aliases do not create different Windows locales).
  Accept 0, INSTALLED or SUPPORTED, with optional ALTERNATE_SORTS; no alternate
  sorts exist in this subset. NULL callback gives 87; incompatible/unknown
  flags give 1004. A callback stopping enumeration is successful. Keep
  partial and apply D114's narrow M8 rule ahead of the broader rules.
- **UTC time.** Each CRT owns _time64, calling existing
  GetSystemTimeAsFileTime, whose void interface has no OS-failure result.
  Pure checked arithmetic subtracts 116444736000000000 100-ns ticks and
  divides by 10000000; retain 0..32535215999 seconds (end of year 3000).
  Earlier/out-of-range FILETIME gives -1; when non-NULL the optional output
  receives that result too. NULL is valid and never invokes an invalid
  handler. No invented errno guarantee on a clock range failure. Live
  tests compare only plausible, bounded nondecreasing readings; wall time
  is not guaranteed monotonic across system clock adjustments. Fixed host
  tests cover epoch/leap-day/2038/end-year-3000 and integer edges.
  _localtime64/_gmtime64/_mktime64, time's legacy export and clock remain
  missing: Task 18 does not authorize calendar/DST/elapsed-clock expansion.
  Reached uses are reported to Task 19, including the existing lz4 clock
  blocker, without a needs= exclusion or success stub.
- **Oracle boundaries.** Normal common behavior gets oracle-generated
  goldens twice, compared for determinism. D107's restrictive accepted-name
  policy, legacy UTF-8 extension, deliberately unsupported NLS/code pages
  and D114's enumeration subset get explicit subset self-checks (oracle=no),
  labeled implementation choices rather than observed Windows differences.
  Any actual documented Windows/Wine difference gets a separate D49 check;
  no runtime failure becomes an oracle exemption. IMPLEMENTED stays 7.

Primary behavior sources retrieved 2026-11-05 (paraphrased above):
- https://learn.microsoft.com/en-us/windows/win32/api/winnls/nf-winnls-isdbcsleadbyteex
- https://learn.microsoft.com/en-us/windows/win32/api/stringapiset/nf-stringapiset-getstringtypew
- https://learn.microsoft.com/en-us/windows/win32/api/winnls/nf-winnls-enumsystemlocalesw
- https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/localeconv
- https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/setlocale-wsetlocale
- https://learn.microsoft.com/en-us/cpp/c-runtime-library/locale-names-languages-and-country-region-strings
- https://learn.microsoft.com/en-us/cpp/c-runtime-library/locale
- https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/configthreadlocale
- https://learn.microsoft.com/en-us/cpp/c-runtime-library/parameter-validation
- https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/time-time32-time64
- https://learn.microsoft.com/en-us/windows/win32/api/minwinbase/ns-minwinbase-filetime
- https://learn.microsoft.com/en-us/windows/win32/api/sysinfoapi/nf-sysinfoapi-getsystemtimeasfiletime
- https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/clock

Data: https://www.unicode.org/Public/16.0.0/ucd/UnicodeData.txt .
Layout: Microsoft SDK 10.0.16299.0 ucrt/locale.h (Microsoft-authored header,
retrieved through the tpn/winsdk-10 mirror, not a primary distribution;
https://raw.githubusercontent.com/tpn/winsdk-10/master/Include/10.0.16299.0/ucrt/locale.h),
compared with the installed llvm-mingw locale.h. No Microsoft SDK compiler
is available locally; static assertions use the Windows-target compiler.
The failed Learn struct-lconv URL supplied no layout evidence. No actual
Windows execution is claimed by this entry.

D177 implementation/oracle findings, 2026-11-05 (before corresponding corrections):
- The generator's initial treatment of symbols and surrogates was too broad:
  C1_PUNCT means punctuation, whereas DEFINED refers to assigned code units.
  Derive PUNCT from UCD P categories, retaining the ANSI C graphic-symbol
  rule for ASCII only; Cs is assigned and gets DEFINED individually. Do not
  synthesize supplementary classification from pairs. The input remains
  UnicodeData, never Wine's tables. Wine observations expose the mistakes
  but are not data used by the generator; exact Windows equivalence remains
  unverified and the API stays partial.
- Through xtask oracle, Wine 11.21 faults (exit 5) at count -2, contrary
  to Learn's any-negative-count contract. Keep that assertion in the D49
  kernel subset case; the ordinary golden continues to test -1.
- Wine's localeconv returns caller-mutated frac_digits again, contrary to
  Learn's copied-values contract. Its setlocale(99,"C") returns NULL but
  invokes no handler and leaves errno 0, contrary to the documented category
  validation. Keep these in a separate UCRT D49 case.
- Wine wcstombs emits 11 rather than 9 bytes for U+00E9/U+20AC/U+1F600:
  surrogate halves are encoded separately, contrary to documented UCRT
  UTF-8 string support. Its mbtowc accepts overlong C0 80 with return 1,
  contrary to the documented invalid-multibyte return -1. Keep those in
  that same D49 case. No errno requirement is inferred for mbtowc from
  its return-value documentation.
- Wine's int_curr_symbol is "USD" without a separator, whereas Learn's
  localeconv table specifies a fourth separator character before NUL.
  Retain the documented "USD " spelling in a D49 assertion. The common
  golden only checks the unambiguous currency symbol/numeric fields.
- Additional primary conversion docs retrieved 2026-11-05:
  https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/mbtowc-mbtowc-l
  https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/wcstombs-wcstombs-l
  https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/mbstowcs-mbstowcs-l
  https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/wctomb-wctomb-l
  mbstowcs/wcstombs reject count > INT_MAX via the existing handler then
  EINVAL/-1; NULL destination still counts. The wctomb page contradicts
  itself on NULL destination (return 0 versus handler/-1); retain the C
  state-reset return 0 as an explicit unverified choice, with partial status.
- The common classification oracle also returns TRUE/no writes for count 0
  and error 87 for an unknown info type. Learn specifies neither precise
  zero-count failure nor which of its two listed errors an unknown type
  gets. Retain zero-count empty success (with non-NULL distinct pointers)
  and unknown-type error 87 as explicit unverified Windows choices. These
  observations are not represented as Windows/Wine differences. This
  supersedes the initial count-zero/invalid-info choices above.
- For US positive currency sign placement retain 3 (sign immediately before
  currency symbol). The positive sign is empty so 1 and 3 render identically;
  the exact Windows locale field is not established by the Learn definitions.
  This corrects the initial 1 choice above, agrees with the oracle, and stays
  an unverified fixed-locale field rather than an observed Windows fact.
  Remaining field provenance needs a Windows check before full locale API
  promotion; all locale APIs remain partial in this checkpoint.
- Focused guest execution exposed a pre-existing kernelbase UTF-8 sizing
  bug newly reached by UTF-8 filenames: MultiByteToWideChar with dst=NULL,
  cap=0 still invoked a writing callback and hit guest panic. GDB evidence
  is target/m8b/task18/panic-diagnose-2.log. Fix both UTF-8 conversion
  wrappers' callbacks to emit only for a nonzero destination capacity,
  preserving the pure rtl conversion interface. This is Task 18's required
  filename/multibyte path, not Task 19 expansion. Microsoft documents sizing
  queries for both APIs (retrieved with the conversion sources); test them
  directly and through actual UTF-8 filename creation.
- Final locale-lifetime review: Learn says successful LC_ALL/LC_NUMERIC/
  LC_MONETARY setlocale calls overwrite the returned lconv object. Refresh
  the calling thread's public object on those updates, not just on the next
  localeconv call. __lconv_init also refreshes its calling thread's object.
  Add a retained-pointer regression; other threads still copy their own
  current settings when they call localeconv. This does not share CRT state.
