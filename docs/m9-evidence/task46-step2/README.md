# M9 Task 46 step 2: implement where each program stops, run it again

Runs of 2026-12-07 (UTC), on `master` at `21fcc245` (step 1) with step
2's working tree. D738 lists the functions implemented and their rules.
Targets were run with `cargo xtask targets run <id> --engine minwine`
(D733's owned headless sway, null audio drivers), from fresh staging;
`--release` where noted. Each copied run has its `metadata.json`,
`result.json` and each run's `stdout` and `stderr`, unedited, under
`targets/<id>/<run>/`. Corpus programs were run with step 1's
`docs/m9-evidence/task46-step1/corpus/corpus_run.sh` (it stages a
`tests/conformance/corpus-<name>` case as `conformance` does, without the
`needs=` exclusion, and runs `target/debug/minwine` once); each
program's `stdout`, `stderr` and `exit` from its last round are in
`corpus/corpus-<name>/`. "Golden" compares them with the case's
`expected/` files, as the conformance runner would.

A trap is the runtime's fail-closed thunk line, `<dll>!<function> is not
implemented: terminating with STATUS_NOT_IMPLEMENTED` (D54); the runner
then reports "ended 2".

The step was done in two sittings. The first sitting's run outputs were
lost with its session (a container restart); what it reached is known
from D738, which it wrote as it went, and its rounds are marked
"(first sitting)" below. Every program was run again in the second
sitting from the first sitting's code, and those runs are the ones
copied here. So a first-sitting row's "stop before" and any intermediate
"stop after" come from D738's text (which function each program reached),
not from a copied run; the last row of each program is from the second
sitting's runs. Which of busybox64u's msvcrt functions it reached first is
not recorded.

## Rounds

| Program | Round | Stop before | Implemented (D738 item) | Stop after |
|---|---|---|---|---|
| openttd `month` | 1 (first sitting) | stack overflow 0xC00000FD in oleaut32's `GetErrorInfo` | the error-info entries jump through combase's (1) | `ws2_32.dll!#115` (`WSAStartup`): stop, ws2_32 is the maintainer's |
| chocolate-doom `timedemo` | 1 (first sitting) | `ucrtbase.dll!wctype` | `wctype` (2) | pass with `--release`: `timed 7117 gametics in 2439 realtics (102.129974 fps)`, exit 255. With the debug engine the run did not end in the 300 s timeout (see below) |
| sumatrapdf `bench`, `gui` | 1 (first sitting) | `kernel32.dll!IsDBCSLeadByte` | `IsDBCSLeadByte` (3) | `CreateToolhelp32Snapshot` (first sitting) |
| sumatrapdf | 2 (first sitting) | `kernel32.dll!CreateToolhelp32Snapshot` | Toolhelp module snapshots (8) | `crypt32.dll!CryptQueryObject`: stop, crypt32 is an absent DLL (D735) |
| notepad-plus-plus `edit` | 1 (first sitting) | `shlwapi.dll!PathIsNetworkPathW` | `PathIsNetworkPathA/W` (4) | `ColorRGBToHLS` (first sitting) |
| notepad-plus-plus | 2 (first sitting) | `shlwapi.dll!ColorRGBToHLS` | the colour functions (11) | `advapi32.dll!AllocateAndInitializeSid` |
| notepad-plus-plus | 3 | `advapi32.dll!AllocateAndInitializeSid` | `AllocateAndInitializeSid`, `CheckTokenMembership`, `FreeSid` (12) | `wintrust.dll!WinVerifyTrust`: stop, wintrust is an absent DLL (D735) |
| 7za | 1 (first sitting) | `kernel32.dll!GetProcessAffinityMask` | `GetProcessAffinityMask` (5) | pass: stdout, stderr and exit equal the goldens |
| busybox64u | 1 (first sitting) | `advapi32.dll!CryptAcquireContextA` | CryptoAPI random numbers, `RtlGenRandom` (6) | msvcrt functions (first sitting) |
| busybox64u | 2 (first sitting) | msvcrt's compares and conversions | the msvcrt functions (9) | pass: stdout, stderr and exit equal the goldens |
| ninja | 1 (first sitting) | `kernel32.dll!QueryInformationJobObject` | `QueryInformationJobObject` with no job objects (7) | pass: stdout, stderr and exit equal the goldens |
| gojq (`needs=M11`, informational) | 1 (first sitting) | `kernel32.dll!WerGetFlags` | `WerGetFlags`, `WerSetFlags` (10) | `kernel32.dll!SetProcessPriorityBoost`: stop, it needs `NtSetInformationProcess`, a new system call, for an M11 program (D738, "Where the programs end") |

fd, bat, lz4, python and rg (`needs=M11`) were run again and still equal
their goldens.

Copied runs: chocolate-doom `20261207T115229Z-minwine` (debug engine,
timeout) and `20261207T115921Z-minwine` (`--release`, pass); sumatrapdf
`20261207T115730Z-minwine`; openttd `20261207T115734Z-minwine`;
notepad-plus-plus `20261207T115733Z-minwine` (before round 3) and
`20261207T120421Z-minwine` (after it). After the last code change (the
Toolhelp and SID functions rewritten over typed structures for
`check-lints`, no change of behaviour) every target was run once more:
sumatrapdf `20261207T122016Z-minwine`, notepad-plus-plus
`20261207T122018Z-minwine`, openttd `20261207T122020Z-minwine` and
chocolate-doom `20261207T122022Z-minwine` (`--release`, 7117 gametics in
2442 realtics), each ending where the table says. The corpus outputs are
those of the last run, after that change (bat and busybox64u import
`FreeSid` and its neighbours, which round 3 added); all three corpus runs
of the second sitting gave the same stdout, stderr and exit for every
program.

## Chocolate Doom and the debug engine

The debug-engine run (`targets/chocolate-doom/20261207T115229Z-minwine`)
timed out after 300 s with no output. It was not stuck: a second debug run
was sampled with `perf record -t` on the guest's main thread (99.7% of a
CPU), and the time was in the host's GDI blits (`gdi::blit::gather`,
`gdi::blit::apply`, `gdi::format::get`/`put`) and SipHash lookups of a
`HashMap<i32, Vec<u32>>`, unoptimized. The `--release` run passes in
2439 realtics (about 70 s); Proton's reference runs in Task 45 took 242 to
245 realtics. The script's 300 s timeout is not met by a debug engine.

## Files

- `targets/<id>/<run>/`: `metadata.json`, `result.json`,
  `runs/<run>/{stdout,stderr}`.
- `corpus/corpus-<name>/{stdout,stderr,exit}`.
