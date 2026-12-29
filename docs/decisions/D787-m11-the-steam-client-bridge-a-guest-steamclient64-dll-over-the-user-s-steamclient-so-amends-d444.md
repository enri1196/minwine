# D787. M11: the Steam client bridge, a guest steamclient64.dll over the user's steamclient.so (amends D444)

- **Status:** active
- **Recorded:** 2026-12-10
- **Milestone:** M11
- **Amended by:** D788, D789, D790, D804, D837, D915, D1001, D1028, D1036, D1037, D1038, D1039, D1040, D1041, D1042, D1043, D1044, D1045, D1046, D1047, D1048, D1049, D1050, D1052, D1053, D1054, D1057, D1058, D1180, D1182, D1611
- **Superseded by:** —

**Decision.** minwine's Steam client bridge (D444's "Steam client bridge")
has two halves:

- a guest `steamclient64.dll` (`guest-dlls/steamclient64`), installed by
  `minwine run --steam` at `C:\Program Files (x86)\Steam\steamclient64.dll`,
  exporting the 41 names Valve's Windows `steamclient64.dll` exports;
- a host half that loads the user's own Linux `steamclient.so` into the
  minwine process and calls it for the guest, one private `Local` call per
  method (`MinwineSteam`, syscall 162), as `MinwineVulkan` does for Vulkan
  (D754).

Interface vtables are thunks generated from a description file minwine
owns, `api/steam/interfaces.txt`. `--steam` also gives the host's running
Steam client a Windows process id and writes the registry values a game's
`steam_api64.dll` reads. Slice 1 (this entry's first) ends with
`SteamAPI_InitFlat` as app 480 passing under minwine. The ABI is in
`docs/abi.md` ("M11 steamclient64.dll's call"); the evidence is in
`docs/m11-evidence/steam-layer/`.

## The user's decisions (2026-12-10)

The user approved the direction on 2026-12-10 and decided these points:

1. **Target: God of War (2018)**, Steam app 1593500, 64-bit, Direct3D 11.
   BioShock Infinite is dropped: it is probably 32-bit (a WineHQ bug
   report calls it that; not verified here), and 32-bit guests wait for
   WoW64 (D444). God of War is not installed yet, so the test stays
   Spacewar (app 480, Valve's test app). Once it is installed, slice 3
   reads its `steam_api64.dll` for the interface set it needs.
2. **Sources.**
   - For this DLL only, reading Proton's `lsteamclient` for behaviour is
     allowed: which calls need conversion, the packing cases, callback
     handling, how it finds `steamclient.so`. Its code and its generated
     tables are not copied: that directory carries the Steamworks SDK
     licence, and its thunks are generated from the SDK's headers.
   - The SDK's headers and `steam_api.json` are never vendored or used.
   - Valve's public documentation and what shipped binaries show stay the
     sources, the disassembly of games' `steam_api64.dll` included, for
     interoperability.
   - What was read from `lsteamclient` is cited below ("Behaviour read
     from lsteamclient"), as entries cite Learn.
3. **Network: option A.** A Steam-enabled launch keeps the host network
   namespace. The client's IPC includes a TCP connection to the Steam
   client's listener on 127.0.0.1, and in a private network namespace
   `CreateSteamPipe` fails (probe r4, r6). The alternative, relaying only
   that port into a private namespace, is not built. minwine creates no
   namespace itself; `cargo xtask steam-check` skips when the client is in
   another network namespace.
4. **The Steam process object** is accepted: a query-only process object
   for the host's running Steam client, which `ActiveProcess\pid` names.
5. **No native Windows run** is authorised for this task; slice 1 needs
   none.

## Context: what a game's steam_api64.dll does (observed)

From the disassembly of Deadlock's `steam_api64.dll` (SteamClient023) and
the strings of God of War Ragnarök's (SteamClient021), with addresses in the
evidence README:

- **Is Steam running?** `HKCU\Software\Valve\Steam\ActiveProcess`, opened
  with `KEY_READ | KEY_WOW64_64KEY`; its `pid` (`REG_DWORD`) must open with
  `PROCESS_QUERY_INFORMATION` and `GetExitCodeProcess` must say
  `STILL_ACTIVE`.
- **The client:** `ActiveProcess\SteamClientDll64`, loaded with
  `LOAD_WITH_ALTERED_SEARCH_PATH`; `GetSteamInstallPath` is the folder of
  `ActiveProcess\SteamClientDll`.
- **Init:** `CreateInterface("SteamClient017")`, kept for the legacy
  `SteamClient()` accessor (init fails without it), then
  `CreateInterface("SteamClient023")`; `CreateSteamPipe`,
  `ConnectToGlobalUser`; `Steam_IsKnownInterface` for every version of the
  list its caller passes (`SteamAPI_InitFlat` passes its SDK's), failing
  on the first unknown one; `GetISteamGenericInterface("SteamUtils010")`,
  `GetISteamUser("SteamUser023")`, `ISteamUtils::GetAppID` (0 fails init);
  `ISteamClient` slot 30 receives a function inside steam_api64.dll.
- **Slots:** the flat exports give each method's slot (846 of 905 resolved).
  `GetSteamID` returns its class through a hidden pointer in `rdx`;
  `ISteamUserStats::GetStat(int32)` is slot 1 and `GetStat(float)` slot 0,
  so MSVC orders overloads differently from declaration order.

The Linux client library (observed, probe r1 to r10): it exports the same
41 names plus `SteamRealPath`; it knows 244 interface versions; with the
same slots a host program gets a valid Steam ID and app 480; it reads the
app ID from `SteamAppId` or `steam_appid.txt` in the host working directory
while it loads, not later; it leaves the fault signal handlers alone.

## Behaviour read from lsteamclient

Proton `proton_10.0`, `lsteamclient/`, read for behaviour only (point 2):

- `steamclient_main.c`: the Windows side reads `SteamAppId` (and
  `IgnoreChildProcesses`) from the guest's own environment and hands it to
  the Unix side's init, because the Unix library reads the host's; the
  warning-message hook and similar client calls into game code are queued
  and run later on a guest thread.
- `unixlib.cpp`: the Unix init makes the host's `SteamAppId` equal to the
  guest's (set, or removed when the guest has none) before it loads the
  library; the library is `$HOME/.steam/sdk64/steamclient.so` with its
  links resolved, loaded `RTLD_NOW`; the exports it looks up; the
  callback-registration function of `ISteamClient` (the slot-30 one) is
  replaced by a host function that always answers "registered", and the
  game's is never called; the post-API-result pair is replaced by no-ops;
  callbacks and call results are converted between the Linux and Windows
  layouts by callback id.
- `unixlib.h`, `unix_private.h`: the init parameters carry the app ID with
  an "unset" flag; the kinds of queued client-to-guest calls (the warning
  hook, a function with data, a method of a game's response object such as
  the matchmaking server lists').
- `steamclient_private.h`: the Windows-side interface object is a vtable
  followed by the Unix object, built per version from a constructor table.

minwine takes from this the app-ID rule, the slot-30 answer and the list of
callback kinds to plan for. The code, the tables and the object layout are
minwine's own: a vtable then a handle is the shape any wrapper of a C++
interface has.

## The design

- **Guest DLL.** `CreateInterface` first sends `INIT` with the app ID this
  process has: `SteamAppId` from its environment, else the number in
  `steam_appid.txt` in its current directory (both how the Linux library
  behaves on the host, r7; inferred for Windows). It then asks the host
  for the version and wraps the answer in a guest object (vtable, host
  object; a fixed pool, never freed). A version the description lacks is
  NULL, with a log line, without asking the client. `Steam_IsKnownInterface`,
  `Steam_NotifyMissingInterface` and `Steam_ReleaseThreadLocalMemory` are
  forwarded: `IsKnownInterface` is the client's answer, because init checks
  every version of its SDK and fails on one unknown. The six `Breakpad_*`
  exports are recorded stubs: forwarding them would let Valve's crash
  handler install host signal handlers over minwine's. The other legacy
  `Steam_*` exports log and return 0 until a target needs them.
- **The description** (`api/steam/interfaces.txt`, D10's plain lines): per
  interface version its vtable length and named slots, each with its Linux
  slot, a conversion (`forward`, `refuse`, `callback-check`, `unbridged`),
  its return kind (`interface:<n>` and `sret-u64` included) and argument
  kinds. `cargo xtask steam-gen` writes `nt_types::steam`'s table, the
  guest thunks and `exports.def`; a test keeps them current. Slice 1
  describes SteamClient017 (all slots anonymous: no shipped DLL here calls
  them), SteamClient023 (the init slots forwarded; `SetWarningMessageHook`
  refused until slice 2; slot 30 `callback-check`), SteamUser023
  (`GetHSteamUser`, `BLoggedOn`, `GetSteamID`) and SteamUtils010
  (`GetAppID`); the rest named where the flat exports resolved them alone,
  unbridged.
- **Host.** `sys::steam` loads the library (after setting `SteamAppId`),
  looks up the exports and calls a vtable slot through one System V caller
  per argument count; the fault handler names the method of a host fault.
  The `steam` crate's engine keeps the client's objects by number (an
  object the host never returned is `STATUS_INVALID_HANDLE`), checks each
  call against the table, masks the result by its return kind, wraps
  interface returns by their version argument and passes its own function
  for slot 30. The runtime serves the call on the calling thread's gate
  stack (D761). The library is looked for at
  `$STEAM_COMPAT_CLIENT_INSTALL_PATH/linux64/steamclient.so`, then
  `~/.steam/sdk64/steamclient.so`.
- **The Steam client process** (point 4). With `--steam` the runtime finds
  the client (`~/.steam/steam.pid`, its executable inside `~/.steam/root`),
  gives it a Windows process id and writes `ActiveProcess`'s `pid`,
  `SteamClientDll64` and `SteamClientDll` (a volatile key below a persistent
  `Software\Valve\Steam`; on Windows the client rewrites them at each start,
  inferred). `NtOpenProcess` of the id with query and synchronize rights
  gives a process object over the client's pidfd: `STATUS_PENDING`
  (`STILL_ACTIVE`) while it runs, waits end when it does, no exit code is
  invented after. Other rights are `STATUS_ACCESS_DENIED` (inferred: the
  client is not the game's to change). Without a running client nothing is
  written and `SteamAPI_Init` says Steam is not running, as on Windows.
  In slice 1 only the top-level process has the object; a launcher's child
  process does not yet.
- **Not written:** `HKLM\Software\Valve\Steam\InstallPath`. steam_api64.dll
  reads it in the 64-bit view, only in `RestartAppIfNecessary` and only
  when neither `SteamAppId` nor `steam_appid.txt` is there; Steam's 32-bit
  installer writes it under `WOW6432Node` (inferred), so the 64-bit read
  would miss it on Windows too. No account value (`ActiveUser`, the Steam
  ID) and nothing from the host's `registry.vdf` is ever written.
- **The check.** `cargo xtask steam-check` copies a local game's
  `steam_api64.dll` read-only into `target/steam-check/app` beside
  `m11_steam_init.exe` and a `steam_appid.txt` of 480, runs it with
  `--steam` and `SteamAppId=480`, and wants `init: ok`,
  `steam-id-valid: yes`, `app-id-is-480: yes` and `shutdown: done`. The DLL
  comes from `MINWINE_STEAM_API64` or a fixed list of known paths, never a
  scan of the Steam library. It skips when no client runs, when the client
  is in another network namespace, or when no DLL is found. It prints
  relations only; Valve's DLL prints the Steam ID on its own stderr, which
  the runner never shows.

## Slices

1. `SteamAPI_Init` as app 480 (this entry; done 2026-12-10).
2. Callbacks: `Steam_BGetCallback`, `Steam_FreeLastCallback` and
   `Steam_GetAPICallResult` with the layouts converted by callback id (8-byte
   packing on Windows, 4 on Linux; `CallbackMsg_t` is 24 bytes on Windows,
   20 on Linux); the warning hook and other client calls into game code
   queued for a guest thread.
3. God of War's interface set, from its own `steam_api64.dll`. Calls that
   write to the account (stats, achievements, cloud) wait for the user's
   yes before they are tested.
4. The compatibility tool (D444's packaging, its own entry).
5. Breadth: more interface versions through the description.

## Amends D444

D444 planned the bridge as "original code, Proton a behaviour reference
only". This entry makes that rule exact for this DLL (point 2: what may be
read, what is never copied or vendored, how it is cited), adds the user's
target and network choice, and records that Steam-enabled launches keep
the host network.

## Rules out

- A Steam emulator; replacing or patching a game's `steam_api64.dll`;
  anything that bypasses Steam's DRM. The bridge forwards to the user's
  own signed-in client and implements no Steamworks behaviour itself.
- Copying Proton's or Wine's code or generated tables (D1); vendoring or
  generating from the Steamworks SDK's headers or `steam_api.json`.
- Writing any value of the host's Steam account or registry into the
  prefix.
- Running Valve's Windows `steamclient64.dll` in the guest (it needs a
  Windows Steam process to talk to), or a helper process holding
  `steamclient.so` (the client identifies the game by its process).
- 32-bit guests (`steam_api.dll`, `steamclient.dll`) until WoW64 (D444).
