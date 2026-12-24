# The MSI engine's exit: the Visual C++ runtime under msiexec /quiet (D921, D929), 2026-12-15

Installer slice 3e's hand run (D921 step 5, D929). minwine's own `msiexec.exe` installs, repeats and
uninstalls Microsoft's `vc_runtimeMinimum_x64.msi`, under the System32 overlay. The guest program
`tests/guest-progs/m11_msi_vc_runtime.c` drives it and checks each step. No Microsoft file is filed
(D874).

The synthetic half of the exit, `msiexec /i install.msi /quiet`, is the `m11_msi_install`
conformance case.

## Inputs

- **The bundle.** `VC_redist.x64.exe` 14.52.37025, the download that
  `docs/m11-evidence/msi-reader/` describes. Its sha256 is in `inputs.txt`, and it is the hash
  `docs/m11-evidence/vc-redist/observation.txt` records.
- **The package and its cabinet,** unpacked from the bundle's attached container 1 with
  `redist::burn` and `redist::cab` (a scratch program, as for the reader run):
  - payload `a1` as `vc_runtimeMinimum_x64.msi`;
  - payload `a4` as `cab1.cab`. The bundle's manifest names `a4`
    `packages\vcRuntimeMinimum_amd64\cab1.cab`, the cabinet of that package.

  Both hashes are in `inputs.txt`.
- **The build:** commit 71e9e25. It holds D928, which sends System32 writes to the prefix, and seed
  level 16. The CLI was built with `cargo build -p cli`, the guest DLLs with `cargo xtask
  guest-dlls`, and the program with the guest toolchain:
  `x86_64-w64-mingw32-clang -O1 -Wall -Wextra -Werror ... -lmsi -ladvapi32`.

## Method

```sh
cp -r target/guest/system32 <scratch>/sys32          # a copy of the overlay, hashed first
minwine run --prefix <new prefix> --system32 <scratch>/sys32 --work-dir <folder> \
    --console=none <folder>/m11_msi_vc_runtime.exe
```

The folder holds the package, `cab1.cab` and the program. The prefix is new. The program runs
`msiexec.exe` from System32 with:

- `/i vc_runtimeMinimum_x64.msi /quiet NOVSUI=1 MSIFASTINSTALL=7 /l*v vc.log`. These are the
  properties the bundle passes to the package (D929 explains why `NOVSUI=1` is needed). Then the
  checks on the product, its files, its registry values and its registration.
- `/i vc_runtimeMinimum_x64.msi /quiet NOVSUI=1` again: the repeat.
- `/x {CE16724D-0E59-47A4-9E10-6C836A8C069D} /quiet`. It fails with 1603 at `WixDependencyCheck`,
  a DLL custom action minwine does not run yet (D925), and rolls back.
- the same with `IGNOREDEPENDENCIES=ALL`. It removes the product.

## Files

- `stdout.txt`: the program's 84 `check` lines and `failures 0`.
- `stderr.txt`: empty.
- `exit.txt`: 0.
- `vc.log`: the first install's `/l*v` log, UTF-16LE, as `msi.dll` wrote it.
- `overlay-check.txt`: `sha256sum -c` of the overlay copy against its hashes from before the run.
  All 80 files are unchanged (D928).
- `prefix-system32-after.txt`: the prefix's `drive_c/Windows/System32` after the uninstall. It is
  empty: the 9 DLLs and the replaced `msvcp140_2.dll` the install put there were removed.
- `inputs.txt`: the three input hashes.

## Results

All 84 checks pass. D929 lists what they show. The log keeps minwine's own `msvcp140.dll`,
`vcruntime140.dll` and `vcruntime140_1.dll` ("kept the existing ... (file versioning rules)").

## The uninstall without `IGNOREDEPENDENCIES=ALL` (D931's exit, D1151), 2026-12-24

`hand-run-187e9072/`, from the build of commit 187e9072: the same inputs and method, with the overlay
copied together with its `syswow64` (one folder, `system32` and `syswow64`). The program no longer
expects `/x` to fail: `/x {CE16724D-0E59-47A4-9E10-6C836A8C069D} /quiet` removes the product. Its
`WixDependencyCheck` is a function of a 32-bit DLL, which runs in SysWOW64's `msiexec.exe`.

The files are those above, and `vcx.log`, the uninstall's `/l*v` log. All 67 checks pass, and the
overlay's files are unchanged.
