# D504. M9 Task 33: the waveOut and PlaySound slices start before Task 32 is done (amends D500, D503)

- **Status:** active
- **Recorded:** 2026-11-28
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

**Decision.** Task 33's waveOut and PlaySound slices start now, before
Task 32 is [DONE], on Task 32's finished code: mmdevapi and `crates/wasapi`
as D479 to D497 left them. This is an explicit exception to §3 rule 1 of
`docs/m9-implementation-tasks.md` ("All hard dependencies must be `[DONE]`
first"), which D500 item 8 applied to these slices. The user chose it on
2026-11-28, to keep one shared physical session at the end (D503 item 3)
instead of two: Task 32's physical evidence waits for Task 33's tone
fixture anyway, so the two tasks reach their supervised session together.

**The risk.** Task 32 is not [DONE] because its native evidence (runs r1
and r2 of `m9-inherit-windows`, D477 item 2, D496 item 3) and its physical
session have not happened. Either may change mmdevapi's behaviour: a "to
check" point of D479 to D497 settled differently, a fix after the physical
session. waveOut built on mmdevapi now may then be built on an answer that
changes.

**The rule.**
- If Task 32's native evidence or its physical session changes mmdevapi's
  behaviour, Task 33's waveOut and PlaySound code is revalidated against the
  changed mmdevapi and adjusted, under §3 rule 4 (reopen and revalidate): the
  change's entry names what Task 33 must recheck, and Task 33's execution
  record says what was rechecked and with which result.
- Task 33 cannot be [DONE] before Task 32 is [DONE]. Its completion items
  that rest on waveOut stay unchecked until then.
- Everything else of D500 holds: waveOut is a COM client of mmdevapi (items
  1 to 7), and the task's own Dependencies text is left as written; the
  execution record states the exception.

**Amends.** D500 item 8 ("they start only once Task 32 is [DONE]"): they
start now, under the rule above. D503 item 3 is unchanged in substance (one
shared session); this entry is why the slices that make its tone fixture do
not wait.

**Rules out.**
- Marking Task 33 [DONE], or checking a waveOut completion item, while Task
  32 is [PROGRESS].
- Treating mmdevapi's current answers as final for waveOut: they are
  rechecked when Task 32's evidence lands.
