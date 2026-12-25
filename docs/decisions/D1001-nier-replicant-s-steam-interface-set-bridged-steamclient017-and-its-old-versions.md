# D1001. NieR Replicant's Steam interface set bridged: SteamClient017 and its old versions (amends D787)

- **Status:** active
- **Recorded:** 2026-12-19
- **Milestone:** M11
- **Amended by:** D1040, D1042, D1046, D1047, D1048, D1050, D1183
- **Superseded by:** —

The Steam bridge describes the interface versions NieR Replicant
ver.1.22474487139 (Steam app 1113560) asks for, in
`api/steam/interfaces.txt` (regenerated with `cargo xtask steam-gen`):
SteamClient017 gets named slots, and SteamUser019, SteamUtils009,
SteamFriends015, STEAMUSERSTATS_INTERFACE_VERSION011,
STEAMREMOTESTORAGE_INTERFACE_VERSION014, SteamNetworking005 and
SteamController006 are added with named slots. Ten more versions it asks
for at init (Screenshots003, HTTP002, UGC010, AppList001, Music001,
MusicRemote001, HTMLSurface004, Inventory002, Video002,
ParentalSettings001) are added with their slot counts only: the game gets
an object, and every call logs "not bridged" and returns 0. The guest's
vtable area grows from 1024 to 2048 words (1292 used).

Context. D787 described SteamClient017 with all 37 slots anonymous,
because no shipped DLL then called them. NieR Replicant's
`steam_api64.dll` is old enough that SteamClient017 is its only client
version: it calls slots 0 (CreateSteamPipe) and 2 (ConnectToGlobalUser),
got 0, called 22 (BShutdownIfAllPipesClosed) and the game exited 255.
Then each NULL interface the client handed back for a version the file
did not describe crashed the game at init.

Sources, as D787's: the slots come from that DLL's flat exports
(`SteamAPI_ISteam<Interface>_<Method>`, each a `jmp *off(%rax)` through
the object's vtable), slot 33 of SteamClient017 from its init code
(a function pointer passed through slot 33 at 0x3b4089c5:
Set_SteamAPI_CCheckCallbackRegisteredInProcess). Where an old version's
flat exports name the same methods in the same order as a newer version
the file describes, the newer version's conversions are taken. Inferred,
not observed: that each method's arguments are the same in both versions
(the flat wrappers show slots, not types); UserStats011's overload order
(its flat names GetStat0 and GetStat) is D790's rule for VERSION012;
SteamUtils009's slot 14 (no flat export) is RunFrame, where SteamUtils010
has it. SteamUser019 and SteamUtils009 are given margin slots past the
last flat export (their own counts are not known); a call there logs.

Consequence. Under `minwine run --steam` the game passes Steam init,
opens its window and creates its renderer; the next blocker is outside
the Steam bridge. Rules out nothing D787 allows: the unbridged and
anonymous slots fail visibly, as before.
