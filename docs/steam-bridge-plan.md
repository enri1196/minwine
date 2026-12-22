# Plan: bridge every Steamworks client interface (M11, Steam layer)

- **Written:** 2026-12-22, at master `2f6a1f26` (D1036 is the newest decision).
- **Asked by the user (2026-12-22):** "There are a ton of stuff to bridge, can
  you plan to bridge them all. I was looking at SteamMatchmaking009 and
  SteamNetworking006, but there many more so please write a detailed plan to
  implement all of them. I want to continue this in another session." Then:
  "Also plan SteamInput007 and the game server interfaces" (both in scope).
- **Status:** a plan only. Nothing here is decided until a slice records its
  decision in `docs/decisions/`. Not committed.
- **Milestone:** M11 (the Steam layer, D787 "Slices" item 5, "Breadth").

Legend used throughout:

- **[obs]** observed here: in a file on this machine (interfaces.txt, the
  flat-slot tables, a shipped binary's strings or disassembly, a minwine run
  log, Proton 11.0 `lsteamclient.dll`'s vtable symbols).
- **[ref]** to be taken from Valve's public API reference,
  `partner.steamgames.com/doc/api/<Interface>` (not fetched for this plan: the
  executing session reads the page before it writes a signature or a callback
  member list).
- **[inf]** inferred, not checked: must be confirmed ([ref], a flat wrapper's
  disassembly, a run, or lsteamclient read for behaviour) before it is written
  into `api/steam/interfaces.txt`.

Two citations in the brief were off and are corrected here: struct returns are
**D817** (`sret-<n>`), not D818 (dsound); D1017 is WinHTTP, not Steam.

---

## 0. Rules for the executing session (read first)

### 0.1 Codegraph is mandatory

`CLAUDE.md`, section **"MANDATORY: codegraph for all code, every agent, every
task"**, applies in full to the executing session and to every subagent it
starts. Every subagent brief copies that section or names it and requires it.
In short:

- Use the whole toolset: `codegraph_search` (find a symbol), `codegraph_node`
  (one symbol, or a file like Read), `codegraph_callers` / `codegraph_callees`,
  `codegraph_impact` (**before every edit** of a function, type or constant;
  the callers it found go in the report or commit message), `codegraph_files`,
  `codegraph_status`, `codegraph_explore` (survey an area / several symbols).
  Load deferred ones with ToolSearch
  `select:mcp__codegraph__codegraph_search,mcp__codegraph__codegraph_node,mcp__codegraph__codegraph_callers,mcp__codegraph__codegraph_callees,mcp__codegraph__codegraph_impact,mcp__codegraph__codegraph_files,mcp__codegraph__codegraph_status`.
- No `grep`/`rg`/`find`/`cat`/`head`/`tail`/`sed`/`awk`/Read on code files
  (`.rs .c .h .cpp .S .asm build.rs`) except: the exact lines about to be
  edited after codegraph located them; files in codegraph's staleness banner;
  calls through struct fields codegraph does not resolve (for example
  `Steam::call` → `serve` through the `Extension` trait, and
  `self.engine`-style calls). Name each exception in the report.
- Shell tools are fine on `api/steam/interfaces.txt`, docs, `.def`, `.txt`,
  `.tsv`, logs, evidence, and on Valve's binaries (`strings`, `objdump`).
- Every report lists the codegraph tools used and for what.

Callers found while writing this plan (re-run `codegraph_impact` before editing):

| symbol | callers |
|---|---|
| `Engine::method` (`crates/steam/src/lib.rs`) | `Engine::dispatch` ← `Engine::call` ← `extension::serve` ← `Steam::call` (trait, not resolved by codegraph) |
| `linux_args`, `arg_slice`, `struct_return`, `responder`, `keep_responder` | `Engine::method` only |
| `Engine::get_api_call_result`, `next_client_call`, `next_response` | `Engine::dispatch` |
| `run_client_calls` (guest) | `Steam_BGetCallback` only |
| `sret_struct` (guest) | 12 generated thunks in `thunks.rs` |
| `runtime::extension::Call` | `runtime::extension::call` ← `dispatch.rs` `local` (the `Extension` arm); tests in `extension/tests.rs`, `dispatch/tests.rs`, `io/tests.rs` |
| `Vfs::host_path` / `Vfs::dos_path` (`crates/nt-layer/src/vfs.rs`, D833) | `reparse.rs` `set` / `get` |
| `steamgen::parse`, `render_table`, `render_thunks` | `steamgen::run`, its tests |

### 0.2 The user's standing rules for the Steam layer

- Multiplayer is supported (D1037, the user, 2026-12-22): a game's own
  multiplayer calls (invites, lobbies, parties, Remote Play Together, game
  search, P2P/relay networking, game servers) are forwarded and logged once
  per method; the bridge starts nothing on its own. Kernel anti-cheat stays a
  non-goal; VAC-secured game servers are forwarded too (Q11a, answered
  2026-12-22). No Steam
  emulator. Never patch a game's files or its `steam_api64.dll`. The bridge
  forwards to the user's own signed-in Linux client and implements no
  Steamworks behaviour itself (D787 "Rules out").
- No Steam account writes (Cloud/RemoteStorage writes, friends changes,
  purchases) without the user's yes. Yeses already given:
  - achievements and stats may be sent (2026-12-10, D790);
  - Steam Cloud for Clair Obscur, and ISteamRemoteStorage016,
    ISteamMatchmakingServers002, ISteamNetworking006, ISteamMatchmaking009
    bridged to the real client as Steam does (2026-12-16, D915);
  - SteamApps009, SteamFriends018 (overlay, rich presence, played-with, voice
    speaking forwarded; invites, messages, chats not), SteamUserStats013,
    SteamMatchMakingServers003, SteamController008, GetIPCountry,
    IsSteamRunningOnSteamDeck (2026-12-22, D1036);
  - SteamInput007 and the game-server interfaces are in scope (2026-12-22).
- Steam code lives only in `guest-dlls/steamclient64`, the `steam.exe` helper
  (`guest-dlls/steam-helper`), `crates/steam`, `crates/steam-abi`,
  `crates/steam-sys` and the CLI. Core crates get only generic hooks (D837).
- Sources (D787 "Sources", interfaces.txt header): Valve's public API
  reference; the flat exports and disassembly of shipped `steam_api64.dll`
  copies; Valve's Windows `steamclient64.dll` export table; Proton/Wine
  `lsteamclient` for behaviour only (its vtable order may be read, as D790,
  D1028 and D1036 read Proton 11.0's `lsteamclient.dll` symbols). Never the
  Steamworks SDK headers or `steam_api.json`; never copy lsteamclient code or
  tables. No downloads.

### 0.3 How to run the plan

- One slice at a time, each implemented by an **Opus, high-effort subagent**;
  the main session briefs it (with §0.1 copied in), reviews, verifies, then
  commits on master with only the files the subagent reported
  (`git add <paths>`, never `git add -A`; another session may share the
  checkout). Push only when the user says so; if SSH push fails, push over
  HTTPS with `gh` credentials. Never create a branch.
- Run slices back to back without asking (verify, commit locally, continue);
  stop for the open questions of §10 and before any launch that needs a yes.
- Targeted checks per slice (§8.3). The full
  `cargo xtask ci --release --without-math-reference` runs **once**, at the
  end of the whole goal (§9 S18), and its exit code and `FAILED` lines are read
  before a separate push.
- Never `pkill -f`; stop processes by exact PID; use `timeout` on tests.
- Game launches only headless, through the existing scripts, with audio into
  their private null sink. Never play sound in the user's session.
- Never write a Steam ID, account name or host path into a golden, a log
  excerpt in docs, or a commit (the Witcher logs contain one; do not copy it).

---

## 1. How the bridge works today (what a slice builds on)

[obs] from the code (codegraph) and D787, D788, D817, D837, D915:

1. `api/steam/interfaces.txt` describes, per interface version, its MSVC
   vtable length and named slots: `<slot> <Name> <conversion> <return>
   [<argument>...] [linux=<slot>]`. `cargo xtask steam-gen`
   (`xtask/src/steamgen.rs`) writes `crates/steam-abi/src/table.rs`
   (`INTERFACES`, `EXPORTS`, `CALLBACKS`), `guest-dlls/steamclient64/src/thunks.rs`
   (one `extern "system"` thunk per slot) and `exports.def`;
   `steam-gen --check` and the test `the_committed_files_are_current` keep
   them current. Never hand-edit the three outputs.
2. A guest thunk calls `forward` / `interface` / `sret` / `sret_struct` /
   `unbridged` (`guest-dlls/steamclient64/src/lib.rs`), which makes one
   `MinwineExtension` call (`EXTENSION_ID` 1, D837) with a 16-slot block
   (`BLOCK_SLOTS`; at most 14 arguments after `this`).
3. The host `Engine` (`crates/steam/src/lib.rs`) checks the object
   (`object::encode`: interface index in the high 32 bits), looks up the
   `Method`, converts the arguments (`linux_args`: `int ptr str fnptr path
   bool u8 u16 mem-<17..64> *-response`), and calls the Linux object through
   `Host::call` / `call_wide` / `call_sret` → `steam_sys::call_method*`
   (System V, integer registers only, at most 14 words).
4. Conversions in use: `forward`, `refuse`, `callback-check` (slot-30 answer),
   `unbridged`, `warning-hook`, `release-request`, `cancel-query`,
   `local-file-change`. Returns: `void bool i32 u32 u64`, `interface:<n>`,
   `sret-u64`, `sret-<n>` (n ≤ 64).
5. Callbacks (D788): `Steam_BGetCallback` converts each payload by id from the
   Linux 4-byte packing to the Windows 8-byte packing (`convert`,
   `to_windows`); an id without a layout passes as the client laid it out,
   logged once. `Steam_GetAPICallResult` does the same for call results, by the
   expected id; a size other than the table's Windows size passes as is.
6. Client-to-guest calls (D788, D915): warning hooks and the server browser's
   response objects are queued by host trampolines (`steam-sys`) and run by
   `run_client_calls` inside `Steam_BGetCallback`, on the thread that asks for
   callbacks. Record: `ClientCall` header (24 bytes) + at most 1023 bytes.
7. Operations (`steam_abi::op`): 0 `INIT` … 10 `CLIENT`; **11 is the next free
   number** (`COUNT`). Guest object pool: 256 (`POOL`), never freed. Engine
   object table: `MAX_OBJECTS`.
8. Not supported yet: float/double arguments and returns, any path other than
   a bare name, struct pointers whose layout differs, function pointers other
   than the warning hook, interface pointers without a version string, guest
   memory handed back to the client after the call.

---

## 2. Inventory A: every version in `api/steam/interfaces.txt`

[obs] counted from the file at `2f6a1f26`. "Bridged" = `forward` plus the
special conversions (`warning-hook`, `callback-check`, `release-request`,
`cancel-query`, `local-file-change`). "Anon." = slots with no line (logged
"not bridged", return 0). "Asked" = **L** seen asked in a minwine run log or a
decision's run, **S** only present in a shipped binary's strings.

| version | slots | bridged | unbr. | anon. | asked by | what is still needed (slice) |
|---|---:|---:|---:|---:|---|---|
| SteamClient014 | 34 | 18 | 1 | 15 | L GoWR SteamStub (D789) | name 19–33 from lsteamclient's 014 vtable, accessors forward (S2); SetLocalIPBinding (S2) |
| SteamClient015 | 30 | 29 | 1 | 0 | L Hogwarts exe (D1028) | SetLocalIPBinding (S2) |
| SteamClient017 | 37 | 32 | 1 | 4 | L all steam_api64 (legacy accessor), NieR (D1001) | name 19, 24, 31, 32 (deprecated → `refuse`, S2); SetLocalIPBinding |
| SteamClient020 | 41 | 36 | 1 | 4 | L GoW 2018; S TLOU, Clair | name 20, 25, 32, 33 (S2) |
| SteamClient021 | 39 | 35 | 1 | 3 | L GoWR | name 20, 30, 31 (S2) |
| SteamClient023 | 37 | 33 | 1 | 3 | L W3, Hogwarts; S Deadlock | name 19, 28, 29 (deprecated post-API-result pair → `refuse`, S2) |
| SteamUser017 | 24 | 5 | 0 | 19 | L GoWR stub, Hogwarts exe | name 3–19, 22, 23 from lsteamclient's 017 vtable (S2) |
| SteamUser019 | 32 | 4 | 25 | 3 | L NieR | as SteamUser021 (S2, S5, S8) |
| SteamUser021 | 32 | 4 | 28 | 0 | L GoW 2018; S TLOU, Clair | §4.2 (S2, S5, S8) |
| SteamUser023 | 33 | 4 | 23 | 6 | L GoWR, W3, Hogwarts | §4.2; anon. 3, 5, 10, 11, 13, 19 named from hogwarts-flat-slots (S2) |
| SteamUtils007 | 30 | 3 | 0 | 27 | L GoWR stub | name from lsteamclient's 007 vtable (S2) |
| SteamUtils009 | 34 | 9 | 20 | 5 | L NieR | §4.3; 13 `api-call-result` (S3) |
| SteamUtils010 | 39 | 9 | 24 | 6 | L GoW 2018, GoWR, Clair | §4.3; 13 `api-call-result` (S3; Clair calls it, [obs] 10 log lines) |
| SteamUtils011 | 40 | 10 | 30 | 0 | L W3, Hogwarts | §4.3; 12 `api-call-result` (S3) |
| STEAMAPPTICKET_INTERFACE_VERSION001 | 1 | 1 | 0 | 0 | L GoWR stub | done |
| STEAMAPPS_INTERFACE_VERSION006 | 22 | 16 | 6 | 0 | L Hogwarts exe | §4.4 (S2, S5, S8) |
| STEAMAPPS_INTERFACE_VERSION008 | 33 | 26 | 7 | 0 | L GoW 2018, GoWR; S TLOU, Clair, NieR exe | §4.4 |
| STEAMAPPS_INTERFACE_VERSION009 | 35 | 26 | 9 | 0 | L W3, Hogwarts | §4.4 |
| SteamFriends015 | 72 | 52 | 20 | 0 | L NieR (calls SetRichPresence, [obs] 3 lines) | §4.5 (S8, Q1) |
| SteamFriends017 | 76 | 53 | 23 | 0 | L GoW 2018, GoWR | §4.5 (S8, Q1) |
| SteamFriends018 | 78 | 68 | 10 | 0 | L Hogwarts; S W3 | §4.5 (messages, Q2) |
| STEAMUSERSTATS_INTERFACE_VERSION011 | 43 | 35 | 8 | 0 | L NieR | §4.6 (S4, S7, S8) |
| STEAMUSERSTATS_INTERFACE_VERSION012 | 45 | 37 | 8 | 0 | L GoW 2018, GoWR | §4.6 |
| STEAMUSERSTATS_INTERFACE_VERSION013 | 44 | 36 | 8 | 0 | L Hogwarts | §4.6 |
| SteamInput005 | 47 | 40 | 7 | 0 | L GoW 2018 | §4.7 (S5, S6, S8) |
| SteamInput006 | 48 | 40 | 8 | 0 | L GoWR; S TLOU, Clair, Deadlock | §4.7 |
| SteamController006 | 31 | 27 | 2 | 2 | L NieR | §4.7; 26, 27 need floats (S4) |
| SteamController008 | 34 | 31 | 3 | 0 | L GoW 2018, GoWR | glyphs (S5), ShowBindingPanel (Q8) |
| STEAMREMOTESTORAGE_INTERFACE_VERSION014 | 55 | 54 | 1 | 0 | L NieR | UGCDownloadToLocation (S5) |
| STEAMREMOTESTORAGE_INTERFACE_VERSION016 | 59 | 58 | 1 | 0 | L Clair (D915) | UGCDownloadToLocation (S5); GetLocalFileChange absolute names (S5) |
| SteamMatchMaking009 | 38 | 38 | 0 | 0 | L Clair (D915) | **complete**; live check only (§8.2) |
| SteamMatchMakingServers002 | 17 | 17 | 0 | 0 | L Clair (D915) | complete |
| SteamMatchMakingServers003 | 18 | 18 | 0 | 0 | L Hogwarts | complete; 16 ServerFriends by S17 (D1058) |
| SteamNetworking005 | 22 | 22 | 0 | 0 | L NieR | complete |
| SteamNetworking006 | 22 | 22 | 0 | 0 | L Clair (D915) | **complete**; live check only (§8.2) |
| STEAMSCREENSHOTS_INTERFACE_VERSION003 | 9 | 0 | 0 | 9 | L NieR (object only, D1001); S all | S9 |
| STEAMHTTP_INTERFACE_VERSION002 | 25 | 0 | 0 | 25 | L NieR | S10 |
| STEAMUGC_INTERFACE_VERSION010 | 74 | 0 | 0 | 74 | L NieR | S11 |
| STEAMAPPLIST_INTERFACE_VERSION001 | 5 | 0 | 0 | 5 | L NieR; S GoW 2018, TLOU, Clair | S9 |
| STEAMMUSIC_INTERFACE_VERSION001 | 9 | 0 | 0 | 9 | L NieR; S all but W3 | S9 |
| STEAMMUSICREMOTE_INTERFACE_VERSION001 | 32 | 0 | 0 | 32 | L NieR; S GoW 2018, TLOU, Clair, GoWR | S9 |
| STEAMHTMLSURFACE_INTERFACE_VERSION_004 | 36 | 0 | 0 | 36 | L NieR | S16 (37 slots, D1057) |
| STEAMINVENTORY_INTERFACE_V002 | 37 | 0 | 0 | 37 | L NieR | S12 |
| STEAMVIDEO_INTERFACE_V002 | 4 | 0 | 0 | 4 | L NieR; S GoW 2018, TLOU, Clair | S9 |
| STEAMPARENTALSETTINGS_INTERFACE_VERSION001 | 6 | 0 | 0 | 6 | L NieR; S all | S9 |
| **total, 45 versions** | **1559** | **947** | **278** | **334** | | |

Exports: 41 (7 `bridge`, 6 `stub`, 28 `unbridged`, the legacy `Steam_*` and
`Steam_GS*`; §4.12). Callback layouts: 44 (§6).

**About SteamMatchmaking009 and SteamNetworking006** (the user's two
examples): every slot of both is already forwarded since D915 (38 of 38 and 22
of 22), with their callbacks (502–516, 1201–1203) described. What is left is
evidence, not code: no run has yet exercised lobbies, lobby chat or P2P
packets live, and the callback ids are inferred (D915 "Sources"). §8.2 adds
read-only live lines for them.

---

## 3. Inventory B: versions in shipped binaries that the file lacks

[obs] `strings` on every `steam_api64.dll` under
`~/.local/share/Steam/steamapps/common/*` and on NieR's executable (the other
installed folders — Crimson Desert, DOOMEternal, KINGDOM HEARTS, Oblivion
Remastered, The Binding Of Isaac — hold no Windows Steam binary; Slay the
Spire 2 is a Linux build). sha256 first 16 in brackets.

| DLL (game, app id) | SDK client | interface versions in its strings |
|---|---|---|
| GodOfWar `[0f16cef53bba8ce2]` (GoW 2018, 1593500) | 020 | User021 Utils010 Apps008 Friends017 Stats012 Input005 Controller008 MM009 MMS002 Net006 RS016 Screenshots003 HTTP003 UGC015 AppList001 Music001 MusicRemote001 HTML_005 Inventory V003 Video V002 Parental001 MatchGameSearch001 Parties002 RemotePlay001 NetSockets011 NetMessages002 NetUtils004 GameServer014 GSStats001 |
| The Last of Us Part I `[1db3fd414039d3e5]` | 020 | as GoW 2018 but Input006, UGC016, NetSockets012 |
| Expedition 33 `[4df999c0c8cb1258]` (Clair, 1903340) | 020 | as TLOU |
| God of War Ragnarok `[1add7f151fa64487]` (2322010) | 021 | User023 Utils010 Apps008 Friends017 Stats012 Input006 Controller008 … UGC020 HTML_005 Inventory V003 Video V007 RemotePlay002 Timeline V001 NetSockets012 GameServer015 GSStats001 MatchGameSearch001 Parties002 |
| The Witcher 3 = Hogwarts Legacy `[e6d9bafb9a41e42f]` (292030, 990080; v165) | 023 | User023 Utils011 Apps009 Friends018 Stats013 **Input007** Controller008 MM009 MMS003 Net006 RS016 Screenshots003 HTTP003 UGC021 HTML_005 Inventory V003 Video V007 RemotePlay004 Timeline V004 NetSockets013 NetMessages002 NetUtils004 GameServer015 GSStats001 Parties002 Music001 |
| Deadlock `[2a785780af426dfc]` (read only, never launched: VAC/online) | 023 | as v165 but Utils010, Input006, MMS002, RemotePlay003, NetSockets012 |
| NieR Replicant `[b8246e1a629b945f]` + its exe (1113560) | 017 | DLL: Client017 Controller006 GameServer012 User019 Utils009; exe: the D1001 set |

Absent versions (27), with slot evidence. "flat" = the flat-slot tables in
`docs/m11-evidence/steam-layer/` (hogwarts = v165, gowr, deadlock, clair);
"ls" = the symbol gap of `win<Interface>_<version>_vtable` in Proton 11.0's
`lsteamclient.dll` divided by 8 — an **upper bound**, usually one more than
the slot count (RTTI word); it never decides a count alone.

**Corrected by S0 (2026-12-22):** each word of an lsteamclient vtable points
at a named function, so its count is exact once the RTTI word is left out.
The counts below are S0's; "+d" is a destructor slot without a flat export.
Evidence: `docs/m11-evidence/steam-layer/README.md`, "The bridge plan's
evidence".

| absent version | asked by | slots: evidence | family slice |
|---|---|---|---|
| **SteamInput007** | **L W3, Hogwarts** (NULL today, `[obs]` logs) | 48: hogwarts flat (0–47, same names and slots as 006); ls 48 (S0: confirmed) | S1 |
| SteamGameServer012 | S NieR DLL | 44: nier flat, slot 0 included; ls 44 (corrected by S0) | S15 (D1054) |
| SteamGameServer014 | S GoW 2018, TLOU, Clair | 44: gow2018 flat 1–41; ls 44 (corrected by S0) | S15 (D1054) |
| SteamGameServer015 | S GoWR, v165, Deadlock | 44: hogwarts flat 1–41 (0 = InitGameServer, no flat export); ls 44: 42, 43 = the deprecated heartbeat pair, no slot 44 (corrected by S0) | S15 (D1054) |
| SteamGameServerStats001 | S all modern | 10: hogwarts flat; ls 10 (corrected by S0) | S15 (D1054) |
| SteamMatchGameSearch001 | S GoW 2018, TLOU, Clair, GoWR | 14: gowr flat; ls 14 (corrected by S0) | S17 (D1058) |
| SteamNetworkingSockets011 | S GoW 2018 | 46: gow2018 flat (0–44), and CreateFakeUDPPort at 45 in both clients (corrected by S14); **not in lsteamclient 11.0** | S14 (D1053) |
| SteamNetworkingSockets012 | S TLOU, Clair, GoWR, Deadlock | 47: gowr / deadlock flat; ls 48, its last not the clients' (corrected by S14) | S14 (D1053) |
| SteamNetworkingSockets013 | S v165 | 47: hogwarts flat; ls 48, its last not the clients' (corrected by S14) | S14 (D1053) |
| SteamNetworkingMessages002 | S all modern | 6: flat; ls 6 (corrected by S0) | S14 (D1053) |
| SteamNetworkingUtils004 | S all modern | hogwarts flat 0–24 (slot 7 and 14 resolved twice, 16 is `SetConfigValue` reached by inline wrappers); ls 26: 25 +d (corrected by S0) | S13 (D1052) |
| SteamNetworkingFakeUDPPort001 (no version string in the API: returned by `CreateFakeUDPPort`) | S all modern but GoW 2018 (corrected by S0) | 4: flat; ls 4 (corrected by S0) | S14 (D1053) |
| SteamParties002 | S all modern | 12: flat; ls 12 (corrected by S0) | S17 (D1058) |
| STEAMREMOTEPLAY_INTERFACE_VERSION001 / 002 / 003 / 004 | S GoW 2018-TLOU-Clair / GoWR / Deadlock / v165 | 7 gow2018 / 8 gowr / 15 deadlock / 20 hogwarts; ls the same (corrected by S0) | S17 (D1058) |
| STEAMTIMELINE_INTERFACE_V001 / V004 | S GoWR / v165, Deadlock | 4 gowr / 18 hogwarts; ls the same (corrected by S0) | S9 |
| STEAMUGC_INTERFACE_VERSION015 / 016 / 020 / 021 | S GoW 2018 / TLOU-Clair / GoWR / v165-Deadlock | 84 gow2018 / 86 tlou / 94 gowr / 99 hogwarts; ls the same. Deadlock's older 021 really stops at 96: 96–98 came without a new version (corrected by S0) | S11 |
| STEAMHTMLSURFACE_INTERFACE_VERSION_005 | S all modern | 38: hogwarts flat 1–37, slot 0 the destructor; ls 38 (S0: confirmed) | S16 (D1057) |
| STEAMHTTP_INTERFACE_VERSION003 | S all modern | 25: flat; ls 25 | S10 |
| STEAMINVENTORY_INTERFACE_V003 | S all modern | 38: flat; ls 38 | S12 |
| STEAMVIDEO_INTERFACE_V007 | S GoWR, v165, Deadlock | 4: flat; ls 4 (corrected by S0) | S9 |
| (object) ISteamMatchmakingServerFriendsResponse | MMS003 slot 16's argument | 3: v165 flat | S17 (D1058) |

Versions the current Linux client knows but no installed game uses (e.g.
SteamUser024, SteamMatchMakingServers004, SteamGameServer016, SteamClient022,
SteamNetworkingSocketsSerialized*): **not planned**. The evidence rule stays:
a version is added only from a shipped binary or a run that asks for it. The
client list in `docs/m11-evidence/steam-layer/steamclient-so-interface-versions.txt`
is from 2026-12-10; the client on disk changed since (2026-12-21, sha256 first
16 `e02b6ee230fa34ac`): S0 re-dumps it.

### What real games actually call (ranking input) [obs]

From `target/{witcher-steam,hog-work,gowr-work,clair-work,nier-work}/runs/*/*.log`
(lines "not bridged yet" and "has no layout"; counts are log lines):

| what | where | count |
|---|---|---|
| interface SteamInput007 NULL | Hogwarts 8, W3 1 | 9 |
| SteamUtils010 slot 13 (GetAPICallResult, anonymous) | Clair | 10 |
| SteamFriends015 slot 43 SetRichPresence | NieR | 3 |
| SteamUtils011 slot 0 GetSecondsSinceAppActive | W3 | 1 |
| SteamUser023 slot 21 RequestEncryptedAppTicket | W3 | 1 |
| SteamUser023 slot 14 GetAuthTicketForWebApi | GoWR (before D1013) | 1 |
| call result 154 (EncryptedAppTicketResponse_t) no layout | Hogwarts | 3 |
| callback 168 (GetTicketForWebApiResponse_t) no layout | GoWR | 19 |
| client-internal ids 1040011/15/44, 1100035/38, 1200002, 1270001/3/6/10/17/18/25 | all | — (no game registers them, D817) |

The handoff note's "six callback layouts" are not itemised in any file. The
runs show two SDK ids without a layout (154, 168; both have the same layout
on both sides [inf], so only the log line changes). The layouts that matter
are those whose packings differ (§6).

---

## 4. Per-method classification of every unbridged or anonymous slot

### 4.1 The rule

Each slot gets exactly one class, written as a `why=` tag on its line (S0
adds the tag to the description format, so `steam-gen --report` can count
classes and a test can refuse an unclassified line):

| class | meaning | conversion line |
|---|---|---|
| **F** | forward as is: integer, pointer, string, bool/u8/u16 arguments the client reads or writes in place (the guest lives in the host's address space, D89), result an integer | `forward` |
| **E:<kind>** | needs a conversion that exists: `sret-u64`, `sret-<n>`, `mem-<n>`, `bool`, `*-response`, `str` | `forward` with that kind |
| **N:C<k>** | needs a new conversion kind C1–C12 (§5) | the new kind |
| **U:Q<k>** | an account, social, purchase, installation or VAC choice for the user (§10); until answered the slot stays `unbridged` (logs, returns 0). Every answer is "forward" since D1051 | `unbridged`, then `forward` |
| **K** | kept out by rule, with the reason recorded (Windows answer, unusable on Linux, deprecated) | `refuse` or a fixed-answer line |

Signature words below are [ref] (check each against Valve's page before
writing it); slot numbers are [obs] (file or flat table) unless marked [inf].

### 4.2 ISteamUser (019, 021, 023; 017 for its anonymous slots)

Slots are 023's (v165 flat, all resolved); 021 and 019 are one lower from
`GetAuthSessionTicket` up only where the table says so — read each version's
own flat table.

| 023 slot | method | args [ref] | class |
|---|---|---|---|
| 3 | InitiateGameConnection_DEPRECATED | `ptr int int(CSteamID) int(u32 ip) u16 bool(secure)` | **U:Q11** (legacy, secure flag); recommend `refuse` |
| 4 | TerminateGameConnection_DEPRECATED | `int u16` | K (pairs with 3) → `refuse` |
| 5 | TrackAppUsageEvent | `int(CGameID) int str` (flat marks `sret`: check the disassembly) | K deprecated → `refuse` |
| 6 | GetUserDataFolder | `ptr int` → host path | **N:C3** (path-out, bool) |
| 7, 8 | Start/StopVoiceRecording | — | **U:Q4** (microphone) |
| 9 | GetAvailableVoice | `ptr ptr int` | U:Q4 |
| 10 | GetVoice | `bool ptr int ptr bool ptr int ptr int` (9 args) | U:Q4 |
| 11 | DecompressVoice | `ptr int ptr int ptr int` | F (pure) |
| 12 | GetVoiceOptimalSampleRate | — | F |
| 13 | GetAuthSessionTicket (023: + `const SteamNetworkingIdentity*`) | `ptr int ptr ptr` | F (021's is forwarded by D842); callback 163 |
| 15 | BeginAuthSession | `ptr int int` | F |
| 16 | EndAuthSession | `int` | F |
| 17 | CancelAuthTicket | `int` | F |
| 18 | UserHasLicenseForApp | `int int` | F |
| 19 | BIsBehindNAT | — | F |
| 20 | AdvertiseGame | `int u32 u16` | **U:Q5** (shown to friends) |
| 21 | RequestEncryptedAppTicket | `ptr int` | F (as SteamUser017's, D1028; **W3 calls it**) |
| 22 | GetEncryptedAppTicket | `ptr int ptr` | F |
| 23 | GetGameBadgeLevel | `int bool` | F |
| 24 | GetPlayerSteamLevel | — | F |
| 25 | RequestStoreAuthURL | `str` | F (call result 165) |
| 26–29 | BIsPhoneVerified, BIsTwoFactorEnabled, BIsPhoneIdentifying, BIsPhoneRequiringVerification | — | F |
| 30 | GetMarketEligibility | — | F (call result 166) |
| 31 | GetDurationControl | — | F (call result 167) |
| 32 | BSetDurationControlOnlineState | `int` | F (local play-time state) |

SteamUser021 differs only by slot 3 `InitiateGameConnection_DEPRECATED`
(same class) and 13 (already forwarded). SteamUser019: slots 0–28 as 021,
29–31 a margin (keep anonymous until a version count is known). SteamUser017's
anonymous 3–19, 22, 23: names from lsteamclient's 017 vtable [obs, S0], each
then takes the class of the same name above.

### 4.3 ISteamUtils (007, 009, 010, 011)

| 010 slot (011 slot) | method | class |
|---|---|---|
| 0, 1 (0, 1) | GetSecondsSinceAppActive, GetSecondsSinceComputerActive | F (**W3 calls 011's 0**) |
| 2 (2) | GetConnectedUniverse | F (already in 009/011) |
| 3 (3) | GetServerRealTime | F |
| 5, 6 (5, 6) | GetImageSize `int ptr ptr`, GetImageRGBA `int ptr int` | F |
| 7 (—) | GetCSERIPPort `ptr ptr` (anon. in 010; named in 009) | F |
| 8 (7) | GetCurrentBatteryPower | F |
| 10 (9) | SetOverlayNotificationPosition `int` | F |
| 13 (12) | GetAPICallResult `int ptr int int ptr` (010: anon.; gowr flat names it at 13 [obs]) | **N:C5** |
| 15 (14) | GetIPCCallCount | F |
| 17, 18 (16, 17) | IsOverlayEnabled, BOverlayNeedsPresent | **U:Q9** (overlay state) |
| 20 (19) | ShowGamepadTextInput `int int str u32 str` (anon. in 010) | U:Q9 |
| 21, 22 (20, 21) | GetEnteredGamepadTextLength, GetEnteredGamepadTextInput `ptr u32` | F |
| 24 (23) | IsSteamRunningInVR | F |
| 25 (24) | SetOverlayNotificationInset `int int` | F |
| 26 (25) | IsSteamInBigPictureMode | F |
| 27 (26) | StartVRDashboard | F |
| 28, 29 (27, 28) | IsVRHeadsetStreamingEnabled, SetVRHeadsetStreamingEnabled `bool` | F |
| 30 (29) | IsSteamChinaLauncher | F |
| 31 (30) | InitFilterText `u32` | F |
| 32 (31) | FilterText `int int str ptr u32` (anon. in 010) | F |
| 33 (32) | GetIPv6ConnectivityState `int` (anon. in 010) | F |
| 35 (33) | ShowFloatingGamepadTextInput `int int int int int` (anon. in 010) | U:Q9 |
| 36 (34) | SetGameLauncherMode `bool` | F |
| 37, 38 (35, 36) | DismissFloatingGamepadTextInput, DismissGamepadTextInput | F |
| — (38) | GetSteamHardwareDefaultConfig (args [ref], unchecked by D1028) | F after the signature is read |
| — (39) | IsRunningUnderProton | K: the Windows client's answer is false (D1028); keep the line, add `why=windows-answer` |

SteamUtils009: the same names one slot up from 7 as the file says; 13 is C5;
30–33 the margin. SteamUtils007: its 27 anonymous slots get names from
lsteamclient's 007 vtable (S0) and then the classes above.

### 4.4 ISteamApps (006, 008, 009)

| 008/009 slot | method | class |
|---|---|---|
| 12, 13 | InstallDLC, UninstallDLC `int` | **U:Q6** |
| 14 | RequestAppProofOfPurchaseKey `int` | U:Q6 (callback 1021) |
| 16 | MarkContentCorrupt `bool` | U:Q6 |
| 17 (006 only) | GetInstalledDepots `int ptr u32` | F after the signature check (008/009 forward it) |
| 18 | GetAppInstallDir `int ptr u32` → u32 bytes | **N:C3** (path-out, length) |
| 24 | RequestAllProofOfPurchaseKeys | U:Q6 |
| 32 | SetActiveBeta `str` | U:Q6 |
| 33, 34 (009) | SetGamePerformanceSetting, SetGameRenderResolution | F after [ref] gives the arguments (D1036 left them unchecked) |

### 4.5 ISteamFriends (015, 017, 018)

| 017 slot (018 slot) | method | class |
|---|---|---|
| 1 (gone) | SetPersonaName `str` | **U:Q3** (account write): `forward` (D1051) |
| 27 (26) | SetInGameVoiceSpeaking `int bool` | **U:Q1** (018 forwards it) |
| 28–31, 33 (27–30, 32) | ActivateGameOverlay* | U:Q1 |
| 32 (31) | SetPlayedWith `int` | U:Q1 |
| 43, 44 (41, 42) | SetRichPresence `str str`, ClearRichPresence | U:Q1 (**NieR calls 015's 43**) |
| 49 (47) | InviteUserToGame `int str` | **U:Q2** (message to a person) |
| 54, 55 (52, 53) | Join/LeaveClanChatRoom | U:Q2 |
| 58, 59 (56, 57) | SendClanChatMessage, GetClanChatMessage `int int ptr int ptr ptr` | U:Q2 |
| 62, 63 (60, 61) | Open/CloseClanChatWindowInSteam | U:Q2 |
| 64 (62) | SetListenForFriendsMessages `bool` | U:Q2 |
| 65, 66 (63, 64) | ReplyToFriendMessage, GetFriendMessage | U:Q2 |
| 73–75 (71–73) | overlay invite dialogs, RegisterProtocolInOverlayBrowser | U:Q1 |

SteamFriends015 has slots 0–71 of 017 (D1001); same classes.

### 4.6 ISteamUserStats (011, 012, 013)

| 012 slot (013) | method | class |
|---|---|---|
| 3 (2), linux=4 (3) | SetStatFloat `str f32` | **N:C1** (allowed: stats, D790) |
| 5 (4) | UpdateAvgRateStat `str f32 f64` | N:C1 |
| 8 (7) | ClearAchievement `str` | **U:Q7** (destructive) |
| 21 (20) | ResetAllStats `bool` | U:Q7 (destructive): `forward` (D1051) |
| 22 (21) | FindOrCreateLeaderboard `str int int` | U:Q7 |
| 30 (29) | GetDownloadedLeaderboardEntry `int(u64) int ptr(LeaderboardEntry_t) ptr int` | **N:C4** (LeaderboardEntry_t: u64 at 24 Windows, 20 Linux, D790) |
| 31 (30) | UploadLeaderboardScore `int int int ptr int` | U:Q7 |
| 32 (31) | AttachLeaderboardUGC `int int` | U:Q7 |

Call results of this interface (1102–1112) need layouts (S7, §6).

### 4.7 ISteamInput (005, 006, **007**) and ISteamController (006, 008)

| Input slot | method | class |
|---|---|---|
| 2 | SetInputActionManifestFilePath `str` (a Windows path) | **N:C2** (path-in) |
| 8 | EnableActionEventCallbacks `fnptr` | **N:C7** (action events) |
| 23 | GetGlyphPNGForActionOrigin `int int u32` → `const char *` host path | **N:C3** (host-path return) |
| 24 | GetGlyphSVGForActionOrigin `int u32` | N:C3 |
| 25 | GetGlyphForActionOrigin_Legacy `int` | N:C3 |
| 36 | ShowBindingPanel `int(u64)` | **U:Q8** (Steam's binding editor: a configuration write) |
| 41 | GetGlyphForXboxOrigin `int` | N:C3 |
| 47 (006, 007) | SetDualSenseTriggerEffect `int ptr(ScePadTriggerEffectParam)` | F if the struct is byte-only with no pointer [inf: check its size and members, see S1], else **N:C4** |

| Controller008 slot | method | class |
|---|---|---|
| 17, 30 | GetGlyphForActionOrigin, GetGlyphForXboxOrigin | N:C3 |
| 25 | ShowBindingPanel | U:Q8 |

SteamController006: 4 ShowBindingPanel (U:Q8), 29 GetGlyphForActionOrigin
(N:C3), anonymous 26, 27 = ShowDigitalActionOrigins / ShowAnalogActionOrigins
(`int int f32 f32 f32` [ref], deprecated overlay drawing) → **N:C1**.

### 4.8 ISteamRemoteStorage (014, 016), ISteamMatchmakingServers003

- RS 54 `UGCDownloadToLocation(int(u64) str int)`: **N:C2** (the location is a
  Windows path).
- RS016 56 `GetLocalFileChange`: today NULL for an absolute name (D915); with
  C3 it returns the converted DOS path instead (S5 amends D915).
- MMS003 16 `ServerFriends(u32 ip, u16 port, ISteamMatchmakingServerFriendsResponse*)`
  [inf: not on Valve's reference pages; arguments from the v165 flat
  wrapper's disassembly; confirmed in both clients by S17] → **N:C9** (a fifth
  response kind), S17 (D1058).

### 4.9 SteamClient (all versions)

- 7 `SetLocalIPBinding(const SteamIPAddress_t &, uint16)`: the file says
  `ptr int`; fix to `ptr u16` → F (a dedicated server binds before
  `CreateLocalUser`). **Corrected by S0 (2026-12-22) [obs]:** that is right
  for 020, 021 and 023; 014, 015 and 017 take the address as a `u32` by value.
- Anonymous deprecated slots (017: 19, 24, 31, 32; 020: 20, 25, 32, 33;
  021: 20, 30, 31; 023: 19, 28, 29; 014: 19–28, corrected by S0 from 19–33,
  as 014 has 29 slots): names from lsteamclient's vtables (S0). The
  `DEPRECATED_Set/Remove_SteamAPI_CPostAPIResultInProcess`
  pair (023's 28, 29) takes a function pointer: lsteamclient makes them no-ops
  (D787 "Behaviour read") → `refuse` with `why=deprecated` (D1038's tag).
  Accessors among 014's 19–28 → F (`interface:<n>`).

### 4.10 Interfaces with every slot anonymous or absent

One table per family is in the slice that does it (S9–S17), each slot from
the flat tables (§3). The default class of a slot in those families:

| family | F (reads, local actions) | N (conversion) | U (user's choice) |
|---|---|---|---|
| Screenshots | TriggerScreenshot, HookScreenshots `bool`, IsScreenshotsHooked, SetLocation, TagUser, TagPublishedFile, WriteScreenshot `ptr u32 int int` | AddScreenshotToLibrary, AddVRScreenshotToLibrary (C2 paths) | — (Q17: library is local) |
| ParentalSettings | all 6 | — | — |
| Video | GetVideoURL, IsBroadcasting, GetOPFSettings, GetOPFStringForApp | — | — |
| AppList | GetNumInstalledApps, GetInstalledApps, GetAppName, GetAppBuildId | GetAppInstallDir (C3) | — |
| Music | all but SetVolume | SetVolume `f32`, GetVolume → `f32` (C1) | — |
| MusicRemote | all | UpdateVolume `f32` (C1); SetPNGIcon_64x64, UpdateCurrentEntryCoverArt buffers F | Q18 |
| Timeline V001/V004 | most | float arguments (C1) | Q19 |
| HTTP | all 25 | callbacks 2101–2103 (C4/§6) | Q21 (probe only) |
| UGC | queries, item state, downloads, playtime | SteamUGCDetails_t (C4), SetItemContent/SetItemPreview/AddItemPreviewFile/UpdateItemPreviewFile/BInitWorkshopForGameServer (C2), GetItemInstallInfo (C3), overloads `linux=` | CreateItem, SubmitItemUpdate, DeleteItem, votes, favourites, subscribe, dependencies, ShowWorkshopEULA (Q13) |
| Inventory | GetResult*, GetAllItems, GetItemsByID, Serialize/DeserializeResult, LoadItemDefinitions, GetItemDefinition*, RequestPrices, GetItemsWithPrices, GetItemPrice, InspectItem | SetPropertyFloat (C1) | StartPurchase, GenerateItems, GrantPromoItems, AddPromoItem(s), ConsumeItem, ExchangeItems, TransferItemQuantity, TriggerItemDrop, TradeItems, Start/SubmitUpdateProperties, SendItemDropHeartbeat (Q14: all forwarded, D1050) |
| NetworkingUtils | GetRelayNetworkStatus (C4), ping location reads, GetLocalTimestamp, GetConfigValue(Info), IPAddr/Identity ToString/Parse | AllocateMessage (C8), SetDebugOutputFunction (C7), SetConfigValue / SetConfigValueStruct / IterateGenericEditableConfigValues with callback ids (C7) | InitRelayNetworkAccess (Q10) |
| NetworkingSockets | handles, names, user data, poll groups, CreateSocketPair, Get*Status (C4) | Receive* / SendMessages (C8), CreateFakeUDPPort (C6), RunCallbacks (C7 pump), option arrays (C7) | ConnectP2P, CreateListenSocketP2P, FakeIP, relay tickets, hosted dedicated server, certificates (Q10); ConnectP2PCustomSignaling / ReceivedP2PCustomSignal (K: the signaling object is called synchronously from the client's thread, §5 C9) |
| NetworkingMessages | GetSessionConnectionInfo (C4), Accept/Close* | ReceiveMessagesOnChannel (C8) | SendMessageToUser (Q10) |
| GameServer | §9 S15 | InitGameServer (C11), GetPublicIP `sret-20` (E), GetSteamID / CreateUnauthenticatedUserConnection `sret-u64` (E) | Q11 |
| GameServerStats | RequestUserStats, Get* | Get/SetUserStat overloads (C1, `linux=`) | Set*/Clear*/Store* for other players (Q11e) |
| HTMLSurface | all input and navigation | callbacks with pointers (§6), FileLoadDialogResponse (C2 array), destructor slot shift (`linux=`) | Q12 |
| Parties | reads | SteamPartyBeaconLocation_t (C4), GetBeaconLocationData's by-value 16-byte struct (C10) | CreateBeacon, JoinParty, OnReservationCompleted, ChangeNumOpenSlots, DestroyBeacon (Q16) |
| RemotePlay | session reads | GetInput (C4), SetMousePosition floats (C1) | BSendRemotePlayTogetherInvite, BStartRemotePlayTogether, ShowRemotePlayTogetherUI (Q16) |
| MatchGameSearch | — | — | all 14 (Q16: online matchmaking) |

### 4.11 Classification counts for the 278 unbridged + 334 anonymous (by S0's report)

**Corrected by S0 (2026-12-22):** `cargo xtask steam-gen --report` counts the
278 unbridged slots as F (forward) 125, N (convert) 34, U (user) 113 and
K (kept-out) 6. This replaces the estimate of F ≈ 175, N ≈ 60, U ≈ 80 and
K ≈ 15, which also covered part of the anonymous slots. The 334 anonymous
slots have no line and so no class: 237 are the ten D1001 all-anonymous
versions, classed in S9–S16; the other 97 are in versions that have named
slots too.

### 4.12 The legacy exports

The 28 `unbridged` exports (`Steam_BConnected`, `Steam_LogOn`, the 14
`Steam_GS*`, `Steam_CreateSteamPipe`, …) are the pre-interface API. No shipped
`steam_api64.dll` here imports them [inf: S0 checks each DLL's import of
`steamclient64.dll` (none: it loads by `LoadLibraryExW` and resolves
`CreateInterface` and the three callback exports only, D787)]. Keep them
`unbridged` (invariant 5); a game that calls one gets a log line.

---

## 5. New conversion kinds

Each kind: description syntax (generator), guest side, host side, lifetime,
threading, tests. All host code stays in `crates/steam`, `crates/steam-sys`,
`crates/steam-abi`; the only core change is C2/C3's generic path hook.

### C1. Float and double arguments and returns

- **Why:** SetStatFloat, UpdateAvgRateStat, GameServerStats setters,
  Controller006 origins, Music, MusicRemote, Timeline, Inventory
  SetPropertyFloat, RemotePlay SetMousePosition, HTML SetPageScaleFactor /
  SetDPIScalingFactor, NetworkingUtils' float config, Music GetVolume.
- **Syntax:** argument kinds `f32`, `f64`; return kind `f32` (and `f64` if a
  method needs it).
- **Generator** (`steamgen.rs`): `arg()`/`ret()` accept them; `render_thunks`
  types the parameter (`a2: f32`) so MSVC's position-based XMM passing is
  honoured by `extern "system"`; the thunk puts `f32::to_bits` / `f64::to_bits`
  in the block. `linux_slots` counts integer words and XMM words apart
  (System V: floats in `xmm0`–`xmm7` in order, overflow on the stack in
  argument order); refuse a method past 8 XMM or 14 words.
- **Host:** `linux_args` returns integer words, XMM words and stack words.
  `steam-sys` gains `call_method_fp(object, slot, ints, xmm, stack, ret)`: a
  small `global_asm!` trampoline that loads `rdi`… `r9`, `xmm0`–`xmm7`, copies
  the stack words, sets `al` to the XMM count, calls, and returns `rax`, `rdx`
  and `xmm0`. steam-sys is the D837 exception to D92 (`// SAFETY:` per block,
  one unsafe operation per block).
- **Guest return:** a thunk returning `f32` is generated with `-> f32`
  (MSVC returns it in `xmm0`).
- **Tests:** steam-sys calls real System V callees of mixed signatures
  (`(this, str, f32)`, `(this, str, f32, f64)`, `(this, i32, f32, f32, f32)`,
  9 floats, floats plus `mem-20`), as `a_struct_by_value_is_read_from_the_stack`
  does; generator: rendered thunk signatures; engine: `FakeHost` sees the bits.
- **Decision:** S4.

### C2. Guest path in (Windows path → host path)

- **Why:** SetInputActionManifestFilePath, UGCDownloadToLocation,
  CheckFileSignature (D788's bare-name rule), UGC content and preview folders,
  BInitWorkshopForGameServer, AddScreenshotToLibrary, HTML
  FileLoadDialogResponse.
- **Syntax:** argument kind `path-in` (replaces `path`; `path-in-array:<n>`
  for an array of `const char *` with count argument `n`).
- **Guest:** the thunk turns the UTF-8 name into an absolute DOS path on the
  calling thread with ntdll's `RtlGetFullPathName_U` (relative names resolve
  against the guest's current directory, which D788 §5 noted the client gets
  wrong today), and passes it UTF-16 in a thread-local buffer of 32767 units.
- **Core hook (generic, amends D837):** `runtime::extension::Call` gains
  `paths: &dyn PathMap`, a trait in `crates/runtime/src/extension.rs`:
  `fn host_path(&self, dos: &[u16]) -> Result<Vec<u8>, NtStatus>` and
  `fn dos_path(&self, host: &[u8]) -> Vec<u16>`. The runtime implements it over
  nt-layer's existing `Vfs::host_path` (D833; `normalize_absolute` for the
  name) and `Vfs::dos_path` (D833). No Steam word in the core. `codegraph_impact`
  on `Call` first (callers in §0.1).
- **Host:** the engine resolves the name, makes a NUL-terminated host string
  that lives for the call, and passes its address. A name that does not
  resolve (an unmapped drive, a device) makes the method return 0 with a
  once-per-method log line (Windows' answer for a bad path differs per method:
  each slice records the method's own).
- **Encoding:** Steam API strings are UTF-8 on both sides [ref: check the
  reference's wording for file names].
- **Tests:** runtime unit tests for the hook (C:, Z:, overlay System32,
  case folding, a missing tail component kept as given); engine tests with a
  fake `PathMap` (relative, `..`, too long, NULL, unresolvable).

### C3. Host path out (host path → guest DOS path)

- **Why:** Input/Controller glyphs (the Controller008 and SteamInput007 glyph
  slots the user asked about), GetUserDataFolder, GetAppInstallDir (Apps,
  AppList), UGC GetItemInstallInfo, RS GetLocalFileChange (absolute).
- **Syntax:** return kind `host-path` (a `const char *` the client returns);
  argument kind `path-out:<len-arg>` with the method's return rule in the
  return word: `bool` (GetUserDataFolder, GetItemInstallInfo) or `u32` (bytes
  written, GetAppInstallDir).
- **Host:** `path-out`: call Linux with a host buffer of
  `max(guest length, 4096)`, convert with `PathMap::dos_path`, encode UTF-8,
  write to the guest buffer if it fits with its NUL; otherwise the method's
  too-small answer (false, or 0 bytes) [ref per method]. `host-path`: convert
  the returned string; keep it in an engine-owned interning table (host bytes,
  never freed, keyed by the client's string; at most 4096 entries, past that
  NULL and a log line) and return the pointer; the guest reads it in place
  (D89), as the country string (D817).
- **What the game sees:** `Z:\home\…\Steam\tenfoot\resource\images\…\*.png`
  instead of `C:\Program Files (x86)\Steam\…` on Windows [inf]: the file is
  the same and opens through `Z:`. Recorded as a difference in S5's decision.
- **Tests:** conversion of a client path inside drive_c (C:), outside (Z:),
  interning returns the same pointer twice, buffer too small, NULL return.

### C4. Struct layouts for arguments (in, out, arrays)

- **Why:** LeaderboardEntry_t, SteamUGCDetails_t, SteamNetConnectionInfo_t,
  SteamNetConnectionRealTimeStatus_t (+ lane status array),
  SteamRelayNetworkStatus_t, SteamPartyBeaconLocation_t (arrays), RemotePlay
  input, possibly ScePadTriggerEffectParam.
- **Syntax:** a new line kind `struct <Name> <member>:<kind>[*<count>] ...`
  (the callback member kinds, plus `<StructName>` for a nested struct),
  computed by the existing `layout()` rule (Windows 8, Linux 4, `steamid`
  1-aligned); argument kinds `out:<Name>`, `in:<Name>`, `inout:<Name>`,
  `out:<Name>*<count-arg>`.
- **Host:** same layout → the pointer passes as is (no copy). Otherwise a host
  buffer of `linux_size * count` (count bounded, e.g. 4096 elements, else
  `Fault`), `in` converted Windows → Linux (`convert` gains its inverse),
  called, `out` converted Linux → Windows and written. NULL passes NULL.
  Pointer members (char * into client memory) are copied as values (D89).
- **Tests:** generator layouts (both packings, nested), round trip, count
  bounds, NULL, unwritable guest memory → `Fault`.

### C5. `api-call-result`: ISteamUtils::GetAPICallResult

- `GetAPICallResult(hCall, pCallback, cubCallback, iCallbackExpected,
  pbFailed)` is the per-object twin of `Steam_GetAPICallResult` (D788).
- **Syntax:** conversion `api-call-result`, return `bool`, args
  `int ptr int int ptr`.
- **Host:** factor `Engine::get_api_call_result` so both entry points share
  it: by the expected id's layout, either the guest buffer directly or a host
  buffer of the Linux size and the converted bytes written back.
- **Tests:** the existing call-result tests run through both entry points.

### C6. Interface objects without a version string, and their destruction

- **Why:** `CreateFakeUDPPort` returns `ISteamNetworkingFakeUDPPort *`;
  `DestroyFakeUDPPort` ends it.
- **Syntax:** return kind `object:<pseudo-version>` naming an interface line
  (`interface SteamNetworkingFakeUDPPort001 4`, the name lsteamclient uses
  [obs]); conversion flag `destroys-this` on the method that frees the object.
- **Host/guest:** the engine keeps the object like any other; after a
  `destroys-this` call it forgets it, and the guest frees its pool entry
  (`wrap`'s pool gains a free path, and grows from 256 if S14's tests need it).

### C7. More client-to-guest functions (generalising the warning hook)

- **Kinds** (new `client_call` kinds 3…):
  - `action-event`: `ISteamInput::EnableActionEventCallbacks(fn)`; each
    `SteamInputActionEvent_t` (InputHandle_t u64, event type, then a union of
    the analog/digital action handle and data [ref]) converted to the Windows
    layout (C4 table) and queued.
  - `net-debug`: `SetDebugOutputFunction(eDetailLevel, fn)`:
    `(ESteamNetworkingSocketsDebugOutputType, const char *)`, as the warning
    hook.
  - `net-callback-<n>`: the networking callbacks a game installs as config
    values of pointer type (ids 201–207 [ref]: connection status changed,
    authentication status, relay status, messages session request / failed,
    signaling (K), FakeIP result) through `SetConfigValue`,
    `SetConfigValueStruct` and the option arrays of `ConnectByIPAddress`,
    `CreateListenSocketIP`, `ConnectP2P`, `CreateListenSocketP2P`. The engine
    swaps the guest pointer for a host trampoline. **As built (D1052):** one
    trampoline per pair of a config value and a guest function, not a table per
    scope: the client works out the scope itself and calls the function that
    applies. The sockets interface as the scope is not forwarded.
- **Pump methods:** conversion flag `pump` on `ISteamInput::RunFrame`
  (Input 3), `ISteamNetworkingSockets::RunCallbacks`, and
  `ISteamUtils::RunFrame`: the guest thunk runs `run_client_calls()` after the
  forwarded call, on the same thread. On Windows the client calls these
  functions during that same call [inf: Valve's reference says the action
  event callback runs "within RunFrame or SteamAPI_RunCallbacks"; check]; here
  they run right after it, before the thunk returns.
- **Bounds:** 4096 queued records per kind, drops counted and logged as
  D788 does; a record whose guest function was cleared is skipped.
- **Tests:** steam-sys trampolines queue converted bytes; engine writes the
  records; generator refuses `fnptr` except in these kinds.

### C8. Networking messages (`SteamNetworkingMessage_t`)

**As built (D1053):** no wrapper. The struct has the same offsets on both sides, so
the game gets the client's own message with the guest DLL's two functions in it, and
there is no table and no bound. The game's own data is copied at the send, and its
free function runs then. What follows is the plan as it was.

The hard case: a received message carries **System V function pointers**
(`m_pfnFreeData`, `m_pfnRelease`) that the game calls directly through the
inline `Release()`; a sent message may carry the **game's** MSVC free function.

- **Layout:** members [ref]: `m_pData`, `m_cbSize`, `m_conn`,
  `m_identityPeer` (SteamNetworkingIdentity), `m_nConnUserData`,
  `m_usecTimeReceived`, `m_nMessageNumber`, `m_pfnFreeData`, `m_pfnRelease`,
  `m_nChannel`, `m_nFlags`, `m_nUserData`, `m_idxLane`. [obs to collect in S0]:
  the Windows offset of `m_pfnRelease` from the flat
  `SteamAPI_SteamNetworkingMessage_t_Release` in a v165 DLL; the sizes of
  `SteamNetworkingIdentity` and `SteamNetworkingIPAddr` from the flat
  `SteamAPI_SteamNetworkingIdentity_*` / `SteamAPI_SteamNetworkingIPAddr_*`
  helpers. A `struct` line (C4) describes it.
- **Receive** (`ReceiveMessagesOnConnection`, `ReceiveMessagesOnPollGroup`,
  `ReceiveMessagesOnChannel`, FakeUDPPort `ReceiveMessages`): argument kind
  `messages-out:<max-arg>`. The engine calls Linux with a host pointer array
  (max clamped to 256 per call: a game loops until 0, so fewer per call is
  visible only as more calls; recorded), then for each Linux message makes a
  **Windows wrapper** (host heap, 8-aligned, guest-writable): fields converted,
  `m_pData` = the Linux buffer (read in place, D89), `m_pfnFreeData` = NULL,
  `m_pfnRelease` = the guest DLL's `release_message`. Table: wrapper →
  Linux message.
- **Release:** `release_message(msg)` (`extern "system"`, in
  `guest-dlls/steamclient64/src/lib.rs`) makes a new op `RELEASE_MESSAGE`
  (11); the engine calls the Linux `m_pfnRelease` through steam-sys and frees
  the wrapper. An unknown pointer: logged once, nothing done. The guest DLL
  tells the host the address of `release_message` with a new op
  `GUEST_FUNCTIONS` (12) at its first `CreateInterface`.
- **Allocate** (`ISteamNetworkingUtils::AllocateMessage(cb)`, Utils slot 0):
  Linux allocation, wrapper with `m_pData` = its buffer, returned.
- **Send** (`SendMessages(n, msgs, results)`): argument kind
  `messages-in:<n-arg>`. Per wrapper: copy back the fields the game may set
  (`m_conn`, `m_identityPeer`, `m_nFlags`, `m_nChannel`, `m_nUserData`,
  `m_idxLane`, `m_cbSize`, `m_pData`). If the game replaced `m_pData` (its own
  buffer and its own `m_pfnFreeData`): copy the bytes into a fresh Linux
  allocation and queue a `free-data` client call (kind of C7) that the thunk
  (`pump`) runs before returning — the library owns the message after
  SendMessages, so the game's buffer is released at once rather than later
  [inf, acceptable: Valve says the free function runs "when the library is
  done"]. Wrappers are freed; Linux messages go to the client.
- **Plain sends** (`SendMessageToConnection`, `SendMessageToUser`) are F.
- **Bounds and threading:** at most 65536 live wrappers (past that the
  message is released on the host and not returned, logged). Release may come
  on any thread: the table sits under the engine lock. Wrappers of a pipe are
  freed at `BReleaseSteamPipe`.
- **Tests:** a `FakeHost` with fake Linux messages: receive, release, double
  release, allocate-send, send with game-owned data (the free call queued),
  bad pointers, bounds.

### C9. More response objects

- `ISteamMatchmakingServerFriendsResponse` (3 slots [obs] v165 flat:
  AddFriendToList, FriendsFailedToRespond, FriendsRefreshComplete; arguments
  from the flat wrappers' disassembly [inf]) as a fifth `Responder`, for
  MMS003 16.
- **Ruled out:** `ISteamNetworkingConnectionSignaling` and
  `ISteamNetworkingSignalingRecvContext`: the client calls them synchronously
  on its own thread and uses the result (`SendSignal` returns bool); guest code
  cannot run there (D788 runs guest functions only on a guest thread asking
  for callbacks). `ConnectP2PCustomSignaling` and `ReceivedP2PCustomSignal`
  stay `refuse` with `why=sync-guest-call`.

### C10. A 9–16-byte struct by value

`GetBeaconLocationData(SteamPartyBeaconLocation_t, …)` passes a 16-byte
struct by value: MSVC passes its address, System V two INTEGER registers [inf].
**Corrected by S0 (2026-12-22) [obs]:** the Linux struct is packed by 4, so
System V takes its **12 bytes on the stack**, not in registers. The method
needs the struct converted as well as moved.
`mem-<n>` covers 17–64 only; extend `mem-` to 9–16 with the register rule.
**Done by S17 (D1058)** as `mem:<Name>`, a described struct on the stack; the
register rule was not needed.

### C11. Game-server initialisation and policy

`ISteamGameServer::InitGameServer(unIP, usGamePort, usQueryPort, unFlags,
nGameAppId, pchVersionString)` (slot 0, no flat export [obs]) gets
conversion `gs-init`: it applies the user's answer to Q11a for the secure flag
(`k_unServerFlagSecure` [ref]); `SetAdvertiseServerActive(bool)` gets
`gs-advertise`, applying Q11c. Both log once what they did.

As built (D1054): neither exists. The answers are to forward, so both methods are
plain forwards, and the second is `social`.

### C12. Description bookkeeping

- `why=<tag>` on every `unbridged` and `refuse` line (tags: `q<k>`,
  `deprecated`, `windows-answer`, `sync-guest-call`, `needs-c<k>`,
  `unchecked-args`); `steam-gen --report` prints counts per interface and
  class; a generator test fails on an untagged line.
- An evidence test: for each interface version and its flat table
  (`docs/m11-evidence/steam-layer/flat-slot-versions.txt` maps a table and
  interface prefix to a version), every named slot's name agrees with the
  table (overloads by `linux=` excepted).

---

## 6. Callback and call-result layouts to add

Rule (D788, D915): add every callback a bridged interface can deliver, with
members [ref] and ids [inf] (the SDK numbering: base + offset, as lsteamclient
lists them, read for behaviour) until a run shows them. Those whose packings
**differ** need the converter; the others stop the "no layout" line and let
call results with the game's Windows size reach the client correctly. A call
result without a layout is passed with the guest's size today: when the sizes
differ the client may refuse it [inf] — the reason this matters.

"Differs" below is computed by the generator's rule from the [ref] members as
remembered here [inf]; the slice re-derives it from the page.

| slice | ids [inf] and structs (✱ = layouts differ) |
|---|---|
| S1 | 2801 SteamInputDeviceConnected_t, 2802 …Disconnected_t, 2803 SteamInputConfigurationLoaded_t ✱ (u32 then u64), 2804 SteamInputGamepadSlotChange_t ✱. **These reach games today in the Linux layout** whenever `EnableDeviceCallbacks` (already forwarded) is on. |
| S2 | User: 101 SteamServersConnected_t, 102 SteamServerConnectFailure_t, 103 SteamServersDisconnected_t, 113 ClientGameServerDeny_t, 117 IPCFailure_t, 125 LicensesUpdated_t, 143 ValidateAuthTicketResponse_t, 152 MicroTxnAuthorizationResponse_t ✱, **154 EncryptedAppTicketResponse_t** [obs id], 163 GetAuthSessionTicketResponse_t, 164 GameWebCallback_t, 165 StoreAuthURLResponse_t, 166 MarketEligibilityResponse_t, 167 DurationControl_t, **168 GetTicketForWebApiResponse_t** [obs id]. Friends: 331 GameOverlayActivated_t, 332 GameServerChangeRequested_t, 333 GameLobbyJoinRequested_t, 334 AvatarImageLoaded_t, 337 GameRichPresenceJoinRequested_t, 344–351 (follower, persona name, profile items). Utils: 701 IPCountry_t, 702 LowBatteryPower_t, 704 SteamShutdown_t, 714 GamepadTextInputDismissed_t, 736 AppResumingFromSuspend_t, 738 FloatingGamepadTextInputDismissed_t, 739 FilterTextDictionaryChanged_t. Apps: 1005 DlcInstalled_t, 1014 NewUrlLaunchParameters_t, 1021 AppProofOfPurchaseKeyResponse_t, 1023 FileDetailsResult_t ✱, 1030 TimedTrialStatus_t. |
| S7 | UserStats: 1102 UserStatsStored_t ✱ (trailing), 1103 UserAchievementStored_t ✱, 1104 LeaderboardFindResult_t ✱, 1105 LeaderboardScoresDownloaded_t ✱, 1106 LeaderboardScoreUploaded_t ✱, 1107 NumberOfCurrentPlayers_t, 1108 UserStatsUnloaded_t, 1109 UserAchievementIconFetched_t ✱, 1110 GlobalAchievementPercentagesReady_t ✱, 1111 LeaderboardUGCSet_t ✱, 1112 GlobalStatsReceived_t ✱. |
| S9 | 2301 ScreenshotReady_t, 2302 ScreenshotRequested_t; 4611 GetVideoURLResult_t, 4624 GetOPFSettingsResult_t; 5001 SteamParentalSettingsChanged_t; Music 4001–4002, MusicRemote 4101–4114; Timeline call results (event / game-phase recording exists ✱ u64 ids) |
| S10 | 2101 HTTPRequestCompleted_t ✱, 2102 HTTPRequestHeadersReceived_t ✱, 2103 HTTPRequestDataReceived_t ✱ |
| S11 | 3401 SteamUGCQueryCompleted_t ✱, 3402 SteamUGCRequestUGCDetailsResult_t ✱ (holds SteamUGCDetails_t), 3403 CreateItemResult_t ✱, 3404 SubmitItemUpdateResult_t ✱, 3405 ItemInstalled_t ✱, 3406 DownloadItemResult_t ✱, 3407–3418 and 3420 (favourites, votes, playtime, dependencies, delete, EULA; neither client knows 3419, D1049) |
| S12 | 4700 SteamInventoryResultReady_t, 4701 SteamInventoryFullUpdate_t, 4702 SteamInventoryDefinitionUpdate_t, 4703 SteamInventoryEligiblePromoItemDefIDs_t, 4704 SteamInventoryStartPurchaseResult_t ✱, 4705 SteamInventoryRequestPricesResult_t |
| S13–S14 | 1221 SteamNetConnectionStatusChangedCallback_t ✱ (SteamNetConnectionInfo_t holds an int64 after a 4-byte handle), 1222 SteamNetAuthenticationStatus_t, 1223 SteamNetworkingFakeIPResult_t, 1251 SteamNetworkingMessagesSessionRequest_t, 1252 SteamNetworkingMessagesSessionFailed_t (the same on both sides, D1052), 1281 SteamRelayNetworkStatus_t |
| S15 | 115 GSPolicyResponse_t, 201 GSClientApprove_t, 202 GSClientDeny_t, 203 GSClientKick_t, 206 GSClientAchievementStatus_t ✱, 207 GSGameplayStats_t, 208 GSClientGroupStatus_t, 209 GSReputation_t ✱, 210 AssociateWithClanResult_t, 211 ComputeNewPlayerCompatibilityResult_t, 1800 GSStatsReceived_t, 1801 GSStatsStored_t (101–103 and 143 shared with S2) |
| S16 | 4501–4516 and 4521–4527 (D1057) HTML_* (most hold `const char *` into the client: ✱ when a pointer follows a 4-byte browser handle; HTML_NeedsPaint_t's pixel pointer is read in place until the next RunFrame) |
| S17 | Parties 5301–5306 (JoinPartyCallback_t ✱, CreateBeaconCallback_t ✱, ReservationNotificationCallback_t, …), RemotePlay 5701–5704 (D1058). GameSearch 5201–5213: posted by neither client, not described |

---

## 7. Data the slices must gather first (S0)

All read-only, from files on this machine (no launches, no downloads):

1. Flat-slot tables with the reader of D1028 (`objdump -d` from each
   `SteamAPI_ISteam*` export to the first `jmp`/`call *disp(%reg)`, `sret`
   marked) for GoW 2018, TLOU, NieR's DLL, all of Clair's DLL, and Deadlock's
   UGC (its 96 vs v165's 99 lines). Committed as
   `docs/m11-evidence/steam-layer/<game>-flat-slots.txt`; the disassembly
   itself is not committed (Valve's code).
2. lsteamclient (Proton 11.0) vtable orders, read through its symbols, for
   the versions without flat exports: SteamClient014/015 rest, SteamUser017,
   SteamUtils007, SteamController006's two anonymous, SteamInput007 vs 006,
   SteamGameServer012/014/015 (slot 0 and 42–44), SteamNetworkingUtils004
   (its 25/26 slots), HTMLSurface's destructor slot. Recorded in the evidence
   README as D1028 did (names and order only).
3. The Windows offsets of `SteamNetworkingMessage_t::m_pfnRelease` and the
   sizes of `SteamNetworkingIdentity` / `SteamNetworkingIPAddr` from the flat
   helpers (§5 C8).
4. `steamclient-so-interface-versions.txt` re-dumped from the current
   `~/.steam/sdk64/steamclient.so`.
5. Which installed game imports or calls which accessor: the flat
   `SteamAPI_SteamX_vNNN` accessors present per DLL (§3 table, committed as
   `docs/m11-evidence/steam-layer/accessors.txt`).

---

## 8. Verification strategy

### 8.1 Unit tests (every slice)

- `crates/steam-abi/src/lib.rs`: `the_interfaces_of_d<n>` per slice, in the
  style of `the_interfaces_of_d1036` (slot counts, names at slots, same
  conversions as the older version by name, `linux=` slots).
- `crates/steam/src/tests.rs`: `…_are_bridged` per slice with `FakeHost` /
  `FakeMem` (arguments arrive as the table says, conversions, bad pointers →
  `Fault`, NULL, bounds, the Windows status for each `CallError`).
- `crates/steam-sys`: every new trampoline against a real System V callee.
- `xtask/src/steamgen.rs`: parser accepts/refuses the new syntax
  (`bad_descriptions_are_refused`), rendered thunks, layouts, the `why=`
  rule, the evidence-agreement test (C12).

### 8.2 A live guest probe against the real client (Spacewar, app 480)

New `tests/guest-progs/m11_steam_bridge.c`, run by a new manual mode
`cargo xtask steam-check --bridge` (skips like `steam-check`: no client, other
network namespace). It does **not** use a `steam_api64.dll`: it loads
`C:\Program Files (x86)\Steam\steamclient64.dll` (the bridge under `--steam`),
calls `CreateInterface` for each SteamClient version, `CreateSteamPipe`,
`ConnectToGlobalUser`, then `GetISteamGenericInterface` for every version the
file describes, and calls slots through the vtable with typed function
pointers. It pumps callbacks itself through `Steam_BGetCallback` /
`Steam_FreeLastCallback` / `Steam_GetAPICallResult`, as `steam_api64.dll`
does (D788 evidence), with `SteamAppId=480` and a `steam_appid.txt`.

It prints relations only, one named line per check, never an id, a name, a
count that identifies the account, or a path:

- `<version>: object yes|null` for every described version;
- reads: `utils.seconds-since-app-active: number`, `user.level: number`,
  `apps.install-dir: dos-path` (a C3 check: starts with `C:` or `Z:`),
  `input.glyph: dos-path`, `user.encrypted-ticket: call-result-ok`,
  `utils.get-api-call-result: same-as-export`;
- D915's, read-only (`mm.lobby-list` and `mm.lobby-data-count` are gone, D1058: any
  lobby method can make the client start the relay access): `net.p2p-session-state: done`,
  `servers.lan: refresh-complete`;
- networking with no relay and no account write: `sockets.pair: yes`
  (CreateSocketPair, a loopback pair inside the client), `sockets.send-receive:
  same-bytes` (SendMessages with an AllocateMessage'd message, then
  ReceiveMessagesOnConnection, Release: C8 end to end),
  `sockets.status-callback: windows-layout`;
- floats (only with the user's yes, Q20): `stats.set-float: stored`
  (Spacewar's own stats);
- HTTP (only with the user's yes, Q21): one GET to a public Valve endpoint,
  `http.completed: windows-layout`;
- game server (only with the user's yes, Q11d): `gs.local-user: yes`,
  `gs.init-insecure: yes`, `gs.logon-anonymous: connected`,
  `gs.advertise: refused` (per Q11c), `gs.logoff: done`.

The program is a manual check (CI has no Steam), like `steam-check`. Its
expected lines live in `xtask/src/steamcheck.rs` beside `EXPECTED`.

### 8.3 Targeted checks per slice (CLAUDE.md "Definition of done")

```sh
cargo xtask steam-gen && cargo xtask steam-gen --check
cargo test -p steam -p steam-abi -p steam-sys
cargo test -p xtask steamgen            # generator tests, the committed-files test
cargo clippy -p steam -p steam-abi -p steam-sys -p xtask -- -D warnings
cargo clippy --manifest-path guest-dlls/Cargo.toml --target x86_64-unknown-linux-gnu -- -D warnings
cargo fmt --check
cargo xtask check-lints
cargo xtask guest-dlls --release && cargo xtask check-guest-binaries && cargo xtask check-guest-unsafe
cargo xtask guest-progs                 # when the probe changes
cargo xtask decisions --index && cargo xtask decisions --check
cargo xtask api-status --check          # only if an export's status changes
cargo xtask steam-check && cargo xtask steam-check --bridge   # manual, with the client running
```

S5 also runs `cargo test -p runtime -p nt-layer` and
`cargo xtask check-nt-layer-deps`. A release guest DLL set is needed for
Denuvo titles (a debug set crashed Hogwarts early, r40).

### 8.4 Game launches

| game | script | allowed |
|---|---|---|
| The Witcher 3 (292030) | `target/witcher-steam/launch.sh <run> [secs]` (headless sway, private sink, `--steam`) | yes |
| God of War Ragnarök (2322010) | `target/gowr-work/launch.sh` or `launch-crypt.sh <run> [secs]` | yes (`--steam`; Proton's script only with a throwaway compatdata) |
| God of War (2018) (1593500) | `target/gow-work/` is **gone**; recreate a launcher from `witcher-steam/launch.sh` | yes |
| Hogwarts Legacy (990080, Denuvo) | `target/hog-work/launch.sh <run> [secs]` | **ask before each launch** |
| Clair Obscur (1903340) | `target/clair-work/launch.sh` | ask (not in the launch list; Cloud allowed) |
| NieR Replicant (1113560) | `target/nier-work/launch.sh` | ask |
| TLOU Part I | none | ask |
| Deadlock | never (VAC, online) | no |
| Spacewar (480) | `cargo xtask steam-check [--bridge]` | yes |

What a launch proves: the "not bridged" / "has no layout" lines for the slice's
versions are gone from `game.log`, and the game reaches the same screen as
before. Compare the log's bridge lines before and after (`grep` on logs is
allowed).

---

## 9. Slices

Order: what real games call first (S1–S3), then the conversions later slices
need (S4–S7), then the user's answers (S8, whenever they come), then breadth
by family (S9–S17). Each slice records one decision, numbered at the time
(the next free one; D1038 is free today, D1037 being the multiplayer decision), amending D787 and whatever else it
changes.

### S0. Evidence, `why=` tags, report, evidence test — D1038

- **What:** §7's data; C12 (`why=` tags on all 278 unbridged lines, the
  `--report`, the evidence-agreement test, `flat-slot-versions.txt`).
- **Files:** `docs/m11-evidence/steam-layer/*` (new tables, README section),
  `api/steam/interfaces.txt` (tags only), `xtask/src/steamgen.rs`.
- **Tests:** generator: tags parsed, untagged refused, report counts; the
  evidence test over the committed tables.
- **Verify:** no behaviour change: `steam-gen --check`, unit tests.
- **Decision:** the description's `why=` field and the evidence test
  (amends D787's description format).

### S1. SteamInput007 and Steam Input's callbacks — D1039

- **Interfaces:** `interface SteamInput007 48`. Slots 0–47 [obs]
  (hogwarts-flat-slots: the same names at the same slots as 006, `sret` at 17,
  21, 29). Before writing: (1) compare each 007 flat wrapper with 006's in
  GoWR's DLL instruction by instruction (argument registers, the hidden
  pointer) to find a signature change; (2) read lsteamclient's
  `winISteamInput_SteamInput007_vtable` order [obs] (symbol gap 48); (3) read
  Valve's ISteamInput page for any changed signature [ref]. If none differ:
  007 takes 006's conversions by name — 40 forwarded (action sets, layers,
  handles, `GetDigitalActionData` `sret-2`, `GetAnalogActionData` `sret-16`,
  `GetMotionData` `sret-40` (D817), origins, strings, haptics, LED, input
  types, gamepad indexes, Xbox origin translation, binding revision, Remote
  Play session id, session configuration settings, `BWaitForData`,
  `RunFrame`, `EnableDeviceCallbacks`), 8 unbridged with tags: 2 (C2), 8
  (C7), 23, 24, 25, 41 (C3), 36 (Q8), 47 (`SetDualSenseTriggerEffect`, below).
- **SetDualSenseTriggerEffect (006, 007):** check `ScePadTriggerEffectParam`:
  size and members [ref ISteamInput page; the struct is declared in Valve's
  DualSense header, which is SDK and **not** to be read]; lsteamclient's
  struct-conversion list (read for behaviour) shows whether it converts it.
  Byte-only and pointer-free → `forward void int ptr` (haptics act on the pad,
  D817). Otherwise wait for C4 (S7).
- **Callbacks:** 2801–2804 (§6), with SteamInputConfigurationLoaded_t and
  SteamInputGamepadSlotChange_t converted. Members [ref], ids [inf] until a
  run shows them.
- **Files:** `api/steam/interfaces.txt`, generated files, `steam-abi` and
  `steam` tests, `docs/status.md`, the decision.
- **Tests:** `the_interfaces_of_d1038` (48 slots, 006's conversions by name,
  sret slots), `steam_input_007_is_bridged`, layout tests for 2803/2804.
- **Verify:** W3 launch (allowed): `interface SteamInput007 is not bridged
  yet` gone, intro plays as `steam009-r1`. Hogwarts: ask first. Steam Input is
  active only for a Steam device (D817): no live action data is expected
  without one; the probe's `SteamInput007: object yes` and `input.init: yes`.

### S2. Plain forwards and the user/utils/apps/friends callbacks — D1040

- **Slots (all F from §4):** SteamUtils 007/009/010/011 reads and local
  actions (not C5, not Q9); SteamUser 019/021/023 auth, reads, encrypted app
  ticket (**W3's 023 slot 21**), `GetAuthSessionTicket` (023 slot 13),
  `DecompressVoice`, `GetVoiceOptimalSampleRate`; SteamUser017 and
  SteamUtils007 anonymous slots named (S0) and classed; SteamClient
  `SetLocalIPBinding` as `ptr u16`; SteamClient deprecated slots named
  (`refuse`, `why=deprecated`); 014's 19–33 accessors; Apps006
  GetInstalledDepots and Apps009 33/34 once their arguments are read;
  `IsRunningUnderProton` tagged `windows-answer`.
- **Callbacks:** S2's row of §6 (154 and 168 included).
- **Tests:** `the_interfaces_of_d1039`, `…_are_bridged` (argument kinds of
  each new forward, bool narrowing of `GetGameBadgeLevel` and
  `SetGameLauncherMode`), layouts.
- **Verify:** W3 (encrypted ticket and `GetSecondsSinceAppActive` lines gone);
  GoWR (`callback 168 has no layout` gone); probe lines for the reads.

### S3. `api-call-result` (ISteamUtils::GetAPICallResult) — D1041

- **Slots:** SteamUtils009 13, SteamUtils010 13 (named from gowr-flat-slots
  [obs], where D788 had only inferred it), SteamUtils011 12; C5.
- **Files:** `steamgen.rs` (conversion word), `steam-abi` (`Conv::ApiCallResult`),
  `crates/steam/src/lib.rs` (shared result path; `codegraph_impact` on
  `Engine::get_api_call_result`), tests.
- **Tests:** both entry points give the same converted bytes; a guest size
  that differs; NULL failed pointer.
- **Verify:** probe `utils.get-api-call-result: same-as-export`; Clair launch
  (**ask**): its 10 slot-13 lines gone.

### S4. Float and double arguments and returns (C1) — D1042

- **Slots:** UserStats 011/012/013 SetStatFloat, UpdateAvgRateStat (allowed);
  SteamController006 26, 27.
- **Files:** `steamgen.rs`, `steam-abi` (`Arg::F32`, `Arg::F64`, `Ret::F32`),
  `crates/steam/src/lib.rs` (`linux_args` split; `codegraph_impact` on it and
  on `Host::call`), `crates/steam/src/host.rs`, `crates/steam-sys/src/lib.rs`
  (trampoline), `guest-dlls/steamclient64/src/lib.rs` (`forward` takes the
  bits unchanged).
- **Tests:** §5 C1.
- **Verify:** probe `stats.set-float: stored` on Spacewar only after Q20's
  yes; otherwise unit tests only.

### S5. Paths both ways (C2, C3) — D1043 (amends D837, D788, D915, D817)

- **Core hook:** `PathMap` on `runtime::extension::Call` (§5 C2), implemented
  over `Vfs::host_path` / `Vfs::dos_path` (D833). `codegraph_impact` on `Call`,
  `extension::call`, and the `Extension` arm of `dispatch.rs` `local`.
- **Slots:** SteamInput 005/006/007 2 (path-in) and 23, 24, 25, 41
  (host-path); SteamController006 29, 008 17, 30 (host-path); SteamUser
  019/021/023 GetUserDataFolder (path-out bool); Apps 006/008/009
  GetAppInstallDir (path-out u32); RS014/016 UGCDownloadToLocation (path-in);
  RS016 GetLocalFileChange (absolute → host-path); SteamUtils
  CheckFileSignature (`path` → `path-in`).
- **Files:** `crates/runtime/src/extension.rs` (+ its tests),
  `crates/runtime/src/dispatch.rs` (passes the map), `crates/steam/*`,
  `crates/steam-abi`, `steamgen.rs`, guest `lib.rs` (`RtlGetFullPathName_U`
  import through `imports.rs`), `docs/abi.md` (the call's new field).
- **Tests:** §5 C2, C3; the existing `a_path_argument_must_be_a_bare_name`
  becomes the conversion test.
- **Verify:** probe `apps.install-dir: dos-path`, `input.glyph: dos-path`;
  W3 launch (no change expected), GoWR launch (its Input006 glyphs, if it
  asks).

### S6. Client-to-guest queues generalised, Steam Input action events (C7) — D1044

- **Slots:** SteamInput 005/006/007 8 `EnableActionEventCallbacks`; `pump`
  on Input 3 `RunFrame` and Utils `RunFrame`. The queue kinds of C7 are
  defined now; the networking kinds land in S13.
- **Files:** `steam-abi` (`client_call` kinds, `SteamInputActionEvent_t`
  layout), `steam-sys` (trampoline), `crates/steam` (records), guest
  `run_client_calls` (`codegraph_impact`: caller `Steam_BGetCallback`) and the
  thunk renderer (`pump`).
- **Tests:** §5 C7.
- **Verify:** unit tests; live only with a Steam Input device (none scripted,
  D817).

### S7. Struct layouts for arguments (C4), leaderboards, UserStats call results — D1045

- **Slots:** UserStats 011/012/013 GetDownloadedLeaderboardEntry
  (`out:LeaderboardEntry_t`); SetDualSenseTriggerEffect if S1 found a layout
  difference.
- **Callbacks:** S7's row of §6.
- **Tests:** §5 C4; a FakeHost leaderboard entry.
- **Verify:** probe: Spacewar's leaderboard "Feet Traveled" download and
  entry read (read-only) after FindLeaderboard.

### S8. The user's answers applied — D1046

Pure data once §10 Q1–Q9, Q13, Q14 are answered: each U slot becomes
`forward` or `refuse`. Expected (recommendations): Friends 015/017 aligned
with 018 (NieR's SetRichPresence), messages kept refused, SetPersonaName
refused, voice per Q4, AdvertiseGame per Q5, Apps per Q6, UserStats
destructive refused and leaderboard writes per Q7, ShowBindingPanel per Q8,
overlay state per Q9. Verify: NieR (ask) for rich presence; probe lines.
Done so in D1046, but for the messages, which are forwarded (Q2). D1051 then
forwarded the rest of it (S12b).

### S9. Small interfaces — D1047

Screenshots003, ParentalSettings001, Video V002 and V007, AppList001 (C3 for
GetAppInstallDir), Music001 (C1), MusicRemote001 (C1; Q18), Timeline V001 and
V004 (C1; Q19). Slots from the flat tables (§3); every slot classed (§4.10).
Callbacks: S9's row. Verify: probe objects and reads; GoWR asks Timeline V001
and Video V007 only if it calls their accessors (check the log).

### S10. ISteamHTTP 002 and 003 — D1048

All 25 slots F (handles u32, strings, buffers; `SetHTTPRequestRawPostBody`
and body reads are buffers; `SetHTTPRequestRequiresVerifiedCertificate` bool;
`SetHTTPRequestContextValue` u64). Callbacks 2101–2103 converted. Verify:
probe GET after Q21's yes.

### S11. ISteamUGC 010, 015, 016, 020, 021 — D1049

- Slots from each DLL's flat table (S0); C++ overloads
  (`CreateQueryAllUGCRequest` page/cursor, `GetQueryUGCKeyValueTag`
  index/key, possibly `SetItemTags`) need `linux=` (D790's rule: MSVC groups
  an overload set at its first declaration, Itanium keeps declaration order;
  read lsteamclient's Windows vtable for MSVC order and its parameter structs
  for declaration order).
- C4 `SteamUGCDetails_t` (GetQueryUGCResult, 3402); C2 SetItemContent,
  SetItemPreview, AddItemPreviewFile, UpdateItemPreviewFile,
  BInitWorkshopForGameServer; C3 GetItemInstallInfo (folder) and the
  `uint64 *` size out.
- Writes per Q13: forwarded, with the C2 file names, since D1051 (S12b). D1049
  had refused them.
- Callbacks: S11's row.
- Verify: probe `ugc.query`, `ugc.older-result` and `ugc.subscribed` (a public
  Workshop query for app 480, read only).

### S12. ISteamInventory V002, V003 — D1050

Every method F, writes and purchases too (Q14); SteamItemDetails_t has the same
layout on both sides; the four SetProperty overloads need `linux=`, and
SetPropertyFloat is C1. Callbacks S12's row; only 4704 differs. Verify: probe
`inventory.all-items`, `inventory.definitions` and `inventory.prices`, reads only
(the test account has no Spacewar item, and the client gives app 480 no
definitions and no prices).

### S12b. Nothing is refused for what it does — D1051

Q3, Q6, Q7 and Q13 answered again: the 157 lines that D1046 and D1049 refused
are forwarded. `refuse` stays for a technical reason alone (deprecated, or it
would destroy objects the bridge holds). The probe makes none of these calls.

### S13. ISteamNetworkingUtils004, unversioned objects, networking callbacks (C6, C7) — D1052

- Utils004 slots 0–24/25 (S0 fixes the count): AllocateMessage (C8, landing
  with S14; refuse until then), relay status (C4), ping location, timestamps,
  config get/set with callback values (C7 `net-callback-*`),
  SetDebugOutputFunction (C7 `net-debug`), IPAddr/Identity helpers (F, after
  S0's sizes).
- `InitRelayNetworkAccess`: Q10.
- C6 machinery (`object:`, `destroys-this`, guest pool free): moved to S14,
  its first user (D1052).
- Callbacks 1221, 1222, 1223, 1281 (C4 structs), and 1251 and 1252, which are
  config values too.
- Done (D1052): AllocateMessage is `unbridged why=needs-c8`. SetConfigValueStruct
  and InitRelayNetworkAccess are no slots of their own, but inline wrappers
  over 16 and 7. S14 marks `RunCallbacks` with `pump=net-callbacks` and walks
  the option arrays with `Engine::net_function`.
- Verify: probe `netutils.*` (local reads).

### S14. ISteamNetworkingSockets 011/012/013, Messages002, FakeUDPPort001 (C8) — D1053

- Every slot of the three Sockets versions from their flat tables; handles
  u32 F; `SteamNetworkingIPAddr` and `SteamNetworkingIdentity` by reference F
  (layouts from S0; C4 if they differ); GetConnectionInfo,
  GetConnectionRealTimeStatus, GetDetailedConnectionStatus (C4 / buffer);
  Receive*/SendMessages (C8); CreateFakeUDPPort (C6); RunCallbacks (`pump`);
  option arrays (C7); custom signaling `refuse` (C9).
- P2P, FakeIP, hosted dedicated servers, relay tickets, certificates: Q10
  (as Networking006 was bridged "as Steam does", recommend the same).
- Messages002: ReceiveMessagesOnChannel (C8), SendMessageToUser (F, Q10),
  sessions; callbacks 1251, 1252.
- Verify: probe `sockets.pair`, `sockets.send-receive`,
  `sockets.status-callback` (loopback only: no relay, no account write).
- Done (D1053): all but the two custom signaling methods of each version. The
  probe has six `sockets.*` lines, and does not ask for Messages002, whose
  first use starts the relay network. No live run reached a fake UDP port,
  `ISteamNetworkingMessages`, P2P or a hosted server.

### S15. The game-server interfaces — D1054

Scope (in, by the user's 2026-12-22 word): SteamGameServer012/014/015,
SteamGameServerStats001, and the game server's own instances of the client
interfaces.

- **How a game's server reaches them [inf, to confirm by disassembling
  `SteamInternal_GameServer_Init_V2` in a v165 DLL]:** `SteamGameServer_Init`
  loads `steamclient64.dll` as `SteamAPI_Init` does (same registry checks),
  `CreateInterface("SteamClient0xx")`, `CreateSteamPipe` (a **second pipe**),
  `CreateLocalUser(&pipe, k_EAccountTypeGameServer)` (a **second
  HSteamUser**), `GetISteamGameServer(user, pipe, "SteamGameServer015")`, then
  `InitGameServer` (slot 0), then the "GameServer" accessors through the same
  client calls with the server's user and pipe: SteamGameServerUtils = a
  SteamUtils version on the server pipe, SteamGameServerNetworking =
  SteamNetworking006, …Stats = SteamGameServerStats001, …HTTP, …Inventory,
  …UGC, …NetworkingSockets/Messages/Utils (the `SteamAPI_SteamGameServer*_v*`
  accessors in §3's strings). `SteamGameServer_RunCallbacks` pumps the server
  pipe through `Steam_BGetCallback`.
- **What the bridge needs:** the versions described (S0's flat tables, slot 0
  `InitGameServer` from lsteamclient's order); `CreateLocalUser`,
  `ReleaseUser`, `BReleaseSteamPipe` are already forwarded; the engine keeps
  objects per client address, so the server's objects are distinct; the
  callback pending buffer is per pipe already. Nothing else changes for the
  server variants of S2–S14's interfaces: they are the same versions on
  another pipe.
- **Slots (015, v165 flat 1–41):** SetProduct, SetGameDescription, SetModDir,
  SetDedicatedServer (bool), LogOn (str token), LogOnAnonymous, LogOff,
  BLoggedOn, BSecure, GetSteamID (`sret-u64`), WasRestartRequested,
  SetMaxPlayerCount, SetBotPlayerCount, SetServerName, SetMapName,
  SetPasswordProtected (bool), SetSpectatorPort (u16), SetSpectatorServerName,
  ClearAllKeyValues, SetKeyValue, SetGameTags, SetGameData, SetRegion — F;
  SetAdvertiseServerActive — C11 per Q11c; GetAuthSessionTicket (ptr int ptr
  ptr), BeginAuthSession, EndAuthSession, CancelAuthTicket,
  UserHasLicenseForApp, RequestUserGroupStatus, GetGameplayStats,
  GetServerReputation — F; GetPublicIP — `sret-20` (SteamIPAddress_t, D915's
  20 bytes); HandleIncomingPacket, GetNextOutgoingPacket (buffers, the shared
  query socket) — F; AssociateWithClan — Q11f; ComputeNewPlayerCompatibility —
  F; SendUserConnectAndAuthenticate_DEPRECATED, SendUserDisconnect_DEPRECATED
  — F (local server bookkeeping) [ref]; CreateUnauthenticatedUserConnection —
  `sret-u64`; BUpdateUserData — F; slot 0 InitGameServer — C11 per Q11a.
- **GameServerStats001 (10):** RequestUserStats (call result 1800), the
  Get*/Set* user stat overloads (C1, `linux=`), Get/Set/ClearUserAchievement,
  StoreUserStats (1801) — writes per Q11e.
- **VAC and the ban-free rule:** the features that touch VAC are the secure
  flag of `InitGameServer` (`k_unServerFlagSecure`, eServerModeAuthentication
  AndSecure), `BSecure`, `GSPolicyResponse_t.m_bSecure`, and the deprecated
  client `InitiateGameConnection_DEPRECATED(..., bSecure)`. A secure server
  makes connecting clients load VAC [inf]. The user's answer (Q11a, 2026-12-22):
  forward a secure `InitGameServer` as Windows Steam does; anonymous and
  insecure servers are forwarded as well.
- **Login:** `LogOnAnonymous` and `LogOn(token)` forwarded (the token is the
  game's own Game Server Login Token); a server is published to the master
  server list only by `SetAdvertiseServerActive(true)` (Q11c).
- **Callbacks:** S15's row of §6, plus 101–103 and 143 (S2).
- **Legacy exports:** the 14 `Steam_GS*` exports stay unbridged (§4.12).
- **Tests:** `the_interfaces_of_d1052`, C11 policy tests (secure flag
  refused/kept per answer), a FakeHost server pipe with its own callbacks.
- **Verify:** probe game-server lines after Q11d's yes (an anonymous,
  insecure, unadvertised server for app 480, logged off at once). No game here
  is known to start a server in single player; GoWR/W3 runs confirm nothing
  regressed.
- Done (D1054): every slot forwarded. Corrections to the above: a server's
  pipe comes from `CreateLocalUser`, without `CreateSteamPipe`; the interface
  comes from `GetISteamGenericInterface` in v165; and the second pipe did need
  changes: the release of a pipe frees its objects, and only the `RunFrame`
  methods run the server browser's answers. The probe has seven `gs.*` lines. No
  game was launched.

### S16. ISteamHTMLSurface 004, 005 — D1057 (gated by Q12)

- MSVC puts the virtual destructor at slot 0 (one slot); Itanium has two
  destructor slots, so every Linux slot is one higher [inf: check with
  lsteamclient's handling] → `linux=<slot+1>` on every line.
- All browser calls F (handles u32, strings, ints; mouse/key enums; bools);
  SetPageScaleFactor, SetDPIScalingFactor C1; FileLoadDialogResponse C2 array;
  AllowStartRequest, JSDialogResponse bool.
- Callbacks 4501–4524 (pointers into client memory, read in place; the paint
  buffer valid until the next callback).
- Verify: probe creates a browser on `about:blank`, gets HTML_BrowserReady and
  one NeedsPaint, removes it (no navigation to the network).
- Done (D1057): every slot forwarded but the destructor, which frees an object the
  client still holds. Corrections to the above: 004 has 37 slots; the callbacks run
  to 4527; the paint buffer lives until the next `RunFrame`. Two things the plan
  did not have: native key codes are X11 keysyms on Linux, and the client asks the
  game's own function before five callbacks, so that function's answers now reach
  it. The probe has five `html.*` lines. No game was launched.

### S17. Parties, RemotePlay, GameSearch, ServerFriends — D1058

Parties002 reads, C4/C10 beacon locations, writes per Q16; RemotePlay
001–004 session reads, GetInput (C4), mouse (C1), invites per Q16;
MatchGameSearch001 per Q16 (all forward, D1037);
MMS003 16 ServerFriends with the C9 responder once its arguments are read
from the v165 flat wrappers. Verify: probe objects and session counts (0).

Done (D1058): every slot forwarded. Corrections to the above: the game search's 14
methods are `return 9` in both clients, which post none of its callbacks;
`SteamPartyBeaconLocation_t` is 12 bytes on Linux and goes on the stack, converted
(C10's `mem-` for 9 to 16 bytes in registers was not needed: `mem:<Name>`); Remote
Play has a fourth callback, 5704. The slice also found that every lobby method can
start the relay access, and took the probe's two out. The probe has the lines `parties.read`
and `remoteplay.sessions`. No game was launched.

### S18. Close-out (no new decision unless one is needed)

- `docs/abi.md` ("M11 steamclient64.dll's call": ops 11, 12, client-call
  kinds, the `PathMap` field), `docs/status.md` "Implemented" (one entry per
  slice with its D number), the evidence README.
- `cargo xtask steam-check` and `--bridge` pass; W3 and GoWR launches clean of
  bridge lines for asked versions.
- `cargo xtask ci --release --without-math-reference` once; read its exit and
  `FAILED`; then ask the user before pushing.

---

## 10. Open questions for the user

**All answered on 2026-12-22.** The user accepted every recommendation except the multiplayer ones, which are all forward (D1037): Q2, Q4, Q5, Q10, Q11a, Q11c, Q11e, Q11f and Q16. The last column now holds the answer. S8 applies them and records them in its decision.

Each with options and a recommendation. Until answered, the slots stay
`unbridged` (they log and return 0, as today).

| # | question | options | recommendation |
|---|---|---|---|
| Q1 | Align SteamFriends015/017 with 018 (overlay activations, rich presence, SetPlayedWith, voice speaking)? NieR calls 015's SetRichPresence. | a) align; b) keep D808's rule for old versions | **decided: a, align** (recommendation accepted) |
| Q2 | Invites, clan chat, friend messages, Steam chat windows (all versions) | — | **decided: forward** (D1037) |
| Q3 | SetPersonaName (015/017) | a) refuse; b) forward | **decided: forward** (b, the user, 2026-12-22, D1051; it replaces the first answer, "refuse"): a game makes the call because the player did something, Windows blocks none, compatibility comes first, and minwine is no sandbox (D89). The probe never makes it |
| Q4 | Voice recording through the Linux client (Start/StopVoiceRecording, GetAvailableVoice, GetVoice) | a) forward; b) refuse | **decided: forward** (voice chat is multiplayer, D1037) |
| Q5 | AdvertiseGame (tells friends which server you play on) | — | **decided: forward** (D1037) |
| Q6 | Apps: InstallDLC / UninstallDLC; MarkContentCorrupt; SetActiveBeta; proof-of-purchase keys | per method | **decided: forward all** (the user, 2026-12-22, D1051; it replaces the first answer, which refused MarkContentCorrupt and SetActiveBeta), for Q3's reason. The probe never makes these two |
| Q7 | UserStats: ClearAchievement, ResetAllStats; FindOrCreateLeaderboard, UploadLeaderboardScore, AttachLeaderboardUGC | per group | **decided: forward all** (the user, 2026-12-22, D1051; it replaces the first answer, which refused ClearAchievement and ResetAllStats), for Q3's reason. The probe never makes these two |
| Q8 | ShowBindingPanel (Input/Controller) | a) forward; b) refuse | **decided: forward** (recommendation accepted) |
| Q9 | Overlay state and overlay UI: IsOverlayEnabled, BOverlayNeedsPresent, Show(Floating)GamepadTextInput | a) forward the client's answers; b) answer "no overlay" (the overlay is not drawn in minwine's windows, D817) | **decided: forward the client's answers** (recommendation accepted) |
| Q10 | Networking through Steam's relay (SteamNetworkingSockets P2P, Messages, FakeIP, InitRelayNetworkAccess, hosted dedicated servers) | — | **decided: forward** (D1037); live tests stay loopback |
| Q11a | Game server secure (VAC) flag at InitGameServer | a) refuse a secure init; b) clear the flag and run insecure; c) forward | **decided: forward** (c): a secure InitGameServer goes to the client as on Windows (multiplayer, D1037; the user, 2026-12-22). Record it in the S8/S15 decision, amending D1037, which still lists Q11a as open |
| Q11b | LogOn(token) and LogOnAnonymous | a) forward both; b) anonymous only | **decided: forward both** (recommendation accepted) |
| Q11c | SetAdvertiseServerActive(true): publish to Steam's master server list | — | **decided: forward** (D1037); the probe never publishes |
| Q11d | May the probe log an anonymous, insecure, unadvertised server in for app 480, then log off? | yes/no | **decided: yes** (recommendation accepted) |
| Q11e | GameServerStats writes for players on the server (Set/Clear/Store user stats and achievements) | — | **decided: forward** (D1037; a server's normal job for its players) |
| Q11f | AssociateWithClan | refuse / forward | **decided: forward** (a server joining its clan is multiplayer, D1037) |
| Q12 | ISteamHTMLSurface in scope? (no game here calls it; the Linux client's browser renders frames the game draws) | yes / later / no | **decided: yes, last (S16)** (recommendation accepted) |
| Q13 | Workshop (UGC) writes: CreateItem, SubmitItemUpdate, DeleteItem, Subscribe/Unsubscribe, votes, favourites, dependencies, ShowWorkshopEULA, playtime tracking | per group | **decided: forward all** (the user, 2026-12-22, D1051; it replaces the first answer, which asked per game for publishing, deleting, votes and favourites), for Q3's reason. The probe never makes one of those |
| Q14 | Inventory writes and purchases: StartPurchase, GenerateItems, GrantPromoItems, AddPromoItem(s), ConsumeItem, ExchangeItems, TransferItemQuantity, TriggerItemDrop, TradeItems, property updates, SendItemDropHeartbeat | a) refuse all; b) forward all but StartPurchase; c) forward | **decided: forward all** (c, the user, 2026-12-22, D1050; it replaces the first answer, "refuse all"): a game makes these calls as on Windows, compatibility comes first, and minwine is no sandbox (D89). The probe never makes one |
| Q15 | — (MicroTxn has no method, only callback 152: layout added, nothing to decide) | | |
| Q16 | Parties (CreateBeacon, JoinParty), Remote Play Together invites, MatchGameSearch | — | **decided: forward** (D1037) |
| Q17 | Screenshots into the user's Steam library (WriteScreenshot, AddScreenshotToLibrary, TriggerScreenshot) | forward / refuse | **decided: forward** (recommendation accepted) |
| Q18 | MusicRemote (the game registers as a Steam Music remote) | forward / refuse | **decided: forward** (recommendation accepted) |
| Q19 | Timeline markers in Steam's game recording | forward / refuse | **decided: forward** (recommendation accepted) |
| Q20 | Probe writes Spacewar's own stats (SetStatFloat, StoreStats) to test C1 live | yes / no | **decided: yes** (recommendation accepted) |
| Q21 | Probe sends one HTTP GET through the client to a public Valve endpoint | yes / no | **decided: yes** (recommendation accepted) |
| Q22 | Versions the Linux client knows but no game here uses | add / wait | **decided: wait** (recommendation accepted) |

---

## 11. Counts (at `2f6a1f26`)

- In the file: **45** interface versions, **1559** vtable slots: **947**
  bridged (930 `forward` + 17 special), **278** `unbridged`, **0** `refuse`,
  **334** anonymous (237 of them in the ten all-anonymous D1001 versions);
  41 exports (7 bridge, 6 stub, 28 unbridged); 44 callback layouts.
- Absent from the file but in shipped binaries here: **27** versions (one of
  them, SteamInput007, asked by two games) and one response object;
  **933** more slots (corrected by S0; the estimate was ≈ 820), and one more
  that S14 found: SteamNetworkingSockets011's 46th, CreateFakeUDPPort.
- Asked by games and still missing [obs]: SteamInput007 (W3, Hogwarts);
  SteamUtils010 slot 13 (Clair); SteamUser023 slot 21 (W3); SteamUtils011
  slot 0 (W3); SteamFriends015 slot 43 (NieR); layouts 154, 168.
