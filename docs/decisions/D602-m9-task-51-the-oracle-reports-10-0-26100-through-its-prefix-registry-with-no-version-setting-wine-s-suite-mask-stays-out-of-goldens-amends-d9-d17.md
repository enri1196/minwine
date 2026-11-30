# D602. M9 Task 51: the oracle reports 10.0.26100 through its prefix registry, with no Version setting; Wine's suite mask stays out of goldens (amends D9, D17)

- **Status:** active
- **Recorded:** 2026-11-30
- **Milestone:** M9
- **Amended by:** D604
- **Superseded by:** —

**Decision.** `cargo xtask oracle` no longer writes `Version` = `win10`
under `HKCU\Software\Wine`. After `wineboot -i` it sets four values under
`HKLM\Software\Microsoft\Windows NT\CurrentVersion` of its fresh prefix:
`CurrentMajorVersionNumber` and `CurrentMinorVersionNumber` (REG_DWORD) and
`CurrentBuildNumber` and `CurrentBuild` (REG_SZ), taken from
`nt_types::layout::OS_MAJOR`, `OS_MINOR` and `OS_BUILD`, so the oracle
reports the version minwine reports: 10.0.26100 today. This is D594 rule 5's
candidate. Wine then reports `RtlGetVersion`'s and `GetVersionEx`'s suite
mask as 0, where minwine reports the client value 0x100 (D594 rule 3,
D595), so no golden prints that mask (D49): `ntdll_m4` and `k32_more` stop
printing it, and `k32_selfcheck` (`oracle = no`) checks it.

**Context.**
- D17 set `win10`, which reported 10.0.19045 (D9). Wine 11.23 (the
  installed oracle, D172) has no 24H2 entry: `win11` reports 10.0.22000.
  With no `Version` value, Wine builds the version from the prefix
  registry. Checked on 2026-11-30 in a scratch prefix with the oracle's
  environment and `m9_version_probe`: the major and minor numbers come from
  the two DWORDs, the build from `CurrentBuildNumber` (setting only
  `CurrentBuild` to 26100 left the build at 19045), and the product type
  from `ProductOptions\ProductType`. `wineboot -i` writes no `Version`
  value, and its registry holds Wine's 19045 values (`CurrentBuild` and
  `CurrentBuildNumber` 19045, 10 and 0, `CurrentVersion` 6.3,
  `ProductType` `WinNT`), so the registry values must change too.
  `CurrentBuild` is set to the same build so a program reading either value
  sees one version; `ProductType` `WinNT` (product type 1) is Wine's
  default and minwine's, and is left as it is.
- What Wine reports with this setting, against `win10` (same Wine, same
  probe): the PEB, `RtlGetVersion` and `KUSER_SHARED_DATA.NtBuildNumber`
  say 10.0.26100, `RtlGetNtVersionNumbers` 0xF00065F4, product type 1;
  `GetVersion(Ex)` still says 6.2.9200 without a manifest (D59);
  `VerifyVersionInfo` for a build of at least 22000 or equal to 26100 now
  succeeds. The suite masks change: `RtlGetVersion`'s and `GetVersionEx`'s
  from 0x100 to 0, `KUSER_SHARED_DATA.SuiteMask` from 0x100 to 0, and so a
  `VER_SUITENAME` check of `VER_SUITE_SINGLEUSERTS` now fails.
- minwine reports `RtlGetVersion`'s and `GetVersionEx`'s suite mask as
  0x100 and `KUSER_SHARED_DATA.SuiteMask` as 0 (D595); Task 51 leaves both
  until the user's Windows 11 client run (D594 open question 1). Wine's
  `KUSER_SHARED_DATA.SuiteMask` of 0 equals minwine's; no golden prints it.
- A full oracle run with `win10` and one with this setting, under the same
  Wine 11.23, differ only in `ntdll_m4` (the build line, the suite mask,
  `RtlGetNtVersionNumbers`) and `k32_more` (the suite mask of
  `GetVersionExW`), besides the addresses in three stderr goldens of
  unhandled exceptions, which differ from run to run. The execution record
  of Task 51 (slice 3) lists the runs and logs.

**Rules.**
1. The oracle's version follows `nt_types::layout`; a later change of the
   reported build changes the oracle with it, and the goldens that print
   the build are re-recorded through `cargo xtask oracle`.
2. No golden prints `RtlGetVersion`'s or `GetVersionEx`'s suite mask while
   Wine and minwine disagree on it. `k32_selfcheck` checks both against
   minwine's value (0x100); when the client run settles the client value,
   that check moves with it (D594, D595).
3. The cases keep their oracle: only the suite mask is dropped from their
   output, because Wine agrees with every other line they print.

**Rules out.** Setting `Version` = `win11` (10.0.22000, not minwine's
build); copying Wine's version table or registry values into minwine;
setting other `CurrentVersion` values in the oracle's prefix (`ProductName`,
`EditionID`, `UBR` and the rest wait on the client run, and Wine does not
read them for the version); marking `ntdll_m4` or `k32_more` `oracle = no`
for one value.
