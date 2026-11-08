# D191. Windows-observed fixes to the classification and locale subset (M8b Task 18)

- **Status:** active
- **Recorded:** 2026-11-05
- **Milestone:** M8b
- **Amended by:** D206
- **Superseded by:** —

Recorded 2026-11-05 on the user's instruction to apply fixes 1 to 4 from the
Task 18 probe comparison. Evidence: artifact of run 42117821746
(`locale-time-probe`, Windows Server 2025 Datacenter, build 26100.33674,
workflow commit df4363f). Observations are probe output, not Microsoft
documentation.

Applied:
- **GetStringTypeW count 0** with valid pointers fails with ERROR_INVALID_PARAMETER
  (87). It returned TRUE before. Windows: `zero count ok=0 error=87`.
- **GetStringTypeW invalid information type** fails with ERROR_INVALID_FLAGS
  (1004), not 87. Windows: `bad_info ok=0 error=1004`.
- **lconv int_curr_symbol** is `USD` with no trailing separator, narrow and
  wide. Windows: `international=[USD]`, `Winternational=[85,83,68]`. The
  `GetLocaleInfo` golden (`[USD]`) already agreed.
- **IsDBCSLeadByteEx** returns FALSE with LastError unchanged for code pages
  1, 2 and 437, as it does for 0, 3, 1252, 65001 and 20127. Windows: every
  byte on pages 1, 2 and 437 gives `lead=0 error=4660` (the sentinel).
  Pages 932, 936, 949, 950, 1361 and 1200 keep their current behaviour (below).

Tests changed:
- `crates/crt` host test `supported_pages` lists 1, 2 and 437 as single-byte.
- `tests/guest-progs/crt_locale_time_windows.c`: the int_curr_symbol expectation
  is `USD` with no separator. The old text, which asserted a documented
  separator, was not an observed Windows value.
- `tests/guest-progs/k32_classification_subset.c` (oracle = no): page 437 is
  checked to return FALSE and keep LastError; zero count and the invalid
  information type have their Windows errors.
- `tests/guest-progs/k32_classification.c` (Wine oracle): the zero-count and
  invalid-information-type blocks are removed. Wine returns TRUE with no error
  for a zero count, and error 87 for the invalid type, and Windows disagrees on
  both. The golden `tests/conformance/k32_classification/expected/stdout` was
  recaptured under Wine 11.21; the only lines removed are those five. Every other
  line is identical.

Corrections:
- D177 said that valid but unimplemented CTYPE2 and CTYPE3 fail with
  ERROR_CALL_NOT_IMPLEMENTED (120), as the honest partial result. The probe
  shows Windows succeeds (`ctype2 ok=1`, `ctype3 ok=1`) for "A". The
  implementation still returns 120. That is a known gap until the CTYPE2 and
  CTYPE3 data exists and is observed, and D177's statement is wrong about
  Windows.

Still open (not changed here):
- localeconv rebuilds its struct on every call; Windows keeps a caller's
  change to the struct until the next setlocale (probe: caller_mutation=5).
- CTYPE2 and CTYPE3 data.
  Superseded for kinds 2 and 4 by D206 (run 42221195630).
- DBCS lead bytes: Windows reports lead bytes on 932, 936, 949, 950 and 1361,
  and the implementation rejects them with 87 (partial, D177).
  DBCS lead bytes implemented for 932, 936, 949, 950 and 1361 by D210 (run 42215027991).
- Locale names: ucrtbase accepts `en-US`, `English_United States.utf8` and
  `.65001` on Windows. D107 lists six names. msvcrt rejects `.UTF-8`, `.UTF8`,
  `.utf8`, `English_United States.utf8`, `en-US` and `.65001`.

Validation: `cargo test -p crt --lib` 135 passed; conformance k32_classification,
k32_classification_subset, crt_locale_time_windows, k32_nls_basics21_windows,
k32_nls_basics21, crt_locale_time, msvcrt_locale_time and k32_nls21 all ok;
`cargo fmt --all -- --check` and the guest format check exit 0;
`cargo xtask ci --without-math-reference` exit 0; `git diff --check` exit 0.
No status changed.
