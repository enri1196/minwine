# D518. M9 Task 33: PlaySound and sndPlaySound over waveOut (amends D499, D503)

- **Status:** active
- **Recorded:** 2026-11-28
- **Milestone:** M9
- **Amended by:** D520, D523
- **Superseded by:** —

**Decision.** `PlaySound`, `PlaySoundA`, `PlaySoundW`, `sndPlaySoundA` and
`sndPlaySoundW` play PCM or IEEE-float WAVE data from memory, a file, a
`WAVE` resource or a registry alias through winmm's own waveOut path (one
`WAVE_MAPPER` stream per sound, `CALLBACK_EVENT`, D513 and D514), one sound
at a time per process; every answer below is native runs r1 to r4's
(`m9_winmm_probe`'s `ps-*` lines; r4, run 46186161982, is the one with a
wave device, r1 to r3 had none;
`docs/m9-evidence/task33-winmm-probe-r<N>-windows/`) or, where they say
nothing, the documented rule or a recorded choice marked **to check**,
with the new probe line that settles it in native run r5. minwine seeds no
sound scheme and plays no sound of its own invention. This makes D499 item
4 exact (it amends D499) and gives the probe new lines that write and
delete temporary `HKCU` keys (it amends D503 item 1, which kept the probe to
observation). Taken by the agent as Task 33's slice 5, as D513 to D515 were.

Pages re-read on 2026-11-28 (WebFetch): the archived PlaySound page
(`previous-versions/dd743680`) and sndPlaySound page
(`previous-versions/dd798676`), "Playing WAVE Resources", "Simple Audio
Playback", "Resource Interchange File Format (RIFF)" (the XAudio2 guide)
and "Notification Sounds for Legacy Audio Applications". The
`api/playsoundapi` reference pages answer 404. No Microsoft Learn page
describes the `HKCU\AppEvents\Schemes` layout; the probe's
`ps-registry-*` lines show it (r1 to r4: `AppEvents\Schemes` default value
REG_SZ 18 bytes, `Apps\.Default\SystemAsterisk\.Current` and
`Apps\.Default\.Default\.Current` REG_SZ 80 bytes).

**1. Exports.** At Windows' ordinals (r1 `export-winmm`, D510 item 5):
`PlaySound` 10, `PlaySoundA` 11, `PlaySoundW` 12, `sndPlaySoundA` 135,
`sndPlaySoundW` 136; minwine's table now starts at 10. The bare
`PlaySound` is `PlaySoundA` (the documented ANSI form of the generic
name); **to check** (`ps-export-bare-is-a`).

**2. Sources** (`fdwSound`, in this order):
- `pszSound` NULL stops the sound playing in the process, waits until it
  stopped, and answers TRUE whatever the flags (r4 `ps-null 1 0`,
  `ps-purge 1 0`, `ps-snd-null 1 0`, `ps-stop-loop 1 0 11.2` ms).
- `SND_ALIAS_ID` (both of its bits): the eight documented IDs
  (`SND_ALIAS_SYSTEMASTERISK` and the others, `sndAlias(ch0, ch1)`) name
  the aliases `SystemAsterisk`, `SystemQuestion`, `SystemHand`,
  `SystemExit`, `SystemStart`, `SystemWelcome`, `SystemExclamation` and
  `SystemDefault`; any other value is not found with
  `ERROR_RESOURCE_NAME_NOT_FOUND` (1814), r1 to r4 `ps-snd-bad-flag 0
  1814` (sndPlaySound with `SND_ALIAS_ID` and a string pointer).
- `SND_RESOURCE` (both bits): `FindResourceW(hmod, name, "WAVE")` (NULL
  `hmod` the executable), `LoadResource`, `LockResource`,
  `SizeofResource`; not found answers FindResource's error (r1 to r4
  `ps-resource-missing 0 1812`, the probe has no resources).
- `SND_MEMORY`: `pszSound` is the RIFF image; its length is the RIFF size
  plus 8.
- `SND_ALIAS`: the alias only, also when `SND_FILENAME` is set too (r1 to
  r4 `ps-alias-and-file 0 2` for a missing name; with an existing file
  **to check**, `ps-alias-and-file-existing`).
- `SND_FILENAME`: the file only.
- none of these: the alias first, then the name as a file (r4
  `ps-file-noflag 1 0`, `ps-noflag-missing-nodefault 0 2`).
An alias is the default value (REG_SZ or REG_EXPAND_SZ, environment
strings expanded, not empty) of
`HKCU\AppEvents\Schemes\Apps\<app>\<alias>\.Current`, where `<app>` is
`.Default`, or with `SND_APPLICATION` the executable's file name without
its directory and extension (**to check**, `ps-app-alias`; Microsoft
documents only that it is "an application-specific alias in the
registry"). The value names a file. The WIN.INI `[sounds]` section is not
read (minwine has no WIN.INI mapping). A file is found with
`SearchPathW(NULL, name, NULL, ...)`, the standard search order: Microsoft's
PlaySound page lists the current, Windows and system directories and
PATH, SearchPath puts the application's directory first, a recorded
difference; no extension is added (**to check**, `ps-file-noext`). A name
of 256 characters or more, or one the A forms cannot convert, is not found
(the documented maximum is 256 with the terminator; **to check**,
`ps-long-name-nodefault`). Not found answers `ERROR_FILE_NOT_FOUND` (2)
for aliases, files and searches (r1 to r4 `ps-alias-missing-nodefault 0
2`, `ps-file-missing-nodefault 0 2`, `ps-snd-missing-nodefault 0 2`).

**3. The default sound.** A sound not found without `SND_NODEFAULT` plays
the alias `.Default` (`Apps\.Default\.Default\.Current`) instead (r4
`ps-alias-missing-default 1 0 1389.4`, `ps-file-missing-default 1 0`).
When that is not found either, the call "makes no sound and returns FALSE"
(both pages), with the first lookup's error (a choice: the runner always
has a scheme). minwine seeds no scheme, so with no scheme the program wrote
itself `SystemAsterisk` and every other alias are not found: FALSE with
`ERROR_FILE_NOT_FOUND`, with or without `SND_NODEFAULT` (Windows plays its
sounds: r4 `ps-alias-asterisk 1 0 1372.7`, `ps-alias-id-asterisk 1 0`); a
recorded difference, a state Windows has after the user picks "No Sounds"
and deletes the default's file, never a sound minwine makes up.

**4. Flags.**
- `SND_SYNC` (0): played on the caller's thread; TRUE once the data played
  (r4 `ps-mem-sync 1 0 166.6` ms for 100 ms of sound). Without a wave
  device (or when the open fails) FALSE, the last error untouched (r1 to r3
  `ps-mem-sync 0 0`, `ps-file-sync 0 0`, `ps-snd-mem 0 0`).
- `SND_ASYNC`: the source is found and parsed on the caller's thread
  (errors answer at once; **to check**, `ps-alias-missing-async-nodefault`,
  `ps-file-missing-async-nodefault`, `ps-mem-junk-async`), its bytes are
  copied, and a new thread of winmm's plays them; TRUE at once (r4
  `ps-mem-async 1 0 6.3` ms), also without a device (r1 to r3
  `ps-mem-async 1 0`, `ps-file-async 1 0`). The copy is minwine's: the
  page says that with `SND_MEMORY | SND_ASYNC` "the memory buffer ... must
  remain valid until the sound has completed playing", so Windows reads
  the caller's buffer; minwine's copy makes a program that frees it early
  still work, and a program that rewrites it while it plays hears the old
  data (a recorded difference).
- `SND_LOOP` with `SND_ASYNC`: one header with `WHDR_BEGINLOOP |
  WHDR_ENDLOOP` and `dwLoops` 0xFFFFFFFF (D514 item 3), until stopped (r4
  `ps-mem-async-loop 1 0`, `ps-mem-nostop-while-looping 0 0`). Without
  `SND_ASYNC` ("you must also set") the sound plays once, synchronously
  (**to check**, `ps-loop-sync`, run on a helper thread that the probe
  stops after 1.5 s if it has not returned).
- `SND_NOSTOP`: while a sound plays, FALSE at once with the last error
  untouched (r4 `ps-mem-nostop-while-looping 0 0 0.0`); checked before the
  source is looked at. Without it a call stops the playing sound, and waits
  until it stopped, before it looks for its own (a choice: "attempts to
  stop any sound that is currently playing"; **to check**,
  `ps-missing-stops-async`). A synchronous sound stopped from another thread
  answers TRUE (**to check**, `ps-sync-stopped`).
- `SND_NODEFAULT`: item 3.
- `SND_PURGE`: "Not supported": ignored, as its NULL-name use is item 2's
  stop (r4 `ps-purge 1 0`); with a name the name plays (**to check**,
  `ps-purge-name-nodefault`).
- `SND_NOWAIT`: "The function ignores this flag": ignored.
- `SND_SENTRY`: plays; no visual cue, which is Windows' answer while the
  user has not enabled SoundSentry (minwine has no SoundSentry).
- `SND_SYSTEM`: plays in the process's own session, logged once as
  `restriction winmm-playsound-system absent` (minwine's mmdevapi has no
  cross-process system-sounds session; D489).
- `SND_RING` (0x100000 alone) and unknown bits: ignored (**to check**,
  `ps-ring`).
- `SND_APPLICATION`: item 2.
The return is a BOOL; the last error is set only where items 2 and 3 name
a code, and restored to its value at entry on success (r4: every success
line shows the 0 the probe set, also `ps-file-noflag`, whose alias lookup
failed first).

**5. One sound at a time.** The process has one playing slot: a claim, a
generation, a stop request. A new sound (without `SND_NOSTOP`) asks the
playing one to stop (`waveOutReset`) and waits until it ended, then claims
the slot; a stop (`pszSound` NULL) does the same and returns. A
synchronous sound plays on its caller, an asynchronous one on a thread
winmm starts for it (`CreateThread`, the DLL pinned once), which frees the
copy and ends after `waveOutClose`. Sounds in other processes are not
affected.

**6. The RIFF parser** (`crates/winmm`, `sound::parse`, no allocation): a
`RIFF` header whose form is `WAVE`; chunks inside the RIFF size and the
bytes available, word-padded, in any order; the first `fmt ` and the first
`data` count, `LIST` and any other chunk are skipped; a chunk header past
the end ends the walk; a `fmt ` or `data` chunk whose size runs past the
end is refused (truncated; **to check**, `ps-mem-data-past-riff`). The
format is read as waveOut reads it (`format_len`: 16 bytes for PCM, 18 for
other tags with `cbSize` 0 when the chunk has 16, 40 for an extensible one)
and checked by `check_format` for `WAVE_MAPPER` (D513 item 4): PCM and
IEEE float, 1 or 2 channels, the block align checked. Anything else
answers FALSE with the last error untouched (r1 to r4 `ps-mem-junk 0 0`):
not RIFF/WAVE, no `fmt ` or no `data`, a short `fmt `, a format waveOut
refuses; compressed tags (ADPCM, IMA ADPCM, GSM 6.10, MP3), which Windows
plays through ACM, log `restriction winmm-acm absent` and formats beyond
the audio service `restriction winmm-format absent`, as waveOutOpen does
(D501, D513). Empty data plays nothing and answers TRUE. Sizes are 32-bit,
all arithmetic 64-bit; the walk advances at least 8 bytes a chunk.

**7. sndPlaySound** is `PlaySound(lpszSound, NULL, fuSound)` with the flags
passed through (the documented subset is SYNC, ASYNC, NODEFAULT, MEMORY,
LOOP, NOSTOP, SENTRY, SYSTEM; r1 to r4 `ps-snd-bad-flag 0 1814` shows a bit
outside it acting as in PlaySound). The A forms convert a name with
`MultiByteToWideChar(CP_ACP)`; memory images, alias IDs and integer
resource IDs pass through.

**8. The fixture** `m9_playsound` (`tests/guest-progs/m9_playsound.c`,
resource script `m9_playsound.rc`; case
`tests/conformance/m9_playsound/case.txt`), `oracle = no`, profile
`audio-loopback`, D496's native mode as `m9_waveout` has it (D515 item 4):
relations only, every Windows-observed value checked with its r4 line,
every choice above checked under minwine and printed as an `observe` line
natively. Tones: left 550 Hz at 0.5 for 600 ms from `SND_MEMORY |
SND_SYNC` (44,100 Hz 16-bit stereo), then right 1,210 Hz at 0.25 for 600
ms from `SND_FILENAME | SND_SYNC` of a file the program writes to its
temporary directory (frequencies none of the other audio cases use); every
other sound is digital silence, checked by its timing and its answers. A
`WAVE` resource is embedded with the toolchain's windres (`// rc:`, D441)
as a raw data block of 8-bit silence, so `SND_RESOURCE` is covered.

**Rules out.** A built-in or generated default sound; a sound scheme
seeded in the prefix; a second audio path beside waveOut; playing
compressed WAVE data through a codec of minwine's own (D499); treating
`SND_PURGE` or `SND_NOWAIT` as anything but ignored without native
evidence.
