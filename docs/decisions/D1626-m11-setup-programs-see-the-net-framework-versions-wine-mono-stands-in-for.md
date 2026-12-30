# D1626. Setup programs see the .NET Framework versions that Wine Mono stands in for (amends D1621)

- **Status:** active
- **Recorded:** 2026-12-30
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

**Decision.** Every prefix says that the .NET Framework 2.0 SP2, 3.0 SP2, 3.5 SP1
and 4.8 are installed, in the registry of both views, in the folders under
`C:\Windows\Microsoft.NET` and through the flat functions of `mscoree.dll`. Those
are the versions whose programs minwine's one runtime (D1620, D1621) runs. A new
prefix has the keys from its first start and an older one gets them at its next
(seed level 24); keys and values that are there already stay.

- **Registry** (`crates/registry/src/seed.rs`, `dotnet_entries`):
  `SOFTWARE\Microsoft\.NETFramework` with `InstallRoot` and `policy`, and
  `SOFTWARE\Microsoft\NET Framework Setup\NDP` with `v2.0.50727`, `v3.0`, `v3.5`,
  `v4\Client`, `v4\Full` and the deprecated `v4.0\Client`.
- **Folders:** the four versions' folders below both `InstallRoot`s. They are
  empty: Wine Mono's files are in `C:\Windows\mono`.
- **mscoree.dll** gains `GetCORVersion`, `GetCORSystemDirectory`, `GetFileVersion`,
  `GetRequestedRuntimeInfo` and `LoadLibraryShim`. They answer for 2.0 unless the
  caller names 4.0 or the process runs managed code already.

**From Microsoft's documentation:** which keys and values say what is installed,
`Release` 528449 for 4.8 on Windows 11, the version numbers of 2.0 to 3.5 (the
example of "Determine which .NET Framework versions are installed"), and that the
flat functions answer for an earlier runtime where one is installed.

**Inferred, not observed on Windows:** 4.8's build number (`4.8.04161`), `CBS`,
`Increment`, `OCM`, `Servicing`, `TargetVersion`, and the values of the `policy`
keys. No native run lists the keys.

**Ruled out.**
- The marks that Steam's step leaves under a script's `HasRunKey`: only an
  installer that ended with success earns one.
- Versions 1.0 and 1.1, which minwine does not claim.
- The hosting interfaces (`CorBindToRuntimeEx`, `CLRCreateInstance`). They are
  absent, so a lookup answers NULL.
- A configuration file given to `GetRequestedRuntimeInfo`: `E_NOTIMPL` and the
  line `mscoree-requested-config` in the log.

**What Microsoft's own setup makes of it.** `DotNetFx35.exe /q` finds the versions
and then ends with 5100: its compatibility list blocks every Windows after 7 and
points to "Turn Windows features on or off". That real Windows 10 and 11 give the
same is **inferred** from the package's own rule (`setup.sdb`,
`BlockFutureClientOS`). minwine reports the 5100 as it is, and Steam's step starts
that setup again at every launch, since only success is marked (D1611).
