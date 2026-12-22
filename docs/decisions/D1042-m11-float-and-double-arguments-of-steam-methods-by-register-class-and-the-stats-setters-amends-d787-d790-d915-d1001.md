# D1042. M11: float and double arguments of Steam methods, by register class, and the stats setters (amends D787, D790, D915, D1001)

- **Status:** active
- **Recorded:** 2026-12-22
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

The Steam bridge passes `float` and `double` arguments, and returns a `float`.
The description has the argument kinds `f32` and `f64` and the return kind
`f32`. `SetStatFloat` and `UpdateAvgRateStat` are forwarded in
STEAMUSERSTATS_INTERFACE_VERSION011, 012 and 013 (the user allowed stats to be
sent, D790), and `ShowDigitalActionOrigins` and `ShowAnalogActionOrigins` in
SteamController006. This is slice S4 of `docs/steam-bridge-plan.md` (its
conversion C1).

**Why it needs more than a kind.** Windows passes a float in the XMM register
of its position in the argument list. System V passes it in the next free XMM
register, whatever the integers took. The bridge's callers knew integer
registers only, so these methods returned 0 uncalled.

## The rules

- **The guest thunk types a float parameter as `f32` or `f64`**, so the
  compiler reads it where MSVC puts it, register or stack. It puts the bits in
  the block, a float's in the low half. A thunk returning `f32` leaves it in
  `xmm0`; that holds for a refused or unbridged slot too, which returns 0.0.
- **The host sorts the words by class.** Integers go in the registers after
  `this`, floats in `xmm0` to `xmm7`. What is left of either class goes on the
  stack in argument order, with the words of a `mem-<n>` struct.
- **The bits are never computed with.** NaN payloads pass, signalling ones
  too.
- **A struct of more than 16 bytes comes back through a hidden pointer** before
  `this`, which takes an integer register. The new caller counts it. It also
  takes a method with such a return and a `mem-<n>` argument but no float: the
  integer caller would misplace the struct by one word. No described method
  has that shape.
- **Limits:** 14 arguments, and nine stack words, as the integer callers have.
  The generator refuses a method beyond them. The plan wanted a ninth float
  refused as well as tested; it is passed on the stack.
- **Not covered:** a struct of up to 16 bytes with only float members in one of
  its halves, which System V returns in an XMM register, and a `double` return.
  No method in the plan has one.
- **A method without floats keeps its path.** Its thunk is the same text, and
  its host caller the same code.

## The caller has no assembly

The plan described a `global_asm!` trampoline. `steam_sys::call_method_by_class`
instead calls through one Rust function type with every register and stack slot
filled: six integers, eight doubles, nine words.

- System V fills each class's registers in order and gives the rest to the
  stack in order. With all registers given, the nine words are the stack's
  first nine. A callee reads only what its own signature has there, and the
  caller removes them.
- The compiler aligns the stack and writes the unwind information.
- The type is variadic (`fn(u64, ...)`), so the compiler also sets `al` to
  eight, the vector registers used. Only a variadic callee reads it.
- `rax` and `xmm0` come back as one `{ u64, f64 }`, `rax:rdx` as a `u128`.
- A fault inside the client is reported as for the other callers, with the
  method's name.

## Sources

- **`SetStat(const char *, float)`, `UpdateAvgRateStat(const char *, float,
  double)`:** Valve's ISteamUserStats page.
- **`Show*ActionOrigins(controller, action, float scale, float x, float y)`:**
  Valve's ISteamController page. It calls both deprecated and says they always
  return true.
- **Checked against Proton 11.0's lsteamclient**, read for argument widths and
  slots: the same types, and the slots the `linux=` words name.
- **No other described slot takes or returns a float** (observed): of the
  functions in lsteamclient's Linux half that load or store a scalar float
  around the client's call, the ones of named slots are these eight. The
  others of versions in the description belong to all-anonymous versions
  (Music, MusicRemote, HTML surface, Inventory), which later slices name.

## The probe, and Spacewar's stats

`steam-check --bridge` has one more line, `stats.set-float: stored`. The user
allowed it to write Spacewar's own stats (Q20).

- **Every float stat of Spacewar is increment-only** (observed in the schema
  the client caches). A raised value could never be taken back, and the
  account must end as it began. So the probe writes no new value.
- **The client enforces the rule itself** (observed): `SetStat` of a lower
  value returns false at once, and the stat keeps its value.
- **The check rests on that.** In each of the three versions a lower value must
  be refused, and the user's own value taken and read back bit for bit. A zero
  or a stale register fails one of the two. Then `StoreStats` stores the value
  the stat already had, and `UserStatsStored_t` (1102) must say
  `k_EResultOK`.
- 1102 has no layout yet (slice S7). The probe reads only the game's ID and the
  result, which are at the same offsets on both sides.

## Runs

- **`steam-check --bridge`, 2026-12-22:** passes, all 46 versions and all
  nineteen checks. With the setters unbridged as before, the line is
  `not-restored`: the call returns 0.
- **No live run exercises** `UpdateAvgRateStat`, whose effect on the average
  cannot be undone, the controller pair, a float that changes a stat, or a
  float return. Unit tests against System V callees cover those shapes.

**Amends.** D787's caller, which took integers only. D790's list of what stays
unbridged: the float setters no longer do. D915's argument rule, which gains
the second register class. D1001's SteamController006, whose two anonymous
slots are named. No line uses the tag `needs-c1` any more.

**Rules out.**
- Describing a float as `int`: Windows' register for it is not an integer one.
- Raising a stat of the user's in a check.
