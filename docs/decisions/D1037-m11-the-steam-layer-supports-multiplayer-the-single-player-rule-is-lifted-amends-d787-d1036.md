# D1037. M11: the Steam layer supports multiplayer; the single-player rule is lifted (amends D787, D1036)

- **Status:** active
- **Recorded:** 2026-12-22
- **Milestone:** M11
- **Amended by:** D1046, D1050, D1051, D1054
- **Superseded by:** —

minwine's Steam layer bridges the Steamworks interfaces that multiplayer
games use, and passes their calls to the user's own Linux Steam client as
Steam on Windows does. This covers invites, lobbies and matchmaking,
parties, Remote Play Together, game search, P2P and relay networking
(SteamNetworking, SteamNetworkingSockets, SteamNetworkingMessages,
SteamNetworkingUtils, FakeIP), and game servers. The user decided this on
2026-12-22: "we need to lift the decision of no multi player. we need to
support the interfaces for multiplayer".

**Context.** Since the Steam layer began (2026-12-10), work followed a
user rule kept in the session notes, not in any decision: "single-player
and ban-free only; never an anti-cheat title online". Under it, D1036 left
SteamFriends018's invites, clan chat and friend messages unbridged
("minwine ... sends no invite or message on its own"). The plan for
bridging every interface (`docs/steam-bridge-plan.md`, §10) recommended
refusing Parties, Remote Play Together invites and GameSearch for the
same reason. A drop-in Proton replacement (D812) must do what Proton does
for these games, whose invite, party and matchmaking buttons do nothing
while the calls return 0.

**The rule now.**
- A call a game makes for multiplayer is forwarded, in every interface
  version that has it. The game makes these calls only from its own
  actions or menus. The bridge itself starts no invite, message or
  matchmaking.
- The calls that reach other people are logged once per method, as
  the bridge's other social calls are.
- This amends D1036: its unbridged `InviteUserToGame`, the clan chat rooms
  and their messages, the friend messages, `SetListenForFriendsMessages`
  and Steam's chat window are to be forwarded. Its "Rules out" item on
  invites and messages no longer applies. It also amends D787: the
  bridge's scope includes the multiplayer interfaces.

**Unchanged.**
- Kernel-level anti-cheat stays a non-goal (plan §1).
- No Steam emulator, no patched game files or `steam_api64.dll` (D787).
- Account writes that are not multiplayer still need the user's yes per
  group. Examples: renaming the persona, purchases and inventory grants,
  `MarkContentCorrupt`, `SetActiveBeta`.
- Whether a VAC-secured game server may run under minwine (the plan's
  Q11a) is still open: the user has not yet answered it.

**Consequences.** The plan's §0.2 rule and its questions Q2, Q5, Q10,
Q11c, Q11e and Q16 follow this decision; the slices that bridge these
interfaces record their own decisions as they land. Tests of multiplayer
paths stay local (loopback sockets, the probe's own lobby under Spacewar,
app 480) unless the user asks for a live session with other players.
