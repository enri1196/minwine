# D1028. M11: Hogwarts Legacy's Steam set: SteamUtils011, SteamClient015, STEAMAPPS_INTERFACE_VERSION006, the encrypted app ticket, and SteamPath (amends D787, D790, D900)

- **Status:** active
- **Recorded:** 2026-12-21
- **Milestone:** M11
- **Amended by:** D1040
- **Superseded by:** —

The Steam bridge carries what Hogwarts Legacy (app 990080, Steamworks
v165, Denuvo) asks for on its way into the game, and the `steam.exe` helper
writes two more values of the client's own key. All of it is in
`api/steam/interfaces.txt`, regenerated with `cargo xtask steam-gen`, and
in `guest-dlls/steam-helper`:

1. **SteamUtils011** (40 slots). The game's `steam_api64.dll` asks for it
   through `GetISteamGenericInterface` and fails `SteamAPI_Init` without
   it ("Unable to initialize SteamAPI"). The slots come from that DLL's 39
   flat exports, all resolved
   (`docs/m11-evidence/steam-layer/hogwarts-flat-slots.txt`), and slot 13,
   `RunFrame`, from its `SteamAPI_RunCallbacks` path (`0x13b40747e`).
   Against SteamUtils010, slot 7 is gone (010's 8 to 34 are 7 to 33 here),
   `IsSteamRunningOnSteamDeck` is gone, and `IsRunningOnSteamHardware`,
   `GetSteamHardwareDefaultConfig` and `IsRunningUnderProton` are new at 37
   to 39. The conversions are 010's for the same name.
   `GetConnectedUniverse` is forwarded, as SteamUtils009's is, and
   `IsRunningOnSteamHardware`, as 010's `IsSteamRunningOnSteamDeck` is.
   `IsRunningUnderProton` stays unbridged: it returns false, the Windows
   client's answer.
2. **SteamClient015** (30 slots) and **STEAMAPPS_INTERFACE_VERSION006**
   (22 slots). The game's executable asks `steamclient64.dll` for
   SteamClient015 after `SteamAPI_Init`, then for SteamUser017 and
   STEAMAPPS_INTERFACE_VERSION006 through it (observed under minwine).
   No DLL on disk has their flat exports. SteamClient015's slots 0 to 18
   are those that SteamClient014, 017, 021 and 023 share. The slot order
   of both comes from the vtables in Proton 11.0's `lsteamclient.dll`,
   read through its symbols for behaviour only (as D790 read
   lsteamclient). STEAMAPPS_INTERFACE_VERSION006 names the same 22 methods
   in the same order as 008's slots 0 to 21, so it takes 008's conversions.
   The one exception is `GetInstalledDepots`, whose arguments in this
   version were not checked; it stays unbridged.
3. **SteamUser017's `RequestEncryptedAppTicket` (20) and
   `GetEncryptedAppTicket` (21)** are forwarded (`u64 ptr int` and
   `bool ptr int ptr`, from Valve's public API reference). The slots come
   from lsteamclient's SteamUser017 vtable. The executable requests a
   ticket, polls its callbacks until the call result arrives (154,
   `EncryptedAppTicketResponse_t`, one 4-byte member, so the Linux layout
   is Windows'), then reads the ticket. The ticket is the user's own Linux
   client's, issued for the logged-in account. minwine never builds or
   alters one, as D790 said of the app ownership ticket.
4. **`SteamPath` and `SteamExe` in `HKCU\Software\Valve\Steam`.** The
   helper writes them while the Linux client runs, with `ActiveProcess`
   and the rest of D900. The values are the client's folder and its
   `steam.exe`, spelled as the Windows client spells them: lower case, `/`
   for `\` (`c:/program files (x86)/steam`). That spelling is **inferred**,
   from what is widely reported of Windows installs; it was not observed
   natively here. Proton writes the same values with `\` and the
   installer's case. Without `SteamPath`, the executable faults
   (`0xC0000005`, `rcx` = -1) right after querying it.

**Observed vs inferred.** Observed under minwine (runs r30 to r35 in
`target/hog-work/runs/`, not committed): the versions and the order of the
calls, the faulting `SteamPath` query, the ticket request, its call result
and the read, and the DLC queries after it. Observed in files: the flat
export slots and lsteamclient's vtables. Inferred: the Windows client's
spelling of `SteamPath` and `SteamExe`, and that the Linux client's
answers (ticket, DLC data, languages) are what the Windows client would
give for the same account.

**Where the game stops now.** In the first run with all of this (r34),
the executable gets the ticket, queries its DLCs, makes its WinHTTP
requests and writes its files. It then shuts down its Steam pipe
(`ReleaseUser`, `BReleaseSteamPipe`, `BShutdownIfAllPipesClosed`), unloads
five DLLs, scans its address space and faults at
`HogwartsLegacy.exe+0x150E312A`. The next run (r35) makes no HTTP request
and faults at the same address with the same registers. So that fault
comes after the Steam layer, and this entry does not address it. The game
also asks for SteamInput007, which stays unbridged: it gets NULL.

**Amends.** D787's interface set (three versions and two methods more).
D790, for SteamUser017 beyond slots 0 to 2. D900, for the two values of the
client's own key, which the helper now writes as well as creating it.

**Rules out.**
- Answering `IsRunningUnderProton` from the Linux client. Under the bridge,
  it could tell a Windows game that it runs under Proton.
- Writing `SteamPath` or `SteamExe` without a running client, as D900
  rules out the other signs.
