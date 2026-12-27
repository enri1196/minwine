# D882. M11: Volume GUID paths of the C: and Z: volumes, derived from the drive letter (amends D880)

- **Status:** active
- **Recorded:** 2026-12-14
- **Milestone:** M11
- **Amended by:** D1304, D1416
- **Superseded by:** —

C: and Z: (D97) are two volumes. Each has one volume GUID path,
`\\?\Volume{GUID}\`, whose GUID is derived from the drive letter, so it is
the same in every call, process and prefix. kernelbase implements
`GetVolumeNameForVolumeMountPointW` and `GetVolumePathNamesForVolumeNameW`
over that model, and kernel32 exports both through the `k32_` jump (D860).
This moves both functions out of D880's "left fail-closed" list: a
program's startup path reaches `GetVolumeNameForVolumeMountPointW`.

## The model

- minwine has no mount manager and no volume GUIDs of its own. The drive
  set is the one `GetLogicalDrives` and `GetLogicalDriveStringsW` already
  report: C: and Z:.
- Both drives share one serial number and one size (D58). They are still
  two volumes here, because they are two different directory trees: C: is
  the prefix's `drive_c` and Z: the host root (D97). One GUID path whose
  root were both trees could not be right.
- The GUID is two FNV-1a 64 passes over `<letter>:minwine-volume`, the
  second seeded with the first. Its version nibble is set to 4 and its
  variant to RFC 4122's. It is written in lowercase hex, as Learn's
  examples show volume GUIDs. The values are pinned in `rtl::volume`'s
  tests:
  - C: is `{f337767f-14f3-4bb2-b222-e24168967b5d}`;
  - Z: is `{884abbfd-a64b-4ae3-b52d-fd82bf20c6e5}`.
- The logic is host-tested in `crates/rtl/src/volume.rs`.

## What the functions answer

- **`GetVolumeNameForVolumeMountPointW`** gives the GUID path for a drive
  root (`X:\` or `\\?\X:\`) or for the GUID path itself. Learn calls a
  volume GUID path a volume mount point.
  - minwine has no mounted folders. Any other path is opened as a
    directory. If it exists, the call fails with
    `ERROR_NOT_A_REPARSE_POINT`; if not, with the open's error, for
    example `ERROR_PATH_NOT_FOUND` for an unmapped drive.
  - Learn requires the trailing backslash and names no error codes. These
    answers are inferred: NULL gives `ERROR_INVALID_PARAMETER`, no trailing
    backslash `ERROR_INVALID_NAME`, and a buffer under 50 units (Learn's
    "reasonable size") `ERROR_FILENAME_EXCED_RANGE`, as
    `GetVolumePathNameW` answers a short buffer.
- **`GetVolumePathNamesForVolumeNameW`** gives the volume's one drive path
  as a list, `X:\`, its NUL and the closing NUL: 5 units.
  - From Learn: a short buffer fails with `ERROR_MORE_DATA`, and
    `*lpcchReturnLength` receives the size needed. On success it receives
    the units copied.
  - Inferred:
    - a short buffer keeps the whole strings that fit, which is Learn's "as
      much of the list as possible";
    - a GUID path in Learn's form that names no volume gives
      `ERROR_FILE_NOT_FOUND`, any other string `ERROR_INVALID_NAME`, and
      NULL `ERROR_INVALID_PARAMETER`;
    - a NULL buffer counts as no room, and a NULL length pointer is not
      written.

## Limits

- A volume GUID path is not a name in minwine's object namespace. Opening
  `\\?\Volume{GUID}\` with `CreateFileW`, or passing it to
  `GetVolumeInformationW`, fails with a path error. It fails visibly; it
  does not reach the drive.
- The ANSI forms, `FindFirstVolumeW` and the other volume enumeration
  functions stay missing.

## Unobserved on Windows

No native run was made. The conformance case `m11_volume_names`
(`oracle = no`) checks what Learn states and what this decision chooses.
It prints every inferred error code, and the GUID itself, as `observe`
lines.

This decision rules out:

- a GUID that changes between calls, processes or prefixes;
- a random GUID stored in the prefix;
- one volume for both drives.
