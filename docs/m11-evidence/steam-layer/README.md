# The Steam client bridge's evidence (D787, D788, D789)

Produced on 2026-12-10, read-only, from files on the developer's machine.
Nothing under the Steam folder was written, no game binary was launched,
and no Steam account value is recorded here: the probe and the test print
relations only (`steam-id-valid: yes`, never the ID).

## Binaries inspected (not committed)

| file (below the Steam folder) | size | sha256 (first 16) | what |
|---|---|---|---|
| `steamapps/common/Deadlock/game/bin/win64/steam_api64.dll` | 317080 | 2a785780af426dfc | SDK with SteamClient023, SteamUser023, SteamUtils010 |
| `steamapps/common/God of War Ragnarok/steam_api64.dll` | 300392 | 1add7f151fa64487 | older SDK: SteamClient021, the same user and utils versions |
| `linux64/steamclient.so` (`~/.steam/sdk64/steamclient.so`) | 51625824 | a097ab3b6aae25b9 | the Linux client library |
| `steamclient64.dll` (linked from `legacycompat/`) | 27059864 | 406d0037a3216091 | Valve's Windows client library |

## Files

- `*-exports.txt`, `*-imports.txt`: export and import names (`objdump -p`).
  `legacycompat-steamclient64-exports.txt` is the 41 names
  `api/steam/interfaces.txt` exports; `steamclient-so-exports.txt` has the
  same 41 plus `SteamRealPath`.
- `deadlock-export-va.txt`: each export of Deadlock's `steam_api64.dll` with
  its address.
- `deadlock-flat-slots.txt`: for each of its 905 `SteamAPI_ISteam*_*` flat
  exports, the vtable slot its body calls (846 resolved by a pattern match,
  59 not, `?`; a few resolved twice). `sret` marks a body that passes a
  hidden return pointer in `rdx` (`GetSteamID`). The slots of
  `api/steam/interfaces.txt` come from here, the ambiguous ones left out.
- `steamclient-so-interface-versions.txt`: the 244 interface version
  strings the Linux library knows.
- `probe/steamclient_probe.c` and `probe/r*.txt`: a host C program that
  loads `steamclient.so` and makes the calls `SteamAPI_Init` makes, with the
  same slots, and the run logs (table below).

The disassembly itself is not committed (it is Valve's code). The addresses
below are in Deadlock's `steam_api64.dll` (image base `0x13b400000`):

- `0x13b407fa0` `SteamAPI_IsSteamRunning`: `RegOpenKeyExW(HKCU,
  "Software\Valve\Steam\ActiveProcess", 0, KEY_READ | KEY_WOW64_64KEY)`,
  `RegQueryValueExW("pid")` (`REG_DWORD`), `OpenProcess(0x400, FALSE, pid)`,
  `GetExitCodeProcess` = `0x103`.
- `0x13b407aa0` `SteamAPI_GetSteamInstallPath`: the same `pid` check, then
  `ActiveProcess\SteamClientDll`, cut at the last separator.
- `0x13b405b30`: the registry reader `RestartAppIfNecessary` uses for
  `HKLM\Software\Valve\Steam\InstallPath`, also with `KEY_WOW64_64KEY`.
- `0x13b4065d0`: `LoadLibraryExW(SteamClientDll64, NULL,
  LOAD_WITH_ALTERED_SEARCH_PATH)`, `CreateInterface("SteamClient017")` kept
  in a global (returned by `0x13b408dd0`, the legacy `SteamClient()`
  accessor; init fails without it), `GetProcAddress
  ("Steam_ReleaseThreadLocalMemory")`, `CreateInterface("SteamClient023")`.
- `0x13b406d50` (the init core): `CreateSteamPipe` (slot 0),
  `ConnectToGlobalUser` (2) or `CreateLocalUser` (3); `Steam_IsKnownInterface`
  for each version of the list the caller passed, "No %s" and failure on
  the first unknown one (`0x13b406e88` to `0x13b406ed9`);
  `GetISteamGenericInterface` (12) of `SteamUtils010`, `GetISteamUser` (5) of
  `SteamUser023`, `ISteamUtils::GetAppID` (9), "No appID found" for 0;
  `SetEnvironmentVariableA` of `SteamAppId`, `SteamGameId`,
  `SteamOverlayGameId`; `ISteamClient` slot 30 with a code address inside the
  DLL (`0x13b403c40`); `gameoverlayrenderer64.dll` from the client's folder,
  a failure silent.
- `0x13b403f90`: `GetProcAddress` of `Steam_BGetCallback`,
  `Steam_FreeLastCallback`, `Steam_GetAPICallResult` (kept at
  `0x13b4492b8`, `0x13b4492c0`, `0x13b4492c8`).
- Callbacks (D788):
  - `0x13b404600`, the dispatch loop `SteamAPI_RunCallbacks` reaches:
    `Steam_BGetCallback(pipe, &msg, &local)`, three arguments; the message
    is read as `m_hSteamUser` at 0, `m_iCallback` at 4, `m_pubParam` at 8
    and `m_cubParam` at 16 (`movslq`), so 24 bytes; each callback object
    registered for the id whose flags byte (offset 8) agrees on the
    game-server bit gets its vtable slot 1 with the payload; the payload's
    `m_cubParam` bytes are then zeroed (`0x13b40475e`, so the payload is
    written by the game); then `Steam_FreeLastCallback(pipe)`.
  - `0x13b403d60`: steam_api64.dll registers its own handler
    (`0x13b404430`) for callback 703 (`mov $0x2bf,%edx`).
  - `0x13b404430`, that handler: finds the call result registered for
    the call handle at offset 0 of the payload, asks it for its size
    (vtable slot 2) and reads its callback id at offset 12, calls
    `Steam_GetAPICallResult(pipe, call, buffer, size, id, &failed)` (the
    last two on the stack), then the object's vtable slot 0 with
    `(buffer, failed, call)`. This copy uses the registered object's
    size, not the 703's `m_cubParam`.
  - `0x13b4077b0`, called first by `SteamAPI_RunCallbacks`: the
    `SteamUtils010` object's slot 9 (`GetAppID`) then slot 14, with no
    argument (`0x13b40781e`). Slot 14 has no flat export (no public name).
- `0x13b408300` `SteamAPI_RestartAppIfNecessary`: `SteamAppId` or an
  openable `steam_appid.txt` means no restart; else `InstallPath` and
  `ShellExecuteW("steam://run/%u")`.

## Probe runs

`SteamAppId=480 timeout -k 3 25 ./steamclient_probe ~/.steam/sdk64/steamclient.so`
from a scratch directory.

| run | conditions | result |
|---|---|---|
| r1–r3, r10 | host namespaces, `SteamAppId=480` | pass: pipe, user, logged on, Steam ID valid, app ID 480; one TCP socket to the client's listener on 127.0.0.1; callbacks arrive; fault signal handlers unchanged; `crashhandler.so` not mapped |
| r4 | `unshare --user --map-root-user --mount --net` | fail at `CreateSteamPipe` |
| r5 | the same without `--net` | pass |
| r6 | `--net` with `lo` up | fail at `CreateSteamPipe` |
| r7 | no `SteamAppId`, `steam_appid.txt` "480" in the working directory | pass |
| r8 | neither | connects; the app ID is not 480 |
| r9 | `SteamAppId` set after `dlopen` and `CreateInterface` | the app ID is not 480: the library reads it while it loads |

## Under minwine

`cargo xtask steam-check` (2026-12-10, Deadlock's `steam_api64.dll` copied
read-only into `target/steam-check/app`, app 480): `load: ok`, `init: ok`,
`user-interface: yes`, `utils-interface: yes`, `logged-on: yes`,
`steam-id-valid: yes`, `app-id-is-480: yes`, `shutdown: done`; exit 0.

Slice 2 (D788), the same command after the callbacks were bridged:
`load: ok`, `init: ok`, `user-interface: yes`, `utils-interface: yes`,
`logged-on: yes`, `steam-id-valid: yes`, `app-id-is-480: yes`,
`warning-hook: set`, `check-file-signature-call: yes`,
`call-completed-callback: yes`, `check-file-signature-result: yes`,
`shutdown: done`; exit 0. The request is
`ISteamUtils::CheckFileSignature` of a bare name that exists nowhere
(read-only); its `SteamAPICallCompleted_t` (703) came through
`Steam_BGetCallback` naming callback 705 with size 4, and its
`CheckFileSignature_t` through `Steam_GetAPICallResult`. minwine's lines:
`SteamUtils010` slot 14 is not bridged (once); `SteamController008` and
`SteamInput006` are not bridged (the game gets NULL); callbacks 1040044,
1100035, 1100038 and 1270006 have no layout in the description and were
passed as the client laid them out.

## God of War Ragnarok under minwine (slice 3, D789)

`GoWR.exe` (below the Steam folder, `steamapps/common/God of War
Ragnarok/`): 46685144 bytes, sha256 `4d242ab557737941`, PE32+, entry
point `0x14699d310` in `.bind` (SteamStub). It ran from a read-only bind
mount of its folder, through `target/gowr-work/launch-headless.sh` (a
nested headless sway, no PipeWire socket, SDL dummy audio, host network,
`minwine run --steam`, `-disablePSPCSteam`, `SteamAppId=2322010`). Nothing
was written below the Steam folder.

- `gowr-flat-slots.txt`: for each of the 933 `SteamAPI_ISteam*_*` flat
  exports of its `steam_api64.dll`, the vtable slot its body calls, as
  `deadlock-flat-slots.txt`. SteamClient021's slots come from here.
- `gowr-stub-trace.txt`: the guest's system calls, from the stub's
  `LoadLibraryA` lookup to its `MessageBoxA` lookup, in the final run
  (r13). Traced read-only under gdb with a breakpoint on the runtime's
  dispatcher; the wrapper's code was not dumped, patched or skipped.
- `gowr-frames/`: the two error boxes the runs showed.

| run | minwine then | what happened |
|---|---|---|
| r1 | no cmdline fallback | "no running Steam client": `/proc/<pid>/exe` of host processes is refused inside the user namespace |
| r1–r2 | no `imagehlp.dll` | the exe does not load (static import); the slice then gives it the `synth` flag |
| r2–r4 | `ucrtbase` | `dxcompiler.dll` ends at `_lock_locales`, then `__pctype_func`, then `___lc_locale_name_func` (not implemented) |
| r5 | no `msvcrt!vsprintf` | the stub's `int3` at `0x1469a00ec` (`0x80000003`) |
| r6–r9 | no `ShellExecuteA` | "Application load error B:0000065559" (`gowr-frames/status-B-shellexecutea-missing.png`); the payload asked for nothing of Steam |
| r10–r11 | no `SteamClient014`, no 32-bit `InstallPath` | the client found, loaded and `SteamClient017` created; `SteamClient014` NULL; `appmanifest_2322010.acf` read; the 32-bit `HKLM\SOFTWARE\Valve\Steam` missing; exit code 53, no box |
| r12 | `InstallPath` published | `InstallPath` read; `steam.exe` looked for there and missing; exit code 53 |
| r13–r15 | `SteamClient014` described | both interfaces created, no method called; `steamclient64.dll` read whole; `SteamStart_*` missing; "Application load error 3:0000065432" (`gowr-frames/status-3-unsigned-client.png`) |

The Steam bridge's relations in r13: the stub found
`ActiveProcess\pid`, opened its process (query rights) and found it
running; `SteamClientDll64` named minwine's DLL, which loaded;
`CreateInterface` returned objects for `SteamClient017` and
`SteamClient014`. No account value was printed or recorded.

Read-only, at 0x40 of each file: Valve's Windows `steamclient64.dll`
(`legacycompat/`) and Ragnarok's `steam_api64.dll` start a `VLV\0`
block (version 1); minwine's `steamclient64.dll` has the DOS stub there.

## God of War Ragnarok past its SteamStub (slice 4, D790)

The same launch as slice 3, with `minwine run --steam` now mapping the
user's Valve-signed `steamclient64.dll` (copied into the prefix from
`~/.steam/root/`) and loading the bridge as `minwine_steamclient64.dll`.
**Test launches bind an empty file over the game's `crs-handler.exe` and
`crs-uploader.exe`**: `target/gowr-work/launch.sh` read-only bind-mounts
`target/gowr-work/empty` (0 bytes, mode 0444) over each, inside the
launch's private mount namespace. The game's files are untouched, and
Crashpad's handler cannot start, so no crash report is written or sent.

| run | minwine then | what happened |
|---|---|---|
| s1 | signed client mapped, SteamClient014 anonymous | "41 exports lead to minwine_steamclient64.dll"; no error box; `SteamClient014` slot 0 not bridged; exit code 53 |
| s2 | SteamClient014 slots 0–18 | `SteamUtils007` not described: NULL; exit code 53 |
| s3 | SteamUtils007 anonymous | its slots 2 and 9 called, not bridged; exit code 53 |
| s4 | SteamUtils007 2 and 9 | `SteamUser017` and `STEAMAPPTICKET_INTERFACE_VERSION001` NULL; "Application load error 6:0000065432" (`gowr-frames/status-6-no-user-or-app-ticket.png`) |
| s5 | both described | past the stub: the game's own code; `kernel32!GetLargePageMinimum` not implemented |
| s6 | `GetLargePageMinimum` | "Setting breakpad minidump AppID = 2322010" (the Linux client); `STEAMAPPS_INTERFACE_VERSION008` NULL; access violation in the game |
| s7 | SteamApps008, SteamUserStats012 | `SteamUtils010` slot 14 not bridged; `user32!MapVirtualKeyExA` not implemented |
| s8 | `MapVirtualKeyExA`, SteamUtils010 slot 14 | `kernel32!GetNumaHighestNodeNumber` not implemented |
| s9 | `GetNumaHighestNodeNumber` | `ucrtbase!_get_narrow_winmain_command_line` not implemented |
| s10 | winmain command line | `ucrtbase!set_terminate` not implemented |
| s11 | `set_terminate`, `_get_terminate` | `vcruntime140!_set_purecall_handler` not implemented |
| s12–s13 | `_set_purecall_handler`, `_get_purecall_handler` | "crsLibraryPath: ./" (Crashpad's client); `0xC0000005` at `0x3FF80400106E` (vcruntime140 `memcpy`), before any window |

The fault (d1–d3, with a temporary log in ntdll that is not kept): the
destination is `0xFFFFFFFFFFFF0000`, size 1, and the caller is
`0x141738F27` in `GoWR.exe`. Before it, the game creates threads with
`CREATE_SUSPENDED` (start `0x141739070`), and calls `GetThreadContext`
(flags `0x100003`) and `SetThreadContext` on each before resuming it.
minwine refuses both for a thread other than the caller (D78), and the
game builds its stack pointer from the zeroed context.

The Steam bridge's relations in s13, the only kind recorded:
- the client loaded with the game's app ID;
- the bridge logs an interface only when it answers NULL, and a slot
  only when it is not bridged. The runs above therefore show these
  requests, each first as a NULL or a slot not bridged:
  - from the wrapper: SteamClient014, SteamUtils007, SteamUser017 and
    the app ticket;
  - from the game: SteamApps008 and SteamUtils010 slot 14.

  In s13 none of them logs, so each got an object;
- `SteamController008` and `SteamInput006` stayed NULL;
- callback 1040044 passed in the client's layout.

No RemoteStorage, Friends or purchase interface was requested. No
account value was printed or recorded. No frame of the game exists yet:
it ends before its first window.

## Slice 5: God of War (2018) and both games' crash clients (D791 to D793)

God of War (2018), app 1593500, is the D3D11 target. Its game-side files
are not committed; they stay under `target/steam-layer/gow/`:

- `api-p.txt`, the export and import listing of its `steam_api64.dll`;
- `api-disasm.txt`, the disassembly of its flat exports;
- `flat-slots.txt`, the vtable slot each flat export calls, from
  `flat_slots.py`.

SteamClient020, SteamUser021 and SteamInput005 in `api/steam/interfaces.txt`
come from them (D791 "The three interfaces").

The runs (`target/gow-work/launch-headless.sh`, the same pattern as
Ragnarok's) used the release build: headless, silent, host network, the
folder read-only. They reached, in order:

| Run | Change | End |
|---|---|---|
| d1 | first runs, with temporary fault logging in ntdll | AV in vcruntime140 `memcpy`, RDI 0xFFFFFFFFFFFF0000: the suspended-thread context pattern (D792) |
| d3 | the same, D792 in progress | window, DXVK 3.2.1 D3D11 start (`out/GoW_dxgi.log`), then the `crs-client.dll` NULL `PEB.LoaderLock` fault (the run went on to its timeout); frames `d3-t060.png`, `d3-t085.png` |
| e1 | `crs-client.dll` hidden (trial) | "You need at least Windows 10." message box; frames `e1-t030.png` to `e1-t195.png` |
| e2 | trial: subsystem 10 read as Windows 10 (reverted) | `kernel32!CreateFiber` not implemented |
| f1 | final build: D791 `PEB.LoaderLock`, D793 SDDL, nothing hidden but the handler and uploader | `advapi32!BuildExplicitAccessWithNameW` in `crs-client.dll`, before a window |

God of War Ragnarok with the final build (`target/gowr-work`, run r4,
`-disablePSPCSteam`) ends at the same import:

- r1 faulted on `PEB.LoaderLock` at 0x101A0BE6;
- r3 stopped at `ConvertStringSecurityDescriptorToSecurityDescriptorW`;
- r4 gets past both.

Relations only, from both games' logs:

- each client loaded with its game's app ID;
- God of War asked for no interface the bridge answers NULL;
- Ragnarok still gets NULL for `SteamController008` and
  `SteamInput006`, and callback 1040044 passes in the client's layout.

No RemoteStorage, Friends or purchase interface was requested. No
account value was printed or recorded.

## Slice 6: the token's user, fibers, the CRT gaps and the native probes (D794 to D796)

Release build, the same scripts:

- **God of War (2018), run h1.** It passes its crash client:
  `BuildSecurityDescriptorW` succeeds, and `CrsClient::startHandler`
  reports a failure because the handler is hidden. It then reaches its
  window and the "You need at least Windows 10." box. Frames
  `target/gow-work/frames/h1-t030.png` to `h1-t195.png` show the box.
  - The check is versionhelpers.h's `IsWindowsVersionOrGreater(10, 0, 0)`,
    inlined at 0x1404003a9 to 0x1404003e5:
    - `VerSetConditionMask` for `VER_MAJORVERSION`, `VER_MINORVERSION` and
      `VER_SERVICEPACKMAJOR`, each `VER_GREATER_EQUAL`;
    - then `VerifyVersionInfoW` with an `OSVERSIONINFOEXW` of size 0x11C,
      major 10;
    - on failure, `MessageBoxA(NULL, "You need at least Windows 10.", …)`
      at 0x140400402.
  - The exe imports no `RtlGetVersion`. `GetVersionExA` is imported, and
    the same message string has a second reference at 0x140906273.
- **God of War Ragnarok, run s2.** It passes its crash client and the CRT
  functions of D796, reaches VKD3D's Vulkan device, then stops at
  `kernel32!GetSystemFirmwareTable('RSMB', 0, …)` at 0x14037103b. The
  call reads the SMBIOS table and takes the system UUID from the type 1
  structure. If the size query returns 0, the function returns at once,
  but minwine does not export the call. No frames.

The steam lines are unchanged from slice 5, relations only:

- each client loaded with its game's app ID;
- Ragnarok gets NULL for `SteamController008` and `SteamInput006`, and
  callback 1040044 passes in the client's layout;
- God of War asks for no interface the bridge answers NULL.

No RemoteStorage, Friends or purchase interface was requested.

### The native probe set (`.github/workflows/m11-steam-windows.yml`)

Built on Linux, run on windows-2025. No Steam or game is involved. The
artifact `m11-steam-windows-<run id>` holds each probe's stdout and exit
code, `source-revision.txt` and `SHA256SUMS`.

- `tests/guest-progs/m11_version_probe.c` copies itself as five variants
  and prints `GetVersionExW`, `RtlGetVersion`, the PEB's version fields
  and `VerifyVersionInfoW` at 10.0, 6.3 and 6.2 (D791):
  - OS 6.0 / subsystem 6.0;
  - OS 6.0 / subsystem 10.0;
  - OS 10.0 / subsystem 6.0;
  - OS 10.0 / subsystem 10.0 (God of War's);
  - OS 6.0 / subsystem 6.0 with a Windows 10 `supportedOS` manifest.
- `tests/guest-progs/m11_security_probe.c` covers D793 and D794:
  - the SDDL part order, bytes and error codes;
  - TokenUser's layout, and the token's owner, primary group and default
    DACL;
  - `BuildExplicitAccessWithNameW`, and `BuildSecurityDescriptorW` for the
    crash client's call and each `ACCESS_MODE` case.

  SIDs under S-1-5-21 print only as relations.
- `m11_start_context` (D792), `m11_peb_loader_lock` (D791) and
  `m11_fibers` (D795) run unchanged. Their "observe" lines and any
  "FAIL" lines are Windows' answers to the inferred values.

### Native run 48656215886 (windows-2025, commit 5e272034)

`run-48656215886/` is the artifact `m11-steam-windows-48656215886`, filed
unedited. `sha256sum -c SHA256SUMS` passes. All five probes exit 0, and
none prints a FAIL line.

Version (`m11_version_probe-stdout.txt`), observed:
- With no manifest, the optional header's **MajorOperatingSystemVersion**
  decides what the version functions report:
  - OS 10.0 / subsystem 6.0 gets `GetVersionExW` 10.0 and
    `IsWindows10OrGreater` TRUE;
  - OS 6.0 / subsystem 6.0 gets 6.2 and FALSE (error 1150).
- A Windows 10 `supportedOS` manifest also gives 10.0.
- `RtlGetVersion` and the PEB's OSVersion are 10.0 in every variant.
  `PEB.ImageSubsystemMajor/MinorVersion` follow the image.
- The two subsystem-10.0 variants (os6-sub10, os10-sub10) did not start:
  exit 0xC000007B, STATUS_INVALID_IMAGE_FORMAT. God of War (2018) has
  subsystem 10.0 and runs on Windows, so the cause is open: possibly the
  probe's patch (MinorSubsystemVersion), not Windows. Their version
  answers were not observed.

## Slice 7: the version rule, wsock32, SDDL and the token, hot keys (D797 to D803)

- **God of War Ragnarok is parked** at the PlayStation PC SDK runtime's
  message (D800). The user decided: no msiexec work and no unpacking of
  the game's MSI. The runtime's installer is not run under minwine.
- **God of War (2018)** gets past its version box with D799's rule:
  the optional header's MajorOperatingSystemVersion, or a Windows 10
  manifest, gives 10.0. With D801's wsock32.dll it then opens its window
  and starts its DXVK device. A thread then overflows its stack at the
  `__chkstk` probe (0xC00000FD). No frame has been presented yet.
- **The Steam client library writes into Steam's folder.** The host
  steamclient.so is loaded in-process (D787). It sets shader-cache
  variables (the Fossilize layer's dump path, Mesa's and NVIDIA's cache
  directories, DXVK's state cache), and from then on the host Vulkan
  driver writes under `~/.local/share/Steam/steamapps/shadercache/`. This
  breaks the rule that minwine writes nothing under Steam's folder, so
  game runs are stopped until the user decides on a fix (D801).
- **Hot keys** fire only from the process's own focused window, and the
  keyboard is never grabbed (D803, the user's decision).

### The native probe set for slice 7

`.github/workflows/m11-steam-windows.yml` now runs these probes:

- `m11_version_probe` with three more variants:
  - OS 10.0 with subsystem 6.2;
  - OS 10.0 with subsystem 6.3;
  - OS 10.0 with subsystem 10.0, as a GUI program.

  They are meant to tell from which subsystem version, and for which
  subsystem, Windows refuses the image (D799).
- `m11_version_probe_pdata`: the same probe built with `.pdata`, with its
  subsystem-10.0 variants only.
- `m11_security_probe`, which adds:
  - `CreateWellKnownSid` for every type, printed as relations;
  - `CopySid`'s errors (D802).
- `m11_firmware_probe`: the SMBIOS table's structure and the firmware
  functions' errors (D797).
- `m11_wsock32_probe`: wsock32's export table and option numbers (D801).
- `m11_start_context`: a second sample of D799's 0x798 start gap.

### Native run 48735496584 (windows-2025, commit 2b7e86ed)

`run-48735496584/` is the artifact `m11-steam-windows-48735496584`, filed
unedited. `sha256sum -c SHA256SUMS` passes. All six probes exit 0, and
none prints a FAIL line.

- **Version:** consistent with run 48656215886.
  - With no manifest, OS 10.0 gives 10.0 at subsystem 6.0 and 6.2.
  - An image with subsystem **6.3** or **10.0** did not start: 0xC000007B,
    STATUS_INVALID_IMAGE_FORMAT. That held for a console and a GUI
    program, and for a build with .pdata.
  - God of War (2018), with subsystem 10.0, runs on Windows, so some other
    property of these probe images matters. Still open; minwine's loader
    does not refuse such images.
- **Firmware:** the ACPI table list (`enum.acpi.*`) includes WAET, a
  virtual-machine table. The list is the runner VM's and must not be
  copied (no VM values). The RSMB answers are relations only.
- **Security and wsock32:** their observe lines are for D802 and D801.

## Slice 8: Steam's environment, the thread stack, God of War to its first screen (D804 to D808)

### Steam's shader-cache folder (D804)

Steam owns `~/.local/share/Steam/steamapps/shadercache/`. minwine wrote
into it before D804, and those files are **left where they are**, neither
touched nor deleted. The listings below were taken read-only, with
`find -printf` for mtime, type, size and path.

**Written by minwine's process before D804** (the host Vulkan driver and
the Fossilize layer, under the client's environment):

- `1593500` (God of War), **2026-12-10 20:44:32**, GoW run d3:
  `mesa_shader_cache_sf/d00116…/<GPU>/` with `index`, `foz_cache.foz` and
  `foz_cache_idx.foz`.
- `1593500`, **2026-12-11 07:47:37**, GoW run v2:
  `fozpipelinesv6/steamapprun_pipeline_cache.923fa…/` with `TOUCH` and
  `bucket.json`, and `radv_builtin_shaders/part0`… parts.
- `2322010` (God of War Ragnarök), **2026-12-10 19:46:57**:
  `mesa_shader_cache_sf/d00116…/<GPU>/` with `index`, `foz_cache.foz` and
  `foz_cache_idx.foz`. This was the day of the Ragnarök runs under
  minwine (r runs 18:51–19:20, d runs 20:13–20:16), so it is probably
  Ragnarök under minwine. That is inferred: the time falls between the
  two windows.

**Probably Steam's own** (inferred): large `steam_cache.foz`,
`replay_cache` and `foz_cache` files from its shader pre-caching:
- `1593500`, 2026-12-10 18:45–19:10, when the folder was created;
- `2322010`, 2026-12-10 20:23–20:26.

The folder's older entries, from June to November 2026, are from earlier
play of Ragnarök outside minwine.

**After D804:** the listings were taken before run w1 and again after
runs w1 to w9. They are identical:
- `1593500`: 183 entries, newest 2026-12-11 07:47:37;
- `2322010`: 191 entries, newest 2026-12-10 20:26:13;
- `find -newermt "2026-12-11 08:26:44"` over both finds 0 files.

Run w1 logged the 45 variables the client had changed, all put back in
one batch after INIT. Mesa now writes to the launch's
`target/gow-work/out/mesa-cache`, and DXVK to the prefix.

### God of War (2018)

| Run | Change | Where it stopped |
|---|---|---|
| w3 | D805: the thread reserve follows the image's 4 MiB | past the `__chkstk` overflow; `d3dcompiler_47.dll!D3DReflect` not implemented |
| w4 | D807: d3dcompiler_47 | `rpcrt4.dll!UuidCreate` |
| w5 | D808: rpcrt4 | `iphlpapi.dll!GetAdaptersInfo` |
| w6 | D808: iphlpapi | `SteamFriends017` not bridged, then `0xC0000005` in the game's handler |
| w7 | D808: SteamFriends017 | runs to the timeout; the frames show the first-run brightness screen through DXVK |
| w8, w9 | Return through a virtual keyboard | still the brightness screen |

- The frames are in `target/gow-work/frames/` (w7-t030 to w7-t195, w8-*
  and w9-*). They are not committed.
- `GetProcAddress` lookups that found nothing, without stopping the game:
  - gdi32 `D3DKMTQueryAdapterInfo` and `D3DKMTEnumAdapters2`;
  - kernelbase `GetTimeFormatEx`, `GetDateFormatEx`,
    `EnumSystemLocalesEx` and `CompareStringEx`;
  - kernel32 `GetLogicalProcessorInformation`;
  - `dsound!DirectSoundCreate` (an absent DLL).

### Native run 48735496584 under minwine (D806)

The table of matching `observe` lines is in D806. For short:
- security: 277 of 281;
- the version probes: 45 of 49 and 18 of 20 (only the refused variants
  differ);
- firmware: 25 of 53 (the ACPI list and the table's contents differ by
  decision);
- wsock32: 35 of 79 (only the exports minwine lacks differ);
- start_context: 3 of 4 (the start gap was 0x88 this time).

### Native run 48747319914 (windows-2025, commit 8b7737b8)

`run-48747319914/` is the artifact `m11-steam-windows-48747319914`, filed
unedited. `sha256sum -c SHA256SUMS` passes. All six probes exit 0, and
none prints a FAIL line.

- **Subsystem 10.0:** each of D806's one-field variants still exits
  0xC000007B, in both builds (with and without .pdata). The variants are
  load config 0x100 and 0x70, NET_RUN_FROM_SWAP, linker 14.16, a 4 MiB
  stack reserve, and a computed CheckSum. So none of these fields alone
  explains why Windows refuses the probe while God of War (2018), with
  subsystem 10.0, runs.
- The question is parked. minwine's loader refuses no such image, and the
  game is unaffected.

## Slice 9: raw keyboard input, God of War (2018) to gameplay (D809, D810)

All runs were silent and headless, in the nested sway under
`target/gow-work` (game folder read-only, Mesa cache under `out/`). Keys
were sent with `cargo xtask keys --stdin` (D785), and the mouse with
D810's pointer lines. The frames are in `target/gow-work/frames/`; none
is copied here.

- **k2, k3 (traced builds):** each key became a WM_INPUT and a key
  message. God of War read every record it took, 40 bytes each with
  RID_INPUT.
  - The game itself drops the WM_INPUT of the first press after an
    activation. Its window procedure accepts raw keys only after a key
    message (D809).
  - The second Return confirmed the brightness screen.
  - The PlayStation data-collection dialog was declined (Esc), then the
    main menu followed.
- **Keyboard re-creation:** each new virtual keyboard brought a
  compositor focus loss and gain, and minwine turned the loss into a
  deactivation. Slice 8's wtype presses were therefore all first presses.
  D809 keeps the focus when the seat's last keyboard goes.
- **k5 (with D809):**
  - The saved settings skip the brightness screen and lead to the main
    menu.
  - Return on a re-created keyboard opened NEW GAME, then SELECT
    DIFFICULTY.
  - The cutscene led into gameplay ("Press [mouse] to swing the
    Leviathan Axe").
  - Left clicks swung the axe and felled the tree; the frames are k5-e03
    and k5-f01 to f06.
- **Steam's shadercache:** both app folders were listed read-only before
  and after the runs, with the same entries and modification times (D804).

## Compatibility tool (D812 to D814)

minwine as a Steam compatibility tool, run on 2026-12-11. Steam was
running, but it was neither launched nor driven: nothing pressed Play.
Each launch was a stand-in for Steam's, with the same command and
environment. All runs were silent (no PipeWire socket, PULSE_SERVER at a
missing socket, SDL's dummy audio driver) and headless, in the nested
sway under `target/gow-work`, with the game folder read-only. The
helpers are `target/gow-work/launch-compat.sh`,
`target/compat-work/snap.sh` and `target/compat-work/diff.py`; none is
committed.

### What the stand-in sends

- **Command:** `<tool>/bin/minwine steam-compat waitforexitandrun
  '<game>/GoW.exe'`. This is the form Steam's `gameprocess_log.txt`
  shows for a tool launch, without the Steam Linux Runtime entry the
  tool does not ask for (D813). The working directory is the game's.
- **Environment:**
  - `SteamAppId`, `SteamGameId`, `SteamOverlayGameId`,
    `STEAM_COMPAT_APP_ID`, `SteamClientLaunch=1`, `SteamEnv=1`;
  - `STEAM_COMPAT_CLIENT_INSTALL_PATH`, `STEAM_COMPAT_DATA_PATH`,
    `STEAM_COMPAT_INSTALL_PATH`, `STEAM_COMPAT_LIBRARY_PATHS`,
    `STEAM_COMPAT_SHADER_PATH`, `STEAM_COMPAT_TOOL_PATHS`;
  - `ENABLE_VK_LAYER_VALVE_steam_fossilize_1=1`,
    `ENABLE_VK_LAYER_VALVE_steam_overlay_1=1`, and
    `STEAM_FOSSILIZE_DUMP_PATH=<shader path>/fozpipelinesv6/steamapprun_pipeline_cache`;
  - `LD_PRELOAD` of Steam's 32- and 64-bit `gameoverlayrenderer.so`.
- **Sources:** the names come from Proton 11.0's `proton` script and
  Steam's own process environment, so the set is inferred, not a
  recorded launch. A real launch's environment is still to be
  recorded.

### Runs

| Run | Tool | compatdata and shadercache | Result |
|---|---|---|---|
| c1 | `target/compat-work/steam/compatibilitytools.d/minwine` | throwaway, `target/compat-work/` | a fresh prefix in `compatdata/1593500/minwine/`; the brightness screen by 20 s. Fossilize took Steam's dump path |
| c2 | the same | the same | brightness, data collection declined (Esc), NEW GAME, balanced, cutscene, then gameplay: the axe prompt, and left clicks swung the axe |
| c3 | `~/.local/share/Steam/compatibilitytools.d/minwine` (installed) | GoW's real `compatdata/1593500` and `shadercache/1593500` | the same path to gameplay (frames below); the run ended on a TERM to `minwine run`, and the entry point logged `ended with status 1` (before D813's 128 + signal) |
| c4 | throwaway | throwaway | after `MESA_DISK_CACHE_SINGLE_FILE` (D814): `mesa_shader_cache_sf/405914c3.../`, the bucket of Proton's RADV cache |

The non-launch verbs went through the installed copy with a throwaway
data path:

- the `iscriptevaluator.exe` launch was skipped with status 0 and its
  log line;
- `getcompatpath` and `getnativepath` converted paths;
- `destroyprefix` deleted nothing;
- a missing data path gave status 1.

Frames from run c3, in `compat-tool-frames/`:

- `main-menu.png`;
- `gameplay-axe-prompt.png`;
- `gameplay-axe-swing.png`.

### The Steam root before and after

The summary is in `compat-tool-folders.txt`. It holds metadata-only
listings, grouped, with long numbers replaced by `<id>`.

- **The install** added only `compatibilitytools.d/minwine`. In the same
  minute Steam itself updated `logs/content_log.txt` and another app's
  download state.
- **Run c3** added files in two places only:
  - `steamapps/compatdata/1593500/minwine/` (156 entries);
  - `steamapps/shadercache/1593500/`: `DXVK_shader_cache/`,
    `fozpipelinesv6/` (one new recording), `mesa_shader_cache/`,
    `vkd3d-proton/`, and two changed `radv_builtin_shaders` files.
- **Proton's `pfx/`:** its 2,178 entries list the same before and after
  (path, size, mtime, ctime, mode). Only metadata was listed; no file
  there was opened.
- **Everything else that changed was the Steam client's own writing.**
  The Steam client tracked the `minwine run` process as the game, through
  its own client connection, as for slice 9's `--steam` runs.
  - What it changed: `config/config.vdf`, `userdata/<id>/config/localconfig.vdf`
    and `librarycache`, `steamapps/appmanifest_1593500.acf`,
    `userdata/<id>/<id>/remotecache.vdf`, `gamerecordings/gamerecording.pb`,
    `config/DialogConfigOverlay_1920x1080.vdf`, `config/htmlcache`, and its
    logs.
  - Its logs say:
    - `gameprocess_log.txt`: "AppID 1593500 adding PID ... as a tracked
      process", then "no longer tracking".
    - `cloud_log.txt`: AutoCloud on exit, looking in Proton's `pfx/` for
      saves, then "Skipping un-modified file". Nothing was uploaded.
    - `stats_log.txt`: "no upload needed".
    - `shader_log.txt`: the shader manager crawled the game's shader
      folder after exit.
  - minwine's processes wrote none of these files. D813 records the
    Steam Cloud consequence.

### What the user does

1. `cargo xtask compat-tool install`; `status` says whether it is the
   current build.
2. Restart Steam.
3. The game's Properties, then Compatibility: force a Steam Play tool,
   and choose "minwine".
4. Play.

`<compatdata>/minwine/steam-compat.log` records each launch and its exit
status, and DXVK logs to `<compatdata>/minwine/logs/`. To go back,
choose a Proton build in the same list.

Since D866, each launch also writes minwine's whole standard output and
error to `<compatdata>/minwine/logs/minwine-<UTC date-time>.log` (the 10
newest are kept), named in `steam-compat.log`, and vkd3d-proton logs to
`logs/vkd3d-proton.log`.

## Shared profile (D816)

Run s1 took place on 2026-12-11 through the same stand-in as the runs
above, with a tool folder staged under `target/compat-work/steam` from
the D816 build.

1. **Before the run:**
   - `pfx/` and the Steam root were listed (`snap.sh s1-before`);
   - SHA-256 of `game.sav` and `steam_autocloud.vdf`;
   - the D813 test prefix was moved aside to
     `compatdata/1593500/minwine-d813-test`. It holds minwine's own save
     from run c3, and nothing of Proton's.
2. **The launch** logged the following (paths shortened to the per-game
   folder `<cd>`):
   - `profile: Proton's steamuser profile backed up once to
     <cd>/minwine/backup/steamuser-2026-12-11; remove
     <cd>/minwine/backup/steamuser-backed-up to back it up again`
   - `profile: C:\Users\steamuser is Proton's
     <cd>/pfx/drive_c/users/steamuser`
3. **The main menu** offered CONTINUE, LOAD GAME and NEW GAME+
   (`compat-tool-frames/shared-profile-main-menu.png`). The game was
   ended there by its recorded PID, with nothing loaded or saved.
4. **After the run:**
   - all 2178 entries of `pfx/` were identical in type, size,
     modification time, change time and mode;
   - the two SHA-256 sums were unchanged;
   - the backup's 2023 `game.sav` kept its modification time.

The cache that run c3 left in `shadercache/1593500/mesa_shader_cache`
(176 MB) was deleted by the main session on 2026-12-11, with the user's
approval. It predates D814's single-file Mesa cache.

## Clair Obscur: Expedition 33's four interfaces (D915)

`steamapps/common/Expedition 33/Engine/Binaries/ThirdParty/Steamworks/Steamv157/Win64/steam_api64.dll`
(295336 bytes, sha256 first 16 `4df999c0c8cb1258`, Steamworks v157,
SteamClient020) was read on 2026-12-16, read-only; the game was not
launched for this. Its strings name `SteamMatchMaking009`,
`SteamMatchMakingServers002`, `STEAMREMOTESTORAGE_INTERFACE_VERSION016` and
`SteamNetworking006`.

- `clair-flat-slots.txt`: for each of its 147 `SteamAPI_ISteamMatchmaking*`,
  `SteamAPI_ISteamNetworking_*` and `SteamAPI_ISteamRemoteStorage_*` flat
  exports, the vtable slot its body calls (`objdump -d` from the export's
  address to the first `call`/`jmp *disp(%reg)`): all 147 resolved. The
  slots of these interfaces in `api/steam/interfaces.txt` come from here;
  God of War Ragnarok's table (`gowr-flat-slots.txt`) agrees on every one
  it resolves.
- What its code shows, with addresses (image base `0x13b400000`):
  - `SteamAPI_ISteamMatchmaking_GetLobbyByIndex` (`0x13b402220`) passes a
    hidden return pointer in `rdx` (`lea 0x30(%rsp),%rdx`): a `CSteamID`
    return is `sret-u64`, as D808's.
  - `SteamAPI_ISteamNetworking_CreateListenSocket` (`0x13b4026e0`) and
    `CreateConnectionSocket` (`0x13b4026b0`) copy their `SteamIPAddress_t`
    argument (16 bytes, then 4) to the stack and pass its address: a
    20-byte struct by value is passed by reference on Windows.
  - `SteamAPI_gameserveritem_t_Construct` (`0x13b403640`) writes the
    `CSteamID` member at `0x16c` (364), after the `int` at `0x168`: the
    class is not 8-aligned inside the struct.

## Hogwarts Legacy's Steam set (D1028)

`steamapps/common/Hogwarts Legacy/Engine/Binaries/ThirdParty/Steamworks/Steamv165/Win64/steam_api64.dll`
(319128 bytes, sha256 first 16 `e6d9bafb9a41e42f`, Steamworks v165,
SteamClient023, image base `0x13b400000`) was read on 2026-12-21,
read-only.

- `hogwarts-flat-slots.txt`: for each of its 921 `SteamAPI_ISteam*_*` flat
  exports, the vtable slot its body calls (`objdump -d` from the export's
  address to the first `jmp`/`call *disp(%reg)`, or a `mov disp(%rax),%r10`
  then `jmp *%r10`); all 921 resolved. `sret` marks a body that passes a
  hidden return pointer in `rdx`. The same reader gives
  `gowr-flat-slots.txt`'s SteamUtils lines exactly. SteamUtils011's slots
  in `api/steam/interfaces.txt` come from here.
- `0x13b407410`, reached from `SteamAPI_RunCallbacks`: the client's slot 12
  (`GetISteamGenericInterface`) with "SteamUtils011" (`0x13b42c3e0`), then
  the utils object's slot 8 (`GetAppID`) and slot 13 (`0x13b40747e`, no
  argument, no flat export): `RunFrame`.
- The game's `Phoenix/Binaries/Win64/HogwartsLegacy.exe` holds the strings
  `SteamClient015`, `SteamUser017` and `STEAMAPPS_INTERFACE_VERSION006`
  far from its other Steam version strings (file offsets near
  `0x163c25a0`).
- Proton 11.0's `files/lib/wine/x86_64-windows/lsteamclient.dll` keeps its
  symbols. The vtables `winISteamClient_SteamClient015_vtable`,
  `winISteamApps_STEAMAPPS_INTERFACE_VERSION006_vtable` and
  `winISteamUser_SteamUser017_vtable` were read through them, slot by slot,
  for the order only (read for behaviour, not copied).

## The bridge plan's evidence (D1038)

What slice S0 of `docs/steam-bridge-plan.md` gathered on 2026-12-22 for the
slices after it. Everything was read from files on this machine; nothing was
launched or downloaded, and Deadlock's files were only read. No disassembly
is filed: it is Valve's code.

Below, **observed** means that a file shows it, as named. **Inferred** marks
the rest, which a later slice checks before it relies on it.

### The tables

Each table is `<Interface> <Method> <slot> [sret]`, one line per flat export,
sorted. The hashes are the first 16 digits of the SHA-256; the ones the plan
lists (its §3) are all unchanged.

| table | file read | game (app id) | SHA-256 | client | rows |
|---|---|---|---|---|---:|
| `gow2018-flat-slots.txt` | `steam_api64.dll` | God of War (1593500) | `0f16cef53bba8ce2` | SteamClient020 | 906 |
| `tlou-flat-slots.txt` | `steam_api64.dll` | The Last of Us Part I | `1db3fd414039d3e5` | SteamClient020 | 921 |
| `clair-full-flat-slots.txt` | `steam_api64.dll` | Clair Obscur: Expedition 33 (1903340) | `4df999c0c8cb1258` | SteamClient020 | 915 |
| `nier-flat-slots.txt` | `steam_api64.dll` | NieR Replicant (1113560) | `b8246e1a629b945f` | SteamClient017 | 696 |
| `deadlock-reread-flat-slots.txt` | `steam_api64.dll` | Deadlock | `2a785780af426dfc` | SteamClient023 | 905 |
| `sts2-linux-flat-slots.txt` | `libsteam_api.so` | Slay the Spire 2, the Linux build | `0ed3199107e021fa` | SteamClient021 | 933 |

Every row of the six is resolved. The older tables stay: `hogwarts` (v165,
`e6d9bafb9a41e42f`, the same DLL as The Witcher 3's), `gowr`
(`1add7f151fa64487`), `clair` (three interfaces of the DLL above) and
`deadlock`.

**How they were read.** D1028's method, in a script: `objdump -d` from each
`SteamAPI_ISteam*_*` export to the first `jmp`/`call *disp(%reg)`, or a
`mov disp(%rax),%r10` then `jmp *%r10`; the slot is `disp / 8`. Run on the
v165 DLL it gives `hogwarts-flat-slots.txt` byte for byte.

**`sts2-linux` shows Itanium slots**, the ones `linux=` names. The plan did
not list this file. It is a shipped binary, as D787's sources allow, and the
only one here that shows a Linux overload order.

**`flat-slot-versions.txt`** says which interface version each table shows,
from the version strings of the same binary (NieR: of the game's executable).
The test `named_slots_agree_with_the_flat_tables` (`xtask/src/steamgen.rs`)
holds `api/steam/interfaces.txt` to the tables through it. No named slot
disagrees.

### Three cautions about the tables

- **`sret` marks a body that passes a stack address in `rdx`, not always a
  struct return.** Observed: in these the address is a copy of an argument:
  `ISteamUser` `TrackAppUsageEvent`, `ISteamNetworking`
  `CreateConnectionSocket`, `ISteamParties` `GetBeaconLocationData`, and
  `ISteamNetworkingUtils` `SetConnectionConfigValueInt32`,
  `SetConnectionConfigValueFloat` and the six `SetGlobalCallback_*`. The real
  returns are the `CSteamID` ones, `ISteamGameServer` `GetPublicIP` (20 bytes)
  and the input action data (D817).
- **`deadlock-flat-slots.txt` is not to be used:** against the re-read of the
  same file (the hash is unchanged), 59 of its 905 rows are unresolved and 46
  have a wrong slot. No line of `interfaces.txt` came from a wrong one.
- **`gowr-flat-slots.txt`** has five unresolved rows, all slot 0 in the other
  tables (`RequestInternetServerList`, `SendMessageToUser`, `SendP2PPacket`,
  `WriteScreenshot`, `CreateQueryUserUGCRequest`), and no `sret` marks.

### Slot counts, from Proton's symbols

Proton 11.0's `lsteamclient.dll` (`15326bfb9e342938`) keeps its symbols, and
each word of a `win<Interface>_<version>_vtable` points at a named function.
So the count is exact, not an upper bound: the table ends at the next
vtable's RTTI word. Read for names, order and counts only, not copied.

| version | flat table | lsteamclient | what the difference is |
|---|---:|---:|---|
| SteamInput007 | 48 | 48 | |
| SteamGameServer012 | 44 | 44 | |
| SteamGameServer014, 015 | 41 (1 to 41) | 44 | 0 `InitGameServer`; 42, 43 the deprecated heartbeat pair |
| SteamGameServerStats001 | 10 | 10 | |
| SteamMatchGameSearch001 | 14 | 14 | |
| SteamNetworkingSockets011 | 45 | not there | |
| SteamNetworkingSockets012, 013 | 47 | 48 | 47, the destructor |
| SteamNetworkingMessages002 | 6 | 6 | |
| SteamNetworkingUtils004 | 25 | 26 | 25, the destructor |
| SteamNetworkingFakeUDPPort001 | 4 | 4 | not in God of War's DLL |
| SteamParties002 | 12 | 12 | |
| Remote Play 001, 002, 003, 004 | 7, 8, 15, 20 | the same | |
| Timeline V001, V004 | 4, 18 | the same | |
| UGC 015, 016, 020, 021 | 84, 86, 94, 99 | the same | Deadlock's older 021 stops at 96: 96 to 98 came without a new version |
| HTML surface 005 | 37 (1 to 37) | 38 | 0, the destructor |
| HTTP 003 | 25 | 25 | |
| Inventory V003 | 38 | 38 | |
| Video V007 | 4 | 4 | |

SteamNetworkingSockets011 is the one uncertain count: a destructor at slot 45
is inferred from 012.

Versions `interfaces.txt` already has:

- **SteamFriends017 has 80 slots, and the file describes 76.** 76 to 79 are
  `RequestEquippedProfileItems`, `BHasEquippedProfileItem`,
  `GetProfileItemPropertyString` and `GetProfileItemPropertyUint` (Ragnarok,
  The Last of Us, `sts2-linux`, lsteamclient); God of War's and Clair's DLLs
  stop at 76.
- STEAMHTMLSURFACE_004 has 37 (36 is `FileLoadDialogResponse`), the file 36.
- SteamClient020, 021 and 023 have one more than the file: 41, 39 and 37,
  `DestroyAllInterfaces`.
- SteamClient014 has 29 (the file 34), SteamUtils007 26 (30), SteamUser019 29
  (32), SteamUtils009 34. The larger numbers are harmless margins.

### Names for the anonymous slots

Observed in lsteamclient's symbols, for the order only:

- **SteamClient014**, 19 to 28: RunFrame, GetIPCCallCount,
  SetWarningMessageHook, BShutdownIfAllPipesClosed, GetISteamHTTP,
  GetISteamUnifiedMessages, GetISteamController, GetISteamUGC,
  GetISteamAppList, GetISteamMusic.
- **SteamClient017, 020, 021, 023:** RunFrame is 19, 20, 20, 19;
  GetISteamUnifiedMessages is 24 in 017 and 25 in 020; the
  Set/Remove_SteamAPI_CPostAPIResultInProcess pair is 31–32, 32–33, 30–31,
  28–29.
- **SteamUser017**, 3 to 23: InitiateGameConnection, TerminateGameConnection,
  TrackAppUsageEvent, GetUserDataFolder, StartVoiceRecording,
  StopVoiceRecording, GetAvailableVoice, GetVoice, DecompressVoice,
  GetVoiceOptimalSampleRate, GetAuthSessionTicket, BeginAuthSession,
  EndAuthSession, CancelAuthTicket, UserHasLicenseForApp, BIsBehindNAT,
  AdvertiseGame, RequestEncryptedAppTicket, GetEncryptedAppTicket,
  GetGameBadgeLevel, GetPlayerSteamLevel.
- **SteamUtils007:** 0 to 25 are SteamUtils010's 0 to 25.
- **SteamController006:** 26 ShowDigitalActionOrigins, 27
  ShowAnalogActionOrigins.
- **SteamNetworkingUtils004:** 7 CheckPingDataUpToDate, 14
  GetIPv4FakeIPType, 16 SetConfigValue.

### SteamInput007 against SteamInput006

Observed: the same 48 names at the same slots, in the flat tables and in
lsteamclient. 46 of the flat wrappers are identical; the two
`Get*ActionOrigins` differ only in the register the compiler picked.
lsteamclient's 48 functions for the two versions are the same instructions, so
the arguments have the same number and width. It passes
`SetDualSenseTriggerEffect`'s pointer through unconverted.

### Networking structs

| what | value | from |
|---|---|---|
| `SteamNetworkingMessage_t::m_pfnRelease` | 0xB8, Windows and Linux | `SteamAPI_SteamNetworkingMessage_t_Release` in both libraries |
| `SteamNetworkingIPAddr` | 18 bytes, the `u16` port at 16 | the flat `SteamNetworkingIPAddr_*` helpers |
| `SteamNetworkingIdentity` | 136 bytes: type 0, size 4, a 128-byte union at 8 | the flat `SteamNetworkingIdentity_*` helpers |
| the message's other members | 0 data (8 bytes), 8, 0xC (4 each), 0x10 the identity, 0x98, 0xA0, 0xA8 (8 each), 0xC0, 0xC4 (4 each), 0xC8 (8), 0xD0 (2) | the copy in lsteamclient's `AllocateMessage`: the same offsets on both sides |

Inferred: which member each of the other offsets is (by the reference's
order: size, connection, identity, connection user data, time received,
message number, channel, flags, user data, lane), 0xB0 as the free function,
and the whole size, 216 bytes on Windows and 212 with Linux's 4-byte packing.

### Overloads

MSVC places an overload set in reverse, so its Linux slots differ. Observed in
`sts2-linux`, against `gowr` and `gow2018`:

| interface | methods | Windows | Linux |
|---|---|---|---|
| UserStats012 | the pairs `linux=` names, which D790 had inferred | as the file | as the file |
| GameServerStats001 | GetUserStat, SetUserStat | 1/2, 4/5 | 2/1, 5/4 |
| Inventory V003 | SetProperty (float, int64, bool, string) | 32, 33, 34, 35 | 35, 34, 33, 32 |
| UGC 015 and later | CreateQueryAllUGCRequest (cursor, page) | 1, 2 | 2, 1 |
| UGC 015 and later | GetQueryUGCKeyValueTag (by key, by index) | 16, 17 | 17, 16 |

UserStats011 and 013 and Inventory V002 follow by analogy (inferred: no Linux
library of their SDKs is here). UGC010 has no overload. The HTML surface has
no overload either, but every Linux slot after the destructor is one higher
than the Windows one: `Init` is 1 on Windows and 2 on Linux.

### Floats by value (slice S4, D1042)

Observed 2026-12-22 in Proton 11.0's `lsteamclient.so`: the functions that load
a scalar XMM register before the client's virtual call, or store `xmm0` after
it, in the versions `interfaces.txt` has or will have.

| interface | Linux slot: method |
|---|---|
| UserStats011, 012 | 4 SetStat (float), 5 UpdateAvgRateStat (float, double) |
| UserStats013 | 3, 4: the same |
| SteamController006 | 26 ShowDigitalActionOrigins, 27 ShowAnalogActionOrigins (three floats) |
| Music001 | 7 SetVolume, 8 GetVolume (returns one) |
| MusicRemote001 | 15 UpdateVolume |
| HTML surface 004 | 32 SetPageScaleFactor, 34 SetDPIScalingFactor |
| Inventory V002 | 35 SetProperty (float) |

Versions not described yet, by method: GameServerStats SetUserStat (float) and
UpdateUserAvgRateStat, Inventory V003 SetProperty, HTML surface 005's two, Remote
Play 003 and 004 SetMousePosition, NetworkingUtils GetLocalPingLocation (returns
one) and CheckPingDataUpToDate, and the Timeline's events, tooltips and state
descriptions. None returns a double.

Spacewar's stats, in the schema the client caches
(`appcache/stats/UserGameStatsSchema_480.bin`): `FeetTraveled` and
`MaxFeetTraveled` are FLOAT and increment-only, `AverageSpeed` is AVGRATE over
3600 seconds, and the integer ones are increment-only.

### The action event struct (slice S6, D1044)

Read on 2026-12-22, for `SteamInputActionEvent_t`.

- **Proton 11.0's `lsteamclient.so`:** the `EnableActionEventCallbacks`
  functions of SteamInput005, 006 and 007 (slot 8) store the game's pointer in
  one variable and pass the client one function of their own, or NULL for NULL.
  That function queues 0x21 (33) bytes of the event as they are, for 64-bit and
  32-bit programs. It queues nothing when the variable is NULL.
- **Members** (Valve's reference): controller (u64), type (enum), then a union
  of `{action (u64), analog data}` and `{action (u64), digital data}`. The
  analog data is an enum, two floats and a bool, the digital data two bools.
- **Packing (inferred):** 8 + 4 + 8 + 13 is 33, so nothing is padded. Packed by
  8 or by 4 the struct would be 40 or 36 bytes.
- **`InputAnalogActionData_t` is 13 bytes** in both files read: v165's
  `steam_api64.dll` copies it in moves of 8, 4 and 1 bytes, and `lsteamclient`
  writes 13.

### Leaderboard entries, UserStats results and action data (slice S7, D1045)

Read on 2026-12-22.

**`GetDownloadedLeaderboardEntry`.** Each flat wrapper jumps to the slot
`interfaces.txt` has, with its arguments as they came. `lsteamclient` 011, 012 and
013 call Linux slots 30, 30 and 29. They convert the entry before and after the
call and pass the details pointer and its count on. The converter moves the last
u64 between 0x18 (Windows) and 0x14 (Linux).

**Action data.** Bytes that `lsteamclient` writes for each method, and that the flat
wrapper of a `steam_api64.dll` copies:

| interface | digital | analog | motion | wrapper read in |
|---|---:|---:|---:|---|
| SteamInput005 | 2 | 13 | 40 | God of War (2018) |
| SteamInput006 | 2 | 13 | 40 | God of War Ragnarök |
| SteamInput007 | 2 | 13 | 40 | The Witcher 3 (v165) |
| SteamController006 | 2 | 13 | 40 | NieR Replicant |
| SteamController008 | 2 | 13 | 40 | the first three |

The motion data was read in `lsteamclient` for SteamController006 and in every
wrapper.

**UserStats results.** Sizes the Linux client sent to Spacewar (app 480), from
`m_cubParam` with no layout for the id in the table:

| id | bytes | id | bytes |
|---:|---:|---:|---:|
| 1102 | 12 | 1107 | 8 |
| 1104 | 12 | 1109 | 144 |
| 1105 | 20 | 1110 | 12 |
| | | 1112 | 12 |

- `lsteamclient`'s callback table has 1106 (32 bytes on Windows, 28 on Linux),
  1111 (16, 12) and a 1112 of (24, 20), whose members are a u64, 32 bits and
  another u64.
- **The client does not check the size it is given** in
  `Steam_GetAPICallResult`: asked with 1 or with 99 bytes for one of these
  results it answers true, and it writes as many bytes as it was asked for. A
  second question about the same call is false.

### The user's answers: arguments and chat callbacks (slice S8, D1046)

Read on 2026-12-22.

**Arguments.** For the 131 methods the answers cover, the widths `lsteamclient`
loads from its parameter block agree with the description but for one:
`ActivateGameOverlayToWebPage` passes one pointer in SteamFriends015, and a
pointer and 32 bits in 017 and 018. `GetVoice` passes nine arguments: a byte, a
pointer, 32 bits, a pointer and a byte in registers, then a pointer, 32 bits, a
pointer and 32 bits on the stack. `lsteamclient` runs the page's address through
its DOS-to-Unix path function, which changes only an address that begins with
`file://`.

**Chat callbacks.** The Linux client's own code (`steamclient.so`) puts each id
next to a size:

| id | size | id | size |
|---:|---:|---:|---:|
| 335 | 0x10 | 341 | 0x1 |
| 338 | 0x14 | 342 | 0xc |
| 339 | 0x10 | 343 | 0xc |
| 340 | 0x12 | | |

338, 339, 340 and 343 are passed in one argument order, 335, 341 and 342 in
another. The library also holds the type names `GameConnectedClanChatMsg_t`,
`GameConnectedChatJoin_t`, `GameConnectedChatLeave_t` and
`GameConnectedFriendChatMsg_t`, in that order.

**The call handle 0.** `IsAPICallCompleted(0, &failed)` answers true with
`failed` true, in SteamUtils010 and 011 (`steam-check --bridge`, app 480).

### The small interfaces (slice S9, D1047)

Read on 2026-12-22 in the Linux `steamclient.so` (`e02b6ee230fa34ac`) and the
Windows `steamclient64.dll` (`2c61298adc6d354c`), by their adapter classes.

**Adapters.** Both libraries have one `CAdapterSteam<Interface><version>` for each
of the nine versions, with 9 (Screenshots003), 5 (AppList001), 9 (Music001), 32
(MusicRemote001), 6 (ParentalSettings001), 4 (Video002 and 007), 4 (Timeline001)
and 18 (Timeline004) methods.

- **AppList001** is five constants in both: 0, 0, -1, -1 and 0. The fourth first
  writes one NUL to the buffer, whatever its size.
- **MusicRemote001** is one function in all 32 slots in both: false.
- **Video002 and 007** hold the same functions.
- **Timeline001** calls the inner object of Timeline004: 0, 1 and 3 its methods 0,
  1 and 2; `AddTimelineEvent` method 4 when the duration is above 0, else 3, with
  the icon moved from the first place to the third.
- **Screenshots003**: the hook's state is kept in the process. The two `Add`
  methods write both names into a request to the Steam process and wait for the
  handle it answers; a NULL name is written as an empty one.

**Callbacks.** The Linux client's code puts each id next to a size:

| id | size | id | size | id | size |
|---:|---:|---:|---:|---:|---:|
| 2301 | 0x8 | 4604 | 0x1 | 5001 | 0x1 |
| 2302 | 0x1 | 4605 | 0x4 | 6001 | 0x58 |
| 4001 | 0x1 | 4611 | 0x108 | 6002 | 0xc |
| 4002 | 0x4 | 4624 | 0x8 | | |

It has none for 3901, 3902 and 4101 to 4114. For 6001 it copies 0x40 bytes of the
phase id.

**Reference pages.** ISteamAppList, ISteamMusicRemote and ISteamParentalSettings
have none: their addresses lead to the documentation's start page. The flat
exports of the last two in God of War Ragnarök's `steam_api64.dll` only jump to
the slot.

**The probe before and after** (app 480, the same program):

| line | before S9 | after |
|---|---|---|
| `applist.answers` | no-name-answer | consistent |
| `music.read` | state-and-volume (not bridged: all 0) | state-and-volume |
| `parental.read` | consistent (not bridged: all 0) | consistent |
| `video.read` | timeout | same-in-both-versions |
| `screenshots.hooked` | no (not bridged) | no |
| `timeline.recordings` | null | nothing-recorded |

### ISteamHTTP (slice S10, D1048)

Read on 2026-12-22 in the same two libraries.

**Adapters.** `CAdapterSteamHTTP001`, `002` and `003` have 15, 25 and 25 methods in
both. Each calls the client's inner interface, `IClientHTTP`.

- **Slot 0 of 002** (and 001) calls the inner `CreateHTTPRequest`, then the inner
  method that slot 22 of 003 calls, with false. Slot 0 of 003 makes only the
  first call.
- **Slot 22 of 002** is a constant true in the Linux library. In the Windows one it
  is the same function as 003's.
- The other slots of 002 and 003 call the same inner methods.

**No pointer is kept.** The inner object is a proxy (`IClientHTTPMap`). A method
writes a 32-bit number the object holds, the request's handle and its arguments
into a message, sends it, waits, and copies the answer out.

- `SetHTTPRequestRawPostBody` writes the content type, the length and then that many
  bytes of the body. Windows' does the same.
- Bytes copied to the caller: 8 for `SendHTTPRequest`'s call, 4 for the header
  size, the body size and the progress, 1 for the timed-out flag, and the given
  size for a header, a body and a chunk. NULL is skipped. Where the answer holds
  fewer bytes than that, the whole buffer is filled with zeros.

**Widths.** `lsteamclient` 002 and 003 load the same for every slot: 32 bits for a
handle, a timeout, an offset, a size and the method, 64 for the context value and
each pointer, a byte for the arguments of `CreateCookieContainer` and
`SetHTTPRequestRequiresVerifiedCertificate`. It returns 32 bits from
`CreateHTTPRequest` and `CreateCookieContainer` and a byte from the rest.

**Callbacks.** Each client's code puts the id next to a size:

| id | Linux | Windows |
|---:|---:|---:|
| 2101 | 0x18 | 0x20 |
| 2102 | 0xc | 0x10 |
| 2103 | 0x14 | 0x18 |

2101 is given to the function that answers a call, 2102 and 2103 to the ones that
post a callback.

**The probe:** `http.completed` is `windows-layout`, at the first run. Before
S10 003 was NULL, so no request could be made; the probe was not run for that.

**For the game server (S15).** Six of the DLLs read have
`SteamAPI_SteamGameServerHTTP_v003`. It is the same version; the object is the
client's for the server's user and pipe (inferred), so 2101 is read on that pipe
and 2102 and 2103 arrive there.

### ISteamUGC (slice S11, D1049)

Read on 2026-12-22 in the same two libraries (`steamclient.so` `e02b6ee230fa34ac`,
`steamclient64.dll` `2c61298adc6d354c`, the first 16 digits of their SHA-256).

**Adapters.** `CAdapterSteamUGC010`, `015`, `016`, `020` and `021` have 74, 84, 86, 94
and 99 methods in both, as `lsteamclient` and the flat tables have. In the Windows
library a name is one function in every version, but for these:

- `GetQueryUGCResult`: one function up to 016, another in 020 and 021;
- `SetItemTags`: the same split. The older one passes false as the third argument;
- `GetNumSubscribedItems` and `GetSubscribedItems`: 021 has its own, with the `bool`.

**Overloads.** From 015 on, slots 1 and 2 are the query by cursor and by page on
Windows, and by page and by cursor on Linux; 16 and 17 are the key-value tag by key
and by index on Windows, and the reverse on Linux.

**SteamUGCDetails_t.** Bytes copied to the caller:

| versions | Linux | Windows | when |
|---|---:|---:|---|
| up to 016 | 0x2624 | 0x2630 | always; zeros after a false |
| 020, 021 | 0x262C | 0x2638 | the inner method writes it |

**GetDownloadedLeaderboardEntry on Windows.** The three adapters are one jump to the
inner proxy (`IClientUserStatsMap`), which reads the answer in order: one byte (the
`bool`), 0x20 bytes into the caller's entry, `4 * max` bytes into its details. It
does not look at the `bool` before it copies.

**The size of a call result.** The Windows function that holds the text "Larger
callback requested by GetAPICallResult() than data exists for (this Steam client may
be older than your API version)" appends zero bytes to a result shorter than the
size asked, to at most 0x400 in all, then copies the smaller of the size asked and
the result's length. The Linux one does the same.

**Callbacks.** 3405, 3406 and 3418 are posted, the others answer calls, and 3419 is
in neither library. The sizes that the members on the reference page do not
explain:

| id | on the page (Windows) | in the libraries (Windows) |
|---:|---:|---:|
| 3401 | 24 | 280 |
| 3402 | 9784 | 9792 |
| 3404 | 8 | 16 |
| 3405 | 16 | 32 |

**The probe.** Before S11 010 had a slot count alone and the others were NULL.

- Items whose details are gone come with their ID and result 9, among whole ones.
- Behind a string's end the client leaves what its memory held, and it is not the same
  from one read to the next.
- `ReleaseQueryUGCRequest` answers true for a handle that was released before, as the
  reference says.
- A query by cursor fills the last 256 bytes of 3401 and one by page does not. The two
  do not begin with the same item.
- `RequestUGCDetails`, which the reference calls deprecated, answered 9 for an item
  that the query had described.
- `stats.leaderboard` failed as soon as D1045's rule about false was gone: the client
  does write an entry for an index past the last. The line now asks only that nothing
  is written behind the struct.

### ISteamInventory (slice S12, D1050)

Read on 2026-12-22 in the same two libraries.

**One check alone:** `cargo xtask steam-check --bridge --only 'inventory.*'` makes only
the probe's checks of those names.

**Adapters.** `CAdapterSteamInventory002` and `003` have 37 and 38 methods in both, as
`lsteamclient` and the flat tables have. In the Windows library each name is one
function in both versions, but for `GetItemsWithPrices` and `GetItemPrice`: 003's take
a second price pointer, and 002's pass NULL for it.

**Overloads.** Slots 32 to 35 are `SetProperty` with a float, an int64, a bool and a
string on Windows, and with a string, a bool, an int64 and a float on Linux, in both
versions. The flat names of NieR's DLL for V002 are `SetProperty2`, `1`, `0` and
`SetProperty`.

**Results.**

- A handle is an index into the client's list. A handle that is not in it has the
  status 8 (invalid parameter).
- `GetResultItems` copies 16 bytes for each item. It writes the count whenever it finds
  the handle, and answers false for an array that is too short. With no items it
  answers true only for the statuses 1 and 27 (expired).
- `GetItemDefinitionIDs` and `GetEligiblePromoItemDefinitionIDs` read the count they are
  given before anything else, with a NULL array too.
- `InspectItem` reads its token and either builds a result from it or asks Steam about
  the item. It changes nothing in the inventory.

**Widths.** `lsteamclient` loads 32 bits for a handle, a definition and a count, 64 for
an id, an update handle, an int64 value and a pointer, a byte for a bool.
`TradeItems` takes the result, the other player's id, then twice an array of ids,
one of quantities and a count.

**Callbacks.** 4700, 4701 and 4702 are posted, the others answer calls, and no other
number of the 4700s is in either library. 4704 is 20 bytes on Linux and 24 on Windows;
the rest have one size: 8, 4, 1, 20 and 8.

**The probe** (app 480). Before S12 V002 was a slot count alone and V003 was NULL. The
same reads by a Linux program on the client itself, without minwine, gave the same:

| read | answer |
|---|---|
| `GetAllItems` | status 1, no items; 4700 with 8 bytes |
| `LoadItemDefinitions` | true; no 4702 and no definition in 20 seconds |
| `RequestPrices` | 4705 with 8 bytes, result 15 (access denied); no prices |

The Linux program also got 4701, with 4 bytes. `GetResultItems` with an item in it was
not seen, so the 16 bytes are from the libraries' code and the reference.

**No game asks here.** No minwine log under `target/` shows a game that calls the
interface; Proton's traces show Hogwarts Legacy asking for V003 by name.

### The calls that were refused (slice S12b, D1051)

Read on 2026-12-22 in the Linux `steamclient.so` (`e02b6ee230fa34ac`) and in
Proton 11.0's `lsteamclient.so`, for behaviour only. None of these calls was made.

**Widths.** What `lsteamclient` loads for each of the 157 methods agrees with the
description. An update handle and an item id have 64 bits; an app id, an index and an
enum 32; a `bool` one byte. `SetItemTags` has a third argument, one byte, in 020 and
021. It converts four strings as file names: those of `SetItemContent`,
`SetItemPreview`, `AddItemPreviewFile` and `UpdateItemPreviewFile`. It frees each
after the call.

**When Steam reads the four names.** In the game's process (`IClientUGCMap`, methods 54,
55, 60 and 62) the client copies the name into its message to Steam. A NULL is sent as
an empty name. In Steam's own code (`CClientUGC`, the same methods) the name is stored
with the update and the answer is whether the update exists. No file is opened there.
That the files are opened by the job behind `SubmitItemUpdate` is inferred.

**347.** `CAPIJobSetPersonaName` answers `SetPersonaName` with id 0x15b and 8 bytes: a
`bool` at 0, a `bool` at 1 and an `EResult` at 4. The result is 16 after a timeout.
With a result of 1 (OK) both `bool`s are set. For some failures only the second is.

### ISteamNetworkingUtils (slice S13, D1052)

Read on 2026-12-22 in the code of the Linux `steamclient.so` (`e02b6ee230fa34ac`), and
in Proton 11.0's `lsteamclient.so` for behaviour only.

**Slots.** The client's `SteamNetworkingUtils004` has 25 methods, at the slots of the flat
tables here. Several flat names share a slot: 7 is `CheckPingDataUpToDate` and
`InitRelayNetworkAccess`, 14 `GetIPv4FakeIPType` and `IsFakeIPv4`, and 16
`SetConfigValue` with its thirteen shortcuts and `SetConfigValueStruct`.

**SetConfigValue.**

- The data type must be the value's own. A function is type 5, and the 8 bytes at the
  data's address are stored.
- The global values lie in the library's own static memory, so they are the process's.
- Scope 3 and 4 use the low 32 bits of the object as the handle.
- Scope 2 adds an offset of 0x118 and more to the object. The interface that
  `GetISteamGenericInterface` gives is an adapter of two words, a vtable and a pointer to
  that inner object. The adapter of `SteamNetworkingUtils004` passes the address on as it
  is.

**GetConfigValue** writes the data type, then the value. A function takes 8 bytes. The
answer is 1 for a value set at the scope and 2 for an inherited one.

**GetRelayNetworkStatus** takes a lock and copies 272 bytes of static memory. It starts
nothing. Its answer is the `int32` at 12.

**The networking callbacks.** The code that raises one finds the function that applies,
then adds an entry of 720 bytes to a list of the sockets interface: the callback id at 0,
the function at 8, the struct at 16. No function means no entry. `RunCallbacks` takes the
list and calls each function on the thread that called it. It knows six ids:

| config value | id | bytes |
|---:|---:|---:|
| 201 | 1221 | 704 |
| 202 | 1222 | 260 |
| 203 | 1281 | 272 |
| 204 | 1251 | 136 |
| 205 | 1252 | 696 |
| 207 | 1223 | 160 |

Value 206 is a function whose result the client uses at once. By Valve's member list 1221
is 712 bytes on Windows (inferred: no Windows client was read for it). The others are the
same on both sides, 1252 too.

**`lsteamclient`** keeps one guest function for each kind, the last one set, and gives
`GetConfigValue`'s result as it is.

**The live client** (app 480): the status is 272 zero bytes with the answer 0, before and
after two seconds of callbacks, while the other `netutils.*` checks had run.

### ISteamNetworkingSockets and messages (slice S14, D1053)

Read on 2026-12-22 in the code of the Linux `steamclient.so` (`e02b6ee230fa34ac`) and of
Windows' `steamclient64.dll` (`2c61298adc6d354c`), and in Proton 11.0's `lsteamclient.so`
for behaviour only.

**Slots.** 46 in `SteamNetworkingSockets011`, 47 in 012 and 013, 6 in
`SteamNetworkingMessages002`, 4 in the fake UDP port. No vtable has a destructor. Both
clients have the same methods at the same slots, without overloads. `lsteamclient`'s 48th
slot for 012 and 013 is its own. In 011 slot 45 is `CreateFakeUDPPort`; God of War 2018's
DLL has no flat export for it.

**The message.** Both clients use the same offsets: `m_pData` 0, `m_cbSize` 8, `m_conn` 12,
`m_identityPeer` 16, `m_nConnUserData` 0x98, `m_usecTimeReceived` 0xA0, `m_nMessageNumber`
0xA8, `m_pfnFreeData` 0xB0, `m_pfnRelease` 0xB8, `m_nChannel` 0xC0, `m_nFlags` 0xC4,
`m_nUserData` 0xC8, `m_idxLane` 0xD0. The object is 0x108 bytes on Linux; the members of
its lists begin at 0xD8. So the 216 bytes of Windows' struct lie in the object and hold
nothing else.

- One release function is used for all messages, and two free the data: the one of
  `AllocateMessage` and one on the path of `ISteamNetworkingMessages`. The first frees
  `m_pData` and leaves the pointer.
- `AllocateMessage` gives a negative size to its allocator, answers NULL without memory, and
  leaves `m_nUserData` as it is.
- `SendMessages` takes stack space for the whole count. It answers -8 for NULL and for a
  message without a connection, and for one longer than the limit by `m_cbSize` alone,
  before it looks at the data. With the last argument false it sets the entries of sent
  messages to NULL and leaves the others; otherwise it releases those itself.

**Structs.** The same offsets and sizes on both sides: the real-time status (120 bytes, 64
for a lane; confirmed live with guard bytes), a relay ticket (2984 bytes), a hosted server's
address (132), a game coordinator login. A count of lanes below 0 or above the connection's
answers 8.

**Without authentication.** A listen socket by address asks for a certificate unless
config value 23, `IP_AllowWithoutAuth`, is 2. A connection is asked the same.

**Custom signaling.** `ConnectP2PCustomSignaling` stores the signaling object in the
connection it makes. Connections are worked on by the client's own thread. That this thread
calls the object is inferred.

**Asking for the messages interface.** The client makes the object when it is first asked for.
That makes a P2P listen socket on virtual port 0x7FFFFFFF at once. In a full run of the
probe, which asked for every described version, the relay network's status was no longer 0 at
the end. Asked for all of them but `SteamNetworkingMessages002`, the client left it at 0.
*Corrected by slice S17:* the path from the interface to the P2P listen socket is real in the
code, but that run may have had another cause instead: the lobby methods the same probe called
("What starts the relay access" below). The probe still does not ask for the interface.

**The live client** (app 480): `GetAuthenticationStatus` answers 1 (never tried) and
`GetRelayNetworkStatus` 0, before and after every `sockets.*` check. `ss` showed UDP sockets
of the process on 127.0.0.1 only. The 1221 callback of a closed pair has 704 bytes.

### The game-server interfaces (slice S15, D1054)

Read on 2026-12-22 in the code of the Linux `steamclient.so` (`e02b6ee230fa34ac`), of Windows'
`steamclient64.dll` (`2c61298adc6d354c`) and of installed `steam_api64.dll` files, and in Proton
11.0's `lsteamclient.so` for behaviour only.

**How a server starts.** `SteamInternal_GameServer_Init_V2` of the v165 DLL
(`e6d9bafb9a41e42f`), in order:

1. `CreateInterface("SteamClient023")`.
2. ISteamClient 7, `SetLocalIPBinding(&ip, 0)`.
3. ISteamClient 3, `CreateLocalUser(&pipe, 3)`: the server's pipe and user in one call.
4. `Steam_IsKnownInterface` for each version of its list.
5. ISteamClient 12 for `SteamGameServer015` on that user and pipe, and for `SteamUtils011` with
   user 0; an app ID of 0 there ends the start.
6. ISteamGameServer 0, `InitGameServer(ip, game port, query port, flags, app, version)`. The
   flags are 2 for mode 3 (secure), 0x20 for mode 1 (no authentication), else 0.

`SteamGameServer_RunCallbacks` calls `Steam_BGetCallback` with the server's pipe and no
`RunFrame`. `SteamGameServer_Shutdown` calls `BLoggedOn`, `LogOff`, `ReleaseUser`,
`BReleaseSteamPipe` and `BShutdownIfAllPipesClosed`. The older `SteamInternal_GameServer_Init`
in NieR's DLL does the same with SteamClient017, `GetISteamGameServer` and SteamUtils009.

**Slots.** 44 in each ISteamGameServer version and 10 in the stats, in the same order in both
clients but for the four stats overloads. Slot 0 and the two deprecated heartbeat methods have
other names in the flat exports, or none.

**The network.** `InitGameServer` binds a UDP socket for query ports 1 to 0xFFFE and none for 0
and 0xFFFF. It stores the game port. The heartbeat to the server list and the relay ping location
it asks for run only with the advertise flag set and the server logged on.

**Objects.** `GetISteamGenericInterface` keeps an adapter for each user, pipe and version.
`BReleaseSteamPipe` deletes those of its pipe whatever their user. `ReleaseUser` deletes those of
its user and pipe when the user is not valid any more. A program that made 20 pipes, one after the
other, with six interfaces each, was given new addresses nearly every time.

**RunFrame.** `ISteamClient::RunFrame` and `ISteamUtils::RunFrame` lead to one function,
`CSteamClient::RunFrame`, which goes through every user of the process and calls the server
browser's response objects there. `RunCallbacks` in the DLLs of NieR, God of War 2018 and v165
calls it through ISteamUtils of the client's pipe only.

**Callback sizes** the Linux client posts: 115 1, 201 16, 202 140, 203 12, 206 140, 207 16, 208 18,
209 32, 210 4, 211 24, 1800 12, 1801 12.

**The live client** (app 480; anonymous, insecure, query port 0xFFFF, never advertised). Both
pipes' users had the number 1. The process's sockets, by `ss` every 20 ms and once by `strace`:

| when | what |
|---|---|
| before a server | one TCP connection to the Steam client, on 127.0.0.1 |
| after `InitGameServer` | also one TCP connection out; no listener and no UDP socket |
| after `LogOnAnonymous` | TCP connections out to connection managers (ports 270xx and 443), a TCP listener on 127.0.0.1, one UDP socket that was never bound and sent 4-byte datagrams to port 270xx |

The UDP socket existed for about 0.6 seconds. `GetPublicIP` answered an address. The relay
network's status was 0 after the logoff.

| `gs.pipes` (100 pipes, five objects each) | answer |
|---|---|
| `BReleaseSteamPipe` forwarded as any method | `null` |
| with `release-pipe` | `objects-every-time` |

### ISteamHTMLSurface (slice S16, D1057)

Read 2026-12-22 in the Windows and Linux clients on this machine, the flat
exports of NieR's and Slay the Spire 2's libraries, and Proton 11.0's
`lsteamclient.so` (order and widths only). Addresses are the Linux client's.

| what | Windows | Linux |
|---|---|---|
| entries of the 004 adapter | 37 | 38 |
| entries of the 005 adapter | 38 | 39 |
| destructor | slot 0, deleting; frees 16 bytes when bit 0 of its argument is set | slot 0 returns at once, slot 1 deletes |
| any other method | n | n + 1 |

- **Paint buffers.** `CSteamHTMLSurface::RunFrame` (0x145a180) first unlocks and
  frees every entry of `m_vecPendingPaintData`, then posts new `HTML_NeedsPaint_t`
  with pointers into the browser's shared memory, four bytes a pixel.
- **Strings in callbacks** are copied (0x1456930) into the pipe's ring of temporary
  return buffers.
- **`FileLoadDialogResponse`** (0x1456800) copies each name in the call. NULL and an
  empty list send the same message, with no file.
- **The registered question.** Before it posts 4503, 4514, 4515, 4516 or 4521 the
  client calls the function of `Set_SteamAPI_CCheckCallbackRegisteredInProcess` and
  tests all of `eax`; no function counts as 0. With 0 it calls
  `AllowStartRequest(true)`, `JSDialogResponse(true)` (4514 and 4515),
  `FileLoadDialogResponse(NULL)` and `RemoveBrowser` of the new window. The Windows
  client does the same.
- **Key codes.** Neither client changes the number. The Linux `steamwebhelper`
  (0x7ed420) maps an X11 keysym to a virtual key and gives 0 for one it lacks.
- **What `Init` and `CreateBrowser` start.** `Init` reads `~/.steam/steam.pid` and
  connects by shared memory to the `steamwebhelper` that is already running; without
  Steam it is false. `CreateBrowser` makes a browser without a window. `ViewSource`
  opens a text editor and `OpenDeveloperTools` a window.

Live, `steam-check --bridge --only 'html.*'`, with `about:blank`:

| seen | |
|---|---|
| first paint | 1 by 1 pixel |
| after `SetSize(200, 120)` | a paint of 200 by 120, the whole surface, every byte readable |
| 4505 HTML_URLChanged_t | 48 bytes, the URL `about:blank` |
| 4506 HTML_FinishedRequest_t | 24 bytes, an empty URL |
| 4508, 4510, 4511, 4512 | 16, 8, 24 and 24 bytes |
| 4503 HTML_StartRequest_t | none for this page, with a handler registered |
| the game's function | asked in the frame, only about the five callbacks |

**The relay status, once.** Of two full probe runs on this day the first ended with
`netutils.relay-status: started`, where `not-started` is wanted. The second had 0 after
every check from `ugc.older-result` on (a temporary trace), and passed. Nine runs of `html.*` with
`netutils.relay-status`, without the `gs.*` lines, and one of every check but `gs.*` gave
`not-started`. The cause is not known; only full runs ask for every version and start a
game server. *Slice S17:* the client asks for relay access in every lobby method, and the
probe called two, see "What starts the relay access" below.

### Parties, Remote Play, game search and the friends query (slice S17, D1058)

Read 2026-12-22 in the Linux `steamclient.so` (`e02b6ee230fa34ac`), Windows'
`steamclient64.dll` (`2c61298adc6d354c`), the flat exports of the v165 library, and Proton
11.0's `lsteamclient` (order and widths only). Addresses are the Linux client's. The members of
the structs are from Valve's reference pages.

**Slots.** 12 in `SteamParties002`; 7, 8, 15 and 20 in Remote Play 001 to 004; 14 in
`SteamMatchGameSearch001`. The adapters of both clients agree, without a destructor.

**SteamPartyBeaconLocation_t.** 16 bytes on Windows with the ID at 8, 12 on Linux with it
at 4.

- By value Windows passes the address of a copy (v165's flat wrapper makes one), and Linux
  takes the 12 bytes on the stack.
- `GetAvailableBeaconLocations` writes its array with a stride of 12 on Linux, and does not
  test the pointer.
- `lsteamclient` converts one element of that array.

**ISteamGameSearch.** Every one of the 14 methods, in both clients, is `mov eax, 9; ret`. No
code in either posts a callback from 5201 to 5213.

**Callbacks**, Windows and Linux bytes where they are posted:

| id | Windows | Linux |
|---|---:|---:|
| 5301 JoinPartyCallback_t | 280 | 276 |
| 5302 CreateBeaconCallback_t | 16 | 12 |
| 5303 ReservationNotificationCallback_t | not found posted | not found posted |
| 5304 ChangeNumOpenSlotsCallback_t | 4 | 4 |
| 5305, 5306 | 1 | 1 |
| 5701, 5702 | 4 | 4 |
| 5703 SteamRemotePlayTogetherGuestInvite_t | 1024 | 1024 |
| 5704 SteamRemotePlaySessionAvatarLoaded_t | 16 | 16 |

**Remote Play.** `RemotePlayInput_t` has 64 bytes on both sides. In 002
`BStartRemotePlayTogether(false)` returns true and does nothing else; with true it opens the
client's window.

**The friends query.** `ServerFriends` is `i32 (address, port, object)`. The client calls the
object from `CJobQueryServerFriends`' code (0x177ae70, 0x177b920):

- slot 0 with the friend's ID, the name the client's own friends list has, and a byte set by
  `setne`; what it means is not documented;
- slot 1 when the server does not answer, slot 2 at the end. After either the client frees the
  query itself (0x177a8d0, the function of `CancelServerQuery`) and calls the object no more.

All of these come from the client's frame function, as for the players and the rules.

**What starts the relay access.** Read twice: in the library a game loads (the addresses here)
and in the other build that the running Steam client has mapped (`86391b57ead7113f`), where the
same callers, the lookup of the lobby state and slot 21 were found again.

The function at 0x1199bb0 gives the user's kept ping location. It posts callback 1200002,
`ClientNetworking_RequestSDRPingLocation`, to a pipe when the caller names one, the location is
missing or older than 3600 seconds, and none was asked for within about a second. It has nine
callers:

| caller | names a pipe |
|---|---|
| the lookup of the user's lobby state for an app (0x1917320), when that app is the calling pipe's | yes |
| the jobs of a lobby search (0x19a6e00), `JoinLobby` (0x19b50e0), `CreateLobby` (0x19b6060) | yes |
| server list of type 0 (internet) or 5 (spectator) (0x1776370) | yes |
| the start of an app (0x1954280), when its setting `matchmaking_pingonstart` is 1 | yes |
| 0x1901830, 0x1909990, 0x19ae800 | no: never posts |

- **Every lobby method makes that lookup**: slots 4 to 32 and 34 to 39 of the client's inner
  interface, which `SteamMatchMaking009`'s slots 4 to 37 call. Slots 0 to 3, the favourites, do not.
  `GetLobbyDataCount` (0x19a5ec0) makes it before it looks for the lobby, so for the ID 0 too.
- `ISteamFriends` makes it for a lobby's ID: `GetFriendCountFromSource`,
  `GetFriendFromSourceByIndex`, `IsUserInSource`, `GetClanChatMemberCount` and
  `GetChatMemberByIndex`.
- A second sender is a game server's heartbeat (0x176f8b0), to the server's own pipes. Its
  conditions were not read to the end. Full runs with the `gs.*` lines passed without the callback.
- The program's own networking object registers for 1200002 when it is made (0x23d1850). The handler
  (0x23d0b30) jumps to the start of relay access (0x23c5c70), `InitRelayNetworkAccess`.
- The LAN server list, which `servers.lan` asks for, is a broadcast. Its code reaches neither
  0x1199bb0 nor 0x23c5c70.
- None of the 256 files of cached app settings has the word `matchmaking`; app 480's are there.

Runs of 2026-12-22, with their kept logs and the times of the client's own log:

| start | run | lobby methods | 1200002 | relay status |
|---|---|---|---|---|
| 11:30:09 | the probe of that hour, five checks | search, `GetLobbyDataCount` | yes | not read |
| 11:32:09 | plain `steam-check`: favourites, a LAN list | none | no | not read |
| 11:33:52 | the five checks again | search, `GetLobbyDataCount` | yes | not read |
| 19:35:00 | full | search, `GetLobbyDataCount` | yes | `started` |
| 19:44:27 | full | the same | no | `not-started` |
| 20:36:30 | `parties.read`, `remoteplay.sessions`, relay status | none | no | `not-started` |
| 20:40:11 | full, without the search | `GetLobbyDataCount` | yes | `started` |

- In every run with the callback its line is the fifth of six about callbacks without a layout, before
  the first line of the `netutils.*` checks. The probe asks for its first callback in `servers.lan`.
- The run at 11:32 attached as app 480 between two that were asked, so while the client had no fresh
  location, and was not asked. The run at 20:36:30, 61 minutes after the request of 19:35, was not
  either.
- Before these, Clair Obscur, which uses lobbies, was sent the callback on 2026-12-16 and 2026-12-20.
  The kept logs of NieR Replicant, The Witcher 3 and Hogwarts Legacy do not have it.

Inferred: `GetLobbyDataCount` is what asked at 20:40, as no other check of that run is found to
reach a sender. Direct calls and the vtables that hold the callers were followed; a call through a
pointer kept elsewhere would have been missed. The age of the location was not read in any run.
`mm.lobby-list` and `mm.lobby-data-count` are no longer in the probe, and `steam-check --bridge`
fails when callback 1200002 is in its log.

**Live**, as app 480, with only the named lines:

| run | answers | relay status |
|---|---|---|
| `parties.read`, `remoteplay.sessions`, `servers.lan` | `counted`, `same-in-every-version`, `refresh-complete` | `not-started` |
| `parties.read`, `remoteplay.sessions`, with a temporary request for `SteamMatchGameSearch001` | `counted`, `same-in-every-version`, an object | `not-started` |
| `parties.read`, `remoteplay.sessions` | `counted`, `same-in-every-version` | `not-started` |

None of these three logs has callback 1200002. The friends query, beacons, invites and input were not called.

### Arguments that a later slice needs

Observed in the flat wrappers or in lsteamclient's argument handling; the
types behind the widths are not shown.

- `ISteamClient` `SetLocalIPBinding`: `(u32 by value, u16)` in 014, 015 and
  017; `(pointer, u16)` in 020, 021 and 023.
- `ISteamParties` `GetBeaconLocationData`: Windows passes the address of a
  16-byte copy; Linux takes **12 bytes on the stack**, the struct packed by 4
  (used by slice S17).
- `ISteamMatchmakingServers003` `ServerFriends`: `(u32, u16, object) -> i32`;
  the object's `AddFriendToList` takes an 8-byte id, a string and a byte
  (used by slice S17).
- `ISteamNetworkingSockets013` `SendMessages` has a fourth, one-byte argument
  that 012 lacks; `SteamGameServer015` `GetAuthSessionTicket` has an identity
  pointer that 014 lacks.
- `STEAMAPPS009` `SetGamePerformanceSetting(u32)` and
  `SetGameRenderResolution(u32, u32)` return nothing; `SteamUtils011`
  `GetSteamHardwareDefaultConfig()` returns 32 bits.

### The clients and the accessors

- **`steamclient-so-interface-versions.txt`** was dumped again from the
  current `steamclient.so` (`e02b6ee230fa34ac`): the same versions, so the
  file is unchanged.
- **`accessors.txt`** lists three things: the versioned accessors each
  `steam_api64.dll` exports, the Steam names each game binary imports from it,
  and the version strings in each game binary. No game here imports a
  versioned accessor: they go through `SteamInternal_FindOrCreateUserInterface`
  and the version string. A binary that loads the DLL late shows no imports.
- **The 28 unbridged exports of `steamclient64.dll`:** none of the
  `steam_api64.dll` files names one or imports the DLL. They name
  `Steam_BGetCallback`, `Steam_FreeLastCallback`, `Steam_GetAPICallResult`
  and `Steam_ReleaseThreadLocalMemory`, and the newer ones
  `Steam_IsKnownInterface` and `Steam_NotifyMissingInterface`.

## Slice S2's readings (D1040)

Read on 2026-12-22 from the files above, and from the running client as
Spacewar (app 480). Relations and sizes only.

- **Corrections to the section above.** SteamFriends017 is described with 80
  slots, and SteamClient020, 021 and 023 with 42, 40 and 38.
  `SteamUtils009::InitFilterText` takes no argument, and its `FilterText`
  takes `(ptr, u32, str, bool)`; 010 and 011 take the newer forms.
  `SteamApps009::GetBetaInfo` takes eight arguments, 008's seven.
- **How the widths were read.** Each `ISteam<X>_<version>_<Method>` function
  of Proton 11.0's `lsteamclient.so` loads its arguments from a parameter
  struct: `movzbl` or `movsbl` for 8 bits, `movzwl` or `movswl` for 16, `mov`
  for 32 or 64. The store after the call shows the result's width.
- **Callback sizes the Linux client sent:**

| id | bytes | id | bytes |
|---:|---:|---:|---:|
| 154 | 4 | 344 | 16 |
| 163 | 8 | 345 | 16 |
| 166 | 20 | 346 | 412 |
| 167 | 24 | 351 | 20 |
| 168 | 2572 | 1023 | 36 (40 on Windows) |

- **`DestroyAllInterfaces`** is called by none of the shutdown paths in
  `steam_api64.dll` of God of War Ragnarök, The Last of Us and The Witcher 3.

## The 32-bit client (D1180, D1181)

Read on 2026-12-24 from `steamclient.dll` in the Linux client's `legacycompat`
folder: 23238808 bytes, sha256 `60af67757a081fd4`, not committed.

- **Exports.** The 41 names of the 64-bit DLL, no forwarder, and at least 16 bytes
  from one to the next.
- **`steamclient32-pops.txt`** has the bytes each interface method takes off the
  stack. The vtables were found through their run-time type information, one
  adapter class for each interface version, and each method was followed to its
  `ret n`. The file says which slots gave none.
- **What the pops show.** A CSteamID, a SteamAPICall_t and every other 64-bit
  number by value takes 8 bytes. A `bool`, a `uint8` and a `uint16` take 4. A
  method that returns a CSteamID or a struct takes 4 more, for the hidden pointer.
- **The networking message.** The function that makes one (`0x38993c20` and on)
  stores the data's address at 0, its size at 4, zero at 8 (the connection), 12 and
  16 (the identity's kind and size), 0x98, 0xA0 and 0xA8 (three 64-bit numbers),
  the two functions at 0xB0 and 0xB4, -1 at 0xB8 (the channel), zero at 0xBC (the
  flags) and 16 bits of zero at 0xC8 (the lane). So the identity follows the
  connection at once, with no gap in front of it.
- **Struct layouts.** `cargo xtask steam-gen --layouts` compiled every struct of
  the description for `x86_64-w64-mingw32`, `i686-w64-mingw32` and
  `x86_64-unknown-linux-gnu` with an assertion for each size and offset: all hold.
- **The live runs.** `cargo xtask steam-check --bridge` and `--x86 --bridge`, one
  after the other as app 480 against the same client: 133 equal lines each.

## How a 32-bit game finds the client (D1180, D1181)

Read on 2026-12-24 in the code of Batman: Arkham City's `steam_api.dll` (2012, 124296
bytes, sha256 `fa91d03d2a73939b`, not committed), and then observed by running it.

- **`SteamAPI_IsSteamRunning`** reads the DWORD `pid` of
  `HKCU\Software\Valve\Steam\ActiveProcess`, opens that process with
  `PROCESS_QUERY_INFORMATION` and wants the exit code 259 (still active). No window,
  event or process name is looked at.
- **`SteamAPI_GetSteamInstallPath`** makes the same check, then gives the folder of
  the text `SteamClientDll` in the same key.
- **`SteamAPI_Init`** loads the file `SteamClientDll` names, by its whole path, once
  the check above passed. It calls its `CreateInterface` for `SteamClient011`, makes
  a pipe, connects to the global user and reads the app ID through `SteamUtils005`. It
  sets `SteamAppId` and `SteamGameId` when they are missing. Then it asks for eleven
  interfaces: SteamUser016, SteamFriends009, SteamUtils005, SteamMatchMaking008,
  SteamMatchMakingServers002, STEAMUSERSTATS 010, STEAMAPPS 004, SteamNetworking005,
  STEAMREMOTESTORAGE 004, STEAMSCREENSHOTS 001 and STEAMHTTP 001. One that is NULL
  fails it.
- **`SteamAPI_RestartAppIfNecessary`** answers no at once when `SteamAppId` is set or
  `steam_appid.txt` names an app. Otherwise it reads `InstallPath` of
  `HKLM\Software\Valve\Steam`, and also answers no when there is none.
- **`SteamAPI_RunCallbacks`** gets its callbacks from `Steam_BGetCallback`,
  `Steam_FreeLastCallback` and `Steam_GetAPICallResult` of the client DLL. A
  callback object has its flags at 4 and its id at 8. Its vtable has the call-result
  `Run`, the callback `Run` and the size, in that order: the two overloads are
  reversed, as on x64.
- **`steam-check --x86`** runs that DLL against the running client, as app 480 in the
  throwaway prefix: 15 lines, all good. In minwine's log Valve's signed
  `steamclient.dll` is mapped and leads to `minwine_steamclient.dll`.
- **BioShock** has no `steam_api.dll`. Its program and Batman's both have a `.bind`
  section, Valve's wrapper; it was not decoded, so which versions it asks for is not
  known.

## The interface versions of old games (D1182)

- **Linux slots.** The slot every described method names was compared with the one the
  function of that version and method calls in Proton 11.0's `lsteamclient.so`: 6034 of
  6034 agree. 33 showed no call to compare.
- **x86 pops.** `steamclient32-pops.txt` now covers the old versions: 4248 of 6048
  slots gave a number, and the thunks agree with all of them.
- **Another object.** SteamClient006 and 007 give another object for
  `GetISteamUtils` than SteamClient008 and later do, so the probe compares their
  `GetISteamUser`.
- **The live runs** of `steam-check --bridge` and `--x86 --bridge` on 2026-12-24: 248
  equal lines each, 179 of them objects, none of them NULL.

## The filters of a server list (D1183)

Read on 2026-12-24 in the clients' code: which form of `ppchFilters` the client
takes, the addresses of `nFilters` structs or the address of one pointer to an array.

- **Valve's 32-bit `steamclient.dll`** (sha256 `60af67757a081fd4`), slot 0 of its
  adapter for SteamMatchMakingServers002, at `0x3865FD10`: for a `ppchFilters` that is
  not NULL it reads one pointer there and passes that and `nFilters` on. For NULL it
  passes NULL. It reads no second pointer.
- **The Linux client's `steamclient.so`** (64-bit, 54919112 bytes), the same slot of
  the same adapter, at `0x1487320`: the same.
- SteamMatchMakingServers004 has the pointer itself as its argument, and its adapter
  passes it on as it is.

So the game's `ppchFilters` is the address of one pointer, to `nFilters`
`MatchMakingKeyValuePair_t` of 512 bytes one after another.

## Steam.dll (D1184)

Read and run on 2026-12-24. The file is the one of the Linux client's `legacycompat`:
385312 bytes, PE32, linked in 2017, sha256 beginning `b2000e57`, signed by "Valve"
through DigiCert SHA2 Assured ID Code Signing CA and DigiCert Assured ID Root CA.

- **What it is.** A layer over `steamclient.dll`. `SteamStartup` reads `pid` and
  `SteamClientDll` under `HKCU\Software\Valve\Steam\ActiveProcess`, loads that client and
  asks its `CreateInterface` for `SteamClient017`. It then calls `CreateSteamPipe`,
  `ConnectToGlobalUser`, `GetISteamUtils` (SteamUtils009), `GetISteamUser` (SteamUser019)
  and `GetISteamApps` (STEAMAPPS_INTERFACE_VERSION008).
- **Which app.** `ISteamUtils::GetAppID`, and the variable `SteamGameId` when that is 0.
- **Ownership.** `SteamIsAppSubscribed` and `SteamCheckAppOwnership` ask
  `ISteamApps::BIsSubscribedApp`. `SteamGetUser` uses `ISteamUser::GetSteamID` and the
  variable `SteamUser`.
- **Files.** Its file functions work on the current directory and the folder of
  `GetAppInstallDir`, with `steam_vpks.vdf` and `vpks\depot_*` when they are there.
- **Its C++ objects** (Steam003 to Steam006) come from the export `_f`, not from
  `CreateInterface`, which answers NULL for them.
- **The rest** of its functions only report "Wrapper not implemented".

**The `PATH` of a game on Windows** (Valve's 32-bit `steamclient.dll`, sha256
`60af67757a081fd4`, `0x388F4BF8` to `0x388F4C6F`): for an app id above 1000 and below
80000 the client gives the child `<install folder>;<PATH>`. The folder is quoted when it
has a `;`. Another part (`0x38463FD0`) copies `steam.dll` into each library folder, where
a game that looks in the folders above its own finds it. Neither was seen in a Windows
run.

**The run** (`cargo xtask steam-check --x86 --steam-dll`, `m11_wow64_steam_dll.c`). As app
480, with the user's own client answering:

```
by-name: not-found
load: ok
startup: ok
client-module: yes
version: ok
logged-in: yes
app-id-is-480: yes
subscribed: yes
user: ok
owned: yes
owned-by-another: no-answer
interface: yes
cleanup: ok
```

With an app id of the old range only the search is asked, and no function of the DLL is
called:

```
path: client-first
by-name: found
```

## The client's own callbacks (D1211)

Read on 2026-12-24 in the four clients of one Steam installation: `steamclient.dll`
(23238808 bytes), `steamclient64.dll` (29461656), `linux32/steamclient.so` (56453568) and
`linux64/steamclient.so` (54919112). Every place with one of the ids as a number was found
by a byte search. It is a send, a check of the id before one, or the registration of one of
the client's own handlers.

| id | size at the sends | read at, 32-bit Windows | read at, 64-bit Linux |
|---|---|---|---|
| 1040011 | 260 | `0x38541d45` | `0x1253a1f` |
| 1040044 | 784 | `0x388a4152` | `0x18a37b0` |
| 1100035 | 4 | `0x3884e36c` | `0x181ca94` |
| 1100038 | 4 | `0x3884e48f` | `0x181cc44` |
| 1200002 | 1 | `0x384ebdef` | `0x1199cd4` |
| 1270003 | 12 | `0x3889fed0` | `0x18a3560` |
| 1270006 | 16 | `0x384742a0` | `0x10d2316` |
| 1270025 | 4 | `0x3846e2d7` | `0x10db0a1` |

- 1270003 is three 32-bit values and 1270006 four. The byte of 1200002 is never written:
  it stands for a struct without members.
- 1040044 was read in `steamclient64.dll` (`0x138a816e2`) and in the 32-bit Linux client
  (`0x19ee6a0`) too: the same offsets.
- `SteamAPI_ManualDispatch_GetNextCallback` of a current `steam_api64.dll` (319128 bytes,
  `0x13b407d40`) goes straight to `Steam_BGetCallback`, without a look at the id.
