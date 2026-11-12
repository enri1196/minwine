# D276. M9 Task 13: the user's decisions on the four Task 13 choices

- **Status:** active
- **Recorded:** 2026-11-12
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

Decided by the user on 2026-11-12, on the choices D271, D272, D273 and D275
left marked **Confirm**:

1. **Untransferable inheritable objects (D271).** A child creation with an
   inheritable object that cannot be transferred fails as a whole with an
   explicit error; the child never gets a dead handle value.
2. **Completion ports and waitable timers (D275).** They become family
   objects, because refusing them breaks what Windows does (native run
   `43295623096`): timers first, then ports. The design is D277. Until a kind
   is implemented and tested, its export keeps failing (point 1).
3. **Arena capacities (D272).** The family member limit rises from 64 to 1,024
   live members; 4,096 family objects and 1,024 concurrent family waits stay.
   Reference bitmaps grow to 1,024 bits; the arena layout version becomes 2
   (D277).
4. **Name limits (D273).** A family member's named create with a name longer
   than 255 units, or with a full catalog, keeps failing with
   `STATUS_INSUFFICIENT_RESOURCES`.

Amends D271 (point 1 confirmed; ports and timers move to D277), D272 (the
member capacity), D273 (confirmed as written) and D275 (its open choice is
taken).
