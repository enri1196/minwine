# D779. M10: secur32 as a guest DLL whose SSPI tables have no security packages (amends D735)

- **Status:** active
- **Recorded:** 2026-12-10
- **Milestone:** M10
- **Amended by:** D784, D786, D1420
- **Superseded by:** —

**Decision.** secur32.dll leaves the absent DLLs (D735). It becomes a
guest DLL that exports `InitSecurityInterfaceW` and
`InitSecurityInterfaceA`. Both return a full `SecurityFunctionTable` in
Learn's layout, and every entry in it fails cleanly, because minwine has
no security packages.

## Why

Launch 15 of The Witcher 3 ended with 0xC0000409. That is the fast fail
of the `abort()` in REDGalaxy64.dll's statically linked CRT (`int 0x29`
at RVA 0x53266d). REDGalaxy64 also links libcurl with schannel:
- Its `win32_init` calls `WSAStartup`.
- It then loads secur32.dll and calls
  `GetProcAddress("InitSecurityInterfaceW")`.
- The lookup-miss log showed that name missing ("absent DLL, D735").
- With no table, `curl_global_init` returns `CURLE_FAILED_INIT`.

Launch 16, with this decision, proves the cause: the 0xC0000409 is gone.
Galaxy's start-up runs on, vkd3d-proton initialises its device, and the
launch next stops at `wininet.dll!InternetGetConnectedState` (D780).

## The table

The layout follows Learn's `SECURITY_FUNCTION_TABLE_W`/`_A` (`sspi.h`),
256 bytes, in `nt_types::abi::SecurityFunctionTable`. `dwVersion` is 5,
the layout that includes `QueryContextAttributesEx` and
`QueryCredentialsAttributesEx`. That value is inferred, and
m10_witcher_imports prints Windows' version.

Every function entry is a valid function, so a caller can call through
any of them. Only Learn's four `Reserved` slots are NULL; they are not
functions. The A and W tables share their functions, because none of
them reads a string.

## Windows differs (a limit of minwine's)

Windows always has security packages: Negotiate, NTLM, Kerberos,
Schannel and others. minwine has none:
- `EnumerateSecurityPackages` returns `SEC_E_OK` with no packages.
- The calls that name a package (`AcquireCredentialsHandle`,
  `QuerySecurityPackageInfo`, `ImportSecurityContext`,
  `ChangeAccountPassword`) return `SEC_E_SECPKG_NOT_FOUND`, Learn's code
  for a package that is not installed.
- The calls on a credentials or context handle return
  `SEC_E_INVALID_HANDLE`, since no such handle can exist.
- `FreeContextBuffer` returns `SEC_E_OK`.

So an HTTPS connection through schannel fails at
`AcquireCredentialsHandle`, as it would on a Windows without Schannel.
The status rows are `partial`.

## Checks and observations

m10_witcher_imports loads secur32 as libcurl does: `LoadLibrary`, then
`GetProcAddress`.

It checks two things, which hold on Windows and under minwine:
- both tables exist, and no function entry of the version-3 layout is
  NULL;
- an unknown package gets `SEC_E_SECPKG_NOT_FOUND` from
  `QuerySecurityPackageInfoW` and from `AcquireCredentialsHandleW`.

It prints these as observe lines:
- the tables' versions;
- whether any packages are enumerated;
- Schannel's `QuerySecurityPackageInfoW` status.

## Launches

The game's launches now run in a private network namespace, with only a
loopback that is down (`unshare --net` in
target/witcher-work/launch.sh). Neither the game nor Galaxy can reach
the real network, whatever secur32 answers.

## Files

- `guest-dlls/secur32/` (new; image base 0x3ff8_3200_0000, no imports);
  `guest-dlls/Cargo.toml` lists it.
- `nt_types::abi::SecurityFunctionTable` (256 bytes, no padding), in
  guest-common's `pod!` list.
- `docs/absent-dlls.txt` drops secur32.dll; `api/scope.txt` plans the two
  exports for M10 and the rest of secur32 for later.

## Rules out

- A real Schannel. That would mean TLS over a host library, with
  certificate validation against the host's trust store. It is the
  future path, and it needs its own decision, since it reaches the
  network.
- NTLM, Kerberos and Negotiate.
