# D925. M11 installer slice 3d: the install runs the execute sequence as a script with rollback, takes product registration from a native probe, and is tested on an msi-package fixture

- **Status:** active
- **Recorded:** 2026-12-15
- **Milestone:** M11
- **Amended by:** D926, D927, D930, D1195, D1633
- **Superseded by:** —

**Decision.** Sub-slice 3d of D921 starts. It was asked for on 2026-12-15 ("go on" after 3c). The rest of this entry is how it is built.

- **The install runs in the guest's `msi.dll`.** It uses `msi-engine` (D922) for conditions, formatted text, costing and the order of a sequence. It reads the package through `MinwineMsi` (D921, D924).
- **`msiexec.exe` is a guest program.** It is a thin command line over `msi.dll`.
- **Two packages are the test cases:**
  - an install fixture that `msi-package`'s tests write;
  - `vc_runtimeMinimum_x64.msi` (3e).
- **The registry layout of an installed product is taken from a native run.** No layout is written from memory. The probe is `tests/guest-progs/m11_msi_install_probe.c`. Its run, and the decision that records what it shows, come before any code that writes or reads that layout.

**The install API.** `msi.dll` adds these exports:
- `MsiInstallProductW` and `MsiInstallProductA`;
- `MsiConfigureProductW` and `MsiConfigureProductA`, with `INSTALLSTATE_ABSENT` (uninstall) and `INSTALLSTATE_DEFAULT`;
- `MsiSetInternalUI`;
- `MsiEnableLogW` and `MsiEnableLogA`;
- the product queries:
  - `MsiQueryProductStateW` and `MsiQueryProductStateA`;
  - `MsiGetProductInfoW` and `MsiGetProductInfoA`;
  - `MsiEnumProductsW` and `MsiEnumProductsA`;
  - `MsiEnumRelatedProductsW` and `MsiEnumRelatedProductsA`.

The product queries read what the install registers, so they land with the registration layout. Every other `msi.dll` export stays absent (D54).

**No user interface.** minwine shows no installer dialog at any UI level.
- With `INSTALLUILEVEL_NONE` (`/quiet`, `/qn`), Windows skips the `InstallUISequence` and runs the `InstallExecuteSequence`. minwine does the same.
- At every other level, Windows would run the UI sequence's dialogs first. minwine logs one line and runs as `INSTALLUILEVEL_NONE` does. The install itself is real, so this is not a fake success. It is a difference from Windows, recorded here.
- Error messages go to the log, as they do on Windows under `/quiet`.

**A script with rollback.** Windows generates an install script from the actions between `InstallInitialize` and `InstallFinalize`, then runs it. minwine does the same:
- Immediate actions add operations: file copies, registry writes and removals, folder creation, registration.
- `InstallFinalize` runs the operations in order. Each one first records what it replaces:
  - a file it overwrites is moved aside, not deleted;
  - a registry value it replaces keeps its old type and data.
- If an operation fails, or an action fails before `InstallFinalize`, the completed operations are undone in reverse order. Nothing is registered, and the install returns `ERROR_INSTALL_FAILURE` (1603).
- A successful script deletes the moved-aside files.

The fixture's `FAIL=1` (a file its cabinet lacks) and `STOP=1` (a type 19 custom action) observe both failures on Windows.

**The standard actions.** Each one falls into one of three groups (D921's "fail visibly" rule), and the log names the group:
1. **Implemented.** Every action the two packages sequence:
   - `FindRelatedProducts` and `AppSearch` (with `RegLocator`);
   - `LaunchConditions`, `CostInitialize`, `FileCost` and `CostFinalize`;
   - `InstallInitialize` and `ProcessComponents`;
   - `UnpublishFeatures`, `RemoveRegistryValues` and `RemoveFiles`;
   - `InstallFiles` and `WriteRegistryValues`;
   - `RegisterUser`, `RegisterProduct`, `PublishFeatures` and `PublishProduct`;
   - `RemoveExistingProducts` and `InstallFinalize`.

   Also `CreateFolders` and `RemoveFolders`, which only need the `CreateFolder` table.
2. **No effect under minwine,** with the reason logged:
   - `ValidateProductID` without a `PIDTemplate` property: Windows sets nothing then either.
   - `InstallValidate`: minwine checks no disk space and no files in use.
   - `AllocateRegistrySpace`: the registry has no quota.
   - `ExecuteAction`: this appears only in the UI sequence, which minwine does not run.
3. **Fails the install** with 1603 and a log line naming it: every other standard action whose tables have rows. An action whose tables are absent or empty does nothing, as on Windows. So a package that sequences `CreateShortcuts` with no `Shortcut` rows still installs.

Custom action types 19, 35 and 51 are implemented (D921). Every other type fails the install until slice 4, unless its condition is false.

**File versioning.** `InstallFiles` follows Microsoft's "File Versioning Rules" for the default `REINSTALLMODE` `omus`:
- A file is copied when the target is missing, or when the target's version is lower.
- A versioned file replaces an unversioned one.
- At equal versions, the language rules decide.
- An unversioned file does not replace an unversioned file whose modified time is later than its creation time.

This matters for 3e. minwine's own `msvcp140.dll` and `vcruntime140.dll` carry the redistributable's version (D855), so a VC++ runtime install leaves minwine's DLLs in the prefix's System32, as Windows leaves an equal version in place. The rules come from Microsoft's documentation. Where the native run shows a case the page does not state, a later entry records it.

**The fixture.** `tests/fixtures/msi/install.msi` is written the way D924's package is: `MSI_WRITE_FIXTURES=1 cargo test -p msi-package fixtures`, and a plain run fails when the committed file is stale. Its contents:
- an embedded stored cabinet with five files;
- a sixth File row, `broken.txt`, that the cabinet lacks; its component installs only under `FAIL=1`;
- Registry rows of every value form (`#`, `#x`, `#%`, `[~]`, `##`, the default value, the `+` and `-` names, root -1) in the 64-bit and 32-bit views;
- an above-`INSTALLLEVEL` feature;
- custom actions of types 19, 35 and 51;
- two raw `RegLocator` searches, a launch condition and a detect-only `Upgrade` row.

Its package code needs `SummaryInfo::set_uuid`, which takes a `uuid::Uuid`. `uuid` 1.29.3 is already in the `msi` crate's closure (`docs/dependencies.md` §1i). It becomes a workspace dependency, pinned with no default features, and a dev-dependency of `msi-package` only. No crate is added to `Cargo.lock`.

**The native probe** (`m11_msi_install_probe.c`) runs in `m11-three-games-windows.yml`:
- A workflow can be dispatched only once it is on the default branch, and that workflow is the registered M11 one.
- The probe runs only with the user's yes for that run (CLAUDE.md).
- It installs and removes the fixture on the runner. Around each step it prints a diff of registry and file snapshots: the `Installer`, `Classes\Installer` and `Uninstall` keys in both views, the fixture's own keys, its folder and the installer cache. Paths, SIDs, names and dates are made tokens.
- It also prints the product queries, and the actions, script operations, properties and notes of each verbose log. It keeps no log file.

**Rules out.**
- Installer dialogs.
- Running the install on the host.
- Writing product registration from memory or from Wine's layout (D1).
- Copying files without the versioning rules.
- A standard action that does nothing silently while its tables have rows.
