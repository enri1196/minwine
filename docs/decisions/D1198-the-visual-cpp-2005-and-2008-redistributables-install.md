# D1198. M11: the Visual C++ 2005 and 2008 redistributables install, and programs load their DLLs from the side-by-side store (amends D314, D859, D885, D924, D927, D930, D1195)

- **Status:** active
- **Recorded:** 2026-12-24
- **Milestone:** M11
- **Amended by:** D1625
- **Superseded by:** —

**Decision.** Four additions let the redistributables that games of 2007 to
2011 ship install, and let those games load what they install:
1. cabinets compressed with LZX are read, by our own decoder;
2. a program can open an MSI package as a session and drive it, with
   `MsiOpenPackage`, `MsiDoAction`, `MsiSequence`, `MsiSetFeatureState` and
   `MsiSetTargetPath`;
3. a static import takes its DLL from the assemblies of the program's
   manifest, before the application directory and System32;
4. `msi.dll` has `DllGetVersion` and advapi32 `IsValidSecurityDescriptor`.

**Context.** `vcredist_x86.exe` of Visual C++ 2005 SP1 is an IExpress archive
with an MSI package, and that of 2008 SP1 is one with Microsoft's own setup
program, which computes costs in a session before it calls
`MsiInstallProduct`. Both packages, and all the DirectX cabinets that games
ship, hold LZX data. D859 and D885 read stored and MSZIP cabinets only and said
that LZX would be decided when a package uses it.

**LZX.** `crates/redist` decodes it from Microsoft's documentation of the
format ([MS-PATCH] and the Cabinet SDK's LZX description), in safe code with no
new dependency. The `cab` crate that D885 rejected stays out: one decoder of
about 300 lines does not justify a second cabinet reader. A malformed stream is
an error, and a window outside 2^15 to 2^21 bytes is refused. Quantum stays
refused.

**Sessions that a program drives.**
- `MsiOpenPackage` runs in the calling process, with the same engine as an
  install. `MsiDoAction` of `INSTALL`, and `MsiSequence` of
  `InstallExecuteSequence`, run the whole sequence and do install. No install
  script is kept from one call to the next, so a single action that writes to
  one (`InstallFiles`, say) fails with 1603 and a line in the log. A database
  handle as the package (`#123`) is not taken.
- An unknown action name returns `ERROR_FUNCTION_NOT_CALLED` (Learn).
- `MsiSetFeatureState` moves the features above and below as Learn describes
  the selection tree, and the costs follow.
- `MsiSetExternalUI` keeps the handler, returns the one before, and logs once
  that it gets no messages.
- A custom action's session refuses `MsiDoAction` and `MsiSequence`.

**Side-by-side imports.** The program's context (D314) is compiled before any
module loads, and the loader asks it for every DLL named without a path, API
sets excepted. The file of an assembly comes from the assembly's directory. The
main image's context applies to the static imports of every DLL. A DLL's own
manifest is still not read (D1195), which matters only for a program that does
not name the assembly itself.

**What is known and what is inferred.** The functions follow Learn; no native
run has observed them. `DllGetVersion` answers 5.0, which native run
49606840429 reported as `VersionMsi`; the build number is inferred. That
`IsValidSecurityDescriptor(NULL)` is FALSE is inferred.

**Evidence.** The LZX decoder gives the same bytes as `cabextract` for all 217
LZX cabinets of the two games tried. Both redistributables install with exit
code 0 and leave the policies, manifests, catalogs and DLLs of
`Microsoft.VC80.*` and `Microsoft.VC90.*` in WinSxS. `m11_msi_install` drives a
session on both widths; `m11_old_setup` checks the security function.

**Rules out.** Writing the redistributables' DLLs to System32 or beside a game,
and recognising a redistributable to skip or replace its installer.
