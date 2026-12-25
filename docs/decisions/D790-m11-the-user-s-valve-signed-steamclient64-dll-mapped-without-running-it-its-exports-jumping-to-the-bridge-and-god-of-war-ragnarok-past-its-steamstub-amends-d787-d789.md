# D790. M11: the user's Valve-signed steamclient64.dll mapped without running it, its exports jumping to the bridge, and God of War Ragnarok past its SteamStub (amends D787, D789)

- **Status:** active
- **Recorded:** 2026-12-10
- **Milestone:** M11
- **Amended by:** D791, D837, D1028, D1042, D1045, D1046, D1181, D1184
- **Superseded by:** —

**Decision.** Slice 4 of the Steam client bridge takes the route the user
chose for the SteamStub's signed-client gate (D789 "The gate"): "Map the
signed dll". Under `minwine run --steam`, the module a game gets for
`C:\Program Files (x86)\Steam\steamclient64.dll` is the user's own
Valve-signed Windows client DLL. The loader maps it, runs none of its
code, and points each of its exports, in memory, at minwine's bridge.
The wrapper then reads Valve's genuine file and its check passes
truthfully: no signature is forged or altered, and no file on disk
changes.

With it, God of War Ragnarok gets past its SteamStub for the first time
under minwine. Its own code runs: `SteamAPI_Init` through SteamClient021,
the Steam interfaces it asks for at start, its CRT start-up, Crashpad's
client. It then ends at an access violation, before any window: see
"Where the game stops".

## The signed client in the prefix

- **Where it comes from.** `$HOME/.steam/root/steamclient64.dll`, the
  Steam root's own copy (in this Steam install it is the file Valve
  ships in `legacycompat/`; D789 "What the files show"). It is used only
  when it parses as a PE32+ DLL.
- **Copied, not exposed.** At each `--steam` launch the CLI compares the
  prefix's `C:\Program Files (x86)\Steam\steamclient64.dll` with the
  user's file, byte for byte, and replaces it when they differ. A Steam
  update therefore reaches the prefix at the next launch, so no copy
  stays stale beyond one. A view of the host file was considered and not
  taken:
  - the guest has full write access to `drive_c`, and the prefix's file
    view has no per-file read-only mapping;
  - a symlink would let a guest write, rename or delete reach the user's
    Steam folder.

  The copy keeps every guest write inside the prefix, and nothing is
  ever written under `~/.local/share/Steam/`. Proton copies the same
  file into its prefix (third-party reading, see "Sources").
- **The bridge** loads under its own name,
  `C:\Program Files (x86)\Steam\minwine_steamclient64.dll`, installed
  beside it by the same rule. The registry's `SteamClientDll64` (D787 §3)
  still names `steamclient64.dll`.
- **The fallback.** When the Steam root has no PE32+ `steamclient64.dll`,
  the prefix gets slice 3's layout (the bridge at the client path) and
  the CLI warns: "minwine: steam: no Valve steamclient64.dll (PE32+) in
  the Steam root (~/.steam/root); the game gets minwine's bridge at the
  client path, which a SteamStub-wrapped game rejects (D790)".

## The loader's special case

It applies only with `--steam` (the CLI sets
`RunConfig::steam_signed_client` only then, and only when the file
qualified), and only to a load whose resolved DOS path is that client
path. Every other load is unchanged.

- **Mapped, never run.** The image is reserved and relocated as any DLL.
  It gets:
  - no entry point, so no `DllMain`;
  - no TLS index and no TLS callbacks;
  - no exception table registration;
  - its imports not bound.
- **Why the imports stay unbound.** Nothing of Valve's code runs, so
  nothing reads its import table. Binding it would load Valve's
  `tier0_s64.dll` and `vstdlib_s64.dll` and run their `DllMain`s, which
  is Valve code. Neither is in the prefix either.
- **The jumps.** For each export, a 14-byte `jmp qword ptr [rip+0]`
  followed by the 64-bit target is written at the export's entry point:
  - an export the bridge has (by name) leads to the bridge's export;
  - any other leads to a fail-closed thunk `steamclient64.dll!<name>` (or
    `#<ordinal>`), the same thunks unbound imports get. It is never Valve
    code.

  Each site must lie in an executable section with room for the whole
  jump (`min(VirtualSize, SizeOfRawData)`), and no two may overlap. A
  forwarded export is an error. Any such failure refuses the load with
  `STATUS_INVALID_IMAGE_FORMAT`. The jumps are written into the image
  before its pages get their protections, so no page is ever writable
  and executable. The module records the bridge as its dependency, so
  the bridge stays loaded as long as it does.
- **Log line**, once per load: "steam: steamclient64.dll is the user's
  Valve-signed client, mapped without running it; its 41 exports lead
  to minwine_steamclient64.dll (D790)". Valve's file has 41 named
  exports, all in `.text`, at least 0x10 apart.
- **Children** do not get the special case. A child that loads the
  client path gets Valve's DLL loaded normally. Its imports then fail
  (`tier0_s64.dll` is not there), so its code still does not run. That
  is a known gap: no child has needed the bridge yet.

## What the wrapper did (observed under minwine)

The SteamStub accepted the module. Nothing indicates that it checks the
image in memory: it neither failed nor reported after reading the file.
In order, after D789's steps:

1. `SteamClient014` slot 0 (`CreateSteamPipe`) was called. Slots 0 to 18
   are now named, as SteamClient021 and SteamClient023 name them.
2. `GetISteamUtils` asked for `SteamUtils007`; the wrapper called its
   slots 2 (`GetConnectedUniverse`) and 9 (`GetAppID`).
3. It asked for `SteamUser017` and `STEAMAPPTICKET_INTERFACE_VERSION001`.
   With both NULL it showed "Application load error 6:0000065432"
   (`gowr-frames/status-6-no-user-or-app-ticket.png`).
4. With both described, it let the game start. The app-ticket call
   reaches the user's own Linux client, which writes the ticket it issues
   for the logged-in account; minwine neither builds nor alters one, and
   prints nothing of it.

## Interfaces described (`api/steam/interfaces.txt`)

- **SteamClient014**: slots 0 to 18. They are those SteamClient021 and
  SteamClient023 share (their flat exports agree on all of them), and
  lsteamclient's SteamClient014 lists the same order.
- **SteamUtils007** (30 slots): 2 and 9, where SteamUtils010 has them;
  lsteamclient's order agrees.
- **SteamUser017** (24 slots): 0 to 2, as SteamUser023.
- **STEAMAPPTICKET_INTERFACE_VERSION001**: `GetAppOwnershipTicketData`,
  named in Valve's public API reference.
- **STEAMAPPS_INTERFACE_VERSION008** (33 slots, from Ragnarok's flat
  exports). Left unbridged:
  - what changes the installation or the account: installing and
    uninstalling DLC, marking content corrupt, proof-of-purchase keys,
    the active beta;
  - `GetAppInstallDir`, whose answer is a Linux path (D788: paths are
    not converted yet).
- **STEAMUSERSTATS_INTERFACE_VERSION012** (45 slots, from the flat
  exports). Five methods are overloaded:
  - MSVC puts the float/double overload first (the flat exports:
    `GetStatFloat` 1, `GetStatInt32` 2);
  - lsteamclient lists the int one first (its parameter structs:
    `int32_t *`, then `float *`);
  - hence the `linux=` slots.

  The user allows achievements to be sent, so `SetAchievement`,
  `IndicateAchievementProgress` and `StoreStats` are forwarded. Left
  unbridged:
  - clearing and resetting;
  - the float setters (the caller takes no float arguments yet);
  - leaderboard writes;
  - `GetDownloadedLeaderboardEntry`: `LeaderboardEntry_t`'s u64 lies at
    24 on Windows and at 20 on Linux.
- **SteamUtils010** slot 14 has no flat export. The game calls it, and
  lsteamclient names it `RunFrame`; it is forwarded.

Not requested by the game in these runs: RemoteStorage, Friends, and
anything of purchases. Those stay unbridged until the user says yes.
`SteamController008` and `SteamInput006` are requested and stay NULL, as
in D788's steam-check run.

## Where the game stops (observed; the next slice)

The game creates threads with `CREATE_SUSPENDED` (start `0x141739070`),
each followed by `GetThreadContext` (`CONTEXT_CONTROL |
CONTEXT_INTEGER`) and `SetThreadContext` on that thread before it is
resumed. Seen from its code (read from memory at the fault, not from the
file, which the stub encrypts):

- it moves the thread's `Rsp` down by a size, aligned to 16;
- it copies data into the space between the new `Rsp` and the old one;
- it sets `Rdi`.

minwine's `NtGetContextThread` and `NtSetContextThread` serve only the
calling thread (D78), so both return `STATUS_NOT_IMPLEMENTED`. The game
does not check, and computes its destination from a zeroed `CONTEXT`.
`memcpy` then writes to `0xFFFFFFFFFFFF0000`, and the process ends with
`0xC0000005` in vcruntime140's `memcpy`.

Serving `Get`/`SetThreadContext` for a thread that is suspended and has
not started yet is the next step. Its shape:

- the start context: `Rip` = `RtlUserThreadStart`, `Rcx` = start, `Rdx` =
  argument, `Rsp` its initial stack;
- the thread starts from the context it was given;
- its `DLL_THREAD_ATTACH` calls run below that `Rsp`, so the data the
  game placed above it survives.

Running threads stay out of scope (plan §1).

Also seen: an access violation in guest-common's `memcpy` cannot be
unwound, because the function has no unwind information. A caller's
`__except` would not see it.

## Ordinary functions added (Windows behaviour, each in `api/status.txt`)

- `kernel32`/`kernelbase!GetLargePageMinimum`:
  `KUSER_SHARED_DATA.LargePageMinimum`, which minwine keeps 0 because it
  has no large pages (D595). That Windows reads the field is inferred.
- `kernel32`/`kernelbase!GetNumaHighestNodeNumber`: the highest
  `NodeNumber` of the NUMA records `GetLogicalProcessorInformationEx`
  gives (D777), so the two agree. Inferred:
  - Windows' own source, the system NUMA map;
  - `ERROR_INVALID_PARAMETER` for NULL.
- `user32!MapVirtualKeyExA`: `MapVirtualKeyExW`, with `MAPVK_VK_TO_CHAR`
  through the system code page as for `MapVirtualKeyA` (D408). The same
  conversion for the Ex form is inferred.
- `ucrtbase`:
  - `_get_narrow_winmain_command_line` and
    `_get_wide_winmain_command_line`: the command line past the program
    name and the blanks after it (WinMain's `lpCmdLine`). The program
    name ends as `argv[0]` does (`crt::argv::winmain_start`); that UCRT
    uses the same rule is inferred.
  - `set_terminate` and `_get_terminate`: the thread's handler, in the
    per-thread block (Learn: each thread keeps its own). `terminate`
    calls it, then `abort`.
- `vcruntime140`: `_set_purecall_handler` and `_get_purecall_handler`
  (one per process); `_purecall` calls the handler, then `abort`.

## Test launches and crash reports

`target/gowr-work/launch.sh` read-only binds an empty file over the
game's `crs-handler.exe` and `crs-uploader.exe`, inside the launch's own
mount namespace (the user's option A). The files on disk are untouched,
and minwine's product code has nothing for it. Crashpad's client
(`crs-client.dll`) initialised in these runs ("crsLibraryPath: ./"). Its
handler, the bound empty file, cannot start, so no report can be written
or sent.

## Sources

- Observed under minwine: the runs `s1` to `s13`
  (`docs/m11-evidence/steam-layer/README.md`, slice 4). The fault's
  registers and the game's code near it were read from the guest at the
  fault, through a temporary log in ntdll that is not kept.
- Read for behaviour only (never copied; the SDK licence):
  - Proton `proton_9.0` `lsteamclient`'s generated method lists, for slot
    orders and the overload order:
    - `cppISteamClient_SteamClient014.cpp`;
    - `cppISteamUtils_SteamUtils007.cpp` and `cppISteamUtils_SteamUtils010.cpp`;
    - `cppISteamUser_SteamUser017.cpp`;
    - `cppISteamApps_STEAMAPPS_INTERFACE_VERSION008.cpp`;
    - `cppISteamUserStats_STEAMUSERSTATS_INTERFACE_VERSION012.cpp`;
    - `unixlib_generated.h`.
  - Inferred from the macos-steam project's
    `docs/research/steam-drm-shared-memory.md`, not read in Wine's or
    Proton's code: Proton's loader maps Valve's DLL for the basename
    `steamclient64` without calling its `DllMain`, and overwrites each
    named export with a jump to lsteamclient's export of that name.
    minwine's differences:
    - only the one path, not every module of that basename;
    - unbound imports;
    - fail-closed targets for exports the bridge lacks;
    - jumps written before the pages are protected.
