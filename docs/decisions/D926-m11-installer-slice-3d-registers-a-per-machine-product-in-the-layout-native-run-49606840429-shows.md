# D926. M11 installer slice 3d registers a per-machine product in the layout native run 49606840429 shows

- **Status:** active
- **Recorded:** 2026-12-15
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

**Decision.** minwine's install writes and removes a product's registration in the layout that native run 49606840429 of `m11_msi_install_probe` recorded on Windows Server 2025. minwine's product queries read that layout. D925 required this run before any registration code. The user approved the run on 2026-12-15, and its output is filed unedited in `docs/m11-evidence/msi-install/run-49606840429/`. Only a per-machine install (`ALLUSERS` 1, or 2) is registered. The run observed no per-user install, so a per-user install fails at its first registration action with 1603 and a log line, until a run observes one.

The run is also the evidence for the rest of slice 3d's behaviour. Where it shows a rule that D925 left open, the rule is recorded here.

## Forms

- **A packed GUID** is how the registry names a product, component, upgrade code or package. Its 32 hex digits come from the braced GUID:
  - the first three groups are reversed digit by digit;
  - each of the last eight bytes has its two digits swapped.

  So `{4D696E77-696E-4500-8000-000000000001}` packs to `77E696D4E69600540800000000000010`.
- **A product version** as a DWORD is `major << 24 | minor << 16 | build`. `1.2.3` is 16908291.
- **A component's key path value:**
  - for a file, the file's full path;
  - for a folder (a null `KeyPath`), the folder's path with its `\`;
  - for a registry value, `RR:\key\name`, where `RR` is the root (`00` HKCR, `01` HKCU, `02` HKLM, `03` HKU), plus 20 in a 64-bit component. The run shows `02:\SOFTWARE\MinwineFixture\View` for a 32-bit component; the `+20` form is Microsoft's `MsiGetComponentPath` page.
  - empty, for a component whose feature is installed but whose condition is false (the fixture's `Broken`).

## The layout

`<P>` is the packed product code, `<U>` the packed upgrade code and `<C>` a packed component code. Every path is under `HKLM` in the 64-bit view.

- **`SOFTWARE\Classes\Installer\Products\<P>`** holds these values:
  - `ProductName` (`REG_SZ`);
  - `PackageCode` (`REG_SZ`, packed);
  - `Language` and `Version` (`REG_DWORD`);
  - `Assignment` 1, `AdvertiseFlags` 388, `DeploymentFlags` 3, `InstanceType` 0 and `AuthorizedLUAApp` 0 (all `REG_DWORD`);
  - `Clients` (`REG_MULTI_SZ`), holding the single string `:`.

  Its subkey `SourceList` holds:
  - `PackageName` (`REG_SZ`), the package's file name;
  - `LastUsedSource` (`REG_EXPAND_SZ`), `n;1;` followed by the package's folder with its `\`;
  - a `Media` subkey whose value `1` is `;`;
  - a `Net` subkey whose value `1` (`REG_EXPAND_SZ`) is the package's folder.
- **`SOFTWARE\Classes\Installer\Features\<P>`** has one empty `REG_SZ` per feature of the package. A feature that is not installed (the fixture's `Extra`) still gets its value.
- **`SOFTWARE\Classes\Installer\UpgradeCodes\<U>`**, and the same key under `SOFTWARE\Microsoft\Windows\CurrentVersion\Installer\UpgradeCodes`, each hold an empty `REG_SZ` named `<P>`. This happens only when the package has an `UpgradeCode`.
- **`SOFTWARE\Microsoft\Windows\CurrentVersion\Installer\Folders`** holds an empty `REG_SZ` named after each folder the install created, with its `\`.
- **`...\Installer\UserData\S-1-5-18\Components\<C>`** holds a value named `<P>`, the component's key path value. It is written for every component of a locally installed feature, and for no other component.
- **`...\Installer\UserData\S-1-5-18\Products\<P>`** has these subkeys:
  - `InstallProperties`, with the values listed below, plus `LocalPackage`: the path of the cached package;
  - `Features`, with one `REG_SZ` per feature;
  - `Patches`, with `AllPatches` (an empty `REG_SZ`);
  - `Usage`, empty.
- **`SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\{product code}`** holds these values:
  - `REG_SZ`:
    - `DisplayName` (`ProductName`), `DisplayVersion` (`ProductVersion`) and `Publisher` (`Manufacturer`);
    - `InstallDate` (`YYYYMMDD`);
    - `InstallSource`, the package's folder with its `\`;
    - `InstallLocation`, from `ARPINSTALLLOCATION`;
    - `Comments`, `Contact`, `HelpLink`, `HelpTelephone`, `Readme`, `URLInfoAbout`, `URLUpdateInfo`, `AuthorizedCDFPrefix` and `Size`. Each comes from its `ARP*` property, and is empty when the property is not set.
  - `REG_EXPAND_SZ`: `ModifyPath` and `UninstallString`, both `MsiExec.exe /I{product code}`.
  - `REG_DWORD`:
    - `Language`, `Version`, `VersionMajor` and `VersionMinor`;
    - `WindowsInstaller` 1;
    - `EstimatedSize`.
- **The cached package.** The install copies the package's bytes, unchanged, to `%WINDIR%\Installer\<name>.msi`. The run checks the copy byte for byte. The name is Windows' own choice. minwine names the file from eight hex digits of the product code's hash, so the name is stable, and takes the next free name if that one is taken.

## Where minwine differs

- **The `Features` values under `UserData`.** Windows writes each feature's components in a compressed GUID form that no Microsoft page documents. The run's values cannot be decoded without guessing. minwine writes the value empty. Its own `msi.dll` takes a feature's components from the cached package instead.
- **`EstimatedSize`.** The run shows 3 for 5,049 bytes of files, and no documented rule explains the number. minwine writes the installed files' size in KiB, rounded up. Only the Programs and Features list shows this value.
- **`%WINDIR%\Installer\SourceHash{product code}`.** Windows writes this file, and leaves it behind even when a launch condition or a type 19 action stops the install. minwine does not write it. No documented API reads it.

## Rules the run shows

- **Installing a product that is already installed** with the same command line succeeds and changes nothing (the `repeat` step). In that session, `Installed` is set and `ProductState` is 5.
- **`msiexec /x {product code}`** runs the cached package's `InstallExecuteSequence` with `REMOVE=ALL`. It removes:
  - the registration;
  - the cached package;
  - the files;
  - the folders the install created, when they are empty;
  - the values the components wrote.
- **A key whose values the uninstall removed** is deleted when it is left with no values and no subkeys. The fixture's `Auto` key and its 32-bit `MinwineFixture` key go. The 64-bit `MinwineFixture` key stays, because it keeps the `Plus` subkey.
- **A `+` row** creates its key, and the key stays after the uninstall. **A `-` row** creates nothing at install time. At uninstall it deletes its key with all its subkeys.
- **Values written from `AppSearch` raw results** keep the `#` form. `MAJOR` is `#10`, so `[MAJOR]` is written back as `REG_DWORD` 10.
- **A type 35 custom action** gives its directory a trailing `\`.
- **The two failures roll back completely**, with no change left behind:
  - the file that `FAIL=1` adds, which is missing from the cabinet (error 1334 in the log);
  - the type 19 action under `STOP=1`.

  Both return 1603, and so does the launch condition under `BLOCK=1`.
- **The queries.**
  - `MsiQueryProductState` returns 5 after the install, -1 for an unknown product and -2 for a string that is not a GUID.
  - `MsiGetProductInfo`'s properties read the `Products` and `InstallProperties` values listed above.
  - `MsiEnumRelatedProducts` returns the product for its upgrade code, then 259.
- **Errors.**
  - `MsiInstallProduct` returns 2 for a missing package and 87 for a NULL path.
  - `MsiConfigureProduct(INSTALLSTATE_ABSENT)` returns 1605 for a product that is not installed, and so does `msiexec /x` of it.
  - `msiexec /i` of a missing package exits with 1619.

## Rules out

- Writing a layout the run did not show. This covers per-user registration, advertised products and patches.
- Writing the undocumented compressed component lists by guessing their encoding.
- Reading another product's registration through anything other than these keys.
