# M9 Task 51: inventory of what encodes Windows 10 22H2 (10.0.19045)

Slice 1 of Task 51 (D587 item 4), taken 2026-11-30 at master `2e51ea5`.
Searched: `19045`, `19041`, `22H2`, `0x4A65`, `CurrentBuild`, `UBR`,
`ReleaseId`, `DisplayVersion`, `ProductName`, `Windows 10`, `BuildLab`,
`NtBuildNumber`, `OS_BUILD`/`OS_MAJOR`/`OS_MINOR`, the `KUSER_SHARED_DATA`
and PEB version offsets, the product type and suite mask, and the
information-class bounds that name a build. Left out by the task's scope:
`docs/m9-evidence/` (history), bcrypt and `crates/cng` (re-based by Tasks 35
and 36, D587 item 3), and numeric look-alikes (collation and math tables,
`0x...19041...` constants).

Classes: **(a)** a value minwine reports or a bound it enforces, to change
(with evidence where marked "r1": the native run of `m9_version_probe`);
**(b)** generated data, to regenerate with its command from native evidence;
**(c)** a decision whose rule names 19045 or Windows 10 behaviour, to audit;
**(d)** history or wording that stays (or changes only as text).

Totals: (a) 31 items, (b) 6 files, (c) 25 decisions to audit, and 26 more
decisions that state a "Windows 10 and later" rule Windows 11 keeps, are
native-run history on other builds, or are bcrypt's (listed under (c) as
unchanged); (d) 10 groups of files.

## (a) Reported values and bounds

| # | Where | What | Source for 26100 |
|---|---|---|---|
| a1 | `crates/nt-types/src/layout.rs` `OS_BUILD` (`OS_MAJOR`, `OS_MINOR`) | 19045; feeds the PEB (`crates/loader/src/process.rs` `peb`), `KUSER_SHARED_DATA` (`kuser_shared_data`), ntdll's `VERSION` (`guest-dlls/ntdll/src/process.rs`: `RtlGetVersion`, `RtlGetNtVersionNumbers` 0xF0004A65, `RtlVerifyVersionInfo`, `RtlGetNtProductType`) and kernelbase's manifest answer for the Windows 10 GUID (`guest-dlls/kernelbase/src/version.rs` `compat`, D314) | r1 `peb-version`, `rtl-*`, `kusd-nt-*` |
| a2 | `guest-dlls/ntdll/src/process.rs` `VERSION` | platform 2, SP 0.0, suite 0x100 (VER_SUITE_SINGLEUSERTS, "as the oracle reports"), product type 1 | client values (D594 item 3); r1 shows Server 2025's |
| a3 | `crates/loader/src/process.rs` `kuser_shared_data` | `NtProductType` 1, `ProductTypeIsValid`, `NativeProcessorArchitecture` 9, `ImageNumberLow/High` 0x8664; `SuiteMask` (0x2D0) is left 0 | r1 `kusd-*`; client product type and suite mask (D594 item 3) |
| a4 | `crates/loader/src/process.rs` `peb` | `OSCSDVersion` 0, `CSDVersion` empty, `OSPlatformId` 2 | r1 `peb-*` |
| a5 | `crates/nt-types/src/layout.rs` `teb::ALLOC_SIZE`, `peb::ALLOC_SIZE`, `process_parameters::SIZE` (D31) | sizes named as 10.0.19045's (TEB 0x1838, PEB 0x7C8, parameters 0x440); allocations are pages, so only the comments and minwine's private TEB slot at 0x1900 (D393) depend on them | r1 `peb-page-last-nonzero` (a bound), structure sizes from published 26100 symbol layouts |
| a6 | `crates/nt-types/src/layout.rs` `ldr_data_table_entry` | 10.0.19045's layout (phnt) | published 26100 layout |
| a7 | `crates/nt-types/src/layout.rs` `kuser_shared_data` | offsets (phnt asserts), `QPC_FREQUENCY_VALUE` 10 MHz "as Windows 10", the 0x720 structure size behind `MINWINE_QPC` at 0xF00 | r1 `kusd-qpc-frequency`, `kusd-page-last-nonzero` |
| a8 | `crates/registry/src/seed.rs` | `CurrentVersion` values: `CurrentMajorVersionNumber` 10, `CurrentMinorVersionNumber` 0, `CurrentBuild`/`CurrentBuildNumber` "19045", `CurrentVersion` "6.3", `ProductName` "Windows 10 Pro", `EditionID` "Professional", `InstallationType` "Client", `SystemRoot`; no `DisplayVersion`, `ReleaseId`, `UBR`, `BuildLab`, `BuildLabEx`, `CompositionEditionID` | r1 `registry-cv*`; client values (D594 item 3) |
| a9 | `guest-dlls/kernelbase/src/version.rs` `GetProductInfo` | `PRODUCT_PROFESSIONAL` 0x30 | client value; r1 `win32-product-info`, `rtl-product-info` show the server's |
| a10 | `guest-dlls/kernelbase/src/version.rs` `WIN8` | the manifest-less 6.2.9200 answer, suite 0x100, product 1 (D59, kept by D587 item 5) | r1 `win32-*` (expected unchanged) |
| a11 | `crates/manifest/src/policy.rs` `Os::Win10` | the Windows 10 GUID gives "the real version" | value follows a1; Windows 11 has no own GUID |
| a12 | `crates/nt-types/src/file.rs` `info_class::FILE_MAXIMUM_INFORMATION` 76, `fs_class::MAXIMUM` 15; `crates/nt-layer/src/lib.rs` `known_file_class` | `FileMaximumInformation`/`FileFsMaximumInformation` of 10.0.19045: valid-but-unimplemented vs invalid class | r1 `classes-file-*`, `classes-volume-query` |
| a13 | `crates/nt-types/src/sync.rs` `thread_class::MAX_CLASS` 51 | `MaxThreadInfoClass` of 10.0.19045 | r1 `classes-thread-query` |
| a14 | `crates/nt-layer/src/info.rs` `MAX_PROCESS_CLASS`, `MAX_SYSTEM_CLASS` 0x100 | rough bounds | r1 `classes-process-query`, `classes-system-query` |
| a15 | `crates/nt-types/src/registry.rs`, `crates/nt-layer/src/registry/info.rs` | key/value classes and access values "10.0.19045's", layouts "as Windows 10" (D305) | r1 `classes-key-query`, `classes-value-query` |
| a16 | `crates/nt-types/src/file.rs` `object_class::MAXIMUM` 8 | object classes | r1 `classes-object-query` |
| a17 | `crates/nt-types/src/sync.rs` (generic mappings), `crates/nt-types/src/section.rs`, `crates/nt-layer/src/handles.rs` `PROCESS_ALL_ACCESS`/`THREAD_ALL_ACCESS` | constants named as 10.0.19045's | SDK values, unchanged since Vista (text only unless a probe differs) |
| a18 | `guest-dlls/ntdll/src/fls.rs` `FLS_MAXIMUM_AVAILABLE` | "10.0.19045" | SDK (4080, unchanged) |
| a19 | `crates/manifest/src/store.rs` `COMCTL6`, `COMCTL5` | Common-Controls 6.0.19041.1 and 5.82.19041.1 (D316); versioned class names `6.0.19041.1!<class>` | r1 `comctl-*` |
| a20 | `guest-dlls/comctl32/src/lib.rs` `DllGetVersion` | 6.16 / 5.82, build 19041 (D398) | r1 `comctl-*-version` |
| a21 | `crates/controls/src/dwm.rs`, `guest-dlls/dwmapi/src/lib.rs` | the attributes 10.0.19045 lets `DwmSetWindowAttribute` set (19 for 20), sizes and ranges; `DwmGetColorizationColor` "Windows 10's default accent" 0xC40078D7 (D437) | r1 `dwm-*`; Windows 11 adds attributes (corner preference, border, caption and text colours, system backdrop, visible frame border thickness) |
| a22 | `xtask/src/oracle.rs` (`HKCU\Software\Wine` `Version` = `win10`) | the oracle's 10.0.19045 (D17) | D594 item 5. Slice 3: done (D602): no `Version` value; the prefix's `CurrentMajorVersionNumber`, `CurrentMinorVersionNumber`, `CurrentBuildNumber` and `CurrentBuild` from `nt_types::layout`; Wine 11.23 reports 10.0.26100 with suite mask 0 |
| a23 | `xtask/src/apiref.rs` `TARGET_BUILD_COLUMN` | `Windows 10 (22H2)`, and "10.0.19045" in the generated header | j00ru column `Windows 11 and Server (11 24H2)` (D594 item 2) |
| a24 | `xtask/src/apiref.rs` `import_apiset` header | "Windows 10 22H2 (10.0.19045)" | D594 item 1 |
| a25 | `xtask/src/coverage.rs` (`api-status` text) | "NT syscalls of the target build (10.0.19045)" | text with a23 |
| a26 | tests: `crates/loader/src/process/tests.rs` (PEB build 19045, KUSD 19045), `crates/runtime/src/process/tests.rs` (KUSD 19045), `crates/rtl/src/version.rs` tests (`WIN10` 19045), `crates/registry/src/tests.rs` and `crates/registry/tests/prefix.rs` (CurrentBuild(Number) "19045"), `crates/manifest/src/tests.rs` (6.0.19041.1, 5.82.19041.1), `crates/runtime/src/actctx.rs` test (5.82.19041.1), `crates/loader/src/apiset.rs` test ("891 contracts") | expectations follow a1, a8, a19, b1 | — |
| a27 | golden `tests/conformance/ntdll_m4/expected/stdout` | `10.0.19045 platform 2 product 1 suite 0x100`, `RtlGetNtVersionNumbers 10.0 0xf0004a65` | re-record with `cargo xtask oracle` after a22. Slice 3: re-recorded (`10.0.26100 platform 2 product 1`, `0xf00065f4`); the suite mask is no longer printed here or in `k32_more`'s `GetVersionExW` line, whose golden also printed it, and `k32_selfcheck` checks it (D602, D49) |
| a28 | case comments `tests/conformance/dwm_attrs/case.txt` | "attributes ... on 10.0.19045" | with a21 |
| a29 | `.github/workflows/m9-iocp-windows.yml`, `m9-inherit-windows.yml` (`runner` input description) | "windows-2022 is build 20348, nearer Windows 10 19045" | text: windows-2025 is the target build |
| a30 | docs: `docs/abi.md` (§Syscall numbers "real syscall of 10.0.19045", the version paragraph, TEB/PEB sizes, §API sets), `docs/registry.md` (seeded values table), `docs/api-coverage.md` ("473 in 10.0.19045"), `docs/status.md` (dwmapi 10.0.19045), `docs/plan.md` §4.4/§5.1 (oracle 10.0.19045, 473 syscalls), `api/reference/SOURCES.md`, `claude.md` ("a real 10.0.19045 schema dump"), `README.md` ("as Windows 10" for dwmapi) | text follows a1 to a25 | — |
| a31 | `api/status.txt` comments (dwmapi rows: "10.0.19045's settable attributes", "Windows 10's default accent") | text with a21 | — |

Not implemented today, noted for completeness (Windows 11 programs may call
them; outside this task unless a target needs them): `RtlGetDeviceFamilyInfoEnum`,
`RtlConvertDeviceFamilyInfoToString`, `RtlGetProductInfo`, `RtlGetSuiteMask`
(r1 prints Windows' answers), `NtQuerySystemInformation`'s
`SystemBuildVersionInformation` (0xDE).

## (b) Generated data

| # | File | Generated by | Today | 26100 |
|---|---|---|---|---|
| b1 | `api/apiset.txt` | `cargo xtask api-ref import-apiset <dll>` | apisetschema.dll 10.0.19041.2788 from the symbol server, 891 contracts (D18) | D594 item 1 (`import-apiset-observed` from r1) |
| b2 | `crates/loader/src/apiset_table.rs` | `cargo xtask apiset-table` | from b1 | regenerate after b1 |
| b3 | `api/reference/nt-syscalls-x64.tsv` | `cargo xtask api-ref import-syscalls` | j00ru `8a6806a`, 473 of 506 in `Windows 10 (22H2)` | 489 in `Windows 11 and Server (11 24H2)` at the same commit (D594 item 2) |
| b4 | `api/STATUS.md` | `cargo xtask api-status --write` | "130 of 473 NT syscalls" | regenerate after b1, b3 |
| b5 | `api/reference/SOURCES.md` table | hand-kept beside the generated files | 19045 sources | follows b1, b3 |
| b6 | `docs/m9-api-scope.tsv` | `docs/m9-ledger.awk` | rows follow `api/apiset.txt` hosts | regenerate if b1 moves a host |

`api/reference/exports-x64.tsv` (mingw-w64 union across builds) has no
target build and stays.

## (c) Decisions to audit

| Decision | What it encodes | Audit |
|---|---|---|
| D9 (amended by D587) | 10.0.19045 in the PEB, `RtlGetVersion`, the oracle, the syscall reference | replaced by Task 51's entries; superseded when the values move |
| D17 (amended by D172) | the oracle's `win10` setting reports 10.0.19045 | new oracle setting (D594 item 5); slice 3: amended by D602 |
| D18 | `api/apiset.txt` is the 19045 schema from the symbol server, 891 contracts | new source (D594 item 1) |
| D31 | KUSD contents (10.0.19045, product type 1), TEB/PEB/parameter sizes of 10.0.19045 | r1 and published layouts; suite mask |
| D37 | PEB version 10.0.19045, `OSPlatformId` 2 | value only |
| D47 | `api-status --check`: every `Nt*` name is a syscall of the target build | rule unchanged; the 24H2 column only adds 16 names, none removed |
| D59 (amended by D314) | manifest-less 6.2.9200; `RtlGetVersion`, `RtlGetNtVersionNumbers`, PEB the real 10.0.19045 | value only (D587 item 5 keeps 6.2.9200); r1 `win32-*` confirms |
| D103 | the UCRT's API set hosts from the 10.0.19045 schema; the system UCRT wins "as on Windows 10" | re-check `api-ms-win-crt-*` hosts in the new schema |
| D174, D175 | a Windows 10 build 19045 mapping run "remains deferred" | moot under D587 (the target is observable); say so, no amendment of the rules |
| D304 (amended by D305, D306, D311) | the registry seeds' version values (10.0.19045, D59) | new seed values (D594 item 3) |
| D314 | the Windows 10 GUID gives the real version 10.0.19045 (run r1 of Task 20) | value only; re-check on 26100 that the GUID still gives the real version |
| D316 | built-in Common-Controls 6.0.19041.1 and 5.82.19041.1, class names `6.0.19041.1!<class>` | r1 `comctl-*` |
| D398 (amended by D434) | comctl32 `DllGetVersion` build 19041 | r1 `comctl-*-version` |
| D437 (amended by D438) | dwmapi as 10.0.19045: settable attributes, sizes, ranges, colorization colour | r1 `dwm-*`; Windows 11 attributes |
| D493 (amended by D507, D512, D516) | ActivateAudioInterfaceAsync: "minwine is Windows 10 19045's API" for agile handlers | wording; Windows 11 shares the rule (Learn's "previous to Windows 10") |
| D505 (amended by D509, D510) | `api-ms-win-mm-time-l1-1-0`'s host in the 10.0.19045 schema | re-check in the new schema |
| D53 | QPC 10 MHz "the value Windows 10 reports" | r1 `kusd-qpc-frequency` |
| D56 | DOS paths follow Windows 10 | no 26100 change known; record unchanged unless evidence differs |
| D77 | `KiUserInvertedFunctionTable` "laid out as Windows 10's" | published 26100 layout |
| D305, D307, D318, D325, D435 | DLL and API layouts "as Windows 10" (registry functions, COM DLLs, shell32/windows.storage, CommandLineToArgvW in shcore) | re-check against the new schema (b1) |

State a "Windows 10 (version N) and later" rule that Windows 11 keeps,
recorded as unchanged unless r1 or a later run shows otherwise (d): D88,
D106, D109, D169, D391, D429, D438, D442, D443, D477, D494, D502, D507,
D549, D572; native-run history on other builds: D173, D176, D247, D248,
D251, D252 (their runs were on 10.0.26300 or 20348 and are history);
bcrypt (outside this task): D569, D570, D574, D583, D588.

## (d) History and wording that stays

- `docs/m9-evidence/**`, `tests/windows-observations/**`,
  `tests/windows-probes/file_mapping/**` (run environments),
  `tests/guest-progs/msvc/environment.txt`: filed evidence, never edited.
- `docs/m9-implementation-tasks.md` records of finished tasks, Appendix B,
  `docs/m9-validation-matrix.md` (build capture rule: `CurrentBuild`/`UBR`).
- `xtask/src/m9check.rs` `parse_build_capture` and its tests: read any
  build; no target build is enforced (a run's build is checked against its
  own capture).
- `.github/workflows/*` build captures (`ProductName`, `DisplayVersion`,
  `CurrentBuild`, `UBR`, `BuildLabEx` queries): observation, not reported
  values; `file-mapping-probe.yml` "A Windows 10 build 19045 run is
  deferred" (D174/D175 history).
- `tests/conformance/k32_file_mapping*/case.txt`, `k32_qpc/case.txt`:
  "Windows 10 is deferred", "as Windows 10 does" (history and a rule
  Windows 11 keeps).
- Comments stating long-standing behaviour: `crates/rtl/src/path.rs`,
  `crates/runtime/src/clock.rs`, `crates/runtime/src/shape.rs`,
  `crates/nt-layer/src/hooks.rs`, `crates/wasapi/src/activate.rs`,
  `crates/xaudio2/src/effect.rs`, `guest-dlls/kernelbase/src/fileops.rs`,
  `guest-dlls/ntdll/src/fls.rs` (module text), `guest-dlls/ole32/src/lib.rs`,
  `guest-dlls/dwmapi/src/lib.rs` (module text), `api/scope.txt` (combase).
- `crates/manifest/src/policy.rs` `WIN10` GUID: the GUID's name; Windows 11
  uses the same GUID.
- `crates/cng/src/hash.rs` "the seven of build 19045": bcrypt history.
- `tests/guest-progs/m9_actctx_probe.c` ("10.0.19045 and 26100 alike"),
  `m9_bcrypt_hash_probe.c` (runner note): probe history.

## Status at the end of Task 51's implementation (slice 2b)

Each item above is re-based with evidence or recorded as unchanged. Runs:
r1 (`task51-version-r1-windows/`, Windows Server 2025, 10.0.26100.33828)
and the client run (`task51-version-r2-win11-client/`, Windows 11 Pro,
25H2 build 26200 on 24H2's code base, LCUVer 10.0.26100.8037).

| # | Status |
|---|---|
| a1 | re-based: `OS_BUILD` 26100 (D595, r1 `peb-version`); the client's 26200 is its enablement package's and not taken (D604) |
| a2 | re-based (build) and confirmed: suite 0x100, product type 1 (client `rtl-get-version-exw`, D604) |
| a3 | re-based: build, `TestRetInstruction`, `ActiveGroupCount` (D595); `SuiteMask` 0x110, `MitigationPolicies` 0x0A, `SharedDataFlags` 0x100 (client `kusd-*`, D604); product type 1 confirmed; `VirtualizationFlags`, `QpcData`, `LargePageMinimum` unchanged with reasons (D595, D604) |
| a4 | unchanged, confirmed by r1 and the client (`peb-csd-version`, platform 2; D595) |
| a5 | unchanged: page allocations; 26100's PEB ends at 0x7BD on both runs (D595) |
| a6 | unchanged, not re-based: no 26100 layout evidence was taken; minwine's entries are written by the runtime and never read back (D55); a follow-up only if a program reads past the 0x120 bytes minwine writes |
| a7 | unchanged: QPC 10 MHz and the 0x720-byte structure confirmed by r1 and the client (`kusd-qpc-frequency`, `kusd-page-last-nonzero`; D595) |
| a8 | re-based: build values, level 8 (D595, r1); client edition values and update revision 8037, level 9 (D604, client `registry-cv`, `registry-product-options`) |
| a9 | confirmed: `PRODUCT_PROFESSIONAL` (client `win32-product-info`, D604) |
| a10 | confirmed: 6.2.9200 (r1 and client `win32-*`) |
| a11 | unchanged: the Windows 10 GUID selects the real version, now 26100 (D595; no run with a `supportedOS` manifest) |
| a12 to a16 | re-based from r1 (D597); the client's `classes` family did not run (its VM went down there) |
| a17, a18 | unchanged: SDK constants unchanged since Vista; the comments that name 10.0.19045 say where they were checked |
| a19 | re-based: Common-Controls 6.0.26100.8037 and `6.0.26100.8037!<class>` (client `comctl-v6-context`, D605); 5.82.19041.1 kept, no evidence (D605) |
| a20 | re-based from r1, confirmed by the client: build 10586 (D598, D605) |
| a21 | re-based from r1 (D599), confirmed by the client; colorization 0xE3006FC4, opaque (D606) |
| a22 | re-based in slice 3 (D602) |
| a23, a24, a25 | re-based: the 24H2 column (D596); `api/apiset.txt` now comes from `import-apiset-observed`, whose header names the file, the schema's size and SHA-256, the edition and LCUVer (D603); `import-apiset` (from a file) keeps its "Windows 10 22H2 (10.0.19045)" title, true of the one file it imported, and no 26100 file is on the symbol server (D594) |
| a26 | re-based with the values they test (slices 2a, 2b) |
| a27 | re-recorded in slice 3 (D602) |
| a28, a29, a30, a31 | text updated with their items (slices 2a, 2b) |
| b1 | regenerated from the client run's in-memory schema, 981 contracts (D603) |
| b2 | regenerated (`apiset-table`) |
| b3 | regenerated in slice 2a (D596) |
| b4 | regenerated; unchanged by b1 once `api/scope.txt` keeps `api-ms-win-core-file-fromapp-l1-1-0` later (D603) |
| b5 | updated (slices 2a, 2b) |
| b6 | regenerated in a scratch file: byte-for-byte equal, so unchanged (D603) |
| D9, D31, D37, D59, D304, D314 | amended by D595 (and D31, D304 by D604) |
| D17 | amended by D602 |
| D18 | amended by D594 and D603 |
| D47 | amended by D596 |
| D103, D305, D307, D318, D325, D435, D505 | re-checked against the new schema: every host they name is unchanged (D603) |
| D174, D175 | moot under D587; unchanged (slice 2a) |
| D316 | amended by D605 |
| D398 | amended by D598 |
| D437 | amended by D599 and D606 |
| D493 | unchanged: a rule Windows 11 shares |
| D53, D56, D77 | unchanged (slice 2a: no 26100 difference shown) |
| D594, D595, D598, D599, D602 | amended by D603 to D606 |

The 26 decisions listed as unchanged keep that status: neither run shows a
difference in what they rule.
