# M9 release exceptions (Task 47, D828)

What M9 closes with that is not `tested`: the rows of `docs/m9-api-scope.tsv`
an M9 task owns that stay missing, `wontfix` or partial, and the private
bridges that stay partial. Nothing here is a success stub: a missing row
binds to the loader's failing thunk (D89), and a partial row's limits are
in its `api/status.txt` comment.

The ledger is generated (`cargo xtask api-status --write`) and checked
(`--check`, `--strict`); the lists below are its filters at D828. To
recompute one, for example the partial M9 rows:

```sh
awk -F'\t' '$7 == "M9" && $5 == "partial"' docs/m9-api-scope.tsv
```

## 1. M9-bounded rows that stay missing (14)

The user's decision 1 of 2026-12-12 (D828): they keep their `later` target,
and their owner task keeps them.

| DLL | Export | Owner | Family | Why it stays |
|---|---|---|---|---|
| ucrtbase.dll, api-ms-win-crt-private-l1-1-0.dll | `_o___p__acmdln` | T46 | target-blockers | `_o_` alias; no target imports it; the plain export is `tested` |
| ucrtbase.dll, api-ms-win-crt-private-l1-1-0.dll | `_o__ismbblead` | T46 | target-blockers | as above |
| ucrtbase.dll, api-ms-win-crt-private-l1-1-0.dll | `_o__strlwr` | T46 | target-blockers | as above |
| ucrtbase.dll, api-ms-win-crt-private-l1-1-0.dll | `_o__strupr` | T46 | target-blockers | as above |
| ucrtbase.dll, api-ms-win-crt-private-l1-1-0.dll | `_o__wrename` | T46 | target-blockers | as above |
| ucrtbase.dll, api-ms-win-crt-string-l1-1-0.dll | `_wctype` | T46 | target-blockers | a data export (the reference marks it `data`); no target imports it |
| setupapi.dll | `pSetupGetIndirectStringsFromDriverInfo` | T41 | ui-language-mui-resources | private setupapi helper; no target reaches it |
| setupapi.dll | `pSetupLoadIndirectString` | T41 | ui-language-mui-resources | as above |

Each DLL/export pair is one row: 10 `_o_` alias rows, 2 `_wctype` rows and
2 setupapi rows.

## 2. Rows kept `wontfix` (22)

The user's decision 2 of 2026-12-12 (D828) kept these as they are.

| DLL | Exports | Owner | Decision |
|---|---|---|---|
| bcrypt.dll | `GetAsymmetricEncryptionInterface`, `GetCipherInterface`, `GetHashInterface`, `GetRngInterface`, `GetSecretAgreementInterface`, `GetSignatureInterface` | T39 | D639: build 26100's bcrypt.dll does not export them (native run r1 of m9_bcrypt_config_probe) |
| kernel32.dll | `GetConsoleInputWaitHandle`, `OpenConsoleW` | T40 | console internals no console program reaches (`api/scope.txt`'s console `wontfix` rule) |
| kernel32.dll | `IsValidUILanguage` | T41 | D667 item 1: build 26100 does not export it (native run r1 of m9_uilang_probe) |
| ntdll.dll | `LdrAccessOutOfProcessResource`, `LdrAlternateResourcesEnabled` | T41 | D667 item 1: not exported by build 26100 |
| ntdll.dll | `LdrRscIsTypeExist`, `LdrSetMUICacheType`, `NtGetMUIRegistryInfo`, `ZwGetMUIRegistryInfo`, `RtlpGetSystemDefaultUILanguage`, `RtlpGetUserOrMachineUILanguage4NLS`, `RtlpQueryDefaultUILanguage`, `RtlpRefreshCachedUILanguage`, `RtlpSetPreferredUILanguages`, `RtlpSetUserPreferredUILanguages`, `RtlpVerifyAndCommitUILanguageSettings` | T41 | D668 item 6: no public declaration, and native runs r1 and r2 of m9_uilang_probe fix no ABI or behaviour |

Also kept as they are, outside the ledger's M9 rows: `ZwAlertThread` and
`ZwTestAlert` (not exported, D246; `--check`'s Zw alias rule names them as
its only exceptions) and `KiUserApcDispatcher` (minwine delivers APCs
through its callback bridge, D245, D249).

## 3. Partial M9 rows (1,635)

`partial` M9 rows by family and owner. Each row's `api/status.txt` comment
says what it does and does not do, and which decision or native run backs it.
No M9 row is `stub` or `missing`.

| Family | Owner | Rows |
|---|---|---:|
| target-blockers | T46 | 314 |
| registry-win32 | T19 | 233 |
| com-apartments-factories | T21 (189), T34 (2) | 191 |
| crt-process | T42 | 124 |
| ui-language-mui-resources | T41 | 64 |
| dpi-monitors-resize | T25 | 61 |
| registry-nt | T19 | 58 |
| focus-clipboard-cursor-popups | T26 | 54 |
| manifests-actctx | T20 | 52 |
| pipes-named-anonymous | T15 | 50 |
| timers-scheduler | T08 | 47 |
| sent-messages-msgwait | T23 | 40 |
| com-bstr-variant | T21 | 32 |
| winmm-waveout-timers | T33 | 31 |
| window-class-queue-core | T04 | 28 |
| directory-notifications | T16 | 22 |
| known-folders-path-helpers | T22 | 20 |
| gdi-clear-blit | T24 | 19 |
| mouse-cursor-raw-input | T28 | 19 |
| winmm-midi-no-device | T33 | 19 |
| createprocess-lifecycle | T14 | 18 |
| gdi-text-fonts | T26 | 16 |
| paint-lifecycle | T24 | 13 |
| crt-conio | T40 | 12 |
| ime-imm32 | T27 | 12 |
| user32-drawing-helpers | T26 | 11 |
| apc-alertable | T07 | 9 |
| xaudio2-faudio-facade | T34 | 8 |
| comctl32-targets | T26 | 7 |
| user32-dialogs-messagebox | T26 | 7 |
| bcrypt-asymmetric-agreement | T38 | 6 |
| bcrypt-config-providers | T39 | 6 |
| copy-progress-sparse | T17 | 5 |
| dpi-shcore | T25 | 5 |
| overlapped-win32 | T11 | 5 |
| user32-menus | T26 | 4 |
| bcrypt-object-random | T35 | 3 |
| keyboard-unicode | T27 | 3 |
| iocp-threadpool-io | T12 | 2 |
| mmdevapi-wasapi-shared | T32 | 2 |
| comctl32-trackmouseevent | T28 | 1 |
| ole-drag-drop-desktop | T26 | 1 |
| user32-scroll-list-combo | T26 | 1 |

## 4. Private bridges that stay partial (2 of 13)

From `docs/m9-private-bridges.tsv`; the other 11 are `tested`.

| Bridge | Owner | Why partial |
|---|---|---|
| audio-service-bridge | T31 | the physical-device path is Task 48's (D530) |
| xaudio2-service-bridge | T34 | its physical-audio items are Task 48's |

## 5. Absent DLLs

`normaliz.dll` (5 exports) and `wldap32.dll` (245) are D735's absent DLLs (`docs/absent-dlls.txt`): present in System32 so
that a load succeeds as on Windows, with no export minwine implements.
Their rows are `later` and post-M9. `opengl32.dll` (368) was the third when
M9 closed; since D1087 it is Mesa's, and its rows are post-M9 still.

## 6. Evidence rows left post-M9

Rows better than `missing` whose target is `later`, M10 or M11 each have a
named post-M9 rule in `docs/m9-scope-rules.tsv` (D828; the ledger refuses
one under the `post-tracked` catch-all). Among them:

- D181's P3 CRT rows implemented before M9 (`_get_narrow_winmain_command_line`,
  `_get_wide_winmain_command_line`, `_get_terminate`, `set_terminate`,
  `_lock_locales`, `_unlock_locales`, `___lc_locale_name_func`,
  `__pctype_func`, vcruntime140's purecall handlers and `set_unexpected`)
  are owned by `m11-steam-gow-runtime`; vcruntime140's `wcschr`,
  `wcsrchr` and `wcsstr` by `m10-dxvk-target`. Their targets stay `later`.
- The api-ms-win-downlevel-version contract rows of D181's version
  functions are `later`-tier rows under `earlier-contracts-later-tier`.
- wsock32's forwarders (D801) are M11 rows under `m11-wsock32`.

## 7. What the M9 targets ask for at run time

The last Task 46 runs' lookup-miss logs (D745,
`docs/m9-evidence/task46-sumatra-4/` and `task46-openttd/`) name no M9-target
row. Their misses (dbghelp, dwmapi, uxtheme, the touch and gesture calls,
`SetProcessMitigationPolicy`, the `*Ex` locale calls of kernelbase, `wine_get_version`)
are post-M9 rows or names minwine does not track, and every target passes
with them.
