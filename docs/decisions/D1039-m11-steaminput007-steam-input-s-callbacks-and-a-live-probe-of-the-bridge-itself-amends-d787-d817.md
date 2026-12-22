# D1039. M11: SteamInput007, Steam Input's callbacks, and a live probe of the bridge itself (amends D787, D817)

- **Status:** active
- **Recorded:** 2026-12-22
- **Milestone:** M11
- **Amended by:** D1040, D1043, D1044, D1046, D1050
- **Superseded by:** —

The Steam bridge carries SteamInput007 (48 slots). It forwards
`SetDualSenseTriggerEffect` in SteamInput006 and 007, and it converts Steam
Input's four callbacks (2801 to 2804) to the Windows layout. `cargo xtask
steam-check --bridge` is a new live check: it asks the bridge itself, without
a `steam_api64.dll`, for every interface version the description has. This is
slice S1 of `docs/steam-bridge-plan.md`.

**Why.** The Witcher 3 and Hogwarts Legacy (Steamworks v165) ask for
SteamInput007 and got NULL. The user put it in scope on 2026-12-22.

## SteamInput007

- **It is 006 slot for slot.** Observed in D1038's evidence: the same 48
  names at the same slots, the same arguments in the flat wrappers, the same
  instructions in lsteamclient's functions. The signatures on Valve's public
  ISteamInput page fit both. So each method takes 006's conversion.
- **41 slots are forwarded, 7 wait** for a later slice, with 006's tags: the
  manifest path (2), the action-event function (8), the four glyph paths (23,
  24, 25, 41), and `ShowBindingPanel` (36), which the user has allowed and S8
  applies.

## SetDualSenseTriggerEffect

D817 left slot 47 unbridged because its `ScePadTriggerEffectParam` was not
described. The pointer now passes as it is. SteamInput005 has no such slot.

- **From Valve's reference:** the signature, a handle and a `const` pointer.
  The page says the struct is in the SDK's DualSense header, which was not
  read. Its example clears the struct and sets a mask, a mode and small
  numbers, no pointer.
- **Observed:** lsteamclient passes the pointer on unconverted, for 32-bit
  programs as well as 64-bit ones. It converts the structs whose layouts
  differ, and a struct holding a pointer would differ for a 32-bit program.
- **Inferred:** the struct holds no pointer and is laid out the same on both
  sides, and the client reads it during the call.
- No game here has been seen to call it, and no run has. It acts on the pad
  and changes no setting, as the vibration calls do (D817).

## Steam Input's callbacks

| id | struct | Windows | Linux |
|---|---|---:|---:|
| 2801 | `SteamInputDeviceConnected_t` | 8 | 8 |
| 2802 | `SteamInputDeviceDisconnected_t` | 8 | 8 |
| 2803 | `SteamInputConfigurationLoaded_t` | 40 | 32 |
| 2804 | `SteamInputGamepadSlotChange_t` | 32 | 24 |

- **Members** are from Valve's reference, the layouts from the generator's
  packing rule. lsteamclient's converter has the same ids, sizes and offsets
  for 2803 and 2804 (observed). It has none for 2801 and 2802, whose ids are
  inferred from the base 2800.
- **A wrong layout until now.** 2803 and 2804 reached a game in the Linux
  layout, logged once: a handler would have read the device handle at offset
  8, where the Linux struct has it at 4. SteamInput005 and 006 could already
  bring them: `Init` and `EnableDeviceCallbacks` have been forwarded since
  D791 and D817. By the reference, only 2801 and 2802 need
  `EnableDeviceCallbacks`; 2803 comes to any game with a handler for it. No
  run here has shown one of the four, before or after.

## The live probe

`tests/guest-progs/m11_steam_bridge.c`, run as Spacewar (app 480) against the
user's running client. It is skipped for the same reasons as `steam-check`,
which is unchanged.

- **Every described version.** steam-check writes the list from
  `api/steam/interfaces.txt`, so a version added there is asked for with no
  other change. SteamClient versions come from `CreateInterface`, all others
  from `GetISteamGenericInterface`. A version that needs another way gets its
  case in `steamcheck::way`; one the client answers NULL for goes in
  `CLIENT_NULL`.
- **Named checks.** One row in the program's `CHECKS` and one line in
  `BRIDGE_CHECKS`; a test compares the two. The first five: Steam Input's
  `Init`, a lobby search, a lobby's data count, a P2P session question and a
  LAN server list. All of them read.
- **The pump calls `ISteamUtils::RunFrame` first,** as `SteamAPI_RunCallbacks`
  does. D788 found that callbacks arrive without it. The LAN list does not: it
  was not refreshed in 20 seconds without the call, and was with it.
- It prints relations only, and every wait has an end.

## Runs

- **`steam-check --bridge`, 2026-12-22:** all 46 versions gave an object, and
  the five checks passed. These are the first live lobby and P2P answers of
  D915's interfaces, and show 510 (`LobbyMatchList_t`), which D915 had
  inferred.
- **`steam-check`:** passes as before.
- **The Witcher 3** under `--steam` (`s1-r1` in
  `target/witcher-steam/runs/`, not committed): the "SteamInput007 is not
  bridged yet" line is gone and the intro cinematic plays as in D1036's run.
  Still in its log: SteamUser023's `RequestEncryptedAppTicket`, SteamUtils011's
  `GetSecondsSinceAppActive`, and five client-internal callback ids.
- **Not exercised:** action data, haptics and the four callbacks. No
  controller was connected. Hogwarts Legacy was not launched.

**Amends.** D787's interface set. D817's SteamInput006:
`SetDualSenseTriggerEffect` is forwarded.

**Rules out.**
- Reading Valve's or Sony's DualSense header to describe the struct.
- A list of versions in the probe beside the description's.
- A probe line that writes to the account or reaches other people without the
  user's yes for that line.
