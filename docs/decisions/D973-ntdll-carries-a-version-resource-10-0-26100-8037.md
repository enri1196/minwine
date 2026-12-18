# D973. ntdll carries a version resource, 10.0.26100.8037

- **Status:** active
- **Recorded:** 2026-12-18
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

minwine's ntdll has a `VS_VERSION_INFO` resource whose file and product
version is the Windows build minwine reports: 10.0.26100.8037 (D595, D604).
The numbers come from `nt_types::layout`: `OS_MAJOR`, `OS_MINOR`, `OS_BUILD`
and the new `OS_REVISION` (8037, the update revision D604 seeds). ntdll's
build script writes the resource through `guest_build::windows_version`,
which uses D855's `version_resource`. The description is "NT Layer DLL",
the `FileDescription` Windows' ntdll carries. The other string values come
from D855's writer.

## Context

After `MD5Init` (D971), `preloader.dll` calls `LdrFindResource_U(ntdll,
{RT_VERSION, 1, 0}, 3)` and `LdrAccessResource`. It then reads
`VS_FIXEDFILEINFO` (signature 0xFEEF04BD, `dwFileVersionMS` and `LS`) to
refuse old Windows: 10.0 builds below 14393, 8.1 without KB5022352, and so
on. minwine's ntdll had no version resource. The lookup failed with
`STATUS_RESOURCE_TYPE_NOT_FOUND` (0xC0000089), which went to the error
reporter (run am23 in `docs/m11-evidence/pspc-appmgr/appmgr-trace.txt`).
With the resource, `LdrAccessResource` returns 0 and the check passes (run
am25).

## Observed and inferred

The version follows D595 and D604, which come from native runs. That
ntdll's file version matches the reported build and revision is how
Windows ships ntdll: its file version is the OS build and the update
revision. This was not observed for ntdll in a native run for this entry.
The registry seed still writes 8037 itself. It is not yet read from
`OS_REVISION`; making it do so is a follow-up.
