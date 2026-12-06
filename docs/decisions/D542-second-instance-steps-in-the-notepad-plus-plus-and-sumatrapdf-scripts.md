# D542. Second-instance steps in the Notepad++ and SumatraPDF scripts

- **Status:** active
- **Recorded:** 2026-11-28
- **Milestone:** M10
- **Amended by:** D734
- **Superseded by:** —

**Decision.** The user accepted the launcher plan's Draft D on 2026-11-28.
Two of the D242 scripts get a second-instance step after their current
steps. While the first copy runs, the program is started again in the same
prefix, with no options but the file:

| Target | Added step | Added end state |
|---|---|---|
| Notepad++ 8.9.9 | after the first copy has opened fixture A, start `notepad++.exe` with fixture B | the second process exits 0 within 5 s; the first copy has both files open: its `session.xml` lists A and B after it closes |
| SumatraPDF 3.6.1 | after the first copy shows fixture PDF A, start `SumatraPDF-3.6.1-64.exe` with fixture PDF B, without `-reuse-instance` | the second process exits 0 within 5 s; the first copy opened B: its `SumatraPDF-settings.txt` lists both in `FileStates` after it closes |

- **Both end states are files the programs write themselves** (Task 45
  item 3). That they list both files follows from the programs' defaults
  ("remember current session" in Notepad++, `RememberOpenedFiles` in
  SumatraPDF). This is still to be confirmed by the first scripted run on
  Windows; if a default proves different, the end state needs a new entry.
- **`-reuse-instance` is not used.** At 3.6.1 it always hands over through
  DDE (`DDEExecute`), which minwine does not have. A plain second launch
  hands over with one `WM_COPYDATA`, because `ReuseInstance` and `UseTabs`
  are on by default. The second launch tests that hand-over (launcher plan
  §6.3).
- **Neither step changes a pinned hash, fixture or profile.** The fixture
  files B are new and will be pinned with A when Task 45 writes the case
  files.

**Context.** Phase 4b of the launcher plan (`docs/launcher-plan.md` §3,
§6.3) is real-program second-instance scripts for the D242 targets that
have a single-instance hand-over. Chocolate Doom and OpenTTD have none and
keep their scripts. Neither program runs under minwine yet, so nothing has
run these steps. Each program's hand-over is reproduced by the
self-checking case `m9_second_instance` instead, with the same calls in the
same order as its source at the pinned version.

**Consequences.** Task 45 writes these steps into the two case files when it
writes the rest. Until then, the hand-overs are covered only by
`m9_second_instance`. Notepad++'s hand-over also needs D543.

It amends **D242** (the scripts and end states of two targets).

Evidence: `docs/launcher-plan.md` §6.3, `tests/guest-progs/m9_second_instance.c`,
`tests/conformance/m9_second_instance/case.txt`.
