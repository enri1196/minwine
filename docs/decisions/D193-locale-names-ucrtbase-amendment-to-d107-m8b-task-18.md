# D193. Locale names: ucrtbase amendment to D107 (M8b Task 18)

- **Status:** active
- **Recorded:** 2026-11-06
- **Milestone:** M8b
- **Amended by:** D203
- **Superseded by:** —

Superseded in part by D203 (runs 42117821746 and 42215027991).

Recorded 2026-11-06. D191 observes UCRT acceptance of en-US,
English_United States.utf8 and .65001 in run 42117821746. Add exactly those
three names through Locale::lookup_ucrt; all UCRT name parsing uses it.
Leave Locale::lookup unchanged for msvcrt and keep D107's six existing inputs.
English_United States.1252 remains rejected by both runtime lookups.

Explicit unverified mapping choice (specified by the user): en-US maps to
Locale::Ansi, returning English_United States.1252 with codepage 1252;
English_United States.utf8 and .65001 map to Locale::Utf8, returning
English_United States.utf8 with codepage 65001. The result strings AND
codepages for these inputs are unverified: the original artifact is unavailable
here and D191 did not record them. Reuse the closest existing values without
claiming new native observations. The next probe's LOCALE ucrtbase lines
record both result and cp.

msvcrt's accepted list and its existing name expectations are unchanged.
Known divergence remains open: minwine msvcrt accepts .UTF-8, .UTF8 and .utf8,
while D191 records native msvcrt rejecting them. It needs its own follow-up
check; this round does not silently amend the legacy contract. The probe
already prints LOCALE msvcrt results for all three inputs.

Host tests preserve the shared-list test and add the exact UCRT list. The
D49 Windows-observation case checks acceptance only for the three additions;
it does not assert their unverified returned strings/codepages. Reviewed
crt_locale_time, msvcrt_locale_time and k32_nls* assertions: no common-oracle
accepted-name expectation needs changing; NLS locale names are separate APIs.
Validation commands/results are recorded in D192.
