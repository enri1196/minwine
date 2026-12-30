# D984. \KnownDlls is an object directory of image sections of minwine's own System32 DLLs, with the four directory and symbolic-link calls and ntdll's _snwprintf_s

- **Status:** active
- **Recorded:** 2026-12-19
- **Milestone:** M11
- **Amended by:** D1300, D1400, D1436
- **Superseded by:** —

minwine has a `\KnownDlls` object directory, as native run 50474286286 of
`m11_knowndlls_probe` shows it on Windows 26100. The directory holds a
`SEC_IMAGE` section for each of the run's 43 DLL names that minwine's
System32 holds, made from minwine's own DLL, never from a Windows file. It
also holds the symbolic link `KnownDllPath`, whose target is
`C:\Windows\System32`. `\KnownDlls32` is an empty directory. Four NT calls
are added as syscalls 187 to 190 (Broker class), with `Zw*` aliases:
`NtOpenDirectoryObject`, `NtQueryDirectoryObject`,
`NtOpenSymbolicLinkObject` and `NtQuerySymbolicLinkObject`.
`NtOpenSection` opens `\KnownDlls\<name>`. ntdll exports `_snwprintf_s`.

## Why

The PS PC SDK packer in God of War Ragnarök's helpers (`PsPcSdkAppMgr.exe`
and the other Sony processes) calls `NtOpenSection(\KnownDlls\ntdll.dll)`
through a raw `syscall` right after its single-stepped one (D982). Without a
`\KnownDlls` minwine answered `STATUS_OBJECT_PATH_NOT_FOUND` (0xC000003A).
`preloader.dll`'s error reporter then called `ntdll!_snwprintf_s`, which
minwine lacked, and each helper ended with exit code 2
(`docs/m11-evidence/pspc-appmgr/appmgr-trace.txt`, section 7).

## The rules

### Observed

The run is filed in `docs/m11-evidence/knowndlls/run-50474286286/` (Windows
Server 2025, build 26100), from `tests/guest-progs/m11_knowndlls_probe.c`.

- `NtOpenDirectoryObject(\KnownDlls, DIRECTORY_QUERY | DIRECTORY_TRAVERSE)`
  succeeds. `NtQueryDirectoryObject` with one entry a call lists 44
  entries and then answers `STATUS_NO_MORE_ENTRIES` (0x8000001A). 43 of them
  are type `Section`, and `KnownDllPath` is type `SymbolicLink`. The names
  keep Windows' spelling, for example `COMCTL32.dll`, `PSAPI.DLL` and
  `Setupapi.dll`.
- `\KnownDlls32` opens.
- `KnownDllPath` opens with `SYMBOLIC_LINK_QUERY`. Its target is
  `C:\Windows\System32`, and `ReturnedLength` is 40, which counts the NUL.
- `NtOpenSection` with `SECTION_MAP_READ | SECTION_MAP_EXECUTE |
  SECTION_QUERY` and `OBJ_CASE_INSENSITIVE`:
  - `ntdll.dll`, `kernel32.dll`, `kernelbase.dll` and `user32.dll` succeed;
  - `version.dll` and `ntdll` (no extension) are
    `STATUS_OBJECT_NAME_NOT_FOUND`;
  - without `OBJ_CASE_INSENSITIVE`, `NTDLL.DLL` is
    `STATUS_OBJECT_NAME_NOT_FOUND` and `ntdll.dll` succeeds.
- Access to the ntdll section: `SECTION_MAP_READ`, `SECTION_MAP_EXECUTE`,
  `SECTION_QUERY` and `SECTION_MAP_WRITE`, each alone, succeed.
  `SECTION_ALL_ACCESS` and 0 are `STATUS_ACCESS_DENIED`.
- `NtQuerySection(SectionBasicInformation)` gives `AllocationAttributes`
  0x01800000 (`SEC_FILE | SEC_IMAGE`) and the image's `SizeOfImage`.
  `SectionImageInformation`'s `TransferAddress` is the loaded ntdll's entry
  point.
- A view of the ntdll or kernel32 section lands away from the loaded
  image with `STATUS_IMAGE_NOT_AT_BASE` (0x40000003). Its headers, export
  directory, `ZwClose` stub and size equal the loaded image's. A view of
  the user32 section, which the probe had not loaded, succeeds at its
  preferred base. The views are `MEM_IMAGE` with `PAGE_READONLY` at the
  base.
- The packer's raw `NtOpenSection`, numbered by the `Zw*` export order
  (D953), succeeds and returns a handle.

### Inferred, not observed

The run did not show these. They are labelled as inferred in the code and
the tests.

- **Directory buffer layout.** `NtQueryDirectoryObject` writes
  `OBJECT_DIRECTORY_INFORMATION` entries (two `UNICODE_STRING`s), one
  zeroed entry, then the NUL-terminated strings, as phnt and the Windows
  driver documentation describe. `Context` is the index of the next
  entry.
- **Short buffers.**
  - When some entries but not all fit, the answer is
    `STATUS_MORE_ENTRIES` (0x105).
  - When not even one fits, the answer is `STATUS_BUFFER_TOO_SMALL`, with
    `ReturnLength` the size of that one.
  - When the link query's buffer has no room for the target and its NUL,
    the answer is `STATUS_BUFFER_TOO_SMALL`, with `ReturnedLength` 40.
- **Access.**
  - A directory grants `DIRECTORY_QUERY`, `DIRECTORY_TRAVERSE` and
    `READ_CONTROL` at most.
  - The link grants `SYMBOLIC_LINK_QUERY` and `READ_CONTROL` at most.
  - A section grants the four rights the run allowed, and `READ_CONTROL`.
  - Other rights, and access 0, are `STATUS_ACCESS_DENIED`.
    `MAXIMUM_ALLOWED` grants everything allowed.
  - Querying needs `DIRECTORY_QUERY` or `SYMBOLIC_LINK_QUERY`.
  - A name relative to a directory handle needs `DIRECTORY_TRAVERSE`.
- **Names.**
  - The directory part (`\KnownDlls`) matches without case, as minwine's
    other object directories do.
  - An empty leaf is `STATUS_OBJECT_NAME_INVALID`.
  - A path below a leaf is `STATUS_OBJECT_PATH_NOT_FOUND`.
  - A relative name that starts with `\` is
    `STATUS_OBJECT_PATH_SYNTAX_BAD`.
  - Opening an object as another type is `STATUS_OBJECT_TYPE_MISMATCH`.
  - Attributes outside `OBJ_VALID_ATTRIBUTES` are
    `STATUS_INVALID_PARAMETER`.
- **The sections.** Their protection is `PAGE_EXECUTE`. They read the DLL
  with read and execute access, sharing read and delete.
- **`_snwprintf_s`** follows the buffer rules Microsoft Learn gives for the
  secure CRT function:
  - a NULL format, a NULL buffer with a size or count, or a size of 0 is
    -1;
  - a count of 0 empties the buffer and is -1;
  - with `_TRUNCATE`, or a count below the size, what fits is stored,
    terminated, and the answer is -1 when output was cut;
  - otherwise output that does not fit empties the buffer and is -1.

  ntdll has no invalid parameter handler or `errno` to report through. `%s`
  is wide.

## How minwine does it

- **Making the sections.** The NT layer makes a section at the first open
  of its name, through the same three-phase image section path as
  `NtCreateSection(SEC_IMAGE)`, and keeps it for the life of the process.
  Every later open shares it. Windows' session manager makes them at boot.
  Making them lazily is not visible to a program: each open answers as if
  the section had always been there.
- **Which names are present.** A name is in the directory exactly when
  System32 holds its DLL as a file. 28 of the 43 are present. That count
  includes `NORMALIZ.dll` and `WLDAP32.dll`, which are absent-DLL images
  (D735) that load as they do through `LoadLibrary`. The 15 missing names
  are:
  - `clbcatq.dll`, `coml2.dll`, `difxapi.dll`, `gdi32full.dll`,
    `MSCTF.dll`, `msvcp_win.dll`, `NSI.dll`, `sechost.dll`, `win32u.dll` and
    `wintypes.dll`: minwine does not implement these DLLs;
  - `wow64.dll`, `wow64base.dll`, `wow64con.dll`, `wow64cpu.dll` and
    `wow64win.dll`: 32-bit programs are a non-goal (plan §1).

  A DLL that minwine adds to System32 later joins the directory without
  any change here.
- **The loader.** minwine's loader still maps DLLs from their files. A
  `\KnownDlls` section and the loaded image come from the same bytes, and
  the image's preferred base is the loaded base, so the run's comparisons
  hold.
- **No general object namespace.** Only `\KnownDlls` and `\KnownDlls32`
  are modelled. Other names given to `NtOpenDirectoryObject` or
  `NtOpenSymbolicLinkObject` are `STATUS_NOT_IMPLEMENTED`, which fails
  visibly.
- **Handles.** A directory or link handle is a new `Object::Namespace` in
  the handle table. `NtQueryObject` gives its type name and its name.
  `NtDuplicateObject` works on it. It is not waitable, and child processes
  do not inherit it.

## What this rules out

- Copying or mapping any Windows file.
- Answering an open of a name minwine's System32 lacks with success.
- Code for the packer specifically: the rules apply to every program.
- A full object manager namespace (`\BaseNamedObjects` directories,
  `\Device`, `\GLOBAL??` links) as part of this decision.
