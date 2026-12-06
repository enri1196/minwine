# D732. M9 Task 45: the target scripts amended from the first runs (amends D242)

- **Status:** active
- **Recorded:** 2026-12-06
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

**Decision.** Three of D242's four scripts change, from Task 45 slice 1's runs
under the pinned GE-Proton (11-7) and from the programs' own sources at their
pinned versions. The user accepted all of them on 2026-12-06. Every target
runs with no audio (the user's rule for Task 45).

- **Chocolate Doom 3.1.1.** The command gains `-nogui`, and the end state's
  exit status is **255**, not 0. At 3.1.1, `G_CheckDemoStatus` reports a
  timedemo's result through `I_Error`, which shows an SDL message box unless
  `-nogui` is given (on Windows `I_ConsoleStdout()` is always false) and then
  calls `exit(-1)`. Without `-nogui` the run waits on the box until it times
  out (slice 1, Proton run `20261206T221656Z`); with it the run ends with
  status 255 and the line `timed 7117 gametics in … realtics` (run
  `20261206T222209Z`). The end state is that line, with 7117 gametics, and
  status 255. `SDL_RENDER_DRIVER=software`, D242's open note, is set in the
  case file.
- **SumatraPDF 3.6.1.** `-for-testing` is dropped: it arrived after 3.6.1,
  which takes it as a file name. The benchmark run is `-bench <fixture.pdf>`
  and its end state is the per-page lines (`page count: 3`, three `pageload`
  and three `pagerender` lines, `Finished`), passed twice under Proton. Its
  exit status is 1: at 3.6.1 `WinMain` starts with `exitCode = 1` and
  `-bench` leaves it unchanged, so the case checks 1 (D242 named no status
  for the benchmark). The GUI run and D542's second-instance step are
  unchanged.
- **OpenTTD 15.3.**
  - Adds `-s null -m null` (no sound or music driver), with `-v win32`
    as before.
  - Gains its graphics base set as a pinned companion: OpenGFX 8.0,
    `https://cdn.openttd.org/opengfx-releases/8.0/opengfx-8.0-all.zip`,
    3,583,152 bytes, SHA-256
    `43a0c1dabf39cb865394f3a6cc36d4da5c10ecfaaf55652043104806810903be`,
    GPL-2.0; the contained `opengfx-8.0.tar` (SHA-256
    `9389bcb0807058c80bd95121e978f05d9ef86b4b1bc3ac2da8da8bb02456043c`) is
    staged into `baseset/` as it is. The CDN publishes no checksum file; the
    hash pins the download made on 2026-12-06.
  - Gets a real end state in place of "the window shows the game", which
    Task 45 item 3 does not accept: an original fixture save is loaded, a
    console script run by the game itself waits a fixed number of ticks and
    writes a file of its own (a save or its screenshot), and quits; the end
    state is that file's presence and checked content, and exit status 0.
    The exact console commands and the check are fixed in the case file
    when the first run shows them, without changing this rule.
- **Notepad++ 8.9.9.** Unchanged except for what D242 left to the case file:
  the typed string is `minwine-`, fixtures A and B are small original text
  files (CRLF), and auto-update stays off through the zip's own
  `disableNppAutoUpdate.xml`.

**Rules out:** checking a program's exit status where its own source sets
another one; a run that can only end on a timeout; any target playing audio.
