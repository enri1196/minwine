# M9 Task 46 follow-up, third part: CryptoAPI hashing and SumatraPDF's next stop (D747)

Runs of 2026-12-07 (UTC), on `master` at `df7d2328` with this follow-up's
working tree (each run's `metadata.json` names the commit and the hash of
the worktree's diff of tracked files). D747 records CryptoAPI hashing
(`CryptCreateHash`, `CryptHashData`, `CryptGetHashParam`,
`CryptDestroyHash`; MD5 and SHA-1 on every verification context, SHA-256
on a `PROV_RSA_AES` one), the user's decision of 2026-12-07. Targets were
run with `cargo xtask targets run <id> --engine minwine` (the release
engine, D741; D733's owned headless sway, null audio drivers), each from
fresh staging, after `cargo xtask guest-dlls --release` and `cargo build
--release -p cli`. Each copied run has its `metadata.json`, `result.json`
and each run's `stdout`, `stderr` and `lookup-misses` (D745), unedited,
under `targets/<id>/<run>/`.

## Rounds

| Round | Run | Stop before | Implemented | Result |
|---|---|---|---|---|
| 0 | `docs/m9-evidence/task46-gdiplus-2/` `20261207T164421Z-minwine` | `gui`: the static import `advapi32.dll!CryptCreateHash` (`CalcDigestWin` behind `CalcMD5Digest`, the thumbnail file's name) | D747: the four hashing functions, `cng::capi::Hashes` | `bench` passes; `gui` fails |
| 1 | `targets/sumatrapdf/20261207T170313Z-minwine` | `gui`: after the window, PgDn and the first settings save, the static import `shell32.dll!SHAddToRecentDocs` (D54's thunk line, exit 2 = STATUS_NOT_IMPLEMENTED's low byte) | nothing: post-M9 in the ledger, a scope decision (below) | `bench` **passes**; `gui` fails |
| final | `targets/sumatrapdf/20261207T170914Z-minwine` (fresh staging, the final tree) | as round 1, the same miss log | — | `bench` **passes**; `gui` fails |

The loop stopped after one round, at the brief's rule for anything
post-M9 in the ledger.

## Round 1: hashing works; the next stop is `SHAddToRecentDocs`

With D747's functions the `gui` run gets past `CalcMD5Digest`: the
settings file the program saves (`SaveSettings` on its standard output)
now has a `FileStates` entry for fixture A, which round 0's never had
(`file-line ... *FilePath = *fixture-a.pdf` passes; round 0's run ended
with the start-up settings). The process then ends with

```
minwine[guest]: shell32.dll!SHAddToRecentDocs is not implemented: terminating with STATUS_NOT_IMPLEMENTED
```

so the second instance's hand-over finds no live first instance (the
`launched-exit 1 5` check: "the launched process did not end") and no
PgDn reaches a page (`PageNo = 3` fails, as does fixture B's `FilePath`).

`SHAddToRecentDocs` is a static import of the executable from shell32. In
SumatraPDF's source at `3.6.1rel`, `src/utils/WinUtil.cpp`
`AddPathToRecentDocs` calls `SHAddToRecentDocs(SHARD_PATH, pathW)` (the
Unicode build's `SHARD_PATHW`), and `src/SumatraPDF.cpp`
`LoadDocumentFinish` calls it for every document loaded ("Add the file
also to Windows' recently used documents"), guarded only by
`CanAccessDisk()` (true without `sumatrapdfrestrict.ini`), plugin mode
and stress testing. Every GUI run that opens a document reaches it.

**A scope decision.** `docs/m9-api-scope.tsv` has `shell32.dll
SHAddToRecentDocs` `later`/`POST` (`tier-default-post-m9`). D325 listed it
among shell32's imported-only names "for Task 46 to find and close (or to
move into a task by a new entry)", and rules out "a shell32 or shlwapi
export that returns success without doing the work". On Windows
(Learn, `SHAddToRecentDocs`, retrieved 2026-12-07) the function returns
nothing; it adds a shortcut to the user's Recent folder
(`FOLDERID_Recent`, `%APPDATA%\Microsoft\Windows\Recent`, which minwine's
known-folder table already names) and updates the application's Jump
List, and a file type's `NoRecentDocs` value suppresses it. minwine has no
shell links (`.lnk`, IShellLink) and no Jump Lists. The options for the
user:

1. Implement it: write a `.lnk` shell link ([MS-SHLLINK]) for the path in
   the Recent folder (a link writer is new code; no IShellLink object is
   needed for `SHARD_PATHA/W`), with Jump Lists left out as a limit; the
   other `SHARD_*` forms refused or limited.
2. A recorded `stub` (invariant 5 allows one a target needs, with its
   reason in `api/status.txt`) that does nothing: it needs a new decision
   amending D325's rule against success without the work.
3. Leave it post-M9 and accept that SumatraPDF's `gui` run cannot pass in
   M9.

What follows `SHAddToRecentDocs` is unknown until a run.

## The lookup-miss log (D745)

Both runs of each round write `runs/<run>/lookup-misses`. The `bench` and
`gui` runs of round 1 and the final run each name the same 38 lookups as
round 0's final `gui` run (`docs/m9-evidence/task46-gdiplus-2/`, files
compared without their `pid` prefixes): kernelbase's locale-name
functions, `SetProcessDEPPolicy`, `GetProcessInformation`,
`SetProcessMitigationPolicy`, `NtSetInformationProcess`, the gesture
functions, uxtheme's, dwmapi's, dbghelp's crash-handler set and
`GetCurrentPackageInfo`. None stopped the run. `SHAddToRecentDocs` is a
static import (a D54 thunk), so it is named on stderr, not in the log.

## Notepad++ (advapi32 changed)

`targets/notepad-plus-plus/20261207T170915Z-minwine`, the final tree:
**pass** (`edit` run: the launched instance ended 0, `fixture-a.txt` equal
to `expected-a.txt`, both files in `session.xml`, exit 0). Notepad++ 8.9.9
imports the same six CryptoAPI functions as SumatraPDF; its 21-line miss
log names no advapi32 function.

## Native runs

None was made (none is authorised). D747's inferred rules (the check
order, `NTE_BAD_UID` for a dead context at `CryptCreateHash`, `NTE_BAD_KEY`
for a key with an unkeyed hash, `HP_HASHVAL` finishing on a size query,
1024 hash objects, a released context's hashes orphaned) wait for one
behind `t46_capi_hash`.

## Checks

| Command | Exit |
|---|---|
| `cargo xtask decisions --index`, `--check` | 0, 0 |
| `cargo fmt --all -- --check`, and with `--manifest-path guest-dlls/Cargo.toml` | 0, 0 |
| `cargo clippy -p cng --all-targets -- -D warnings` | 0 |
| `cargo clippy --manifest-path guest-dlls/Cargo.toml --target x86_64-unknown-linux-gnu -p advapi32 -p guest-common -- -D warnings` | 0 |
| `cargo test -p cng` (607 passed) | 0 |
| `cargo xtask guest-dlls`, `guest-dlls --release`, `guest-progs` | 0, 0, 0 |
| `cargo xtask check-guest-binaries`, `check-guest-unsafe`, `check-lints` | 0, 0, 0 |
| `cargo xtask api-status --write`, `--check --strict` | 0, 0 |
| the ledger regenerated per `docs/m9-ledger.awk` | errors 0 |
| `cargo xtask conformance t46_capi_hash t46_dlls t46_gdiplus t46_lookup_misses t46_step2 t46_trust m9_bcrypt_object m9_registry` | 0 |
| `cargo xtask conformance --repeat 3 t46_capi_hash` | 0 |
| `cargo xtask conformance --corpus` (`corpus-curl`, `corpus-gojq` excluded, `needs M11`) | 0 |

Logs: `target/m9/task-46/capi-hash/logs/` (not committed).

## Files

- `targets/sumatrapdf/<run>/` and `targets/notepad-plus-plus/<run>/`:
  `metadata.json`, `result.json`, `runs/<run>/{stdout,stderr,lookup-misses}`.
