# D594. M9 Task 51: where the 26100 values come from: the version probe, the in-memory API set schema, j00ru's 24H2 column and client values (amends D18)

- **Status:** active
- **Recorded:** 2026-11-30
- **Milestone:** M9
- **Amended by:** D603, D604, D607
- **Superseded by:** —

**Decision.** Task 51 takes every 10.0.26100 value from one native
observation, run r1 of the new probe `m9_version_probe` on `windows-2025`
(Windows Server 2025, build 26100), filed unedited as
`docs/m9-evidence/task51-version-r1-windows/`, except where a value differs
between the server and client editions: those keep a client value, named
below with its source. `api/apiset.txt` is generated from the in-memory API
set schema r1 prints, because the Microsoft symbol server serves no 26100
`apisetschema.dll`; the syscall reference switches to j00ru's
`Windows 11 and Server (11 24H2)` column, checked against r1's ntdll walk.
Slice 1 records this before any reported value changes (D587 item 4: until
Task 51 changes them, everything keeps reporting 19045). The inventory is
`docs/m9-evidence/task51-inventory.md`.

**Context.**
- D18 took `apisetschema.dll` 10.0.19041.2788 from the symbol server, keyed
  by TimeDateStamp and SizeOfImage and checked against Winbindex. For 26100
  that path is closed: on 2026-11-30 Winbindex listed 25 builds of the file
  with version 10.0.26100.x (10.0.26100.1 to 10.0.26100.9818), and the
  symbol server answered 404 for every one of their keys (the 19045 key
  `71AFFC1B20000` still answers). The file also changes within 24H2: 152,880
  bytes at 26100.1, 194,048 from 26100.7705, 204,152 at 26100.9549, so
  "the 26100 schema" names one update revision, not one file.
- The `windows-2025` runner reports update revisions that do not follow the
  client's: Task 36's runs r4 to r6 saw 10.0.26100.33828 (UBR 0x8424) while
  Winbindex's newest client 24H2 revision of the schema file is 9818; the
  runner image once reported 10.0.26300.9457 (Task 07's runs, D247). A run
  is target evidence only when its build capture says 26100.
- j00ru/windows-syscalls at `8a6806a` (the commit `api/reference/` already
  pins) has the columns `Windows 11 and Server (11 24H2)` and
  `Windows 11 and Server (Server 2025)`; they list the same 489 names
  (`Windows 10 (22H2)`: 473). The 16 names 24H2 adds: NtAlertMultipleThreadByThreadId,
  NtAlertThreadByThreadIdEx, NtChangeProcessState, NtChangeThreadState,
  NtCreateCpuPartition, NtCreateIoRing, NtCreateProcessStateChange,
  NtCreateThreadStateChange, NtOpenCpuPartition,
  NtQueryInformationCpuPartition, NtQueryIoRingCapabilities,
  NtReadVirtualMemoryEx, NtSetEventEx, NtSetInformationCpuPartition,
  NtSetInformationIoRing, NtSubmitIoRing; none is removed.
- Wine 11.23 (the installed oracle, D172): `win11` reports 10.0.22000; with
  no `Version` setting it takes the version from the prefix registry
  (`CurrentBuildNumber` 26100 gives `ver` 10.0.26100), and then
  `RtlGetVersion`'s suite mask is 0 where `win10` gave 0x100 (checked
  2026-11-30 in a scratch prefix).

**Rules.**
1. **API set schema (amends D18's source).** `api/apiset.txt` is generated
   by `cargo xtask api-ref import-apiset-observed <r1 stdout>` (new in
   slice 1) from r1's `observe apiset <contract> <host|-> [importer=host
   ...]` lines: `PEB->ApiSetMap` of the runner, schema version 6, sorted by
   name, with the same columns, lookup rule and checks as D18 (the hashed
   length must be the name minus its last `-N`; the importer refuses a run
   whose summary disagrees with its lines). The generated header names the
   evidence file and the schema's size and SHA-256. Then
   `cargo xtask apiset-table` and `api-status --write` as before. D18's
   format, lookup rule and `importer=host` exceptions are unchanged.
   - To check (r1, `apiset-file*`): whether the in-memory schema equals
     System32\apisetschema.dll's `.apiset` section byte for byte (no
     extension schema merged); whether the file's SHA-256 matches any client
     24H2 build Winbindex lists (then the client file is the same binary).
   - Recorded with slice 2: the contracts 26100 adds, drops or re-hosts
     against the 19045 file, and each decision that names a host (D103,
     D305, D307, D318, D325, D435, D505) re-checked against them.
2. **Syscall reference.** `import-syscalls` selects the
   `Windows 11 and Server (11 24H2)` column (`TARGET_BUILD_COLUMN`) at the
   same pinned commit; `in_target` then counts 489. r1's `observe syscall`
   lines (every `Nt*` export whose body is `4C 8B D1 B8 <imm32>`) must list
   the same names; a name in one list only is recorded before the file is
   regenerated. Windows' numbers are evidence only: minwine's stay in
   `nt-types` (claude.md: never renumber).
3. **Version fields.**
   - From r1 as observed (shared by client and server builds of 26100):
     major 10, minor 0, build 26100 in the PEB, `RtlGetVersion`,
     `RtlGetNtVersionNumbers` (with its 0xF0000000 marker) and
     `KUSER_SHARED_DATA`; `OSPlatformId`, `OSCSDVersion` and `CSDVersion`;
     the registry's `CurrentBuild`, `CurrentBuildNumber`,
     `CurrentMajorVersionNumber`, `CurrentMinorVersionNumber`,
     `CurrentVersion`, `DisplayVersion`, `ReleaseId`, `BuildLab`,
     `BuildLabEx` and `BuildBranch`, and the information-class bounds of
     the inventory's items a12 to a16.
   - Client values, not Server 2025's: the product type (`RtlGetVersion`'s
     `wProductType`, `RtlGetNtProductType`, `KUSER_SHARED_DATA.NtProductType`:
     1, VER_NT_WORKSTATION, as minwine reports today), `ProductOptions\ProductType`
     (`WinNT`), the suite masks (`RtlGetVersion`'s `wSuiteMask` 0x100 today;
     `KUSER_SHARED_DATA.SuiteMask`, 0 today), `GetProductInfo`
     (`PRODUCT_PROFESSIONAL` today), and the registry's `ProductName`,
     `EditionID`, `InstallationType` and `CompositionEditionID`. r1 shows
     the server's values for each; the client values wait on the user's
     answer to open question 1 and are not decided here.
   - `UBR` (and anything printing the update revision) waits on open
     question 2.
4. **What stays.** D59's 6.2.9200 for `GetVersion(Ex)` and
   `VerifyVersionInfo` without a compatibility manifest (D587 item 5);
   r1's `win32-*` lines are its 26100 evidence.
5. **The oracle (D17) is not changed by this entry.** Slice 3 changes it
   with its own entry; the observation above (no `Version` setting plus a
   registry build of 26100) is its candidate, with the suite-mask difference
   kept out of goldens as D49 requires.

**Open questions (for the user).**
1. The client-only values in rule 3 need a client source. Server 2025
   cannot show them, Microsoft Learn documents their meanings but not an
   edition's values, and Wine is not evidence. A run of
   `m9_version_probe.exe` on a Windows 11 24H2 Pro machine would settle all
   of them at once (and give a client in-memory API set schema to compare).
   Without one, which values minwine keeps (today's 0x100, product type 1,
   `PRODUCT_PROFESSIONAL`, "Windows 10 Pro", "Professional", "Client") is
   the user's call.
2. The update revision: the runner's (a server revision, 33828 in Task 36's
   runs) or a client 24H2 revision, which the API set schema of rule 1 then
   does not match.

**Rules out.** Copying Wine's version tables or registry values; taking a
26100 value from documentation where a native run can show it; regenerating
`api/apiset.txt` or `api/reference/nt-syscalls-x64.tsv` from anything but the
filed run and the pinned j00ru commit; reporting Server 2025's product type,
suite mask or edition names as minwine's.
