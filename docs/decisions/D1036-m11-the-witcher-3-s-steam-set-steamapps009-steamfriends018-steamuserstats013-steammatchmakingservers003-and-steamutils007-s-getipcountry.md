# D1036. M11: The Witcher 3's Steam set: STEAMAPPS_INTERFACE_VERSION009, SteamFriends018, STEAMUSERSTATS_INTERFACE_VERSION013, SteamMatchMakingServers003, and SteamUtils007's GetIPCountry (amends D787, D817)

- **Status:** active
- **Recorded:** 2026-12-22
- **Milestone:** M11
- **Amended by:** D1037, D1040, D1043, D1046
- **Superseded by:** —

The Steam bridge carries the interface versions of Steamworks v165's
`steam_api64.dll` that it lacked: STEAMAPPS_INTERFACE_VERSION009 (35
slots), SteamFriends018 (78), STEAMUSERSTATS_INTERFACE_VERSION013 (44) and
SteamMatchMakingServers003 (18). SteamUtils007 gets `GetIPCountry` at slot
4. All of it is data in `api/steam/interfaces.txt`, regenerated with
`cargo xtask steam-gen`; the engine needed no change. The user asked for
SteamApps009 on 2026-12-22 ("Add SteamApps009"), then on the same day for
SteamFriends018 and SteamUserStats013, SteamMatchMakingServers003,
SteamController008, `GetIPCountry` and `IsSteamRunningOnSteamDeck`.

**Why.** The Witcher 3 (app 292030, its DX12 build) under `--steam` asked
`GetISteamApps` for STEAMAPPS_INTERFACE_VERSION009, got NULL ("not bridged
yet") and faulted in its own `Steam.dll` (`0xC0000005`, run `shots-1222`
in `target/witcher-steam/runs/`, not committed). Without `--steam` it played
its intro. With this entry, run `steam009-r1` plays the intro cinematic
under `--steam`, from the same launch script (headless sway, private null
sink).

**Where the slots come from.** The Witcher 3's `bin/x64_dx12/steam_api64.dll`
is the same file as Hogwarts Legacy's (319128 bytes, sha256 first 16
`e6d9bafb9a41e42f`), so `docs/m11-evidence/steam-layer/hogwarts-flat-slots.txt`
(D1028, all 921 flat exports resolved) gives every slot. Proton 11.0's
`lsteamclient.dll` vtables for the four versions, read through its symbols
for the order only (as D790 and D1028 read it), list the same methods in
the same order.

1. **STEAMAPPS_INTERFACE_VERSION009.** Slots 0 to 32 are 008's methods at
   008's slots and take 008's conversions, `GetInstalledDepots` included.
   `SetGamePerformanceSetting` (33) and `SetGameRenderResolution` (34) are
   new. They hand the client settings, and their arguments were not
   checked, so they stay unbridged and return 0.
2. **SteamFriends018.** Against SteamFriends017, `SetPersonaName` and
   `GetUserRestrictions` are gone: 017's 2 to 41 are 1 to 40 here, its 43
   to 75 are 41 to 73. Four reads are new at 74 to 77:
   `RequestEquippedProfileItems`, `BHasEquippedProfileItem`,
   `GetProfileItemPropertyString` and `GetProfileItemPropertyUint`. Their
   signatures are from Valve's public API reference: a `CSteamID`, then
   the item type and property enums, all ints. They are forwarded.
   The user asked for this version to be bridged as Steam does, so 018
   forwards more than D808 forwarded for 017:
   - the overlay calls (27 to 30, 32, 71 to 73);
   - rich presence (`SetRichPresence`, `ClearRichPresence`);
   - `SetPlayedWith`;
   - `SetInGameVoiceSpeaking`, its `bool` zero-extended (D915).
   The overlay layer is still not loaded into minwine's Vulkan (D804), so
   whatever the client does with an overlay call happens outside the
   game's window. These stay unbridged and return 0: what reaches other
   people as a message or a chat membership (`InviteUserToGame`, the clan
   chat rooms and their messages, the friend messages,
   `SetListenForFriendsMessages`), and opening or closing Steam's own chat
   window. Under the user's rule, minwine passes through what a game
   shows through the client, but sends no invite or message on its own.
3. **STEAMUSERSTATS_INTERFACE_VERSION013.** 012 without
   `RequestCurrentStats` (012's 0): 012's 1 to 44 are 0 to 43 here, with
   012's conversions. The overloads keep D790's rule. MSVC, and
   lsteamclient's Windows vtable, put each float or double overload first.
   The Linux client's declaration order puts the int one first. Hence the
   `linux=` slots, one lower than 012's. Achievements and stats may be sent
   (D790).
4. **SteamMatchMakingServers003.** Slots 0 to 15 are 002's, with 002's
   conversions and response objects (D915; the response classes have no
   version and did not change). `ServerFriends` is new at 16, so
   `CancelServerQuery` moves to 17 and still frees its query's host
   object. `ServerFriends` has no entry in Valve's public API reference and
   its arguments were not checked. It stays unbridged and returns 0.
5. **`GetIPCountry` and `IsSteamRunningOnSteamDeck`.**
   - D817 already forwards both in SteamUtils010, and `GetIPCountry` in
     009 and 011. SteamUtils007 had only slots 2 and 9 named. lsteamclient's
     007 vtable has `GetIPCountry` at 4, as 010 does, so 4 is forwarded
     here.
   - `IsSteamRunningOnSteamDeck` exists only in 010. 011 replaced it with
     `IsRunningOnSteamHardware`, which D1028 forwards.
   - The country string stays where the client keeps it. The guest reads
     it there, because it runs in the host's address space (D89), as D817
     says. Both answers are the user's own Linux client's.
6. **SteamController008** has been bridged since D817: 31 of its 34 slots
   are forwarded, and the v165 flat exports agree with them slot for slot.
   This entry changes none of them. Three stay unbridged, for D817's
   reasons:
   - `GetGlyphForActionOrigin` and `GetGlyphForXboxOrigin` return host
     file paths, which are not converted yet (D788);
   - `ShowBindingPanel` opens Steam's binding editor, a configuration
     write.

**Observed vs inferred.** Observed under minwine: the version the game
asks for, the NULL and the fault, then the intro cinematic under `--steam`
(`steam009-r1`, screenshot `shot-4.png`). Observed in files: the flat export
slots and lsteamclient's vtable order. From Valve's public API reference:
the four new SteamFriends018 signatures. Inferred: that the Linux client's
answers are the Windows client's for the same account and machine, as
D817 and D1028 say. Not exercised live: the Friends018 overlay and rich
presence calls, the stats writes, and the server browser. The Witcher 3's
intro reaches none of them. Unit tests cover them: `the_interfaces_of_d1036`
in `crates/steam-abi` and `the_interfaces_of_d1036_are_bridged` in
`crates/steam`. Hogwarts Legacy asks for the same versions, but was not
launched for this.

**Still NULL or unbridged in The Witcher 3's run.** SteamInput007 (the
game gets NULL and goes on), SteamUtils011's `GetSecondsSinceAppActive` and
SteamUser023's `RequestEncryptedAppTicket` (both return 0; the game goes
on).

**Amends.** D787's interface set (four versions more, one method more).
D817, for SteamUtils007's `GetIPCountry`. D808's SteamFriends017 rules are
not changed. Only 018 forwards the overlay calls, rich presence,
`SetPlayedWith` and voice speaking, at the user's request.

**Rules out.**
- Sending an invite or a message, or joining a chat, through SteamFriends018
  on the bridge's own account. Those calls stay unbridged until a user
  asks for them.
- Guessing the arguments of `SetGamePerformanceSetting`,
  `SetGameRenderResolution` or `ServerFriends`.
