# D18. `api/apiset.txt` is a real 10.0.19045 schema dump (M0, for M1)

- **Status:** active
- **Recorded:** —
- **Milestone:** M0
- **Amended by:** D594, D603
- **Superseded by:** —

**Source.** `apisetschema.dll` 10.0.19041.2788, from Windows 10 22H2 KB5025297 (19045.2913), sha256 `714abf6f…b21b576`. It was downloaded from the Microsoft symbol server (key `71AFFC1B20000`), and the hash was checked against Winbindex's index. Newer 22H2 builds are listed by Winbindex but are not on the symbol server. Only contract and host DLL names are committed; the binary is not. No Wine data is involved (D1). Provenance and regeneration steps are in `api/reference/SOURCES.md`.

**Format.** `cargo xtask api-ref import-apiset <dll>` parses the schema (version 6) and writes one line per contract: `<contract> <host|-> [importer=host ...]`. That is 891 contracts: 113 with no host, and 6 importer exceptions such as `kernel32.dll=kernelbase.dll`. The file is now generated. The hand-written globs are gone because a glob such as `api-ms-win-core-file-l1-2-*` can match an unrelated contract that happens to share the prefix.

**Lookup rule.** As in Windows: drop `.dll` and the last `-N` component of the requested name, then compare the rest case-insensitively (`coverage::apiset_key`). The importer checks that every schema entry's hashed length matches this rule. The M1 loader implements the same rule, plus the importer exceptions. The `--check` rule "apiset pattern matches no contract" is replaced by "no duplicate contract": a full dump contains many contracts that mingw's reference doesn't know.

All 211 core-tier contract DLLs in the reference resolve to a host. Coverage changed a little: 30 functions moved to `later`, because their real hosts aren't core-tier.
