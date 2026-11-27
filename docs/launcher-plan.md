# Launchers and cooperating processes: plan

Status: draft, 2026-11-26. Nothing here is decided until it is recorded as a
D entry. Entries this plan proposes are marked "proposed, not recorded".

## 1. Why

Many games are started by a launcher, or run beside a store client, and the two
programs cooperate. The target set (`tests/targets/manifest.txt`) has eight
`win32` entries. Each is a standalone free program, and none of them needs a
second process to start or run. So the current targets cannot detect a gap
here. The 3D tiers that would bring launchers in are chosen in M10 (plan §5.2).

The plan lists "launchers' child processes" under M11. This plan moves the
observation work forward, into M9, so that the architecture choices are made
from evidence before M10 selects targets. The implementation phases (§5,
phases 3 and 4) need a milestone chosen by the user (§7).

## 2. What minwine does today

The rules below come from the decisions that are in force.

| Behaviour | Within a family (a root and its descendants, D223, D272) | Between independent roots (two `minwine run` launches, same prefix) |
|---|---|---|
| `CreateProcess`, inherited handles, waiting on a process and reading its exit code | yes (D271, D272, Task 14) | — |
| Named events, mutexes and semaphores | yes, through the arena name catalog (D273) | no: `STATUS_OBJECT_NAME_NOT_FOUND` (D273, asserted by a test) |
| Named sections (shared memory by name) | no, each name stays in the creating process (D273, "not yet family-wide") | no |
| Named pipes | yes | yes, the pipe names are per prefix (D284) |
| Registry, file sharing, byte-range locks | yes | yes, per prefix (D289, D304) |
| Another process's HWND (`FindWindow`, `SendMessage`, `WM_COPYDATA`, `HWND_BROADCAST`) | no, an invalid handle (D334) | no |
| `OpenProcess` by process id | only for the process itself and its own children. Any other family member, the parent included, gets error 50, `ERROR_NOT_SUPPORTED` (D278, §6.1). | no |

## 3. Launcher behaviours to cover

| # | Behaviour | Typical use |
|---|---|---|
| B1 | The launcher starts the game as a child, passes arguments and an inherited event or pipe, waits for it to exit and reads its exit code | almost every launcher |
| B2 | The game opens an event, mutex or semaphore **by name** that the launcher created | "launcher is running" checks, ready signals |
| B3 | The game opens a **named section** that the launcher created, and both sides see each other's writes | shared status blocks, overlays, the store client SDK |
| B4 | The game finds the launcher's window (`FindWindow`, `EnumWindows`, `GetWindowThreadProcessId`) and sends it `WM_COPYDATA` or a posted message | status reporting, handing over the command line |
| B5 | A second, separately started copy finds the first through a named mutex plus its window, hands over its command line and exits | single-instance programs: Notepad++, SumatraPDF `-reuse-instance`, most store clients |
| B6 | The two programs talk over a named pipe | many launchers' IPC |
| B7 | The game opens the launcher's process by id (`OpenProcess`) and waits on it, to exit when the launcher goes | anti-tamper "parent alive" checks |

B5 is the only behaviour that **requires two independent roots**. All the
others happen between a parent and its child.

## 4. Test strategy

1. **Observation probe, `m9_launcher_probe`** (phase 1). An observation-only
   guest program, written the same way as the other M9 probes (`m9probe.h`).
   - It is one exe in several roles: the launcher (no arguments) starts copies
     of itself as `game`, `second` and so on.
   - It prints `observe` lines and gives no verdict.
   - It runs natively through `.github/workflows/m9-inherit-windows.yml`.
   - Its native output becomes the evidence for each rule a later decision takes.
   - Under minwine it shows where today's behaviour differs. No golden output is
     compared, because there is none yet.
2. **Self-checking fixture, `m9_launcher`** (phase 2). It turns the native
   observations into pass/fail lines, one per behaviour B1 to B7. Its `case.txt`
   names the evidence (`oracle = no`).
   - Behaviours that minwine does not support yet are listed as expected
     failures. A case grammar for that may be needed; check xtask first.
   - B5 between two independent roots needs the conformance runner to start a
     second root. That is an xtask addition (proposed, not recorded).
3. **Real programs** (phase 4). A second-instance script for Notepad++ and
   SumatraPDF, which are already selected (D242): open file A, then start the
   program again with file B. On Windows, B opens in the first window and the
   second process exits. These checks are additions to scripts of selected
   targets, so they need a D entry.
4. **M10 target selection** (phase 5). At least one game started by its
   launcher as a child (B1 to B4, B6), and one that needs a running store
   client or single-instance hand-over (B5).

## 5. Phases

| Phase | Work | Output | Needs |
|---|---|---|---|
| 0 | **Done.** This plan and the first version of the probe | `docs/launcher-plan.md`, `tests/guest-progs/m9_launcher_probe.c`, `tests/conformance/m9_launcher_probe/case.txt` | — |
| 1 | **Done** (runs r1 45891538951 and r2 45894988321, §6.2). Native run of the probe; file the evidence | `docs/m9-evidence/launcher-probe-r1-windows/` | the user's yes for each workflow run (claude.md) |
| 1b | **Done** (§6.1). Run the probe under minwine and list the differences | a table in this plan, §6 | — |
| 2 | **Fixture and D422 done:** `m9_launcher` passes all eleven checks natively (run 45896115707, `docs/m9-evidence/launcher-r1-windows/`) and is `ok` under minwine with eight xfail. **Still open:** second-root support in the conformance runner, needed only from phase 3b. `m9_launcher` self-checking fixture; second-root support in the conformance runner | fixture, case, xtask change, D entry | phase 1 |
| 3a | **Done.** `OpenProcess` for every family member (D423, B7) and named sections across a family (D424, B3); both checks pass under minwine and are off `xfail`. Open: the file cleanup and the creation race D424 lists. | D entry, nt-layer | phase 2 |
| 3b | **Step 1 done (D426):** every root joins `<prefix>/run/objects`; names, sections, ids and `OpenProcess` reach across launches (unit-tested with two roots). **Still to do:** timed lock with a diagnostic, value validation, a kill test, the conformance runner's second launch and a cross-launch fixture. A prefix-wide named-object namespace for events, mutexes, semaphores and sections, so that independent roots meet. It amends D273's "independent roots" rule. | D entry, arena or prefix map, nt-layer | the user's decision (§7) |
| 4 | A window namespace shared by processes, for lookup (`FindWindow`, `EnumWindows`, `GetWindowThreadProcessId`) and `WM_COPYDATA` / posted messages with marshaling. It amends D334. | D entry, user32 | phase 3b's shared region |
| 4b | Real-program second-instance scripts for Notepad++ and SumatraPDF | targets D entry, scripts | phase 4 |
| 5 | Launcher titles in the M10 target set | M10 selection D entry | M10 |

## 6. Findings

### 6.1 Phase 1b: the probe under minwine (run r1, 2026-11-26)

Raw output: `docs/m9-evidence/launcher-probe-minwine-r1/` (`stdout.txt`,
`notes.txt`). The run used the headless Weston backend as the Wayland display.
Every child the probe starts is in the launcher's family, so this run covers
nothing between independent roots.

| Behaviour | Result under minwine | Lines |
|---|---|---|
| B1 inherited event, exit code | works | `inherited-event-set 0`, `child-exit 0x4c500001 expected` |
| B2 named mutex, event, semaphore | works within the family: open, wait, signal and release are visible both ways, and `CreateMutex` on an existing name gives 183 | `names-child-mutex-*`, `names-child-event-*`, `names-child-semaphore-*`, `names-event-after-child 0`, `names-semaphore-previous-after-child 3` |
| B2 `Global\` prefix | not found (2), as on Windows (§6.2). | `names-child-mutex-open-global 0 2` |
| B2 different case | found. **Differs from Windows**, which gives 3 (§6.2). | `names-child-mutex-open-upper-case 1 0` |
| B2 wrong type under a name | error 6 (`ERROR_INVALID_HANDLE`), as on Windows (§6.2). | `names-child-event-open-as-semaphore 0 6` |
| **B3 named section** | **missing.** The child gets 2 on open. `CreateFileMapping` on the same name creates a second, separate section and reports error 0, not 183. Neither side sees the other's writes. | `names-child-section-*`, `names-section-game-write not-seen` |
| **B7 `OpenProcess` by id** | **missing for the parent.** It fails with 50 (`ERROR_NOT_SUPPORTED`). This is D278's documented limit: only the process itself and its own children. | `names-child-process-open-launcher 0 50` |
| **B4 another process's window** | **missing** (D334). `FindWindow`, `FindWindowEx` and `EnumWindows` see nothing. `SendMessage`, `SendMessageTimeout` and `WM_COPYDATA` to the NULL that comes back fail with 1400. The posted and broadcast messages never reach the launcher. | `window-child-*`, `window-post-seen 0`, `window-broadcast-seen 0` |
| **B5 single instance** | **half works.** The named mutex detects the first copy (183), but the hand-over fails because the window cannot be found. | `single-child-mutex 1 183`, `single-child-find-first 0`, `single-handovers 0` |

Note: `window-child-post 1 0` and `window-child-broadcast-post 1 0` are not
deliveries. Posting to the NULL window from `FindWindow` posts to the calling
thread, which succeeds on Windows too, and the broadcast reached only the
child's own windows (D334).

What this changes in §5:
- **B7 joins phase 3a.** Opening any family member's process by id, which
  lifts D278's limit, is the smallest gap. The arena's member table (D272) already holds the Windows
  process ids, so a launcher-alive check needs only a process object that
  refers to a member.
- **B3 (phase 3a) and B4 (phase 4) are confirmed as the main gaps.** Even a
  launcher that starts its game as a child cannot share memory by name or
  reach the game's window.
- **The case difference** was confirmed by the native run (§6.2). The
  prefix and wrong-type results match Windows.

### 6.2 Phase 1: the probe on native Windows (run r1, 2026-11-26)

Evidence: `docs/m9-evidence/launcher-probe-r1-windows/`.
- Workflow `m9-inherit-windows`, run 45891538951.
- Windows Server 2025, build 10.0.26100.33828, runner image `win25-vs2026
  20261123.321.1`.
- Built from `1b85de0`; `m9_launcher_probe.exe` SHA-256 `59417493…026678`.
- The probe printed `observe done` and exited 0.
- The folder was taken from the base64 tar in the job log. The tar's SHA-256
  (`b87038a1…`) and every file listed in `SHA256SUMS` were checked. The exe
  itself is not retained.

Compared line by line with the minwine run r1 (§6.1):

| Behaviour | Windows | minwine r1 | Verdict |
|---|---|---|---|
| B1 inherited event, exit code | works | works | same |
| B2 named mutex, event, semaphore in a child | works; 183 on create-existing; zero wait on the owned mutex times out (258) | same | same |
| B2 `Global\` prefix on a `Local\` name | 2 (not found) | 2 | same |
| B2 wrong type under a name | 6 (`ERROR_INVALID_HANDLE`) | 6 | same |
| **B2 different case** | **3 for another case of the prefix, 2 for another case of the name** (run r2) | found | **differs** |
| B3 named section | the child opens it, reads the launcher's token and writes its own; 183 on create-existing | 2; a second section is created | **missing** (D421) |
| B7 `OpenProcess` on the launcher | opens; zero wait 258; `GetProcessId` is the parent's | 50 | **missing** (D421) |
| B4 window lookup | `FindWindow` by class and by title, `FindWindowEx` and `EnumWindows` all find the launcher's window; owner process is the parent; title and class read back | nothing found | **missing** |
| B4 `WM_COPYDATA` | delivered with data intact (`cbData` 13, including the NUL); `wParam` is the child's window; `InSendMessage` 1 in the receiver; result 0x4c50 returned to the sender | 1400 | **missing** |
| B4 sent message, `SendMessageTimeout` | delivered; results 77 and 42 returned | 1400 | **missing** |
| B4 send back to a sender blocked in `SendMessage` | the launcher sends to the child's window from inside its handler; the child processes it while waiting (`in-send=1`) and the launcher gets 99 | not reached | **missing** |
| B4 posted and broadcast messages | both arrive (`post-args 7009`, `broadcast-seen 1`) | neither arrives | **missing** |
| B4 `PostMessage(HWND_BROADCAST)` last error | succeeds with last error 5 | succeeds with 0 | minor; see below |
| B5 single instance | 183, the first window is found, the hand-over is delivered (`0x5eed match`), result 1 | 183, then the window is not found | **missing** |

Notes:
- **Case (settled by run r2, 45894988321,
  `docs/m9-evidence/launcher-probe-r2-windows/`, built from `87d3d55`).**
  Win32's named-object lookups are case-sensitive in both parts of the name:
  - `LOCAL\` or `local\` followed by the exact name gives 3
    (`ERROR_PATH_NOT_FOUND`): the prefix is a link that is only found with
    its exact spelling;
  - `Local\` followed by the name in upper case, and a bare name in upper
    case, give 2 (`ERROR_FILE_NOT_FOUND`), for a mutex, an event and a
    section alike.

  minwine found every mutex and event variant (r2 lines under minwine: all
  `1 0`). **Fixed by D425** (kernelbase no longer folds the case): the
  `m9_launcher` fixture's `B2-case` check passes and is off its `xfail`
  list. The cause was kernelbase: it passed `OBJ_CASE_INSENSITIVE` and
  matched the `Global\` and `Local\` prefixes in any case, as D75 had
  recorded.
- **Broadcast last error.** Windows returned success with last error 5
  (`ERROR_ACCESS_DENIED`), most likely from a window on the runner's desktop
  that UIPI does not let a medium-integrity process post to. It is not part of
  the launcher contract, and no rule is taken from it.
- **Nesting.** The native order of lines shows the nesting: the launcher's
  `window-send-back-result` comes before its `window-copydata`, and the
  child's `window-child-back` before its `window-child-hello-result`. Phase 4
  must deliver a send to a thread that is itself waiting in a cross-process
  send, as Windows does within a process (Task 23).

## 7. Open questions for the user

1. *(Answered 2026-11-26, D421: phase 3a as an M9 follow-up, 3b and 4 as the first M10 work.)* **Milestone.** Should phases 3 and 4 be done as M9 follow-ups (the area of
   Tasks 13 and 23) or in M11, as plan §5 has it now?
2. *(Answered 2026-11-26, D421: the whole prefix.)* **Scope of sharing.** Should the shared namespace (3b, 4) cover the whole
   prefix, as named pipes do (D284), or should it stay with families and treat
   independent roots as Windows sessions? The prefix is the Windows behaviour
   for one user. The cost is that one shared region serves every program in the
   prefix.
3. *(Answered 2026-11-26, D422: `xfail` in `case.txt`.)* **Expected failures.** Should a self-checking case be able to declare
   expected failures, or should the fixture skip the behaviours that are not
   supported and print `skip <reason>`?

## 8. Draft decision entries

Both drafts were recorded on 2026-11-26. Draft A is D421
(`docs/decisions/D421-one-shared-object-region-for-each-prefix-instead-of-one-for-each-family.md`)
and Draft B is D422
(`docs/decisions/D422-expected-failures-in-self-checking-conformance-cases.md`).
The recorded entries are the reference; the drafts below are kept as history.

### Draft A. One shared object region for each prefix, instead of one for each family (amends D272, D273)

**Decision.** Every process running in a prefix shares one object region. It
replaces the memfd arena each family has today (D272). The region holds:
- the named events, mutexes and semaphores, with their name catalog (D273);
- the member table and the process/thread id allocator;
- from phase 4, the window table.

Two `minwine run` launches in the same prefix therefore see the same names, as
all of one user's processes in one Windows session do. Named pipes (D284), the
registry (D304) and byte-range locks (D289) already work this way.

**Context.** The launcher probe under minwine
(`docs/m9-evidence/launcher-probe-minwine-r1/`, §6.1) shows that the
single-instance and store-client cases (B5) can never be met while each family
has its own namespace: the second copy is always a separate launch. The user
chose the prefix scope on 2026-11-26.

**Design.**
- **Location.** A file at `<prefix>/run/objects`, mapped `MAP_SHARED` by every
  process in the prefix and opened with `O_CLOEXEC`. Its layout is the D272
  layout plus a header with a magic value, a layout version and the size of
  each table. A process whose layout version differs refuses to start, with a
  capability diagnostic. It never reads a region it does not understand.
- **Lock and liveness.** The same robust, process-shared mutex as D272. Each
  member slot records the host pid, a pidfd-checked start time and a
  generation. A process that takes the lock with `EOWNERDEAD` clears the dead
  members' references before it continues (D272's sweep).
- **Recovery.** If the header fails its check and the member table shows no
  live process, the region is recreated. If live processes are present, the
  new process refuses to start and names the file. A region is never repaired
  while it is in use.
- **Named sections.** A named section is backed by a file in
  `<prefix>/run/sections/`, named by the catalog slot and its generation. Any
  member opens the file by path, so no member ever needs another's
  descriptors, as D273 requires. This is D273's proposed path, at prefix
  scope.
- **`OpenProcess`.** It opens any live member by its Windows process id. The
  object is a pidfd the opener gets itself with `pidfd_open` on the member's
  host pid, after checking the start time. This lifts D278's limit.
- **Families keep their meaning** for inheritance and job-like lifetime (D223,
  D271). They stop being a namespace boundary.

**Rules out:**
- a server process, or any process that answers lookups for others;
- a region that holds descriptor numbers or pointers;
- reading a region whose layout version is not understood;
- a namespace for each launch.

### Draft B. Expected failures in self-checking conformance cases

**Decision.** A self-checking case (`oracle = no`) may list the checks it is
expected to fail:

```
xfail = B3 B4 B5 B7
```

The fixture prints one line per check, `check <id> pass` or
`check <id> fail <detail>`. The runner then judges the case from those lines,
not from the exit code:
- a listed check that fails is reported as `xfail`;
- a listed check that **passes** fails the case ("unexpected pass: remove it
  from xfail");
- an unlisted check that fails fails the case.

A case with `xfail` keeps its exit code out of the verdict, because the
fixture exits with its failure count.

**Context.** The `m9_launcher` fixture (phase 2) checks behaviours that
minwine does not support yet. The alternatives were:
- skipping those checks, which hides the moment they start to pass;
- leaving the case red, which hides new regressions behind known failures.

"Fail visibly" (D89) favours a list that must be shrunk by hand. The user
chose this on 2026-11-26.

**Consequences.**
- `xtask/src/oracle.rs` takes the new key.
- The conformance report prints `xfail` and `unexpected-pass` counts.
- `api/status.txt` may not claim `tested` from a check that is listed in
  `xfail`.
- `xfail` is refused under the `native-windows` profile: Windows is the
  reference, so nothing is expected to fail there.

**Rules out:** skip lines in fixtures standing in for unsupported behaviour,
and an expected failure that is not tied to a named check id.
