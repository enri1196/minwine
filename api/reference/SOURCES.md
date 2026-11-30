# Reference API lists

Generated files. Do not edit by hand; regenerate with `cargo xtask api-ref`.

| File | Source | Pinned commit | License of source |
|---|---|---|---|
| `exports-x64.tsv` | [mingw-w64](https://github.com/mingw-w64/mingw-w64) `mingw-w64-crt/lib64` + `lib-common` `.def` files, preprocessed for x86-64 | `dbbc8e99d9b85408f2c0a5565cb689c44eef0650` | Public domain (DISCLAIMER.PD); ZPL 2.1 for parts so marked |
| `nt-syscalls-x64.tsv` | [j00ru/windows-syscalls](https://github.com/j00ru/windows-syscalls) `x64/csv/nt.csv` | `8a6806ac9148633e8afbbdb42e6002930b002741` | No license file; only function names and presence flags are kept |
| `../apiset.txt` | the in-memory API set schema (`PEB->ApiSetMap`) of a Windows 11 Pro client at 10.0.26100.8037, printed by `m9_version_probe` (`docs/m9-evidence/task51-version-r2-win11-client/run1/m9_version_probe-stdout.txt`) | schema sha256 `7fd618278d7252e99218e10a1beb8dd78cdd97f710c8ae2824e179c86c3da1d5` (170,392 bytes) | Microsoft data, not committed as a binary; only contract and host DLL names are kept |

## What they contain

- `exports-x64.tsv`: 1,169 DLLs and 98,883 exports, the union of everything
  mingw-w64's import libraries know for x86-64. Columns: `dll`, `name`,
  `kind` (`code`/`data`), `ordinal`, `forward`. Ordinal-only exports are
  named `#N`. Subset variants (`*_windowsapp`, `*_onecore`) and include
  fragments (`*-common`) are skipped, and `a == b` aliases record the real
  export `b`.
- `nt-syscalls-x64.tsv`: 506 NT syscall names across all x64 builds, 489 of
  them present in the target build (Windows 11 24H2, 10.0.26100: j00ru's
  column `Windows 11 and Server (11 24H2)`, D594). Columns: `name`,
  `in_target`, `in_latest`, `first_seen`. Windows' syscall numbers are
  deliberately not kept: ours are defined in `crates/nt-types`. The column
  was checked against the ntdll walk of native run r1 of `m9_version_probe`
  (`docs/m9-evidence/task51-version-r1-windows/`, 10.0.26100.33828): its
  488 syscall stubs are 488 of the 489 names; the 489th, `NtQuerySystemTime`,
  is a kernel service whose ntdll export is a user-mode body (it reads
  `KUSER_SHARED_DATA`), which r1 lists as `syscall-nonstub`.
- `../apiset.txt`: the API set schema (version 6) of the target build,
  10.0.26100 at update revision 8037 (D603): 981 contracts, 843 with a
  default host, 6 importer exceptions (format in `docs/abi.md`). It is the
  schema a Windows 11 Pro client had loaded (`PEB->ApiSetMap`), printed by
  run 1 of the client run of `m9_version_probe`; the machine runs 25H2
  (build 26200), which is 24H2's 26100 code base with an enablement package
  (`LCUVer` 10.0.26100.8037, `apisetschema.dll` 10.0.26100.7705). Its
  contract and host lines equal those of the file's `.apiset` section,
  which the same run printed (the two byte strings differ in layout: 170,392
  and 170,372 bytes). The Microsoft symbol server serves no 26100
  `apisetschema.dll` (D594). Server 2025's schema (run r1, 10.0.26100.33828)
  has the same contracts (four with another last version number), plus one
  in-memory extension entry, and hosts 27 of them differently (D603). All 211 core-tier contracts in `exports-x64.tsv`
  resolve through it. The previous file was Windows 10 22H2's
  (`apisetschema.dll` 10.0.19041.2788, 891 contracts, D18).

## Known gaps

- **kernelbase.dll has no list.** mingw-w64 ships no import library for it.
  kernel32's list covers the functions kernel32 forwards to kernelbase.
  Closing the gap needs an export dump of a real `kernelbase.dll`.
- **msvcp140.dll has no list** (the C++ standard library). Add one when the
  corpus needs it.
- **The lists are a union across Windows versions**, not exactly the target
  build (10.0.26100). A function may be listed that the target build lacks,
  or the reverse. Diffing against a real 26100 export dump would close this.
- **Undocumented exports** that no import library declares are missing.
  The corpus report (`cargo xtask api-status --corpus`) shows any that real
  programs import.

## Regenerating

```sh
git clone https://github.com/mingw-w64/mingw-w64 /tmp/mingw-w64
git -C /tmp/mingw-w64 checkout <commit>
cargo xtask api-ref import-mingw /tmp/mingw-w64        # needs a C preprocessor (cc -E)

git clone https://github.com/j00ru/windows-syscalls /tmp/windows-syscalls
cargo xtask api-ref import-syscalls /tmp/windows-syscalls

# the schema of a native m9_version_probe run (D594, D603); the header
# records the file, the schema's size and SHA-256, the edition and LCUVer
cargo xtask api-ref import-apiset-observed \
  docs/m9-evidence/task51-version-r2-win11-client/run1/m9_version_probe-stdout.txt
# (an apisetschema.dll file still works: cargo xtask api-ref import-apiset <dll>)

cargo xtask api-status --write && cargo xtask api-status --check
```

Review the diff, update the commits in the table above, and commit both the
lists and `api/STATUS.md`.
