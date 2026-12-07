# M9 Task 46 follow-up, second part: the lookup-miss log and GDI+'s caption set (D745, D746)

Runs of 2026-12-07 (UTC), on `master` at `d52c2327` with this follow-up's
working tree (each run's `metadata.json` names the commit and the hash of
the worktree's diff of tracked files). D745 records the lookup-miss log;
D746 the five gdiplus functions. Targets were run with `cargo xtask
targets run sumatrapdf --engine minwine` (the release engine, D741; D733's
owned headless sway, null audio drivers), each from fresh staging, after
`cargo xtask guest-dlls --release` and `cargo build --release -p cli`.
Each copied run has its `metadata.json`, `result.json` and each run's
`stdout`, `stderr` and `lookup-misses` (D745: the runner now sets
`MINWINE_LOOKUP_MISSES` for every program), unedited, under
`targets/sumatrapdf/<run>/`.

## Rounds

| Round | Run | Stop before | Implemented | Result |
|---|---|---|---|---|
| 0 | `docs/m9-evidence/task46-gdiplus/` `20261207T160617Z-minwine` | `gui`: `gdiplus.dll!GdipCreatePen1`, a delay-load miss (shown then only as `unhandled exception 0xC06D007F`) | D745 (the miss log), D746 (`GdipCreatePen1`, `GdipScaleWorldTransform`, `GdipTranslateWorldTransform`, `GdipFillEllipseI`, `GdipDrawRectangleI`, the world transform) | `bench` passes; `gui` fails |
| 1 | `20261207T163802Z-minwine` | `gui`: after the window, the caption and PgDn, the static import `advapi32.dll!CryptCreateHash` (D54's thunk line, exit 2 = STATUS_NOT_IMPLEMENTED's low byte) | nothing: a tier conflict (below) | `bench` **passes**; `gui` fails |
| final | `20261207T164421Z-minwine` (fresh staging, the final tree) | as round 1, the same miss log | — | `bench` **passes**; `gui` fails |

The loop stopped after one round, at the brief's "tier conflict" rule.

## Round 1: the caption draws; the next stop is CryptoAPI hashing

With D746's functions the `gui` run gets past `src/Caption.cpp`'s
`DrawCaptionButton`: `wait-window *SumatraPDF*` matches the window and
the PgDn key is delivered (`result.json` steps). No gdiplus lookup failed
in either round (the `gui` run's `lookup-misses` names no `gdiplus.dll`
function). The process then ends with

```
minwine[guest]: advapi32.dll!CryptCreateHash is not implemented: terminating with STATUS_NOT_IMPLEMENTED
```

before the `launch` step, so the second instance never starts and the
settings file is the start-up one (no `FileStates`).

`CryptCreateHash` is a static import of the executable from advapi32
(a D54 thunk, so this stop is named on stderr, not in the miss log). In
SumatraPDF's source at `3.6.1rel` its callers are in
`src/utils/CryptoUtil.cpp`: `CalcDigestWin`, behind `CalcMD5Digest`,
`CalcSHA1Digest` and `CalcSHA2Digest`
(`CryptAcquireContextW(..., CRYPT_VERIFYCONTEXT)`, `CryptCreateHash`,
`CryptHashData`, `CryptGetHashParam(HP_HASHSIZE, HP_HASHVAL)`,
`CryptDestroyHash`, `CryptReleaseContext`), and `VerifySHA1Signature`
(the update check's signature, with `CryptImportKey`). `CalcMD5Digest` is called by
`src/FileThumbnails.cpp` `GetThumbnailPathTemp` (a document's thumbnail
file is named after the MD5 of its path: `FileHistory.cpp`, `HomePage.cpp`
and `LoadThumbnail`/`HasThumbnail`) and by `src/AppTools.cpp`
`Md5OfAppExe`. The first is what an open document reaches.

**A tier conflict.** advapi32's CryptoAPI is implemented only for random
numbers (D738 item 6: `CryptAcquireContextA/W`, `CryptGenRandom`,
`CryptReleaseContext`), and D738 says "hashing stays M11" (D179's
footnote). `docs/m9-api-scope.tsv` has `advapi32.dll CryptCreateHash`
`later`/`POST` (`tier-default-post-m9`). Moving CryptoAPI's MD5 (and SHA-1)
hashing into M9 for SumatraPDF is the user's decision; the smallest set
is `CryptCreateHash` (`CALG_MD5` for the thumbnail path), `CryptHashData`,
`CryptGetHashParam` (`HP_HASHSIZE`, `HP_HASHVAL`) and `CryptDestroyHash`
over a verification context, the digests from `crates/cng`'s hash code
(bcrypt's MD5 and SHA-1 already exist, Task 36).
The next stop after that is unknown until a run.

## The lookup-miss log in the runs (D745)

Both runs of each round write `runs/<run>/lookup-misses`; `result.json`
names them (`lookup_misses`). The `gui` run's 38 misses are the
program's probes, each once: kernelbase's locale-name functions
(`CompareStringEx`, `LCIDToLocaleName`, ...; probed by name in
kernelbase), `SetProcessDEPPolicy`, `GetProcessInformation`,
`SetProcessMitigationPolicy`, `NtSetInformationProcess`, the gesture
functions, uxtheme (`IsAppThemed`, `IsThemeActive`,
`IsThemeBackgroundPartiallyTransparent`, `OpenThemeDataForDpi`, ordinals
135 and 106), dwmapi's `DwmIsCompositionEnabled`, `DwmDefWindowProc`,
`DwmGetWindowAttribute`, dbghelp's crash-handler set
(`MiniDumpWriteDump`, `SymInitializeW`, `StackWalk64`, ...) and
`GetCurrentPackageInfo`. None of them stopped the run; SumatraPDF falls
back when each is NULL. The same 38 lines appear in the `bench` run and
in the final run (the file compared without its `pid` prefixes). None of
these lines reached stderr, which is unchanged apart from D735's
absent-DLL line, which left it.

## Captured output unchanged (D745's proof)

- `cargo xtask conformance --corpus`: exit 0, every eligible corpus case
  ok (`corpus-curl` and `corpus-gojq` excluded, `needs M11`, as before).
- `cargo xtask conformance gdi_display gdi_draw gdi_draw_selfcheck
  gdi_font_enum gdi_glyph gdi_glyph_selfcheck k32_delay k32_selfcheck
  m9_delayload m9_gdi ntdll_m4 png_icons png_icons_oracle t46_dlls
  t46_gdiplus t46_lookup_misses t46_step2 t46_trust`: exit 0, all ok.
  `t46_dlls`' stderr is now empty: D735's line for its `winspool.drv`
  lookups moved to the miss log.
- `cargo xtask conformance --repeat 3 t46_gdiplus t46_lookup_misses`: ok.
- The new case `t46_lookup_misses` names misses by name, by ordinal and in
  an absent DLL, once each, in its log file, with nothing on stderr.

## Native runs

None was made (none is authorised). D746's inferred rules (the identity
start, `InvalidParameter` for a bad order or a non-finite factor, a
non-World pen not transformed, the mitred and centred outline, empty
sizes, a singular transform drawing nothing) wait for one behind
`t46_gdiplus`; D745 has no Windows counterpart.

## Checks

| Command | Exit |
|---|---|
| `cargo xtask decisions --index`, `--check` | 0, 0 |
| `cargo fmt --all`, and with `--manifest-path guest-dlls/Cargo.toml` | 0, 0 |
| `cargo clippy -p gdi -p gdiplus -p nt-types -p runtime -p cli -p xtask --all-targets -- -D warnings` | 0 |
| `cargo clippy --manifest-path guest-dlls/Cargo.toml --target x86_64-unknown-linux-gnu -p gdiplus -p guest-common -- -D warnings` | 0 |
| `cargo test -p gdi -p gdiplus -p nt-types -p runtime -p cli -p xtask` | 0 |
| `cargo xtask guest-dlls`, `guest-dlls --release`, `guest-progs` | 0, 0, 0 |
| `cargo xtask check-guest-binaries`, `check-guest-unsafe`, `check-lints` | 0, 0, 0 |
| `cargo xtask api-status --write`, `--check --strict` | 0, 0 |
| the ledger regenerated per `docs/m9-ledger.awk` | errors 0 |
| `cargo xtask conformance --corpus` | 0 |
| `cargo xtask conformance` (the 18 cases above), `--repeat 3 t46_gdiplus t46_lookup_misses` | 0, 0 |

## Files

- `targets/sumatrapdf/<run>/`: `metadata.json`, `result.json`,
  `runs/<run>/{stdout,stderr,lookup-misses}`.
