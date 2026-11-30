# D603. M9 Task 51: api/apiset.txt is the in-memory schema of the Windows 11 client run, 10.0.26100.8037 (amends D18, D594)

- **Status:** active
- **Recorded:** 2026-11-30
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

**Decision.** `api/apiset.txt`, and through `cargo xtask apiset-table` the
loader's table, is the API set schema a Windows 11 Pro client had loaded
(`PEB->ApiSetMap`), as run 1 of the client run of `m9_version_probe`
printed it (`docs/m9-evidence/task51-version-r2-win11-client/run1/m9_version_probe-stdout.txt`):
schema version 6, 170,392 bytes, SHA-256 `7fd618278d7252e9…6c3da1d5`, 981
contracts, 843 with a default host, 6 importer exceptions. It is generated
by `cargo xtask api-ref import-apiset-observed <that file>` (D594 rule 1),
whose header now names the edition and the update the schema belongs to:
"client (Windows.Desktop) 10.0.26100.8037 (LCUVer; the PEB reports build
26200)". The user chose this run as the source on 2026-11-30: the update
revision follows the API set source, and the API set source is the client
run (D604). D18's format, lookup rule and importer exceptions are
unchanged.

**Context.**
- The machine runs Windows 11 Pro 25H2, build 26200, which is 24H2's 26100
  code base with an enablement package: `LCUVer` 10.0.26100.8037, `BuildLab`
  `26100.ge_release.240331-1435`, ntdll/kernelbase/kernel32 file version
  26100.7920, `apisetschema.dll` 26100.7705 (the run's `registry-cv` and
  `image-*` lines). The title takes the update from `LCUVer`
  (`registry-cv LCUVer`) and the edition from `rtl-device-family-strings`;
  without those lines it falls back to the PEB's build, as before.
- D594 rule 1's two checks. (1) The in-memory schema and the file's
  `.apiset` section have different bytes (170,392 and 170,372 bytes,
  `apiset-file-section-equals-memory no`) but the same 981 contracts with
  the same hosts and exceptions line for line (`observe apiset` against
  `observe apiset-file`): no extension schema is merged on this client.
  (2) Whether the file matches a Winbindex build no longer matters: the
  run is a client, and its file (193,944 bytes, SHA-256 `62653bdf…5aa90`,
  `apiset-file`) is the client's own.
- Against Server 2025's schema (run r1, 10.0.26100.33828, 982 contracts):
  the 982nd is `SchemaExt-Win3-Product-Extension-ClientCore`, an entry the
  server's in-memory map has and neither machine's file has (r1's file
  section counts 981), whose hashed length is not its name minus a last
  `-N` (`hashed-length-mismatch`), so `import-apiset-observed` would refuse
  r1. Of the 981 common contracts, four have another last version number
  (`api-ms-win-dx-d3dkmt-l1-1-8`/`-9`, `ext-ms-onecore-shlwapi-l1-1-0`/`-1`,
  `ext-ms-win-dx-d3dkmt-dxcore-l1-1-5`/`-6`,
  `ext-ms-win-shell-exports-internal-l1-1-2`/`-1`) and 27 are hosted
  differently: 12 hosted only on the server (Hyper-V compute, Active
  Directory, `vmsvcext.sys`, `superfetchlite.dll` and others) and 15 only
  on the client (`cmclient.dll`'s container contracts, gaming overlays,
  parental controls, PIN enrollment, `wwapi.dll` and others). None of the 31
  is one minwine names or ships.

**What changed against the 19045 file (891 contracts).** By lookup key
(the name minus its last `-N`): 97 contracts added, 7 dropped, 12
re-hosted, 108 with a new last version number; the six importer exceptions
are the same (`api-ms-win-core-processthreads-l1-1-4` is now `-l1-1-8`,
still `kernel32.dll` with `kernel32.dll=kernelbase.dll`).
- *Re-hosted that touch minwine's DLLs:* `api-ms-win-core-heap-obsolete-l1-1-0`
  (kernel32 to kernelbase; minwine's kernelbase implements all 28
  `Global*`/`Local*` functions and kernel32 forwards them, so every row stays
  `tested`) and `api-ms-win-core-file-fromapp-l1-1-0`
  (`windows.storage.onecore.dll` to kernelbase). The second would move its
  ten brokered file functions (`CopyFileFromAppW` and the rest) from
  `later` to M4 through `plan kernel*.dll *File*`, a finished milestone, and
  `api-status --strict` refuses that. Hosting alone puts nothing in scope:
  `api/scope.txt` gains `plan api-ms-win-core-file-fromapp-l1-1-0.dll *
  later`, so the rows keep their target, beside kernelbase's
  `MapViewOfFile3FromApp later`. With it, `api-status --list '*'` is
  identical before and after the regeneration (98,888 rows), `api/STATUS.md`
  does not change and `docs/m9-api-scope.tsv` regenerates byte for byte.
- *Added that touch minwine's DLLs:* `api-ms-win-core-commandlinetoargv-l1-1-0`,
  `-featuretoggles-l1-1-0` and `-ioring-l1-1-2` (kernelbase);
  `api-ms-win-core-kernel32-private-l1-2-0`,
  `ext-ms-win-kernel32-updateresource-l1-1-0` and
  `ext-ms-win-kernelbase-processthread-l1-2-0` (kernel32);
  `api-ms-win-service-legacy-l1-1-0` (advapi32); six of ole32's and six of
  user32's `ext-ms-win-*`; `ext-ms-win-shell-shell32-l1-4-0`/`-l1-5-0`. No
  guest DLL, guest program, corpus binary or reference list names one; an
  import of one now binds to the host's export or, where minwine's host
  lacks it, to D54's fail-closed thunk, where before it failed as an
  unknown DLL. `CommandLineToArgvW` through the new kernelbase contract is
  such a case: minwine keeps the function in shcore (D435) and kernelbase
  does not export it (a follow-up, if a program imports it).
- *Dropped:* `api-ms-win-eventlog-private-l1-1-0` (advapi32),
  `api-ms-win-rtcore-session-l1-2-0`, `ext-ms-onecore-security-antitheft-l1-1-0`,
  `ext-ms-onecore-service-devicedirectory-antitheft-l1-1-0`,
  `ext-ms-win-networking-nlaapi-l1-1-0`, `ext-ms-win-shell-knownfolderext-l1-1-0`,
  `ext-ms-win-virtualizationcontext-l1-1-0`; none is named by minwine.
- All 211 core-tier contracts of `api/reference/exports-x64.tsv` still
  resolve to a host.

**The decisions that name a host, re-checked.** Unchanged in the new
schema, so their rules stand: D103 (the 15 `api-ms-win-crt-*` contracts
map to `ucrtbase.dll`); D305 and D307 (`api-ms-win-core-registry-l1-1-*`
and `api-ms-win-downlevel-advapi32-l1-1-*` to kernelbase,
`api-ms-win-core-registry-l2-*` to advapi32); D318
(`api-ms-win-core-com-l1-1-*` and `api-ms-win-downlevel-ole32-l1-1-0` to
combase; `api-ms-win-core-com-private-l1-3-0` became `-l1-3-1`, same host);
D325 (`api-ms-win-core-shlwapi-legacy-l1-1-0`,
`api-ms-win-downlevel-shlwapi-l1-1-*` and `api-ms-win-core-path-l1-1-0` to
kernelbase); D435 (`api-ms-win-downlevel-shell32-l1-1-0` and
`api-ms-win-shcore-obsolete-l1-1-0` to shcore; the new kernelbase contract
above); D505 (`api-ms-win-mm-time-l1-1-0` to kernel32). Their "as Windows
10" wording describes layouts 10.0.26100 keeps.

**Amends.** D18 (the source: the client run's in-memory schema, not an
`apisetschema.dll` from the symbol server; 981 contracts, not 891) and D594
rule 1 (the run is the client run, not r1; its two checks answered above).

**Rules out.** Generating the schema from r1 (a server's, with an
extension entry the lookup rule rejects); hand-editing `api/apiset.txt` or
the loader table; putting a contract's functions in a finished milestone
because its host moved.
