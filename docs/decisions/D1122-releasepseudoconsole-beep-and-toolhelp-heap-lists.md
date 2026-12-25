# D1122. ReleasePseudoConsole, Beep over winmm, and Toolhelp heap lists

- **Status:** active
- **Recorded:** 2026-12-24
- **Milestone:** M11
- **Amended by:** D1154, D1261
- **Superseded by:** —

**Decision.** Three existing parts of minwine carry three missing functions.
The user agreed the scope on 2026-12-24.

**`ReleasePseudoConsole`** is console allocation operation 42. From then on the
pseudoconsole closes by itself, as `ClosePseudoConsole` closes it, when the
last process attached to it has left; before the first one attaches it stays
open. The `HPCON` still has to be closed (all Learn). A process that dies says
nothing to the pseudoconsole, so a host thread, started by the release, looks
at the console record every 20 ms.

**`Beep`** plays a square wave through winmm's `waveOut`, loaded on first use,
and returns when it has been played (Learn: synchronous; 37 to 32767 Hz, else
`ERROR_INVALID_PARAMETER`). minwine has no beep device driver, and the wave
functions already reach the host's audio. The square wave and
`ERROR_NOT_SUPPORTED` without a sound device are inferred. It has not been
heard: only its argument errors and the wave's frequency are tested.
`ucrtbase`'s `_beep` stays silent (D656).

**Toolhelp heap lists.** A snapshot with `TH32CS_SNAPHEAPLIST` of this process
records its heap handles. `Heap32First` and `Heap32Next` walk the live heap
through `HeapWalk` (D1093), so they show the blocks at the time of the call. This
replaces D832's empty heap list. Another live process's heaps are not read:
the snapshot is `ERROR_NOT_SUPPORTED`, as for modules. Documented:
`ERROR_NO_MORE_FILES` at the end and for an id that is no heap,
`ERROR_INVALID_DATA` when a changed heap cannot be walked on. Inferred: a
heap's id is its handle, a block's handle its address; a moveable block is
`LF32_FIXED`, since `HeapWalk` does not tell it apart; `dwSize` must be exact.

**Ruled out.** Copying every block into the snapshot: a large heap would make
each snapshot expensive, and Windows does not put the blocks there either
(`Heap32First` takes a process id, not the snapshot).
