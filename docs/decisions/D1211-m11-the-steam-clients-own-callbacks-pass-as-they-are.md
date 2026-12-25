# D1211. M11: the Steam client's own callbacks pass to the game as they are (amends D788)

- **Status:** active
- **Recorded:** 2026-12-24
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

**Decision.** Eight callback ids that the client sends to itself reach a game's pipe too.
The bridge passes them unchanged, because their bytes are the same in the Windows client.
They stay out of `api/steam/interfaces.txt`; `CLIENT_OWN` in `crates/steam-abi` has each id
with its size:

| id | bytes | | id | bytes |
|---|---|---|---|---|
| 1040011 | 260 | | 1200002 | 1 |
| 1040044 | 784 | | 1270003 | 12 |
| 1100035 | 4 | | 1270006 | 16 |
| 1100038 | 4 | | 1270025 | 4 |

- The log says once per id that the callback is the client's own. Before, it said that a
  layout was missing.
- One of these ids with another size gets the old line: a newer client may have changed
  it, and it has to be read again.

**Can a game see them?** Of either width, only one that looks at every callback itself.
`steam_api` hands a callback to the objects registered for its id and drops the rest.
A game that uses `SteamAPI_ManualDispatch_GetNextCallback`, or calls `Steam_BGetCallback`,
is given each one. None of the nine `steam_api` DLLs of the installed games, and not
`Steam.dll`, holds any of the ids. All of this was
read in the code; no Windows run has shown these callbacks.

**Why the layouts agree.** The four clients (Windows and Linux, 32 and 64 bits) send each
with the same size, so none holds a pointer. The two larger ones, field by field:

- 1040011: a 32-bit number, then text of 255 bytes at offset 4.
- 1040044: a 64-bit number, a 32-bit one, a count at offset 12, then up to 64 entries of
  12 bytes, each a 64-bit and a 32-bit number. The entries are packed in all of them.

The addresses are in `docs/m11-evidence/steam-layer/README.md`, "The client's own
callbacks".

**Why they are not described.** Valve's public reference has none of them. The
description takes names and members from there (D787), and names of ours would look like
Valve's.

**Ruled out.** Holding them back. The Windows client gives them too, as far as its code
shows, and 1200002 in the log is how `steam-check` sees that the client asked for relay
access (D1058).
