# D927. M11 installer slice 3d: msi.dll's install API and msiexec.exe run msi-install in the calling process

- **Status:** active
- **Recorded:** 2026-12-15
- **Milestone:** M11
- **Amended by:** D929, D1198
- **Superseded by:** —

**Decision.** msi.dll runs an install in the process that calls it. `MsiInstallProduct` and `MsiConfigureProduct` run msi-install (D925, D926) there, with no installer service and no second process. The package is read on the host through `MinwineMsi` (D921). The machine is changed through kernelbase's registry and file calls. minwine's `msiexec.exe` is a small guest program in System32. It parses its command line with `msi_engine::msiexec` and calls those exports. This completes slice 3d of D921: an install, its rollback, its registration and its removal. The exit packages of slice 3e can now be run.

## What msi.dll exports

The install API, A and W:

- `MsiInstallProduct`;
- `MsiConfigureProduct` and `MsiConfigureProductEx`;
- `MsiSetInternalUI` and `MsiEnableLog`;
- the queries over D926's layout: `MsiQueryProductState`, `MsiGetProductInfo`, `MsiEnumProducts` and `MsiEnumRelatedProducts`.

The session API (`MsiOpenPackage`, `MsiDoAction`, `MsiGetProperty`) stays absent (D54). Slice 3d needs no session handle, and D925 keeps custom-action DLLs out.

## How an install runs

- **The package.**
  - Tables come from the host's COLUMNS and ROWS answers, row pages read until the table's total.
  - Files come from FILE, in chunks of up to `MAX_TRANSFER`. A `#name` cabinet is a stream of the package. Another cabinet is a file in the package's folder, which msi.dll opens and passes to the host by handle.
  - Uncompressed files are read from the package's folder.
  - The word count and the package code come from SUMMARY.
- **The machine.**
  - Registry keys open from the predefined roots, in the view each key asks for (`KEY_WOW64_32KEY` or `KEY_WOW64_64KEY`, D305's redirection).
  - A key is deleted with `RegDeleteTreeW` and then `RegDeleteKeyExW` in the same view.
  - Files and folders use the Win32 file calls. A file's version and language come from its version resource.
- **The system properties.**
  - The folder properties come from the process environment (`ProgramFiles`, `ProgramFiles(x86)`, `CommonProgramFiles`, `SystemRoot`, `TEMP`, `APPDATA`, `LOCALAPPDATA`, `ALLUSERSPROFILE`, `USERPROFILE`, `PUBLIC`, `SystemDrive`). They follow the per-machine forms run 49606840429 printed: for example, the Start menu is the common one. `ROOTDRIVE` is the system drive. Windows picks the drive with the most free space, which was `D:\` on the runner.
  - `VersionNT`, `VersionNT64` and `WindowsBuild` come from `GetVersionExW`, capped at 603 and build 9600, as the msiexec log of the run shows. An unmanifested caller therefore sees 602 and 9200, as the probe did.
  - `Msix64`, `MsiAMD64` and `Intel` are the processor level.
  - `Privileged`, `AdminUser` and `MsiRunningElevated` are 1. minwine is no sandbox (D89), and per-machine installs are the only ones registered (D926).
  - `UILevel` is 2. `VersionMsi` is 5.00. The language ids come from the user's LCID and the system UI language.
- **The UI.** No installer UI is shown. `MsiSetInternalUI` keeps the level it is given and returns the previous one, as Learn specifies. An install at a level other than none or default logs that it ran with no UI.
- **The log.**
  - `MsiEnableLog`'s file receives every line msi-install logs, whatever the mode.
  - The file is UTF-16 with a byte-order mark, as Windows writes it (run 49606840429).
  - `INSTALLLOGATTRIBUTES_APPEND` appends; otherwise each install starts a new file.
- **Errors.**
  - A NULL path is `ERROR_INVALID_PARAMETER`, and a missing file `ERROR_FILE_NOT_FOUND` (run 49606840429).
  - A file that is not a package is `ERROR_INSTALL_PACKAGE_INVALID` (Learn).
  - A second install while one runs in the same process is `ERROR_INSTALL_ALREADY_RUNNING`.
- **`MsiConfigureProduct`.**
  - `INSTALLSTATE_ABSENT` runs the cached package (`LocalPackage`) with `REMOVE=ALL`. `INSTALLSTATE_DEFAULT` runs it again.
  - The other states (advertise, a per-feature state) are `ERROR_CALL_NOT_IMPLEMENTED`.
  - A product that is not installed is `ERROR_UNKNOWN_PRODUCT`, and a string that is not a GUID is `ERROR_INVALID_PARAMETER` (run 49606840429).
- **`INSTALLLEVEL`.** `CostFinalize` sets it to 1 when it is unset. The run shows it empty before costing and 1 after.

## msiexec.exe

`msi_engine::msiexec` parses Learn's "Command-Line Options" and is host-tested:

- `/i` and `/package`, `/x` and `/uninstall`, each with a package or a product code. The code may also follow the option directly (`/I{…}`), the form of the `UninstallString` Windows writes.
- `/quiet`, `/passive` and `/q[n|b|r|f][+|-|!]`.
- the restart options.
- `/l…` and `/log`.
- `PROPERTY=VALUE` pairs.

What msiexec.exe does with them:

- `/i` of a package calls `MsiInstallProduct` with the pairs. `/x` of a package adds `REMOVE=ALL`.
- A product code goes to `MsiConfigureProductEx` (`INSTALLSTATE_DEFAULT` or `INSTALLSTATE_ABSENT`).
- A package that is not there exits `ERROR_INSTALL_PACKAGE_OPEN_FAILED`, and an absent product `ERROR_UNKNOWN_PRODUCT` (both run 49606840429).
- A command line msiexec does not take exits `ERROR_INVALID_COMMAND_LINE`.
- The other documented actions (`/a`, `/j`, `/p`, `/f`, `/update`, `/y`, `/z`) exit `ERROR_CALL_NOT_IMPLEMENTED` with a log line.

`cargo xtask guest-dlls` copies msiexec.exe beside the DLLs, as it copies D837's `steam.exe`.

## Checked by

`tests/conformance/m11_msi_install` is self-checking: `oracle = no`, with no golden.

- **What it runs.** It installs the case's copy of `install.msi` and checks each answer against run 49606840429:
  - the failures and their rollback;
  - the files and the values in both registry views;
  - the registration, `MsiGetProductInfo` and the enumerations;
  - the log;
  - a repeat install, the removal, and msiexec's `/i`, `/x` and error exits.
- **Where the package comes from.** The msi-package fixture test writes the copy and checks it, together with `tests/fixtures/msi/install.msi`.
- **The one expected failure (D533): `install-app-search`.** AppSearch reads `PROCESSOR_ARCHITECTURE` from `HKLM\SYSTEM\CurrentControlSet\Control\Session Manager\Environment`, where Windows always has it. minwine's registry seed has no such value yet, so the fixture's `Arch` value is empty instead of `AMD64`. The fix is a registry seed change for every prefix, outside this slice.

## Rules out

- An installer service, or a separate process per install.
- Any installer UI.
- The session API.
- Per-user installs (D926).
- Advertising, patches, administrative installs and repair by `/f`.
- Any success stub for the documented actions minwine does not carry out: they fail visibly.
