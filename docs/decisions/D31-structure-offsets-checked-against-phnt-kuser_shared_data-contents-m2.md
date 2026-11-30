# D31. Structure offsets checked against phnt; `KUSER_SHARED_DATA` contents (M2)

- **Status:** active
- **Recorded:** —
- **Milestone:** M2
- **Amended by:** D595, D604
- **Superseded by:** —

The TEB, PEB and `RTL_USER_PROCESS_PARAMETERS` offsets in `nt_types::layout` were checked against phnt (commit `53fbbdc`, 2026-03-25). Their structure definitions were compiled with llvm-mingw and `offsetof` printed under Wine. All plan §7 offsets match. The `KUSER_SHARED_DATA` offsets match phnt's own `static_assert`s.

phnt describes the newest Windows, so its sizes are larger than 10.0.19045's. The allocations use 10.0.19045 sizes rounded up to pages: the TEB is 0x1838 bytes (2 pages), the PEB 0x7C8 (1 page), and the process parameters structure 0x440 (up to `DefaultThreadpoolThreadMaximum`).

`KUSER_SHARED_DATA` holds the static fields only:
- `NtMajorVersion`/`NtMinorVersion`/`NtBuildNumber` 10.0.19045;
- `NtProductType` 1 (workstation) with `ProductTypeIsValid`;
- `NativeProcessorArchitecture` 9 (AMD64);
- `ImageNumberLow`/`High` 0x8664;
- `NtSystemRoot` `C:\Windows`.

The time fields stay zero until time is implemented (M4), and the page is read-only.
