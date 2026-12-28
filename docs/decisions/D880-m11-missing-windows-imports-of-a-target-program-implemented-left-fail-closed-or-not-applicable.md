# D880. M11: Missing Windows imports of a target program: implemented, left fail-closed, or not applicable

- **Status:** active
- **Recorded:** 2026-12-14
- **Milestone:** M11
- **Amended by:** D882, D1308, D1448
- **Superseded by:** —

Each Windows function that the target program imports from a DLL that
minwine ships, and that minwine lacked, gets one of three outcomes:

- **Implemented**, with tests, when the program's startup path can reach
  it.
- **Left unexported.** It then binds to a fail-closed thunk (D54).
- **Not applicable.** Another component provides it, or a non-goal uses it.

There are no success stubs.

## Implemented

- **kernelbase.** Seven functions, with their logic in host-tested
  `crates/rtl/src/acl.rs`:
  - `InitializeSecurityDescriptor`;
  - `SetSecurityDescriptorDacl`, `SetSecurityDescriptorOwner` and
    `SetSecurityDescriptorGroup`;
  - `InitializeAcl`, `AddAccessAllowedAce` and `MapGenericMask`.

  advapi32 forwards all seven to kernelbase, which is where native run
  49113584341 (`m11_exports_probe`) shows they live.
- **kernelbase, ANSI NLS forms.** `LCMapStringA`, `GetStringTypeA`,
  `GetDateFormatA`, `GetTimeFormatA` and `EnumSystemLocalesA` are built
  over the W forms in code page 1252, or in the process ACP with
  `LOCALE_USE_CP_ACP`. kernel32 exports each one through the `k32_` jump,
  as the same run shows.
- **advapi32, `BuildTrusteeWithSidW`.**
- **The event log's writer.** `RegisterEventSourceW`, `ReportEventW` and
  `DeregisterEventSource`. A report becomes one minwine log line holding
  the source, the type, the event id and the strings. Nothing is stored:
  `limit eventlog-minwine-log`.
- **The service manager's client, over an empty database**
  (`limit services-none`):
  - `OpenSCManagerA/W` open a manager handle.
  - `OpenServiceA/W` fail with `ERROR_SERVICE_DOES_NOT_EXIST`.
  - `StartServiceCtrlDispatcherW` fails with
    `ERROR_FAILED_SERVICE_CONTROLLER_CONNECT`, as Learn gives for a program
    that the manager did not start.
  - Every function that takes a service handle fails with
    `ERROR_INVALID_HANDLE`, because no such handle can exist:
    `QueryServiceStatus`, `StartServiceA/W`, `ControlService`,
    `QueryServiceConfigW`, `QueryServiceConfig2W`, `ChangeServiceConfigW`,
    `ChangeServiceConfig2W` and `DeleteService`.

  On Windows these functions are sechost's. minwine ships no sechost, so
  advapi32 holds them.
- **iphlpapi, `GetAdaptersAddresses`.** It returns `ERROR_NO_DATA` under
  D808's `limit iphlpapi-adapters`, after Learn's argument checks.
- **A new `cryptsp.dll`** at base `0x3FF8_4200_0000`. It holds only
  forwarders to advapi32's CryptoAPI functions: the hash and provider
  functions that a program's `d3dcompiler_47.dll` imports, and
  `CryptGenRandom`. This is the reverse of Windows, where advapi32
  forwards to cryptsp.
- **msvcp140, `std::clog`.** A program imports it as data. Before, the
  data import bound to a code thunk, and the first use crashed because the
  thunk's bytes were read as the ostream's vbtable pointer. clog now has
  its own filebuf over stderr, and is neither tied nor unit-buffered, as
  `[narrow.stream.objects]` requires. MSVC's own `tie` for clog is not
  observed.

## Left fail-closed

- **advapi32, services:** `CreateServiceW`, `RegisterServiceCtrlHandlerW`
  and `SetServiceStatus`. Only installing a service, or running as one,
  reaches them.
- **advapi32, security paths that a third-party library uses only when a
  non-default option is on:** `AccessCheck`, `DuplicateToken`,
  `GetEffectiveRightsFromAclW` and `LookupAccountSidA/W`.
- **advapi32, file security:** `GetFileSecurityW` and `SetFileSecurityW`,
  used by an archiver tool.
- **advapi32, CryptoAPI keys and providers:** `CryptDecrypt`,
  `CryptEncrypt`, `CryptImportKey`, `CryptExportKey`, `CryptGetUserKey`,
  `CryptEnumProvidersW`, `CryptGetProvParam`, `CryptSetHashParam`,
  `CryptSignHashW` and `CryptDestroyKey`.
- **crypt32:** all 15 names. A third-party HTTP library's TLS backend and
  a certificate store reach them only on a TLS connection.
- **iphlpapi:** the five `Convert*` functions, `GetNetworkParams`,
  `IcmpCreateFile` and `IcmpSendEcho`.
- **kernel32:** `HeapWalk`, `GetVolumeNameForVolumeMountPointW` and
  `GetVolumePathNamesForVolumeNameW`.
- **gdi32:** `D3DKMTOpenAdapterFromDeviceName`.

## Not applicable

- `D3DCompile`: the program ships Microsoft's `d3dcompiler_47.dll` in its
  own binary folder, which is loaded from the application directory first.
- dxgi, d3d9 and d3d12: DXVK (D762) and vkd3d-proton (D765) provide them.
- mscoree: only the .NET crash reporter uses it, and .NET is a plan §1
  non-goal.
- xmllite: only a developer tool shipped beside the program uses it.
- mpr, netapi32 and dnsapi are already synthesized known DLLs (D54,
  D879).
- msvcp140_1 comes from the Steam VC redistributable (D878).
- mswsock is left absent. Only a third-party DLL imports it, and no module
  imports that DLL statically.

## Unobserved on Windows

These answers are inferred from Learn and the headers, and are marked
`inferred` in the code and in `api/status.txt`:

- the error orders of `AddAccessAllowedAce`;
- the refusal of a self-relative descriptor;
- `OpenServiceW`'s answer for a NULL or empty name;
- `RegisterEventSourceW`'s answer for a remote server;
- the access granted by `OpenSCManagerW`;
- `GetAdaptersAddresses` leaving `*SizePointer` unchanged.

The conformance case `m11_import_gaps` (`oracle = no`) prints these as
`observe` lines without failing on them. A native run of that program
would settle them. No native run was made for this decision.

This decision rules out:

- fake success for services or the event log;
- shipping a sechost.dll or ntmarta.dll for the api-set names they host;
- a crypt32 implementation in this batch.
