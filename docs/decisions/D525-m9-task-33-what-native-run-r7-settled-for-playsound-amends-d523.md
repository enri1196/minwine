# D525. M9 Task 33: what native run r7 settled for PlaySound (amends D523)

- **Status:** active
- **Recorded:** 2026-11-29
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

**Decision.** Native run r7 confirms every inference D523 made and answers
its open points as minwine already does: `PlaySound(NULL)` returns when a
synchronous sound on another thread ends; an asynchronous sound started
beside one waits for it and then plays; a second synchronous sound waits
and then plays; an asynchronous name not found leaves the memory sound; a
refused file stops nothing; FindResource's 1812 answers FALSE
asynchronously. No code changes; a host test states the not-found point.
`m9_playsound` passed natively with its source unchanged since the run's
revision, so the case claims the run (D521). Task 33's slice 8, taken by the
agent within the task's instructions, as D513 to D523 were.

Evidence (read, never edited): run r7, 46203353579, `audio=vbcable`, built
from f91dfce: `docs/m9-evidence/task33-winmm-probe-r7-windows/` (the
`ps-r7-*` lines, cited by name: "<result> <last error> <ms>") and
`docs/m9-evidence/task33-winmm-r7-windows/m9_playsound/` (exit 0, `m9
playsound: pass`, no `differs` line). No Microsoft Learn page says anything
of these points (D518's list, D520, D523).

**1. Settled: Windows agrees with minwine.**
- *`PlaySound(NULL)` returns when the other thread's synchronous sound
  ends* (D523 item 2's inference). Called 300 ms into a 2 s synchronous
  sound on another thread it took 1754.0 ms (`ps-r7-null-during-sync 1 0
  1754.0`), the other thread's call 2054.4 ms (`-thread 1 2054.4`), and it
  returned 1.0 ms after that thread's call did
  (`-end-minus-thread-end 1.0`).
- *An asynchronous sound beside a synchronous one waits for it, then
  plays* (D523 item 2's inference; `ps-r7-sync-then-async-queued` asked
  it). The asynchronous call returned in 0.1 ms
  (`ps-r7-sync-then-async 1 0 0.1`), the other thread's sound played to its
  end (`-thread 1 2059.6`), and `SND_NOSTOP` right after that end answered
  FALSE with the error untouched (`-queued 0 0 0.0`): a sound was playing.
  The 100 ms sound started 1.7 s earlier is the only one it can be, so it
  played after the synchronous one, not beside it; the `PlaySound(NULL)`
  after it took 17.7 ms (`-stop 1 0 17.7`, against `ps-r7-null 1 0 0.1`
  with nothing playing). `m9_playsound`'s own [minwine] line agrees:
  `observe threads async-beside-sync-queued 0`, `-error 0`.
- *A second synchronous sound waits, then plays* (D523 item 2's
  inference). Started 300 ms into the other thread's 2 s sound it took
  1931.3 ms (`ps-r7-sync-then-sync 1 0 1931.3`) while that sound played to
  its end (`-thread 1 2064.5`): about the 1764 ms left of it plus the
  163.9 ms its own sound takes alone (`ps-r7-mem-sync 1 0 163.9`), so it
  played after it (an inference from the durations).
- *An asynchronous name not found leaves the memory sound* (D523 item 2's
  "to check"): after a sound from memory, `ps-r7-missing-async 1 2`, then a
  synchronous name not found still answers 3
  (`ps-r7-missing-after-async-missing 0 3`). minwine's `Slot::not_found`
  reads the state without changing it; `the_not_found_code_follows_the_last_sound`
  now states it.
- *A refused file stops nothing* (D523 item 2's "to check"). A file cut
  inside its `data` chunk, played while a 2 s asynchronous sound played,
  answered FALSE with the error untouched (`ps-r7-file-cut-while-async 0 0
  0.3`), and `SND_NOSTOP` after it answered FALSE (`-nostop 0 0 0.0`): the
  sound still played, and the stop after it took 9.9 ms (`-stop 1 0 9.9`).
  minwine's refused files stop nothing (D523 kept it); only a refused
  memory image stops the playing sound.
- *FindResource's 1812 answers FALSE asynchronously* (D523's "1812 by
  inference"): `ps-r7-resource-missing 0 1812`,
  `ps-r7-resource-missing-async 0 1812`.
- *A memory `data` chunk is read to its own size* (D523 item 2): the probe's
  chunk 40,000 bytes past its RIFF size, now the family's last call, raised
  the access violation again (`observe family-exception-playsound
  0xc0000005`).

**2. The fixture and its claim (amends D523 item 4).** `m9_playsound`
passed natively: the [minwine] line `async-beside-sync-queued` observed 0
with the error 0, the value it checks under minwine, which item 1 makes
Windows' answer. `tests/guest-progs/m9_playsound.c`, `m9_playsound.rc` and
`k32.h` are unchanged since f91dfce (`git log f91dfce..HEAD --
tests/guest-progs/` is empty), so by D521's rule the case claims r7: its
`profiles` and `release-profiles` gain `native-windows` and its
`windows-evidence` is `docs/m9-evidence/task33-winmm-r7-windows/m9_playsound`.
The line stays marked [minwine] in the source, since a change to the
fixture would end the claim until another run; turning it into a check
waits for the next change the fixture needs.

**3. Still to check.** Whether Windows reads a resource's `data` chunk past
its size as it reads memory; D520 item 5's remaining points (D513, D514
and D515's); the physical session (D503 item 3, D477 item 3).

**Rules out.**
- `PlaySound(NULL)` returning before a synchronous sound on another thread
  ends; an asynchronous or a second synchronous sound playing beside it.
- An asynchronous name not found that forgets the memory sound.
- A refused file that stops the playing sound.
