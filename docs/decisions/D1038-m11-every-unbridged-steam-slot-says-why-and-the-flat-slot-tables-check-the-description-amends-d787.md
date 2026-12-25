# D1038. M11: every unbridged Steam slot says why, and the flat-slot tables check the description (amends D787)

- **Status:** active
- **Recorded:** 2026-12-22
- **Milestone:** M11
- **Amended by:** D1040, D1046, D1182
- **Superseded by:** —

In `api/steam/interfaces.txt`, every method line whose conversion is
`unbridged` or `refuse` ends with `why=<tag>`, which names what the slot
waits for. The generator refuses a line without one, a tag it does not know,
and a tag on any other line. `cargo xtask steam-gen --report` counts the
slots by interface, class and tag. A test holds the named slots to the
flat-slot tables read from shipped `steam_api64.dll` files.

**Why.** `docs/steam-bridge-plan.md` bridges every Steamworks client
interface in slices. Until now the reasons for the 278 unbridged slots were
spread over several decisions, so nobody could count what was left or see
which slots wait for the same thing. And nothing checked a slot number after
it was typed in.

**The tags.** Each belongs to one class:

| class | tag | meaning |
|---|---|---|
| forward | `planned` | a plain forward that a later slice makes; until then the return and arguments on the line are not checked |
| forward | `unchecked-args` | the same, once its arguments are known |
| convert | `needs-c<k>` | needs the plan's conversion C`<k>` (§5), C1 to C11 |
| user | `q<k>` | the plan's question Q`<k>` (§10), 1 to 22; Q11 only by its parts, `q11a` to `q11f` |
| kept-out | `deprecated` | Valve deprecated it, and the bridge leaves it out |
| kept-out | `windows-answer` | the zero it returns is the Windows client's answer |
| kept-out | `sync-guest-call` | the client would call guest code on its own thread and use the result |

- A tag is bookkeeping. It is not in the generated files, which are byte for
  byte what they were before this entry.
- A `q` tag stays after the user's answer, until the slice that applies the
  answer converts the line. The user answered them all on 2026-12-22.
- SteamUser's `InitiateGameConnection` is `q11a`: its last argument is the
  same secure flag as a game server's.
- **Exports take no tag.** The 28 unbridged exports share one reason: they
  are the API from before the interfaces, and no `steam_api64.dll` read here
  names one. The file's header says so.
- **Anonymous slots take none either.** They have no line. The report counts
  them in their own column.

**The report on this entry's file:** 1559 slots in 45 interface versions:
947 bridged, 278 unbridged, none refused, 334 anonymous. The unbridged are
125 forward, 34 convert, 113 user and 6 kept-out.

**The evidence test.** `named_slots_agree_with_the_flat_tables`
(`xtask/src/steamgen.rs`) reads
`docs/m11-evidence/steam-layer/flat-slot-versions.txt`, which says which
interface version each table shows. Every named slot must be in the table
under the same name. For a table from a Linux library, the `linux=` slot is
the one compared. The file lists each exception with its reason, and an
exception that is no longer needed fails the test too.

The six tables this entry adds, and how they were read, are in the evidence
README, "The bridge plan's evidence". One comes from a Linux
`libsteam_api.so`. It is a shipped binary, as D787's sources allow, and it
shows the Linux overload order that D790 had inferred for UserStats012.

**What the test found.** No named slot is wrong. SteamFriends017 is described
with 76 slots, but newer DLLs have 80 under the same version string. The
exception file records it, and the plan's slice S2 widens the description.
Until then, a call to one of those four slots reads past the guest's vtable.

**Amends.** D787's description format: one more field on two kinds of line.

**Rules out.**
- A new unbridged or refused method without a reason.
- Changing a slot to match one table. A disagreement is settled from the
  binaries, or listed as an exception with its reason.
- Tables of `deadlock-flat-slots.txt`'s quality as evidence: the test skips
  that file and uses its re-read.
