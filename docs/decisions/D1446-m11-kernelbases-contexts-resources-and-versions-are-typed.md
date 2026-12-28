# D1446. M11: kernelbase's contexts, resources and versions are typed

- **Status:** active
- **Recorded:** 2026-12-28
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

**Decision.** The third area of kernelbase.dll is converted as D1444 and D1445 did the first two: activation contexts, resources and their strings, file versions, the system's version, and the languages with their MUI strings. The version functions answer as native run B29 shows Windows', and with that three inferred rules go. Runs B29 and B30 are in `docs/m11-evidence/typed/`. It amends D197, D315, D767, D768 and D902.

**Types.** `HActCtx`, the cookie of an activated context (`Cookie`), a found resource (`DataEntry`), a loaded one and `VersionBlock` are types of their own, so a context is no cookie and a found resource is not its data. `Id` is a resource's name or number. The compiled context keeps the typed records of D708.

**File versions.** What changes in older decisions:
- *D768:* the wide functions, too, leave the ANSI copies of the strings behind the block; it had the room zero, as inferred. `VerQueryValueA` finds a string in a block that `GetFileVersionInfoW` made (run B29).
- *D767:* the size asked for is twice the block's length rounded up to 4, plus 4: 492 for 242 bytes. It had 2n + 4, which is the same only when n is a multiple of 4. A block of the wide functions has the mark too.
- *D197:* no flag is refused; it had error 87. A buffer of 0 or 1 bytes is error 122, before the file is looked at; it had 87.
- *D902:* a name that is NULL or empty is error 1812, and no search or opening is tried.
- `VerQueryValue` sets the last error to 0 after success. What is not found is error 1813 with the length 0, a block of no length error 13.

D834 stays: a file without a resource directory is error 1813, one without a version 1814.

**Contexts** (D315). `CreateActCtx` compares `cbSize` with the fields that the flags name and refuses less with error 87; D315 took any size but 0. An architecture above 14 and an empty directory are error 87, an empty source error 8.

**Resources.** The name `#7x` is the number 7 and `#x` is 0. `LoadString` takes the low 16 bits of a number and empties the buffer when there is no string. `EnumResourceTypesEx` takes the flag 0x10. `VerifyVersionInfo` with a mask but no condition is error 1150.

**Defects of the DLL before.** Each part named here is one of `m11_kernelbase_resources` and fails there, in both widths:
- A manifest that also names an optional second version of a private assembly ended the process (`X-twice`).
- `LoadString` with a number above 16 bits read outside the module's table (`R-strings`).
- In a UTF-8 process a resource's name or type that needs more bytes than units came as an empty one (`R-utf8`).
- `RegLoadMUIString` failed when the value grew between two readings (`R-mui`).
- A bad pointer left blocks, files and mappings behind in 16 calls (`L-resources`).
- Paths above 1,024 and strings above 4,096 characters were refused (no test).

Two suspicions were not confirmed on it and are no repairs: an assembly's directory that becomes NULL, and a name that grows during `VerFindFile`. The order in which `SetEnvironmentStringsW` looks at a block before it changes anything has no test that fails there either (D1444).

**What is Windows' own.** Windows leaks in most parts of `L-resources`. That part and `R-mui` are the cases `m11_kernelbase_resources_own`, which are not asked of Windows.

**Inferred.**
- The smallest buffer of the version functions is 6 bytes, the head of a block. Windows refuses 0 and 1; what is between was not asked.
- The four bytes "ANSI" between the block and the copies are minwine's own mark. What Windows has there is not known, nor how it lays out the copies.

**Locks.** This area has none of its own. Activated contexts are in the thread's own list.

**Where minwine still differs from Windows.**
- A manifest whose `optional` dependency is missing makes no context on Windows (14001); minwine makes one. The reading of manifests is `crates/manifest`, which other parts use.
- `LoadString` with room for −1 characters, `GetFileVersionInfo` without a buffer, `VerQueryValue` without a block, path or place and `CreateActCtx(NULL)` fault on Windows and are an error here. `FindResource` faults here for a bad place and is error 87 in a 64-bit process there.
- `EnumResourceTypes` without a routine is error 87, on Windows 998 or a fault; the flag 2 is error 120, there 15100.
- `VerFindFileA` asks for too few bytes on Windows when the code page is UTF-8; minwine asks for enough.

**What it rules out.** A second reading of a manifest's, a resource's or a version's name that was measured. Room behind a version block that only one of the two forms fills.

**Checks.** See D1445, which has those of the first three areas together. `k32_file_version_subset` held the three inferred rules and follows Windows now. After run B30, where `R-strings` faulted for room −1, the test catches that; it has not been asked of Windows again. That `LoadStringW` with room 0 stores the address of an empty string is as the DLL before did it, and is not known from Windows.
