# D100. API targets across the whole ladder and the finished-milestone check (M8a)

- **Status:** active
- **Recorded:** —
- **Milestone:** M8a
- **Amended by:** —
- **Superseded by:** —

- `api/scope.txt` targets cover the whole milestone ladder, `M0` to `M11`
  (D89: M9 windowing, input and audio; M10 graphics; M11 game
  compatibility). `M12` and above, leading zeros and sub-milestones such as
  `M8a` are refused: CRT work stays `M8`. `api-status --target M10` filters
  by them, and `api/STATUS.md` lists every milestone of the ladder for the
  core tier and the targets in use for the later tier.
- `--strict`, which CI runs, now also refuses a core-tier export that
  targets a finished milestone (up to `conformance::IMPLEMENTED`, now M7)
  but is still missing. This enforces docs/api-coverage.md's rule that a
  milestone is done only when everything targeting it is tested or
  explicitly moved. A stub is an explicit, recorded state and passes.
- The check found 20 functions M4 had kept since it closed: kernelbase-
  hosted API set functions that M4's broad globs (`*File*`, `Virtual*`,
  `*TimeZone*`, `GetSystemTime*`) caught, plus `IsApiSetImplemented`. As in
  D60, they are moved by explicit rules ahead of the M4 globs:
  `GetFileVersionInfo*` and `VerFindFile*` to M8 with D60's resource work,
  `VirtualAlloc2*`, `VirtualAllocFromApp`, `VirtualProtectFromApp`,
  `VirtualUnlockEx`, `PathCchRemoveFileSpec`,
  `GetSystemTimeAdjustmentPrecise`, `EnumDynamicTimeZoneInformation`,
  `GetDynamicTimeZoneInformationEffectiveYears` and `IsApiSetImplemented` to
  later. M4 now has no missing function. No later-tier DLL gets an M9–M11
  rule yet; those milestones plan their own.
