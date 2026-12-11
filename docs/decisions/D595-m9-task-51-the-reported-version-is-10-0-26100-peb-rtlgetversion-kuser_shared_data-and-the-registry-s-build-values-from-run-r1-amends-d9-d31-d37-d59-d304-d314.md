# D595. M9 Task 51: the reported version is 10.0.26100: PEB, RtlGetVersion, KUSER_SHARED_DATA and the registry's build values from run r1 (amends D9, D31, D37, D59, D304, D314)

- **Status:** active
- **Recorded:** 2026-11-30
- **Milestone:** M9
- **Amended by:** D604, D799
- **Superseded by:** —

**Decision.** minwine reports build 26100 wherever it reported 19045, with
the values 10.0.26100's client and server builds share taken from native
run r1 of `m9_version_probe` (run 46490587453, `windows-2025`, Windows
Server 2025 Datacenter 10.0.26100.33828, built from `f58dae4`, filed as
`docs/m9-evidence/task51-version-r1-windows/`), as D594 rule 3 lays down.
The values that differ between client and server editions, and those that
carry the update revision, are not changed by this entry: they wait on the
run of the same probe on the user's Windows 11 24H2 PC, which the user
chose on 2026-11-30 as their source (and, for the update revision, the run
the API set schema comes from). This is Task 51's slice 2a.

**What moves (r1's lines in brackets).**
- *The build number* `nt_types::layout::OS_BUILD` is 26100 [`peb-version
  major=10 minor=0 build=26100 csd=0x0 platform=2`]. Through it: the PEB's
  `OSBuildNumber`; `KUSER_SHARED_DATA.NtBuildNumber` [`kusd-nt-build-number
  0x65f4`]; `RtlGetVersion` [`rtl-get-version-w st=0x0 major=10 minor=0
  build=26100 platform=2 csd=(empty)`]; `RtlGetNtVersionNumbers`, 0xF00065F4
  with its free-build marker [`rtl-nt-version-numbers major=10 minor=0
  build=0xf00065f4 build-low=26100`]; `RtlVerifyVersionInfo`, which
  compares against it [`rtl-verify-build-eq-26100 0x0`,
  `rtl-verify-build-gt-26100 0xc0000059`]; and kernelbase's answer for a
  manifest naming the Windows 10 GUID (D314).
- *`KUSER_SHARED_DATA`* also gains two fields every 26100 machine shares:
  `TestRetInstruction` 0xC3 [`kusd-test-ret-instruction 0xc3`] and
  `ActiveGroupCount` 1 [`kusd-active-group-count 0x1`], minwine having one
  processor group (its affinity masks are 64 bits). The fields minwine
  already sets match r1: `TickCountMultiplier` 0x0FA00000, the image
  numbers 0x8664, `NativeProcessorArchitecture` 9, `ProductTypeIsValid` 1,
  `NtMajorVersion`/`NtMinorVersion` 10.0, `QpcFrequency` 10 MHz (D53),
  `NtSystemRoot` `C:\Windows`.
- *The registry* (seed level 8, `crates/registry/src/seed.rs`):
  `CurrentBuild` and `CurrentBuildNumber` "26100", and the values the seed
  lacked: `DisplayVersion` "24H2", `ReleaseId` "2009", `BuildBranch`
  "ge_release", `BuildLab` "26100.ge_release.240331-1435", `BuildLabEx`
  "26100.1.amd64fre.ge_release.240331-1435", all `REG_SZ`
  [`registry-cv <name> r=0 type=1 ...`]. The `BuildLab` strings name 24H2's
  release build (26100.1, compiled 2024-03-31) and not the update revision,
  so they move now. `CurrentMajorVersionNumber` 10, `CurrentMinorVersionNumber`
  0 and `CurrentVersion` "6.3" already match r1.
- *Unchanged and confirmed by r1:* `OSPlatformId` 2, `OSCSDVersion` 0 and an
  empty CSD string [`peb-csd-version length=0 ...`]; D59's 6.2.9200 for a
  program without a compatibility manifest [`win32-get-version 0x23f00206`,
  `win32-get-version-exw-w ... major=6 minor=2 build=9200`].

**The registry seed (amends D304).** D304 says seeds "only add what is
missing and never overwrite a value a program has set". A store created
before this entry holds level 1's `CurrentBuild` and `CurrentBuildNumber`
"19045", which no program set; left alone they would contradict the PEB.
So the seeds gain a list of superseded values (`seed::superseded`): when a
newer level's entry meets a value that still holds exactly an older seed's
type and bytes, it replaces it; any other value is kept. A program that set
`CurrentBuild` to "19045" itself is indistinguishable from the seed and
gets 26100, which is what the process reports anyway. Level 1 no longer
carries the two build values; level 8 seeds them for new stores.

**What waits on the client run (D594 rule 3, the user's choice).** The
product type (`RtlGetVersion`'s `wProductType`, `RtlGetNtProductType`,
`KUSER_SHARED_DATA.NtProductType`: 1 today, r1 3), the suite masks
(`RtlGetVersion` 0x100 and `KUSER_SHARED_DATA.SuiteMask` 0 today, r1 0x190
for both), `GetProductInfo` (`PRODUCT_PROFESSIONAL` today, r1 8), the
registry's `ProductName`, `EditionID`, `InstallationType`,
`CompositionEditionID` and `ProductOptions\ProductType`. Of
`KUSER_SHARED_DATA`'s other fields, `MitigationPolicies` (r1 3, the NX
policy, which defaults differently on client and server editions) and
`SharedDataFlags` (r1 0x11E, whose bits include the multi-session SKU flag
and the UAC state) are edition and policy values and wait too. With the
update revision, also waiting: `UBR`, `BaseBuildRevisionNumber` and
`LCUVer` (r1 33828, `10.0.26100.33828`).

**Not moved, deliberately.**
- `KUSER_SHARED_DATA.QpcData` (r1 0x83, the RDTSC bypass flags): it tells a
  reader to compute the counter from the TSC with Windows' bias and shift,
  which minwine's counter (D109) does not follow; setting it would make an
  inlined reader wrong. `LargePageMinimum` (r1 2 MiB) stays 0: minwine has
  no large pages. `CyclesPerYield`, `VirtualizationFlags`,
  `ActiveConsoleId`, the physical page and processor counts are the
  machine's or the session's (the probe marks the last ones `machine-`).
- The CSD string's buffer: r1 has `MaximumLength` 2 and a buffer holding an
  empty string, minwine a zeroed `UNICODE_STRING`; both read as empty.
- The TEB, PEB and parameter sizes D31 names (10.0.19045's) stay as they
  are: the allocations are pages, and r1 shows 26100's PEB in use only to
  0x7BD [`peb-page-last-nonzero 0x7bd`] and `KUSER_SHARED_DATA` to 0x720
  [`kusd-page-last-nonzero 0x720`], far below minwine's own slot at 0xF00
  (D109).
- The Windows 10 GUID: r1 ran with a manifest that names no `supportedOS`,
  so it does not show the GUID's answer on 26100. Microsoft documents that
  Windows 11 has no GUID of its own and the Windows 10 GUID selects the
  real version; D314's rule stands with 10.0.26100 as its value. The client
  run can confirm it if the probe gains a manifest case.

**Amends.** D9 (the emulated version is 10.0.26100 in the PEB and
`RtlGetVersion`; the oracle stays D17's until Task 51's slice 3; the
syscall reference is D596's). D31 (`NtBuildNumber` 26100,
`TestRetInstruction`, `ActiveGroupCount`; product type and suite mask as
above). D37 (the PEB's version 10.0.26100). D59 and D314 (the real version
`RtlGetVersion`, `RtlGetNtVersionNumbers`, the PEB and the Windows 10 GUID
report is 10.0.26100; 6.2.9200 and 6.3.9600 unchanged). D304 (the seeds'
version values and the superseded-value rule above).

**Goldens.** `tests/conformance/ntdll_m4/expected/stdout` was recorded under
Wine with D17's `win10` setting and prints `10.0.19045` and
`RtlGetNtVersionNumbers 10.0 0xf0004a65`. Goldens change only through
`cargo xtask oracle` (D17), and the oracle's version setting is Task 51's
slice 3, so `ntdll_m4` differs in those two lines until slice 3 sets the
oracle (D594 rule 5: no `Version` setting and a prefix registry build of
26100) and re-records it; the suite mask Wine then reports (0) differs from
minwine's 0x100 and must stay out of the golden (D49).

**Rules out.** Reporting Server 2025's product type, suite masks or edition
names; taking the update revision from the runner; hand-editing a golden;
overwriting a seeded value a program changed.
