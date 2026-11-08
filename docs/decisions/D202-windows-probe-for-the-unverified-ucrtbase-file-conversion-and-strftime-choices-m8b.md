# D202. Windows probe for the unverified ucrtbase file, conversion and strftime choices (M8b)

- **Status:** active
- **Recorded:** 2026-11-06
- **Milestone:** M8b
- **Amended by:** —
- **Superseded by:** —

Recorded 2026-11-06 for the user's probe-only assignment. Group A observes
D182's `_mkdir`, `_wchmod`, `_wgetcwd`, `_wstat64i32`, `_findfirst64i32`,
`_dup`, `_fsopen` and `freopen_s` choices. Group B observes D177/D182's
single-character, secure and restartable conversions and `wcsxfrm`. Group C
observes D178's `%c`, `%x` and `%X` in `strftime`. The probe holds no expected
values and this entry records no Windows result. No Windows machine is
available in this run; a local cross-build establishes compilation only.

Source: `tests/windows-probes/crt_unverified/probe.c`; collection details and
output labels: its `README.md`. Native workflow:
`.github/workflows/crt-unverified-probe.yml`, named `crt-unverified-probe`,
manual `workflow_dispatch` only with read-only permissions. It preserves the
locale-time workflow's pinned Windows Server 2025 runner, MSVC C11/no-CRT
build, existing D186 SEH import definition, output capture and SHA256SUMS.
UCRT is loaded by name. Each case and each group capture SEH exceptions;
reaching END is collection completion, not an assertion about API behavior.

Collection defaults (inputs, not claimed Windows behavior): set LC_ALL in
UCRT explicitly to C for files; `English_United States.utf8` for conversions;
`English_United States.1252` for English-US collation/time, with C also tested
for time. If a named locale cannot be selected, record the skip. Do not use
the machine-default locale. Use a fixed 1995-03-14 12:41:29 calendar input,
zero errno, LastError 0x1234, returning invalid-parameter handler and a5 output
buffer fill. Dump raw non-ASCII bytes/code units, complete conversion state,
counts, errors and handler/exception information without comparing to expected
values. A Windows wchar_t is one UTF-16 unit: test wctomb with both U+1F600
surrogate units individually. Test `_TRUNCATE` across accented and surrogate
boundaries. Test all sharing modes with both read and update streams and
independent Win32 opens; use `rb?` for the unknown mode flag and `rb` for
the NULL-path reopen. These are observation inputs, not runtime policy changes.

A 3 GiB file is attempted only after FSCTL_SET_SPARSE succeeds, by seeking and
setting EOF, without data writes or SetFileValidData; otherwise print
`skipped: size` with the setup reason. Files live under a fresh
`target/m8b/task18/crt-probe/run-<pid>/` relative to the launch directory.
For find times, record a new file with no explicit timestamps, then a zero
SetFileTime request, with raw GetFileTime values alongside the CRT time
fields. Zero SetFileTime inputs leave times unchanged; they cannot establish
truly absent timestamps. The absent-time/-1 question remains open if the
filesystem supplies times in both observations. No unsupported native result
is inferred from either that limitation or a size/locale skip.

A result is not evidence until the user commits/pushes, dispatches the new
workflow revision and the artifact is read, including `probe-stdout.txt`,
exit/exception/skip lines and its hashes/environment. No `api/status.txt`
row changes until those results are read and a new decision records the
outcome. No runtime, scope, guest, golden or conformance file changes here.
