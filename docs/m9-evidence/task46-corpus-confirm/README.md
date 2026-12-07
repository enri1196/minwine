# M9 Task 46: corpus confirmation runs (D742)

Runs of 2026-12-07 (UTC), on `master` at `87415b7f` (Task 46 step 2)
with this change's working tree: `tests/corpus/manifest.txt` without the
seven tags and the conformance runner's new `--keep-prefix` flag. No
engine, guest DLL or test-program code differs from `87415b7f`. Host:
Linux 7.3.6-3-cachyos, rustc 1.100.1. Engine: the debug build
`target/debug/minwine`, as `cargo xtask conformance` builds and runs it;
guest DLLs from `cargo xtask guest-dlls` (debug). The corpus binaries were
checked against `tests/corpus/manifest.txt` with `sha256sum -c` before the
runs (all 25 entries OK), and the runner checks each staged file again.

The user's decision of 2026-12-07: each of the eight programs three times
from a fresh prefix and once in a retained prefix, with its approved case
(`tests/conformance/corpus-<name>`: arguments, inputs, companions and
goldens unchanged); if every run of a program passes, its tag goes.

## How the runs were made

Every run is `cargo xtask conformance <case>`: the runner stages the
case, runs minwine and compares exit, stdout, stderr (minwine's own
`minwine: ` lines dropped) and the work tree with the case's `expected/`
files, and fails on any process left behind. The runner skips a case whose
manifest entry has a `needs=` milestone after M8 even when the case is
named, so the tags were dropped from the manifest first (the edit this
change keeps).

- **Fresh prefix**: what the runner does by default. Before each run it
  deletes `target/conformance/<case>/prefix` and the work directory,
  creates the prefix with only `drive_c/app`, copies the program and its
  companions there after checking their SHA-256 against the manifest, and
  copies the case's inputs into a new work directory. minwine creates the
  rest of the prefix (registry hives, `drive_c/Windows`, `Users`, ...) on
  that run.
- **Retained prefix**: `cargo xtask conformance --keep-prefix <case>`,
  right after the third fresh run. The runner does not delete the prefix,
  so minwine runs in the one the third fresh run created and left
  (registry hives, profile folders, `run/`, the share catalog), with the
  program restaged over itself and a new work directory with the inputs.
  `prefix-birth.txt` shows, for each case, the prefix and
  `registry/machine.hive` created during the third fresh run and still in
  place after the retained run.

`confirm_runs.sh` is the exact script, run from the repository root as

```sh
docs/m9-evidence/task46-corpus-confirm/confirm_runs.sh docs/m9-evidence/task46-corpus-confirm \
  corpus-fd corpus-7za corpus-busybox corpus-bat corpus-lz4 corpus-ninja corpus-python corpus-rg
```

For each run it keeps the runner's output (`<case>/<run>/runner.txt`),
minwine's raw `stdout` and `stderr` as the runner saved them, and the
SHA-256 of every file the run left in its work directory (`work.sha256`).
`runs.txt` has case, run, runner exit code and wall time in milliseconds.

## Results

Verdict is the runner's line (`<case>: ok`); the runner's exit code is 0
in every row. Exit is the program's exit code: the runner compared it with
the case's `expected/exit`, which is 0 for all eight. Duration is the wall
time of the whole `cargo xtask conformance` command (cargo's up-to-date
check of `cli`, staging, the run and the comparison). stderr is empty in
all 32 runs, and stdout equals `expected/stdout` byte for byte in all 32.

| Program | Case | Run | Prefix | Verdict | Exit | Duration (ms) |
|---|---|---|---|---|---|---|
| fd | `corpus-fd` | fresh1 | fresh | ok | 0 | 1115 |
| fd | `corpus-fd` | fresh2 | fresh | ok | 0 | 503 |
| fd | `corpus-fd` | fresh3 | fresh | ok | 0 | 502 |
| fd | `corpus-fd` | retained | retained | ok | 0 | 481 |
| 7za | `corpus-7za` | fresh1 | fresh | ok | 0 | 501 |
| 7za | `corpus-7za` | fresh2 | fresh | ok | 0 | 491 |
| 7za | `corpus-7za` | fresh3 | fresh | ok | 0 | 501 |
| 7za | `corpus-7za` | retained | retained | ok | 0 | 471 |
| busybox64u | `corpus-busybox` | fresh1 | fresh | ok | 0 | 610 |
| busybox64u | `corpus-busybox` | fresh2 | fresh | ok | 0 | 613 |
| busybox64u | `corpus-busybox` | fresh3 | fresh | ok | 0 | 611 |
| busybox64u | `corpus-busybox` | retained | retained | ok | 0 | 591 |
| bat | `corpus-bat` | fresh1 | fresh | ok | 0 | 756 |
| bat | `corpus-bat` | fresh2 | fresh | ok | 0 | 755 |
| bat | `corpus-bat` | fresh3 | fresh | ok | 0 | 554 |
| bat | `corpus-bat` | retained | retained | ok | 0 | 734 |
| lz4 | `corpus-lz4` | fresh1 | fresh | ok | 0 | 178 |
| lz4 | `corpus-lz4` | fresh2 | fresh | ok | 0 | 180 |
| lz4 | `corpus-lz4` | fresh3 | fresh | ok | 0 | 179 |
| lz4 | `corpus-lz4` | retained | retained | ok | 0 | 159 |
| ninja | `corpus-ninja` | fresh1 | fresh | ok | 0 | 158 |
| ninja | `corpus-ninja` | fresh2 | fresh | ok | 0 | 159 |
| ninja | `corpus-ninja` | fresh3 | fresh | ok | 0 | 160 |
| ninja | `corpus-ninja` | retained | retained | ok | 0 | 137 |
| python | `corpus-python` | fresh1 | fresh | ok | 0 | 683 |
| python | `corpus-python` | fresh2 | fresh | ok | 0 | 659 |
| python | `corpus-python` | fresh3 | fresh | ok | 0 | 661 |
| python | `corpus-python` | retained | retained | ok | 0 | 637 |
| rg | `corpus-rg` | fresh1 | fresh | ok | 0 | 321 |
| rg | `corpus-rg` | fresh2 | fresh | ok | 0 | 312 |
| rg | `corpus-rg` | fresh3 | fresh | ok | 0 | 313 |
| rg | `corpus-rg` | retained | retained | ok | 0 | 301 |

All 32 runs pass. python had no tag (D576 removed its `needs=M9` when
Task 35 made it pass) and is confirmed with the others.

## The normal runner afterwards

With the tags gone, the corpus run takes the seven programs like any other
case:

- `conformance-corpus.txt`: `cargo xtask conformance --corpus`, exit 0.
  17 cases ok; corpus-curl and corpus-gojq `excluded, needs M11`; no
  eligibility gap.
- `conformance-corpus-repeat20.txt`: `cargo xtask conformance --corpus
  --repeat 20`, exit 0 after 91 s: each of the 17 cases ok 20 times in a
  row, each run from a fresh prefix.

## `--release`

The conformance runner has no release mode: it builds `cli` in the debug
profile and runs `target/debug/minwine`. No run here comes near the
runner's 60 s case limit (the slowest command took 1.1 s), so a release
engine would only make the runs faster. It was not used.
