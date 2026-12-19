# D974. NtMapViewOfSection accepts MEM_DIFFERENT_IMAGE_BASE_OK (amends D170)

- **Status:** active
- **Recorded:** 2026-12-18
- **Milestone:** M11
- **Amended by:** D981
- **Superseded by:** —

`NtMapViewOfSection` accepts the allocation type
`MEM_DIFFERENT_IMAGE_BASE_OK` (0x800000, `winnt.h`) and ignores it, as it
ignores `MEM_TOP_DOWN` (D170 step 4, D173). Every other unknown bit is still
`STATUS_INVALID_PARAMETER` (D173).

## Context

`preloader.dll` (D968) maps `runtime.dll`, the packer's runtime, with
`NtCreateSection(SEC_IMAGE, PAGE_EXECUTE)`. It then calls
`NtMapViewOfSection(..., ViewShare, MEM_DIFFERENT_IMAGE_BASE_OK,
PAGE_EXECUTE_WRITECOPY)` at fixed bases near ntdll, stepping 2 MiB at a
time. It retries without the flag only when the status is
`STATUS_INVALID_PARAMETER_9`. minwine answered `STATUS_INVALID_PARAMETER`
for every base, and the packer reported 0xC00004C2 (runs am25 and am26 in
`docs/m11-evidence/pspc-appmgr/appmgr-trace.txt`). With the flag accepted,
`runtime.dll`'s view lands at 0x3ff802200000 and the packer goes on.

## Observed and inferred

The flag's name and value are in the SDK's `winnt.h`. Microsoft Learn does
not document it for `NtMapViewOfSection`. Its meaning, that an image view
may go to a base other than the one the memory manager would choose, is
inferred from its name. The fallback on `_9` suggests older kernels refuse
it. minwine already places an image view at the base asked for and
reports `STATUS_IMAGE_NOT_AT_BASE` when that is not the preferred base
(D445), so ignoring the flag changes nothing there. Accepting it was not
observed on Windows, and no native run was made for this entry.

## Tests

`nt-layer`'s `view_access_and_protection_matrices`: the flag is granted, and
the flag with `MEM_RESERVE` is still `STATUS_INVALID_PARAMETER`.
