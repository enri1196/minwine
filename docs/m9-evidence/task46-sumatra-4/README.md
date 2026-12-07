# M9 Task 46 follow-up, fourth part: SHAddToRecentDocs and SumatraPDF's end state (D748)

Runs of 2026-12-07 (UTC), on `master` at `8dc703cb` with this follow-up's
working tree (each run's `metadata.json` names the commit and the hash of
the worktree's diff of tracked files, `3dd8d1e6…` for every run here; the
tree changed afterwards only by `cargo fmt`, documentation and this
folder). D748 records `SHAddToRecentDocs` writing a real shell link
([MS-SHLLINK]) into the Recent folder, the user's decision of 2026-12-07.
Targets were run with `cargo xtask targets run <id> --engine minwine` (the
release engine, D741; D733's owned headless sway, SDL's `dummy` audio
driver), each from fresh staging, after `cargo xtask guest-dlls --release`
and `cargo build --release -p cli`. Each copied run has its
`metadata.json`, `result.json` and each run's `stdout`, `stderr` and
`lookup-misses` (D745), with the launched second instance's
`launched-stdout`, `launched-stderr` and `launched-lookup-misses` where
the script launches one, unedited, under `targets/<id>/<run>/`.

## Rounds

| Round | Run | Stop before | Implemented | Result |
|---|---|---|---|---|
| 0 | `docs/m9-evidence/task46-sumatra-3/` `20261207T170914Z-minwine` | `gui`: the static import `shell32.dll!SHAddToRecentDocs` (`AddPathToRecentDocs` from `LoadDocumentFinish`) | D748: `SHAddToRecentDocs`, `shell::lnk` | `bench` passes; `gui` fails |
| 1 | `targets/sumatrapdf/20261207T173545Z-minwine` | none | — | `bench` **passes**; `gui` **passes** |
| repeat | `targets/sumatrapdf/20261207T173606Z-minwine` (fresh staging, kept with `--keep` to read the links) | none | — | both **pass** |
| repeat | `targets/sumatrapdf/20261207T173622Z-minwine` (fresh staging) | none | — | both **pass** |

One round was enough: with `SHAddToRecentDocs` the `gui` run reaches its
end state, and the loop stopped there.

## Round 1: SumatraPDF's end state

Every check of `tests/targets/sumatrapdf/case.txt` passes in the three
runs:

- `bench`: `page count: 3`, three `pageload` and three `pagerender`
  lines, `Finished (in 8.66 ms): fixture-a.pdf` (8.69 and 8.70 ms in the
  repeats), exit 1 (D732);
- `gui`: the window, PgDn, the second instance launched with fixture B
  ends 1 within 5 s (30 ms in round 1; D734), Ctrl+Q, exit 0, and the
  settings file the program writes lists `FilePath = …fixture-a.pdf` and
  `FilePath = …fixture-b.pdf` in its `FileStates`, with `PageNo = 3`.

The links themselves (the kept staging of `20261207T173606Z`, read with a
throwaway parser written from MS-SHLLINK §2, not committed): the prefix
user's `AppData\Roaming\Microsoft\Windows\Recent` holds
`fixture-a.pdf.lnk` and `fixture-b.pdf.lnk`, nothing else. `fixture-a`'s
is 413 bytes: `HeaderSize` 0x4C, the `LinkCLSID`, `LinkFlags` 0x92
(`HasLinkInfo`, `HasWorkingDir`, `IsUnicode`), `FileAttributes` 0x20,
`FileSize` 1218 (the fixture's), `ShowCommand` 1; a 151-byte LinkInfo with
`LinkInfoHeaderSize` 0x1C, `VolumeIDAndLocalBasePath`, a 17-byte VolumeID
(`DRIVE_FIXED`, minwine's volume serial, an empty label),
`LocalBasePath` the staged fixture's full `Z:\…\app\fixture-a.pdf` path,
an empty `CommonPathSuffix`; `WORKING_DIR` the staged `…\app` folder; the
terminal block. SumatraPDF calls `SHAddToRecentDocs(SHARD_PATH, path)`
(`SHARD_PATHW`) once per loaded document (`AddPathToRecentDocs`,
`src/utils/WinUtil.cpp` at `3.6.1rel`), so the second instance's hand-over
of fixture B adds the second link through the first instance.

## The lookup-miss log (D745)

Every SumatraPDF run here names, in `bench`, `gui` and the launched
instance's log alike, the same 38 lookups as round 0's final run
(`docs/m9-evidence/task46-sumatra-3/`, files compared without their `pid`
prefixes): kernelbase's locale-name functions, `SetProcessDEPPolicy`,
`GetProcessInformation`, `SetProcessMitigationPolicy`,
`NtSetInformationProcess`, the gesture functions, uxtheme's, dwmapi's,
dbghelp's crash-handler set and `GetCurrentPackageInfo`. None stopped a
run, and no new lookup failed. Notepad++'s log has its 21 lines, Chocolate
Doom's 6.

## Rechecks

- Notepad++ 8.9.9, `targets/notepad-plus-plus/20261207T173624Z-minwine`:
  **pass** (`edit`: the launched instance ended 0, `fixture-a.txt` equal
  to `expected-a.txt`, both files in `session.xml`, exit 0).
- Chocolate Doom 3.1.1, `targets/chocolate-doom/20261207T173634Z-minwine`:
  **pass** (`timedemo`: `timed 7117 gametics in 219 realtics`, exit 255).

## Native runs

None was made (none is authorised). D748 §9 lists what one would settle:
a Windows-written Recent link compared byte for byte with minwine's for
the same file (`LinkFlags`, the ID list, the ExtraData blocks,
`LinkInfoHeaderSize`), the link's name and the collision rule, whether a
directory, an `.exe` and a missing file get a link, where
`FTA_NoRecentDocs` is read, what a NULL `pv` deletes, and whether the
last error changes. `t46_recent_docs` is the case such a run would check.

## Checks

| Command | Exit |
|---|---|
| `cargo xtask decisions --index`, `--check` | 0, 0 |
| `cargo fmt --all -- --check`, and with `--manifest-path guest-dlls/Cargo.toml` | 0, 0 |
| `cargo clippy -p shell -p nt-types --all-targets -- -D warnings` | 0 |
| `cargo clippy --manifest-path guest-dlls/Cargo.toml --target x86_64-unknown-linux-gnu -p shell32 -p guest-common -- -D warnings` | 0 |
| `cargo test -p shell`, `cargo test -p nt-types` (116 passed, 10 of them `tests/lnk.rs`) | 0, 0 |
| `cargo xtask guest-dlls`, `guest-dlls --release`, `guest-progs` | 0, 0, 0 |
| `cargo xtask check-guest-binaries`, `check-guest-unsafe`, `check-lints` | 0, 0, 0 |
| `cargo xtask api-status --write`, `--check`, `--strict` | 0, 0, 0 |
| the ledger regenerated per `docs/m9-ledger.awk` (one row changes: `shell32.dll SHAddToRecentDocs`, `T46`, `M9-bounded`, `t46-recent`) | errors 0 |
| `cargo xtask conformance t46_recent_docs t46_capi_hash t46_dlls t46_gdiplus t46_lookup_misses t46_step2 t46_trust m9_known_folders m9_shell_idlist shell_argv_drop shell_selfcheck` | 0 |
| `cargo xtask conformance --repeat 3 t46_recent_docs` | 0 |
| `cargo xtask conformance --corpus` (`corpus-curl`, `corpus-gojq` excluded, `needs M11`) | 0 |

Logs: `target/m9/task-46/recent/` (not committed).

## Files

- `targets/sumatrapdf/<run>/`, `targets/notepad-plus-plus/<run>/` and
  `targets/chocolate-doom/<run>/`: `metadata.json`, `result.json`,
  `runs/<run>/{stdout,stderr,lookup-misses}` and, for a launched second
  instance, `runs/<run>/launched-{stdout,stderr,lookup-misses}`.
