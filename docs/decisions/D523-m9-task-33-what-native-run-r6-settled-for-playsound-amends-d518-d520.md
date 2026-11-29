# D523. M9 Task 33: what native run r6 settled for PlaySound (amends D518, D520)

- **Status:** active
- **Recorded:** 2026-11-29
- **Milestone:** M9
- **Amended by:** D525
- **Superseded by:** —

**Decision.** The "to check" points of D520 that native run r6 answers are
settled as below, minwine now answering as Windows does where it differs.
D520 item 3's inferred not-found rule is confirmed for synchronous calls
and corrected in two places (an asynchronous call answers 2; a refused
memory image forgets the memory sound, because it stops the playing one);
its inferred TRUE for an asynchronous unknown alias ID is refuted.
`m9_playsound`'s one `differs` line in r6 shows that `PlaySound(NULL)`
waits for a synchronous sound on another thread, which D520 item 3 had
inferred returned at once. Task 33's slice 7, taken by the agent within the
task's instructions, as D513 to D520 were.

Evidence (read, never edited): run r6, 46200099519, `audio=vbcable`, built
from 6fd6c77: `docs/m9-evidence/task33-winmm-probe-r6-windows/` (the
`ps-*` lines, cited by name; the `ps-r6-*` lines and those after them are
D520's new ones) and `docs/m9-evidence/task33-winmm-r6-windows/m9_playsound/`
(exit 1, one line: `differs threads stop-other-thread returned at once got
0 want 1`). No Microsoft Learn page says anything of these points (D518's
list, D520).

**1. Settled: Windows agrees.**
- *The bare `PlaySound` export is the ANSI form at an address of its own*
  (D520 item 3's "to check"): `ps-export-bare-is-a no`,
  `ps-export-bare-is-w no`, `ps-bare-ansi-name 1 0` (an ANSI file name
  played), `ps-bare-wide-name 0 2` (a UTF-16 name not found). minwine's
  export (ordinal 10, `PlaySoundA`'s behaviour) is Windows'.
- *A LIST chunk before `fmt ` is skipped* (`ps-mem-list-first 1 0`), as
  minwine's walk skips every chunk that is not the first `fmt ` or the
  first `data` after it.
- *The not-found code of a synchronous call* (D520 item 3's rule, its own
  probe lines): 2 with no sound before (`ps-r6-missing-first 0 2`, after a
  file sound); 3 after a sound from memory, for an alias and for a file name
  (`ps-r6-missing-after-mem 0 3`, `-missing-file-after-mem 0 3`); 2 after
  `PlaySound(NULL)` (`-missing-after-null 0 2`) and after a file sound
  (`-missing-after-file 0 2`); still 3 after an asynchronous memory sound
  ended (`-missing-after-async-ended 0 3`, 400 ms after it started).
  `SND_ALIAS_ID` with an unknown value is 1814 after a memory sound too
  (`ps-r6-unknown-id-after-mem 0 1814`).

**2. Changed: Windows differs.**
- *`PlaySound(NULL)` waits for a synchronous sound playing on another
  thread* (amends D520 item 3). `m9_playsound` called it 400 ms into a 2 s
  synchronous sound on another thread: it did not return within 600 ms
  (`stop-other-thread returned at once got 0`), answered TRUE with the
  error 0, and the other sound played to its end (`it played to its end`
  and `sync-stopped-result` passed). The call's duration is not printed;
  that it returns when that sound ends is an inference (the fixture now
  checks it, and the probe times it). minwine's `PlaySound(NULL)` asks an
  asynchronous sound to stop and waits for it, as before, and waits for a
  synchronous sound on another thread without asking it to stop.
- *A new asynchronous sound leaves a synchronous one on another thread
  alone and returns at once* (amends D520 item 3, its "to check"):
  `ps-sync-then-async 1 0 0.1` (TRUE in 0.1 ms) while the other thread's
  2 s sound played to its end (`ps-sync-then-async-thread 1 2059.6`).
  minwine no longer asks a synchronous sound to stop for a new sound. An
  asynchronous call that finds a synchronous sound playing on another
  thread returns TRUE at once and its own thread waits for that sound to
  end before it plays (a `PlaySound(NULL)` or a refused memory image in
  between cancels it). That the asynchronous sound plays after the
  synchronous one, not beside it, is an inference from the wait of the
  first point (one sound at a time, D518 item 5); the probe's
  `ps-r7-sync-then-async-queued` line asks it. A new synchronous sound
  against a synchronous one on another thread waits for it to end and then
  plays, by the same inference (`ps-r7-sync-then-sync`).
- *A refused memory image stops the playing sound* (amends D520 item 3,
  its "to check"). A 64-byte junk `SND_MEMORY` image, called while a 2 s
  asynchronous sound played, answered FALSE with the error untouched in
  5.1 ms (`ps-r6-junk-while-async 0 0`), and an `SND_NOSTOP` sound right
  after it played (`ps-r6-junk-while-async-nostop 1 0`): nothing played any
  more. It also forgets the memory sound: a name not found after a refused
  memory image is 2 (`ps-r6-junk-after-mem 0 0`, then
  `ps-r6-missing-after-junk 0 2`), where D520 said a failed call changes
  nothing. minwine now does what `PlaySound(NULL)` does for every refused
  `SND_MEMORY` image (the junk image, a missing `fmt ` or `data`, a format
  refused), then answers FALSE with the last error untouched; a name not
  found still changes nothing (r5's alias family of four 3s in a row).
  Whether a refused file or resource image stops the playing sound is to
  check; minwine's refused files and resources stop nothing, as before.
- *An asynchronous call's not-found code is 2* (amends D520 item 3). After
  a sound from memory, an asynchronous missing alias answered TRUE with 2
  (`ps-r6-missing-async-after-mem 1 2`), where the rule gave 3. The rule
  is now: a synchronous call whose name is not found leaves 3 when the last
  sound the process started came from memory and neither `PlaySound(NULL)`
  nor a refused memory image came since, 2 otherwise; an asynchronous one
  answers TRUE with 2. Whether the asynchronous call forgets the memory
  sound is to check (the probe's next line came after a `PlaySound(NULL)`).
- *An asynchronous unknown alias ID answers FALSE* (amends D520 item 3,
  which inferred TRUE for 1812 and 1814): `ps-r6-unknown-id-async 0 1814`.
  minwine answers TRUE asynchronously only for a name not found (2); 1814
  and `FindResource`'s error (1812) answer FALSE as a synchronous call
  does (1812 by inference).
- *A `data` chunk in memory plays its own size, whatever the RIFF size*
  (amends D520 item 3, its "to check"). The probe's image whose `data`
  chunk names 40,400 bytes, 400 of them inside the RIFF size, raised an
  access violation inside the synchronous call
  (`observe family-exception-playsound 0xc0000005` straight after
  `ps-mem-list-first`; the call's own line never printed). Windows reads
  the `data` chunk to its declared size; r5's one byte past
  (`ps-mem-data-past-riff 1 0`) is the same rule. minwine's memory walk
  (`SND_MEMORY` and, by inference, a `WAVE` resource) no longer clips the
  `data` chunk at the RIFF size; it reads one byte of every page of the data
  on the caller's thread before a synchronous sound plays (an asynchronous
  one copies them there), so unreadable memory raises the access violation
  in the caller, as on Windows, rather than in waveOut's worker. A file's
  `data` chunk past the file's end is still refused (`ps-file-cut 0 0`).

**3. Not settled by r6 (timings).** The probe's other changes since r5 are
races: `cb-thread-trace` saw `CALLBACK_THREAD`'s `WOM_CLOSE` before
`waveOutClose` returned (r5 after it), and `event-bad-delay-min ... kill=97`
(r5 `kill=0`): the one-shot 1 ms event had fired and gone before
`timeKillEvent`, as `event-oneshot-kill-after-fire 97` says it does. D509
and D514 stand.

**4. The fixture (amends D520 item 4).** `m9_playsound` checks every answer
above as Windows': `PlaySound(NULL)` returns no earlier than the other
thread's synchronous sound ended; a new asynchronous sound returns at once
beside a synchronous one on another thread, which plays to its end; whether
the asynchronous sound waited for it (`SND_NOSTOP` right after it ended) is
a [minwine] line, observed natively; a refused memory image stops the
playing sound and leaves 2 for the next name not found; an asynchronous
name not found after a memory sound is TRUE with 2; an asynchronous unknown
alias ID is FALSE with 1814; a LIST chunk before `fmt ` plays. The riff
family ends with a memory sound both play (`plain-last`): minwine refuses
its 999 Hz image (a recorded difference), which now forgets the memory
sound, and the alias family after it wants Windows' 3. It claims no
`native-windows` profile: its r6 run failed, a passing run of this version
is needed first (run r7).

**5. The probe (r7 lines, D477 item 2's pattern).** `ps-r7-null-during-sync`
(the duration of `PlaySound(NULL)` 300 ms into a 2 s synchronous sound on
another thread, and that thread's result and duration),
`ps-r7-sync-then-async-queued` (`SND_NOSTOP` right after the other thread's
sound ended: FALSE if the asynchronous sound waited for it),
`ps-r7-sync-then-sync` (a second synchronous sound while one plays on
another thread: both durations), `ps-r7-missing-after-async-missing` (does
an asynchronous name not found forget the memory sound),
`ps-r7-file-cut-while-async` (does a refused file stop the playing sound),
`ps-r7-resource-missing-async` (1812 asynchronously); the
`mem-data-far-past-riff` line moves to the end of the family, after the
others, since it faults on Windows.

**6. Still to check.** The `ps-r7-*` points of item 5; whether Windows
reads a resource's `data` chunk past its size as it reads memory; D520
item 5's remaining points (none of r6's lines asked them); and D513, D514
and D515's remaining points, the physical session.

**Rules out.**
- `PlaySound(NULL)`, a new sound or a refused image asking a synchronous
  sound on another thread to stop.
- A refused memory image that leaves the playing sound alone, or the
  memory sound's 3 after it.
- 3 from an asynchronous call; TRUE from an asynchronous 1814.
- Clipping a memory image's `data` chunk at its RIFF size.
