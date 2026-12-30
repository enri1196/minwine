# D597. M9 Task 51: the information class bounds of 10.0.26100, from run r1 (amends D45)

- **Status:** active
- **Recorded:** 2026-11-30
- **Milestone:** M9
- **Amended by:** D1645
- **Superseded by:** —

**Decision.** The bounds that separate a valid class minwine does not
implement (`STATUS_NOT_IMPLEMENTED`) from an invalid one
(`STATUS_INVALID_INFO_CLASS`) are 10.0.26100's, read from native run r1 of
`m9_version_probe` (run 46490587453, `windows-2025`, 10.0.26100.33828,
`docs/m9-evidence/task51-version-r1-windows/`). Its `classes-*` lines call
each class with a zero-length buffer: a valid class answers
`STATUS_INFO_LENGTH_MISMATCH` or another status, an invalid one
`STATUS_INVALID_INFO_CLASS` (0xC0000003). Each bound is one past the last
class r1 does not refuse, where every class above it up to the probe's
limit is refused.

| Call | Constant | 19045 | 26100 | r1 |
|---|---|---|---|---|
| `NtQueryInformationFile`, `NtSetInformationFile` | `info_class::FILE_MAXIMUM_INFORMATION` | 76 | 83 | `classes-file-query` 82 the last valid, `classes-file-set` 76; both refuse 83 to 127 |
| `NtQueryVolumeInformationFile` | `fs_class::MAXIMUM` | 15 | 16 | `classes-volume-query` 1 and 3 to 15 valid, 16 to 47 refused |
| `NtQueryInformationThread`, `NtSetInformationThread` | `thread_class::MAX_CLASS` | 51 | 60 | `classes-thread-query` 59 the last valid, 60 to 95 refused |
| `NtQueryInformationProcess` | `MAX_PROCESS_CLASS` | 0x100 | 118 | `classes-process-query` 117 the last valid, 118 to 159 refused |
| `NtQuerySystemInformation` | `MAX_SYSTEM_CLASS` | 0x100 | 254 | `classes-system-query` 253 the last valid, 254 and 255 refused |
| `NtQueryObject` | `object_class::MAXIMUM` | 8 | 5 | `classes-object-query` 0 to 4 valid, 5 to 23 refused |

The key and value classes already match: `NtQueryKey` refuses class 9 and
up and `NtQueryValueKey` class 5 and up with `STATUS_INVALID_PARAMETER`
(`classes-key-query 0-8:c0000023 9-23:c000000d`, `classes-value-query
0-4:c0000023 5-15:c000000d`), as `crates/nt-layer/src/registry/info.rs`
does (D305).

**Notes.**
- The thread bound is shared by query and set; r1 probes query only, so
  the set side's 60 is the same `MaxThreadInfoClass`, not observed.
- r1 probed system classes 0 to 255 only; classes from 256 stay invalid as
  before.
- The object bound is a query bound: 5 and 6 (the session classes) are
  set-only and 7 is refused too, so `NtQueryObject` now refuses 5 to 7 as
  r1 shows. `NtSetInformationObject` answers `STATUS_INVALID_INFO_CLASS`
  for every class but the handle flags, as before.
- Inside the bounds, minwine still answers `STATUS_NOT_IMPLEMENTED` for a
  class it lacks where Windows may answer another status for that class
  (for instance the directory classes 1 to 3 that `NtQueryInformationFile`
  refuses); this entry moves the bounds only.

**Amends.** D45 (its "classes 1 to 75" for files and "classes below 0x100"
for the process and system queries).

**Rules out.** Taking a bound from phnt or the SDK where r1 shows it.
