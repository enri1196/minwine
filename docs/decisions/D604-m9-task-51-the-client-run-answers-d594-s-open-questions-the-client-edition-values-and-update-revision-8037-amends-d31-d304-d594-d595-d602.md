# D604. M9 Task 51: the client run answers D594's open questions: the client edition values and update revision 8037 (amends D31, D304, D594, D595, D602)

- **Status:** active
- **Recorded:** 2026-11-30
- **Milestone:** M9
- **Amended by:** D607
- **Superseded by:** —

**Decision.** D594's client source is the user's run of `m9_version_probe`
on a Windows 11 Pro VM, filed as
`docs/m9-evidence/task51-version-r2-win11-client/` (run 1, the r1 binary,
complete through the `apiset` and `syscalls` families; run 2, the probe
with `--skip-<family>`, adding `comctl` and `dwm`). minwine reports its
client-edition values and its update revision, 8037, wherever minwine
reports them; the build stays 24H2's 26100. The user answered D594's open
questions on 2026-11-30: (1) the client-only values come from this run;
(2) the update revision follows the API set source, which is this run
(D603), so it is 8037.

**Why the build stays 26100.** The client is 25H2, build 26200 in the PEB,
`RtlGetVersion`, `KUSER_SHARED_DATA` and `CurrentBuild`, with
`DisplayVersion` "25H2". 25H2 is 24H2's 26100 code base with an enablement
package that raises those numbers: the same run shows `BuildLab`
`26100.ge_release.240331-1435`, `BuildLabEx`
`26100.1.amd64fre.ge_release.240331-1435`, `LCUVer` 10.0.26100.8037,
ntdll, kernelbase and kernel32 file version 26100.7920, and
`SystemBuildVersionInformation`'s strings name 26100 too. The target stays
24H2 (D587): `CurrentBuild`/`CurrentBuildNumber` 26100, `DisplayVersion`
"24H2", `ReleaseId` "2009" and the `BuildLab` strings as D595 set them from
r1; 26200 and "25H2" are the enablement package's and are not taken. The
values below do not depend on the enablement package (the run's
monthly-update numbers, 8037, are 24H2's).

**What moves (the client run's lines in brackets).**
- *Registry, seed level 9* (`crates/registry/src/seed.rs`, `client_entries`):
  under `CurrentVersion`, `UBR` 8037 and `BaseBuildRevisionNumber` 1
  (REG_DWORD) [`registry-cv UBR r=0 type=4 size=4 data=8037/0x1f65`,
  `registry-cv BaseBuildRevisionNumber ... data=1/0x1`; Server 2025 has
  33828 for both], `LCUVer` "10.0.26100.8037", `CompositionEditionID`
  "Enterprise", `CurrentType` "Multiprocessor Free", `SoftwareType`
  "System" (REG_SZ); under `SYSTEM\ControlSet001\Control\ProductOptions`
  (reached through `CurrentControlSet`), `ProductType` "WinNT" (REG_SZ) and
  `ProductSuite` "Terminal Server" (REG_MULTI_SZ, 34 bytes)
  [`registry-product-options ...`]. Like every seed they are added where
  missing and never overwrite a program's value; no older seed value
  changes, so `seed::superseded` gains nothing.
- *`KUSER_SHARED_DATA`* (`loader::process::kuser_shared_data`):
  `SuiteMask` 0x110, VER_SUITE_TERMINAL | VER_SUITE_SINGLEUSERTS
  [`kusd-suite-mask 0x110`, the value `RtlGetSuiteMask` also answers,
  `rtl-suite-mask 0x110`]; `MitigationPolicies` 0x0A, NX opt-in and SEH
  validation policy 2 [`kusd-mitigation-policies 0xa`; Server 2025's 3 is
  NX opt-out], both policies of 32-bit processes (a 64-bit process always
  has DEP), so the value reports the client's policy without promising
  behaviour minwine lacks; `SharedDataFlags` 0x100, see below.
- *Confirmed, unchanged:* `RtlGetVersion`'s and `GetVersionEx`'s
  `wSuiteMask` 0x100 and product type 1 [`rtl-get-version-exw ...
  suite=0x100 product=1`, `win32-get-version-exw-ex ... suite=0x100
  product=1`], `RtlGetNtProductType` 1 and `KUSER_SHARED_DATA.NtProductType`
  1, `GetProductInfo` `PRODUCT_PROFESSIONAL` 0x30 [`win32-product-info
  result=1 error=0 type=0x30`, `rtl-product-info` 0x30 for 10.0, 6.2 and
  6.1], the registry's `ProductName` "Windows 10 Pro", `EditionID`
  "Professional", `InstallationType` "Client", `CurrentVersion` "6.3", and
  D59's 6.2.9200 without a manifest [`win32-get-version 0x23f00206`].

**`SharedDataFlags`.** The client has 0x10C in run 1 and 0x10D in run 2
(and in the unfiled PowerShell attempt). The bits are `DbgErrorPortPresent`
(0), `DbgElevationEnabled` (1), `DbgVirtEnabled` (2),
`DbgInstallerDetectEnabled` (3), ..., `DbgMultiSessionSku` (8). minwine
reports 0x100:
- bit 8, the edition's (a Windows 11 client SKU property; Server 2025 has
  it too);
- not bit 0: it says the error port is up, the state of the error-reporting
  service at the moment of reading, which is why it changed between the two
  runs; minwine has no such port;
- not bits 2 and 3 (UAC file and registry virtualization, installer
  detection), nor bit 1 (UAC elevation, clear on this client anyway, set
  on Server 2025): they tell the system DLLs and programs that UAC's
  mechanisms are active, and minwine implements none of them.

**Not moved.** `VirtualizationFlags` stays 0: both observing machines are
virtual (the runner on Azure, the client a KVM guest), both have 1, and
Microsoft documents the field's bits for ARM64 only, so no evidence tells
an edition value from the hypervisor's; it is the machine's, as D595 said.
`CyclesPerYield`, `ActiveConsoleId`, the time zone and the processor and
page counts are the machine's or the session's. Nothing private to the
machine is seeded: `ProductId`, `DigitalProductId(4)`, `InstallDate`,
`InstallTime`, `RegisteredOwner`, `RegisteredOrganization`, `BuildGUID`.

**Recorded for functions minwine does not implement.** With minwine's
build 26100 and this revision: `RtlGetSuiteMask` 0x110;
`RtlGetDeviceFamilyInfoEnum` uap 0x000A0000_65F4_1F65 (10.0.26100.8037),
device family 3, form 0 [`rtl-device-family uap=0xa000066581f65 ...
uap-revision=8037 family=3 form=0`], and
`RtlConvertDeviceFamilyInfoToString` "Windows.Desktop" and "Unknown";
`NtQuerySystemInformation(SystemBuildVersionInformation)` with the head
`262144,10,0,<build>,8037,...` [`sysinfo-build-version-ex`]. None is
exported today (the inventory's note); the task that adds one takes these.

**The suite-mask check (amends D602 rule 2).** `k32_selfcheck`'s
`version_suite` keeps `GetVersionExW` and `RtlGetVersion` at 0x100, the
confirmed client value, and adds `KUSER_SHARED_DATA.SuiteMask` (read at
0x7FFE02D0) == 0x110. Wine 11.23 under the oracle's setting answers 0 for
all three, so they stay out of goldens (D49); the case is `oracle = no`.

**Amends.** D594 (its open questions are answered as above; rule 3's
client values are the client run's). D595 (its "What waits on the client
run" list is settled: the values above move or are confirmed; the Common-
Controls versions are D605's and the colorization colour D606's). D31
(`KUSER_SHARED_DATA`'s suite mask, mitigation policies and shared-data
flags). D304 (seed level 9). D602 rule 2 (the check above).

**Rules out.** Reporting the enablement package's 26200 or "25H2";
Server 2025's revision 33828; seeding a machine's private values; setting
a flag that announces a mechanism minwine does not have.
