# D520. M9 Task 33: what native run r5 settled for waveOut and PlaySound (amends D515, D518)

- **Status:** active
- **Recorded:** 2026-11-28
- **Milestone:** M9
- **Amended by:** D521, D523
- **Superseded by:** —

**Decision.** The "to check" points of D518 that native run r5 answers are
settled as below, minwine now answering as Windows does where it differs;
`m9_playsound`'s `differs` lines in r5 are Windows' answers and the fixture
and the DLL follow them; `m9_waveout`'s first native run passed with no
`differs` line, which settles every relation it checks (amends D515 item
4, whose claim it now has the evidence for; item 1 says why the case does
not claim the profile yet). Task 33's slice 6, taken by the
agent within the task's instructions, as D513 to D518 were.

Evidence (read, never edited): run r5, 46196453484, `audio=vbcable`, built
from a3e2e6d: `docs/m9-evidence/task33-winmm-probe-r5-windows/` (the
`ps-*` lines, cited by name; r1 to r4's are D518's) and
`docs/m9-evidence/task33-winmm-r5-windows/<program>/` (`m9_waveout` exit 0,
`m9 waveout: pass`; `m9_playsound` exit 6). No Microsoft Learn page was
needed beyond D518's list: the archived PlaySound page re-read for it says
nothing of the points below.

**1. waveOut: settled, Windows agrees.**
- r5's waveOut lines equal r4's except timings, so D513 and D514 stand.
  One line changed: `cb-thread-trace open:h:0` (r4 `open:w?:0`):
  `CALLBACK_THREAD`'s `WOM_OPEN` carries the handle, as D514 item 6 says;
  r4's probe read the message before it had stored the handle.
- `m9_waveout` natively: every check passes (devices, formats, tone,
  header, callbacks with the window delivery, control, loops, volume;
  `follow` is skipped natively by design). Its `observe formats` lines
  (`pcm16-2-768000 0`, `float64-2-48000 0`, `adpcm-mapper 0`) are the
  recorded differences of D513 item 4 (Windows opens them; minwine refuses
  them with its restriction lines). The run is the case's native evidence
  (`docs/m9-evidence/task33-winmm-r5-windows/m9_waveout`), but the case
  cannot claim `native-windows` as it stands: the case loader refuses
  `stderr-has` and `stderr-lacks` beside that profile (M9 Task 05's rule),
  and the case needs both for its restriction lines. The run's observation
  names the case `m9_waveout`, so a second case cannot take the claim
  either. How to claim it (moving the stderr lines, or letting the replay
  ignore them) is left open, not decided here.

**2. PlaySound: settled, Windows agrees with D518.**
`SND_PURGE` with a name looks the name up (`ps-purge-name-nodefault 0
2`); an unknown alias ID 1814 (`ps-unknown-id-nodefault 0 1814`); junk
memory with `SND_ASYNC` FALSE with the error untouched (`ps-mem-junk-async
0 0`); `SND_NOWAIT`, `SND_SENTRY`, `SND_SYSTEM`, `SND_RING` and `SND_PURGE`
with an image play (`ps-nowait`, `-sentry`, `-system`, `-ring`,
`-purge-mem 1 0`); no `fmt `, no `data`, a 14-byte `fmt ` and 12-bit samples
refused with the error untouched (`ps-mem-no-fmt`, `-no-data`,
`-short-fmt`, `-bits-12 0 0`); empty data TRUE (`ps-mem-empty-data`);
float played (`ps-mem-float`); the probe's ADPCM image refused, FALSE with
the error untouched (`ps-mem-adpcm 0 0`; minwine refuses every compressed
tag and logs `winmm-acm`); `SND_LOOP` without `SND_ASYNC` plays once
(`ps-loop-sync by-itself 1 162.8`); a file cut inside its data refused
(`ps-file-cut 0 0`); aliases of the program's own, with and without
`SND_ALIAS`, REG_EXPAND_SZ expanded, and `SND_APPLICATION` naming
`Apps\<executable name without extension>` (`ps-own-alias`,
`-own-alias-noflag`, `-expand-alias`, `-app-alias 1 0`,
`-app-alias-without-flag 0 2`, `-own-alias-deleted 0 2`). Kept: Windows
plays 999 Hz PCM (`ps-mem-rate-999 1 0`), which the audio service cannot
carry (D513 item 4, `restriction winmm-format absent`).

**3. PlaySound: changed, Windows differs (amends D518).**
- *The bare `PlaySound` is its own function (item 1).* `ps-export-bare-is-a
  no` (and `m9_playsound`'s `bare-export-is-a 0`): its address is not
  `PlaySoundA`'s. minwine exports it as a function of its own at ordinal
  10 that behaves as `PlaySoundA` (the documented ANSI form of the generic
  name); which form Windows' bare export takes is to check
  (`ps-export-bare-is-w`, `ps-bare-ansi-name`).
- *A sound not found does not stop the playing one (item 4, D518's "to
  check").* After an asynchronous sound started, a missing alias failed and
  the sound still played (`ps-missing-stops-async-missing 0 3`, then
  `-nostop 0 0`; `m9_playsound`'s `nostop-after-missing 0 0`). minwine
  looks the sound up and parses it first; only a sound that will play (its
  own or the default sound) stops the playing one and waits for it (item
  5's claim). A refused image is looked at first too, so it stops nothing
  (to check).
- *A NULL name stops only an asynchronous sound (items 2 and 5).* A 2 s
  synchronous sound on another thread played to its end and answered TRUE
  after a `PlaySound(NULL)` 300 ms in (`ps-sync-stopped stopped 1 2063.3`;
  `m9_playsound`'s `it stopped early got 0`, `sync-stopped-result 1`). The
  slot now knows whether its sound is synchronous; the stop asks only an
  asynchronous one, and `PlaySound(NULL)` returns TRUE at once while a
  synchronous sound plays elsewhere. A new sound still stops a synchronous
  one playing on another thread and waits (to check, `ps-sync-then-async`).
- *`SND_ASYNC` with a sound not found answers TRUE (item 4).* With the
  not-found error set (`ps-alias-missing-async-nodefault 1 2`,
  `ps-file-missing-async-nodefault 1 2`); a refused image stays FALSE with
  the error untouched (`ps-mem-junk-async 0 0`). minwine answers TRUE with
  the lookup's error for every not-found code of an asynchronous call
  (1812 and 1814 by inference).
- *The not-found error is 2 or 3 (item 2).* r5 shows `ERROR_PATH_NOT_FOUND`
  (3) where D518 has `ERROR_FILE_NOT_FOUND` (2), for the same calls. Every
  r5 line fits one rule: **3 when the last sound the process started came
  from memory (`SND_MEMORY`) and no `PlaySound(NULL)` came after it; 2
  otherwise** (a process that started no sound, or whose last sound came
  from an alias, a file or a resource, or after a NULL call). The 3s:
  `ps-missing-stops-async-missing` (after an asynchronous image), and in
  `m9_playsound` the alias family's four missing names (after the riff
  family's images), `flags purge-missing-nodefault` (after an image with
  `SND_PURGE`) and `threads missing` (after an asynchronous image). The 2s:
  r1 to r5's `ps-alias-missing-nodefault` (an image looped, then
  `PlaySound(NULL)`), `-noflag-missing-nodefault` (after alias sounds),
  `-file-missing-nodefault`, `-alias-and-file`, `-snd-missing-nodefault`
  (after file sounds), `-purge-name-nodefault` and the two asynchronous
  ones (after `ps-final-stop`), `-app-alias-without-flag` and
  `-own-alias-deleted` (after alias sounds), and `m9_playsound`'s
  `file missing-nodefault`, `alias application-alias-without-flag` and
  `deleted-alias` (after file or alias sounds). A failed call changes
  nothing (the alias family's 3s run on after a failure). Microsoft
  documents no code; why Windows answers so is not known, so the rule is an
  inference from these 20 lines, and the probe asks it directly
  (`ps-r6-missing-after-*`). It applies to every not-found name (alias,
  file, search); 1812 and 1814 are unchanged.
- *A name of 256 characters or more fails with the error untouched (item
  2).* `ps-long-name-nodefault 0 0` (300 characters); D518 answered 2.
- *A file name without an extension gets `.wav` (item 2).* `ps-file-noext 1
  0` (the probe played `m9winmm` from `m9winmm.wav`; `m9_playsound`'s
  `no-extension-added 1`): minwine's SearchPathW gets `".wav"` as its
  extension, which SearchPath adds only to a name without one.
- *`SND_ALIAS` with `SND_FILENAME` is the alias, then the file (item 2).*
  `ps-alias-and-file-existing 1 0` played the existing file (and
  `m9_playsound`'s `alias-and-existing-file 1`); a missing name is still
  not found (`ps-alias-and-file 0 2`). It is the search of a name without a
  source flag.
- *The RIFF walk (item 6).* A `data` chunk counts only after the `fmt `
  chunk: LIST, `data`, a junk chunk, then `fmt ` is refused with the error
  untouched (`ps-mem-list-order 0 0`; `m9_playsound`'s `list-and-order
  0`); whether a LIST before `fmt ` is skipped is to check
  (`ps-mem-list-first`). In a memory image a `data` chunk that runs past
  the RIFF size plays the bytes inside it (`ps-mem-data-past-riff 1 0`,
  one byte past; `m9_playsound`'s `data-past-riff 1`), while a file whose
  `data` chunk runs past the file's end is still refused (`ps-file-cut 0
  0`); how far past is to check (`ps-mem-data-far-past-riff`).

**4. The fixture (amends D518 item 8).** `m9_playsound` checks every answer
above as Windows' (its observed values become checks where minwine now
agrees), wants the not-found code of item 3's rule, checks that a
synchronous sound on another thread plays to its end after
`PlaySound(NULL)`, and keeps observing natively only the recorded
differences (no default sound or scheme, 999 Hz, a NULL module's resource).
It claims no `native-windows` profile: its r5 run failed, a passing run of
this version is needed first (run r6), and its case has `stderr-has` lines,
the obstacle item 1 describes for `m9_waveout`.

**5. Still to check.** The bare export's form; a new sound against a
synchronous one on another thread; a refused image against a playing
sound; the not-found rule's own probe lines; LIST before `fmt `; a `data`
chunk far past the RIFF size; whether an asynchronous call's 1812 or 1814
also answers TRUE; and D513, D514 and D515's remaining points (the
default's place in the device order, `WAVE_MAPPER` following a default
change, the worker's priority, the device-interface path, the message
pointer checks, mono and zero volumes, the playback rate's effect, device
loss, the bit `waveOutPrepareHeader` refuses, `reserved` after done, nested
loop starts, MMTIME sizes 5 to 11, the window delivery under a profile with
a display and the owned sink), the physical session.

**Rules out.**
- Stopping the playing sound for a sound that is not found, or a
  synchronous sound on another thread for `PlaySound(NULL)`.
- FALSE from an asynchronous call whose name is not found.
- A fixed not-found code: the code follows item 3's rule.
- A `data` chunk before `fmt `, or a memory image refused for a `data`
  chunk one byte past its RIFF size.
- The bare `PlaySound` at `PlaySoundA`'s address.
