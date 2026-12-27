# D800. M11: God of War Ragnarok past SMBIOS, its monitor listing through setupapi, and the PlayStation PC SDK Runtime stop

- **Status:** active
- **Recorded:** 2026-12-10
- **Milestone:** M11
- **Amended by:** D825, D874, D1359
- **Superseded by:** —

**Decision.** With D797's SMBIOS table, God of War Ragnarok gets past
`GetSystemFirmwareTable`. It then stops at a message box saying the
PlayStation(R) PC SDK Runtime is missing. Whether and how that runtime
gets into the prefix is the user's decision, so the iteration stops
there (see "The stop").

Five setupapi functions the game imports to list monitors are added over
D764's empty device tree. The other statically imported functions that
minwine lacks are not reached in these runs, so they wait.

## The runs

Each run used `GAME_ARGS=-disablePSPCSteam` and `launch-headless.sh`;
frames are in `target/gowr-work/frames/`.

- **s3 (220 s).** No `STATUS_NOT_IMPLEMENTED` stop. The game creates its
  window ("SDL video driver: wayland", the app identity line). From t030
  to t215 every frame shows the same message box: "The program can't start
  becuase PlayStation(R) PC SDK Runtime is missing from your computer. Try
  reinstalling the program to fix this problem." (the game's own
  spelling), with an OK button. The run ended at the timeout (124).
- **s4 (100 s, the setupapi additions built).** The same stop. Its t030,
  t060 and t095 frames are identical to s3's.

`out/misses.log` lists lookups that failed and that the game tolerated,
with no stop. The game goes on after each:

- `GetCurrentPackageId`, `CreateSymbolicLinkW`;
- `VirtualAlloc2`, `VirtualAlloc2FromApp`, `NtAllocateVirtualMemoryEx`;
- `GetNumaProcessorNode`, `GetNumaProcessorNodeEx`,
  `GetNumaNodeProcessorMaskEx`;
- `CompareStringEx`, `EnumSystemLocalesEx`, `GetDateFormatEx`,
  `GetTimeFormatEx`;
- the game's own `Steam_ReleaseThreadLocalMemory`;
- ntdll's `__wine_dbg_output`, probed by a library that looks for Wine.
  minwine rightly does not have it.

They are not implemented here: none is a stop yet.

## The stop

The message is GoWR.exe's own string. What follows is read from the
binary (`objdump`, read-only), not traced at run time, so it is inferred:

- the function near 0x141930d4f builds a directory with `"%s\%s\%s\%s"`
  from:
  - the `FOLDERID_ProgramData` known folder;
  - `"Sony Interactive Entertainment Inc"`;
  - `"PSPC_SDK"`;
  - `"S22"`;
- the strings beside them are `PsPcSdk.dll` and `installing.txt`.

So the game looks for the runtime in
`C:\ProgramData\Sony Interactive Entertainment Inc\PSPC_SDK\S22\` and
finds nothing.

On Windows, Steam installs the runtime the first time the game launches.
The game folder's `installscript.vdf` runs `install_pspc_sdk_runtime.bat
quiet`, which runs `msiexec /quiet /i` over two MSIs in the game folder:

- `PsPcSdkRuntimeManager.msi` (about 1.8 MB);
- `PsPcSdkRuntimeInstaller.msi` (about 514 MB).

Its key is `HKCU\Software\Valve\Steam\Apps\2322010`. `-disablePSPCSteam`
does not skip the check.

The choices, for the user:

- **(a) Windows Installer in minwine.** `msiexec`, so the script runs as on
  Windows. This is a large piece of work.
- **(b) Install outside the game.** Unpack the MSIs' files into the
  prefix with a host tool and write what the installer would write. That
  needs to know the MSIs' registry and service actions, and the runtime
  may include a service or a driver.
- **(c) Stop here** for Ragnarok and go on with God of War (2018).

Nothing was installed or written into the prefix's `ProgramData`; the
game folder is untouched.

The message box filled the whole headless output (1920x1080) with
stretched glyphs. That is worth a look on its own: sway's tiling may
have resized the dialog.

## setupapi: the monitor listing

GoWR.exe imports from setupapi:

- `SetupDiGetClassDevsA`;
- `SetupDiGetDeviceRegistryPropertyA` and `SetupDiGetDeviceRegistryPropertyW`;
- `SetupDiGetDeviceInterfaceDetailW`;
- `SetupDiEnumDeviceInfo`;
- `SetupDiDestroyDeviceInfoList`;
- `SetupDiEnumDeviceInterfaces`.

`SetupDiGetDeviceInstanceIdW` is in the brief's list; it is added with
the others.

The call site (0x1405fc81d, read from the binary) passes
`GUID_DEVINTERFACE_MONITOR` (`{E6327CAD-DCEC-4949-AE8A-991E976A79D2}`,
the same class DXVK lists, D764) and `DIGCF_PRESENT |
DIGCF_DEVICEINTERFACE` (0x12). It then:

- calls `SetupDiEnumDeviceInterfaces`;
- loops over `SetupDiEnumDeviceInfo` with an `SP_DEVINFO_DATA` (`cbSize`
  32);
- reads registry properties and interface details per device.

Listing real monitors would hand the guest the host's hardware ids and
EDIDs. So the set stays empty, as D764 decided for DXVK
(`guest-dlls/setupapi/src/lib.rs`):

- **`SetupDiGetClassDevsA`:** `SetupDiGetClassDevsW`; the enumerator
  string is not read.
- **`SetupDiEnumDeviceInfo`:** `ERROR_NO_MORE_ITEMS` at once (Learn's end of
  the enumeration). A `cbSize` other than 32 is
  `ERROR_INVALID_USER_BUFFER` (inferred, as D764's
  `SetupDiEnumDeviceInterfaces`).
- **`SetupDiGetDeviceRegistryPropertyA/W` and
  `SetupDiGetDeviceInstanceIdW`:** an empty set has no device:
  `ERROR_INVALID_PARAMETER` (inferred, as D764's
  `SetupDiGetDeviceInterfaceDetailW`).
- **A handle that is no set:** `ERROR_INVALID_HANDLE` (inferred).

`api/scope.txt` plans the five at M11, in the "M11 God of War firmware"
block. Tested by `conformance:m11_setupapi` (self-checking, oracle no: a
native machine has monitors).

## Not reached, so not implemented

These are imported by GoWR.exe, missing in minwine, and not called in s3
or s4:

- **crypt32:** `CertAddStoreToCollection`, `CertGetEnhancedKeyUsage`,
  `CertOpenStore`, `CertVerifyTimeValidity`, `CryptDecodeObject`,
  `CryptMemAlloc`, `CryptMemFree`, `CryptVerifyMessageSignature`.
- **wintrust:** `WTHelperGetProvCertFromChain`,
  `WTHelperGetProvSignerFromChain`, `WTHelperProvDataFromStateData`.
- **winhttp:** `WinHttpAddRequestHeaders`, `WinHttpSetOption`.

The crypt32 and wintrust ones look like a signature check (of
`PsPcSdk.dll`, perhaps) that the game would reach once the runtime is
there. That is inferred: they are not traced.

## Tests

`conformance:m11_setupapi` (new) and `conformance:m10_dxvk_imports`
(D764's setupapi checks) pass.
