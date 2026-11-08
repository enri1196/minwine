# D204. Native CRT corrections and bounded open items (M8b Tasks 18/19/21)

- **Status:** active
- **Recorded:** 2026-11-06
- **Milestone:** M8b
- **Amended by:** —
- **Superseded by:** —

wcsxfrm English-US keys remain open: D212 STOP (run 42259262682).

Recorded 2026-11-06. Authority for EVERY value below is
`target/m8b/task18/windows-observations/run-42213276670-crt-unverified/`:
probe-stdout.txt, environment.txt and source.txt, source 108fac4, Windows
Server 2025 build 26100.33674. This run supersedes the following D182/D178
choices; Wine 11.21 remains only an oracle (D1/D49).

- (a) _mkdir(NULL): -1, errno ENOENT (2), LastError 3, no handler. Replace
  EINVAL/handler with that observed tuple, only for the probed narrow entry.
  The unprobed _wmkdir(NULL) policy is unchanged/unverified.
- (b) freopen_s(&out,NULL,"rb",stream): EBADF (9), errno 9, out NULL,
  no handler. Replace EINVAL. The probe does not establish the original
  stream's lifetime; preserve it as the default, do not infer closure.
  Other invalid-argument precedence and mode variants remain unverified.
- (c) U+1F600 UTF-8 split 2+2: mbrtowc returns -2 holding the partial
  sequence, then 2 with U+FFFD, initial state after completion. mbtowc of
  the full sequence returns 4 with U+FFFD, including with NULL output.
  Replace the former non-BMP EILSEQ. Internal nonzero state bytes retain
  minwine's representation; exact native mbstate_t byte ABI remains unverified.
- (d) wcrtomb(0xD83D) returns (size_t)-1, errno EILSEQ (42), no handler,
  zero state; stop buffering a high surrogate for a subsequent low half.
- (e) wcstombs_s(_TRUNCATE), A U+00E9 U+1F600 B: capacity 3 gives
  bytes 41 C3 00, count 3, return STRUNCATE (80). Capacity 6 gives
  41 C3 A9 00, count 4; capacity 12 gives 41 C3 A9 F0 9F 98 80 42 00,
  count 9. Derived byte rule: convert complete sequences into the FULL
  capacity first, stop before a sequence that does not fit, then append NUL
  or overwrite the last byte when capacity was exhausted. Thus the accent
  fits in capacity 3 before its last byte is overwritten; the 4-byte emoji
  cannot fit the remaining 3 bytes at capacity 6. This is not arbitrary
  copying of as many bytes of each character as possible. Non-TRUNCATE
  capacity/error handling is preserved. mbstowcs_s preserves whole pairs:
  capacities 3,2,8 give A E9 NUL / A NUL / A E9 D83D DE00 B NUL and counts
  3,2,6. Return policy at the pair boundary remains OPEN below, by instruction.
- (f) mbstowcs_s/wcstombs_s: NULL destination/nonzero size and non-NULL
  destination/zero size return EINVAL (22), call the handler, preserve
  *ret (probe sentinel -777) and write no destination. ERANGE (34) for
  capacity 1 and EILSEQ (42) for the probed invalid sequences set *ret=0
  and empty the destination. ERANGE calls the handler, EILSEQ does not.
  Change the shared failure helper to preserve the count for EINVAL;
  unprobed NULL-source count behavior uses that same default, unverified.

Confirmed by run 42213276670, retained with guest regressions:
_wchmod uses S_IWRITE (128) to clear read-only, 0444 sets read-only, -1
clears it (independent GetFileAttributesW view); existing-directory _mkdir
is EEXIST (17); _wstat64i32 on a 3 GiB file is EOVERFLOW (132), st_size=0
(independent Win32 handle establishes size); _fsopen unknown mode "rb?" is
NULL/EINVAL with handler; _dup(-1) is EBADF with handler; _wgetcwd(buffer,0)
is EINVAL with handler. These are confirmations of existing behavior.

D178 strftime fixed input 1995-03-14 12:41:29, run 42213276670:
C %c="Tue Mar 14 12:41:29 1995", %x="03/14/95", %X="12:41:29";
English_United States.1252 %c="3/14/1995 12:41:29 PM", %x="3/14/1995",
%X="12:41:29 PM". Correct C %c, keep the other five; these choices are
observed, no longer unverified. Other locale/time inputs are not proved here.

Open, unchanged by instruction:
- wcsxfrm: this run emits real weight keys (apple length 14, Banana 17,
  cafe-with-accent 16); retain the identity transform AND its comments.
- CTYPE2/3: retain failure 120; DBCS lead bytes: retain partial behavior.
- _wgetcwd exact-size: run 42213276670 reports required 66 including NUL,
  but maxlen 66 returns NULL/ERANGE, no handler, prefix starts 0000 003A
  005C and ends 005C. Source directories() passes cwd_buffer itself and
  counts[2]=(int)exact, not buffer+1 or length-1; buffer has 32768 units.
  No probe pointer/length bug found. The first code unit was cleared and
  trailing slash appears in the dump; cause remains an open edge case.
  Do not change _wgetcwd's exact-fit rule based on this run.
- _TRUNCATE return values: source secure_conversions() uses the SAME
  A+accent+emoji+B input and _TRUNCATE for both boundary labels. Pair:
  wide capacity 3 / byte capacity 6 truncate emoji+B, return 0 in BOTH
  directions, counts 3/4. Accent: capacities 2/3 truncate accent+emoji+B
  (byte direction retains the accent lead), return 80, counts 2/3.
  Full capacity 8/12 fits all and returns 0, counts 6/9. Neither label
  uses a shortened input or finite count. Return 0 despite discarded
  source is real in the artifact and remains open. Preserve existing
  STRUNCATE at pair boundary; tests assert observed bytes/counts/guards,
  deliberately not that open return. No claim of full tuple conformance.

Defaults with no new evidence preserve previous behavior, including LC_ALL
query strings (D203), internal state packing, stream lifetime, unrelated
invalid arguments, string-copy size-zero choices and all other D182 defaults.
No new API status promotion or completion claim; Tasks 18/19/21 stay PROGRESS.

Tests: crt::secure replacement/boundaries and crt::calendar time strings;
crt_corpus21_windows for (c)-(f), full-capacity and both boundary outputs,
error counts/handler; crt_files21_windows for (a)/(b) and file confirmations;
crt_corpus19_windows for all six time strings. Existing common cases
crt_locale_time, crt_files21, crt_corpus21, crt_corpus19 pass unchanged;
none asserts a contradicted value at its current output granularity.
All assertions requiring these native tuples stay oracle=no. No golden was
edited or recaptured, and no false oracle-compatible output was manufactured.

Validation and limitations: see the dated progress entry and
`target/m8b/task18/corrections/validation.tsv` for command, exit and log paths.

D203/D204 validation results (2026-11-06, logs under corrections/ above):
CRT library 138 tests, guest DLLs/programs, binary/unsafe checks, all nine
conformance cases x3, API write/check/strict, host/guest fmt, diff check and
CI --without-math-reference all exit 0. api/STATUS.md remains byte-identical.
Windows-target guest clippy exits 101 only on the unchanged RaiseException
import (guest-clippy-windows.log). Reported guest fmt failures in
intrinsics.rs/math.rs do NOT reproduce: guest-fmt.log exit 0, protected
files unchanged. Full math CI was not rerun; historical-full-ci.log is an
unchanged copy of task18/followup/ci.log (exit 124 in
analytic::analytic_complex_mathematical_acceptance), historical evidence
only. scope-audit.log verifies protected paths and master at 108fac4.
