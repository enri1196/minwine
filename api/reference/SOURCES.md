# Reference API lists

Generated files. Do not edit by hand; regenerate with `cargo xtask api-ref`.

| File | Source | Pinned commit | License of source |
|---|---|---|---|
| `exports-x64.tsv` | [mingw-w64](https://github.com/mingw-w64/mingw-w64) `mingw-w64-crt/lib64` + `lib-common` `.def` files, preprocessed for x86-64 | `dbbc8e99d9b85408f2c0a5565cb689c44eef0650` | Public domain (DISCLAIMER.PD); ZPL 2.1 for parts so marked |
| `nt-syscalls-x64.tsv` | [j00ru/windows-syscalls](https://github.com/j00ru/windows-syscalls) `x64/csv/nt.csv` | `8a6806ac9148633e8afbbdb42e6002930b002741` | No license file; only function names and presence flags are kept |
| `../apiset.txt` | `apisetschema.dll` 10.0.19041.2788 (Windows 10 22H2, KB5025297, 19045.2913) from the Microsoft symbol server | sha256 `714abf6fb87298d04c3137fb2a53c86335fb6fbe1f3d922a000293482b21b576` | Microsoft binary, not committed; only contract and host DLL names are kept |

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
- `../apiset.txt`: the API set schema (version 6) of Windows 10 22H2
  (10.0.19045), the previous target, until M9 Task 51 regenerates it from
  native evidence (D594 rule 1): 891
  contracts with their default host and importer exceptions (format in
  `docs/abi.md`). The binary comes from 19045.2913, the newest 22H2 build
  that [Winbindex](https://winbindex.m417z.com/?file=apisetschema.dll)
  lists and the symbol server still serves. All 211 core-tier contracts in
  `exports-x64.tsv` resolve through it.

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

# symbol server key = TimeDateStamp (8 hex digits) + SizeOfImage (hex)
curl -fL -o /tmp/apisetschema.dll \
  https://msdl.microsoft.com/download/symbols/apisetschema.dll/71AFFC1B20000/apisetschema.dll
sha256sum /tmp/apisetschema.dll    # must match the table above
cargo xtask api-ref import-apiset /tmp/apisetschema.dll

cargo xtask api-status --write && cargo xtask api-status --check
```

Review the diff, update the commits in the table above, and commit both the
lists and `api/STATUS.md`.
