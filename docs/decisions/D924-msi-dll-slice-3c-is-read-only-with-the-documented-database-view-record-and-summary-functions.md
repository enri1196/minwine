# D924. msi.dll slice 3c is read-only, with the documented database, view, record and summary functions; its test package is written by an msi-package test

- **Status:** active
- **Recorded:** 2026-12-15
- **Milestone:** M11
- **Amended by:** D1197, D1198
- **Superseded by:** —

**Decision.** Sub-slice 3c of D921 adds `guest-dlls/msi`, minwine's `msi.dll`, at base `0x3FF8_4400_0000`. It exports a read-only database API:

- **Opening a database:** `MsiOpenDatabaseW` and `MsiOpenDatabaseA`, with `MSIDBOPEN_READONLY` only.
- **Database queries:**
  - `MsiDatabaseOpenViewW` and `MsiDatabaseOpenViewA`;
  - `MsiDatabaseGetPrimaryKeysW` and `MsiDatabaseGetPrimaryKeysA`;
  - `MsiDatabaseIsTablePersistentW` and `MsiDatabaseIsTablePersistentA`;
  - `MsiGetDatabaseState`.
- **Views:** `MsiViewExecute`, `MsiViewFetch`, `MsiViewClose` and `MsiViewGetColumnInfo`.
- **Records:**
  - `MsiCreateRecord`, `MsiRecordGetFieldCount`, `MsiRecordIsNull` and `MsiRecordDataSize`;
  - `MsiRecordGetInteger` and `MsiRecordSetInteger`;
  - `MsiRecordGetStringW`, `MsiRecordGetStringA`, `MsiRecordSetStringW` and `MsiRecordSetStringA`;
  - `MsiRecordReadStream` and `MsiRecordClearData`.
- **Summary information:**
  - `MsiGetSummaryInformationW` and `MsiGetSummaryInformationA`;
  - `MsiSummaryInfoGetPropertyCount`;
  - `MsiSummaryInfoGetPropertyW` and `MsiSummaryInfoGetPropertyA`.
- **Handles:** `MsiCloseHandle` and `MsiCloseAllHandles`.

Every other `msi.dll` export is absent (D54). D921 left three choices open until 3c started. The user asked on 2026-12-15 that 3c start, and these answers follow the recommendations made to the user that day:
- the database is read-only;
- the export list is the documented database, view, record and summary set;
- the test package is written by a test of `msi-package`.

**Read-only.** Slice 3's install (3d) reads the package and writes files and registry values through NT calls. It never writes the database back. Opening a database in any other mode fails with `ERROR_CALL_NOT_IMPLEMENTED` (120), with a log line naming the mode. This covers `MSIDBOPEN_TRANSACT`, `MSIDBOPEN_DIRECT`, the two create modes, `MSIDBOPEN_PATCHFILE` and a path given as the persist argument. A query other than SELECT fails at `MsiDatabaseOpenView` with `ERROR_BAD_QUERY_SYNTAX`, as every query outside D923's form does. Opening a database read-only is real, so no part of this is a fake success. `MsiGetDatabaseState` answers `MSIDBSTATE_READ` (0). `MsiGetSummaryInformation` accepts an update count, because no setter is exported for it to fake.

**Why this export list.** The targets' imports cannot choose it. Both binaries that import `msi.dll`, the Burn bundle `VC_redist.x64.exe` and the WiX custom action DLL `WixDepCA` inside both Visual C++ MSIs, are 32-bit and import `msi.dll` by ordinal only:
- the bundle delay-imports ordinals 8, 17, 45, 70, 88, 90, 111, 115, 116, 118, 125, 137, 141, 169, 171, 173, 190, 205 and 238;
- `WixDepCA` imports 8, 17, 26, 32, 49, 51, 73, 74, 103, 116, 118, 121, 124, 125, 159 and 160.

`api/reference/exports-x64.tsv` has no ordinals, and Wine's `msi.spec` is ruled out by D1, so these ordinals cannot be named here. The set chosen is the one Microsoft documents for reading a database (the "Database Functions" and "Record Processing Functions" pages). That is the set that 3d's install, `msiexec` and slice 4's custom actions are built on. 3d adds the install and session functions its exit packages need. Ordinals are not assigned (the `.def` file lists names only), so a program that imports `msi.dll` by ordinal still fails to load. That stays true until a native export dump is filed with the user's yes for that run.

**The rules.** The functions follow Microsoft's reference pages:
- `MsiViewFetch` returns `ERROR_NO_MORE_ITEMS` after the last row, and `ERROR_FUNCTION_FAILED` before `MsiViewExecute`.
- Executing a view again requires `MsiViewClose` first, unless every row was fetched.
- `MsiRecordGetString` follows the `ERROR_MORE_DATA` protocol, with counts in characters and no terminating null.
- `MsiViewGetColumnInfo` describes each column as a type letter and a width. An upper-case letter means the column is nullable.

The documented pages do not give every return code. The conformance case records Wine's answers as the golden where Wine follows the documentation. Each answer that comes from the oracle alone is marked "inferred" in `api/status.txt`. The rules are:
- **Handles.** A handle is a small integer from minwine's own table (one table for databases, views, records and summaries, as on Windows). A handle of the wrong kind is `ERROR_INVALID_HANDLE`.
- **Strings.** Strings come from the host as UTF-8. The W functions answer UTF-16, and the A functions convert through kernelbase's `WideCharToMultiByte` with `CP_ACP`.
- **Stream fields.** A stream column's field holds the package and the stream's name. `MsiRecordReadStream` reads it through `MinwineMsi`'s `STREAM` operation.

**The host side.** A view is prepared, executed and fetched on the host (D923). `MinwineMsi` gets four operations, appended after `CLOSE` (8):
- `PREPARE` (9): the SQL in, a view id and its columns out;
- `EXECUTE` (10): a view id and the marker values in, the row count out;
- `FETCH` (11): rows out, paged, in the `ROWS` format;
- `FINISH` (12): the view freed.

A bad query is a new outcome reason, `BAD_QUERY`, with the documented operation it broke in `detail`. Their wire format is in `nt_types::msi` and `docs/abi.md`.

**The test package.** D921 asked how the conformance case gets its synthetic `.msi`, because `xtask` takes no new dependencies (D10). It is written the way `t46_trust`'s images are:
- A test in `crates/msi-package` builds the package with the `msi` crate's writer.
- `MSI_WRITE_FIXTURES=1 cargo test -p msi-package fixtures` writes it into the case's folder.
- A plain `cargo test` fails if the committed file differs from what the test builds.

The `cfb` crate stamps the current time on the compound file's root entry. So the test zeroes the root entry's two timestamps in the built bytes, and the file is the same on every run.

**Rules out.**
- Writing a database, or pretending to, in 3c. A writable database needs its own entry.
- Naming exports by ordinal from Wine's spec (D1), or guessing ordinals.
- A generator script outside the Rust tests, or a new `xtask` dependency, for the test package.
