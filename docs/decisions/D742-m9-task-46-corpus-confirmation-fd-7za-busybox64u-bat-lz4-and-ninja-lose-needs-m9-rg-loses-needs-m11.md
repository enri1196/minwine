# D742. M9 Task 46: corpus confirmation; fd, 7za, busybox64u, bat, lz4 and ninja lose needs=M9, rg loses needs=M11 (amends D179, D195, D736)

- **Status:** active
- **Recorded:** 2026-12-07
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

**Decision.** In `tests/corpus/manifest.txt`, fd, 7za, busybox64u, bat,
lz4 and ninja lose their `needs=M9` tags and rg loses its `needs=M11` tag.
They are ordinary corpus cases now: `cargo xtask conformance --corpus`
and the plain `cargo xtask conformance` run them, and their approved
cases and goldens are unchanged. gojq and curl keep `needs=M11`. The user
decided on 2026-12-07 that the tags go if each program passes its approved
case three times from a fresh prefix and once in a retained prefix. All
32 runs passed (`docs/m9-evidence/task46-corpus-confirm/`).

**Context.** Task 46 instruction 4 removes an M9 tag only after the
program's approved run passes from a fresh prefix with verified
companions; its validation asks for three repetitions and fresh- and
retained-prefix tests. Steps 1 and 2 (D735 to D738) brought these programs
to match their goldens once each, through step 1's script, because the
runner skips a tagged case even when it is named. rg's only static
blockers were `ProcessPrng` and `GetUserProfileDirectoryW` (D736, D737).
python is in the confirmation too, but it has no tag to change: D576
removed its `needs=M9` when Task 35 made it pass.

**How the runs were made.** Each run is the conformance runner's own
comparison (exit, stdout, stderr without minwine's lines, the work tree,
no process left behind), with the debug engine the runner builds:

1. Fresh prefix: `cargo xtask conformance <case>`, which deletes the
   case's prefix and work directory, stages the program and companions
   after checking their SHA-256 against the manifest, and lets minwine
   create the rest of the prefix. Three times per program.
2. Retained prefix: `cargo xtask conformance --keep-prefix <case>` right
   after the third fresh run, in the prefix that run created and left
   (registry hives, profile folders, the share catalog), with the program
   restaged over itself and a fresh work directory.

The runner gains `--keep-prefix` for step 2: before, every run deleted the
prefix, so a retained-prefix run could only have been compared by hand.
It changes nothing else, and m9-check's runs keep a fresh prefix. Test:
`conformance::tests::keep_prefix_runs_in_the_previous_prefix_and_a_fresh_work_directory`.

After the tag change, `cargo xtask conformance --corpus` exits 0 with 17
cases ok and curl and gojq excluded for M11, and `--corpus --repeat 20`
passes every case 20 times. No run failed and no output varied: stderr was
empty and stdout equal to the golden in all 32 confirmation runs. The
corpus binaries are not in the repository, so a run without them fails
its corpus cases, as for the corpus cases that were already untagged.

**Amends.**
- D179: its table of tags for corpus-7za, corpus-busybox, corpus-bat,
  corpus-fd and corpus-rg, and its tags for corpus-lz4 and corpus-ninja,
  no longer hold. corpus-curl and corpus-gojq keep theirs.
- D195: "its rg and gojq `needs=M11` tags stand" holds for gojq only.
- D736: "The `rg` and `gojq` `needs=M11` tags ... are not changed here"
  stays true of D736; rg's tag is changed here, on the user's decision,
  after the runs D736 called for.

**Not changed.** gojq (stops at `SetProcessPriorityBoost`, D738) and curl
keep `needs=M11`. No golden, case argument or companion changed, and no
blocker was reclassified. D209's acceptance of the tags as M8b's closure
state is history and is not amended.
