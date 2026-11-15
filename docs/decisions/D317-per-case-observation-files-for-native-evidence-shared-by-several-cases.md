# D317. Per-case observation files for native evidence shared by several cases

- **Status:** active
- **Recorded:** 2026-11-15
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

A native Windows evidence folder that several cases claim holds one
`observation-<case>.txt` per claimed case, and `cargo xtask m9-check --profile
native-windows` replays a case from its own `observation-<case>.txt` when the
folder has one, else from the folder's `observation.txt` (D241). Each such file
marks every exe the folder's `SHA256SUMS` lists and the folder does not keep as
`not-retained`, its own and the other cases'.

**Context.** D241's replay read one `observation.txt` per folder and refused an
observation for another case, so a run of two claimed cases could replay only
one of them. Two such runs are claimed: `docs/m9-evidence/task11-r2-windows/`
(`m9_uring`, `m9_overlapped_native`) and `docs/m9-evidence/task12-r2-windows/`
(`m9_iocp`, `m9_tpio`). The user chose this file over splitting those folders
into per-case subfolders or rerunning them natively (2026-11-15, through Task
20's session), after every runner the Task 11 to 17 runs used was shown
byte-identical to a committed script.

**Consequences.** One folder can replay several cases without moving or
rehashing the files of the run. The m9-inherit-windows workflow, since
4d5d922, writes one folder per program with its own `observation.txt`, so new
runs need no per-case file. A per-case file is read even when it is wrong: an
`observation-<case>.txt` for another case is an `error`, never a fallback.

**Rules out.** Choosing among several observations by content, or letting a
folder's `observation.txt` vouch for a case it does not name.

Evidence: the native evidence replay paragraphs in the Task 11 to 20 execution
records of `docs/m9-implementation-tasks.md`.
