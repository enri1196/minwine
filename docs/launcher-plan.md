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
| 1 | **Done** (runs r1 45891538951 and r2 45894988321, §6.2). Native run of the probe; file the evidence | `docs/m9-evidence/launcher-probe-r1-windows/` | the user's yes for each workflow run (CLAUDE.md) |
| 1b | **Done** (§6.1). Run the probe under minwine and list the differences | a table in this plan, §6 | — |
| 2 | **Fixture and D533 done:** `m9_launcher` passes all eleven checks natively (run 45896115707, `docs/m9-evidence/launcher-r1-windows/`) and is `ok` under minwine with eight xfail. **Still open:** second-root support in the conformance runner, needed only from phase 3b. `m9_launcher` self-checking fixture; second-root support in the conformance runner | fixture, case, xtask change, D entry | phase 1 |
| 3a | **Done.** `OpenProcess` for every family member (D534, B7) and named sections across a family (D535, B3); both checks pass under minwine and are off `xfail`. Open: the file cleanup and the creation race D535 lists. | D entry, nt-layer | phase 2 |
| 3b | **Done (D537).** Every root joins `<prefix>/run/objects`; names, sections, ids and `OpenProcess` reach across launches. Hardening: a 5 s lock wait reports its holder; region indices are checked and chain walks are bounded; a test kills members at random. The conformance runner's `second-launch` key, and `m9_cross_launch` (`ok` under minwine, with X-find and X-copydata as xfail until phase 4). | D entry, arena or prefix map, nt-layer | the user's decision (§7) |
| 4 | **Done (D538–D541).** HWNDs and the window table are prefix-wide; lookups, posts, sends, nested sends and `WM_COPYDATA` reach other processes. `m9_launcher` and `m9_cross_launch` pass every check under minwine with no xfail. Step 5 done: native run r3 46121042150 (D541) showed timed-out sends are withdrawn (now done across processes too) and `SMTO_ABORTIFHUNG` waits out its timeout as minwine's does. Recorded differences: a broadcast's last error 5 (UIPI from the runner's session) and the missing `IsHungAppWindow`. A window namespace shared by processes, for lookup (`FindWindow`, `EnumWindows`, `GetWindowThreadProcessId`) and `WM_COPYDATA` / posted messages with marshaling. It amends D334. | D entry, user32 | phase 3b's shared region |
| 4b | **Started** (§6.3; D542, D543). Neither program runs under minwine yet. Their hand-overs are reproduced in `m9_second_instance`: SumatraPDF's passes; Notepad++'s stops at its message-only window (nine xfail). The scripts are D542 (amends D242); what Notepad++'s hand-over needs is D543, being built. Native run r1 filed: all but one check passed; FindWindow finds message-only windows, against D543 item 1. D543 is built: under minwine both hand-overs pass, with only `N-msgonly-parent` xfail. Native run r2 passed all 23 checks; D544 amends D543 with how message-only windows are found. Open: the programs themselves, which wait for Task 45. Real-program second-instance scripts for Notepad++ and SumatraPDF | targets D entry, scripts | phase 4 |
| 5 | **Done (D545).** The user selected `unvanquished` (gl) and `unvanquished-server` (console) as the M10 launcher titles; `openmw` stays a candidate (§6.4). Running them is Task 45's work. Launcher titles in the M10 target set | M10 selection D entry | M10 |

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
| B3 named section | the child opens it, reads the launcher's token and writes its own; 183 on create-existing | 2; a second section is created | **missing** (D532) |
| B7 `OpenProcess` on the launcher | opens; zero wait 258; `GetProcessId` is the parent's | 50 | **missing** (D532) |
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
  `1 0`). **Fixed by D536** (kernelbase no longer folds the case): the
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

### 6.3 Phase 4b: the targets' hand-overs (2026-11-28)

**The programs do not run under minwine yet.** No D242 target has been run
by a script: Task 45, the target runner, is still TODO.
- **Notepad++ 8.9.9** (pinned zip, hash checked) stops at load:
  `wintrust.dll` is neither shipped nor in `docs/known-dlls.txt`, and nor
  are `dwmapi`, `msimg32` and `sensapi`. With those four added locally (an
  experiment, not committed), it stops at its first unimplemented call,
  `gdi32!CreatePen`. Running it is M9 ledger work, not launcher work.
- **SumatraPDF 3.6.1** could not be fetched: `www.sumatrapdfreader.org`
  is not reachable from this environment (403).

**What their sources do** (read at the pinned tags):

| | Notepad++ 8.9.9 | SumatraPDF 3.6.1, plain second launch |
|---|---|---|
| Finding the first | named mutex `nppInstance` (183), then `FindWindow` by class, retried 5 × 100 ms | named section `SumatraPDF-<hash of exe path and appdata>` holding the first's process id; `FindWindowEx(HWND_DESKTOP, …, frame class)` until a window of that process |
| Before handing over | a private restore message; `IsZoomed` / `IsIconic`, `ShowWindow` if needed; `SetForegroundWindow` | `AllowSetForegroundWindow(pid)`; `OpenProcess(PROCESS_QUERY_INFORMATION)`, which shows an error box when it fails |
| The hand-over | a **message-only window** (`HWND_MESSAGE`), `ChangeWindowMessageFilterEx`, then three `WM_COPYDATA` with that window as wParam | one `WM_COPYDATA`, `dwData` "DdeW", wParam 0, a UTF-16 `[Open("…",0,1,0)]` |
| The first's checks | for each payload: `IsWindow`, `GetWindowThreadProcessId` (not itself), `OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION)`, `OpenProcessToken` + `GetTokenInformation(TokenIntegrityLevel)` ≥ medium, `QueryFullProcessImageNameW` on both equal; then a confirmation `SendMessageTimeoutW` back to the sender window (`SMTO_ABORTIFHUNG \| SMTO_BLOCK`, 1 s) that must return a magic value | the command string must end in a NUL; answered TRUE |
| Fallback | none | DDE (`DDEExecute`) if the `WM_COPYDATA` returns 0; `-reuse-instance` forces DDE |

So `-reuse-instance`, which §3 named, is the wrong script for SumatraPDF:
it always uses DDEML. A plain second launch hands over through
`WM_COPYDATA`, because `ReuseInstance` and `UseTabs` are on by default.

**The fixture.** `m9_second_instance` makes each program's calls in the
same order. Under minwine:
- **SumatraPDF's hand-over passes** (S-section, S-find, S-talk, S-copydata,
  S-copydata-answer).
- **Notepad++'s passes up to its sender window.** It finds the first,
  restores it and reads its state (N-mutex, N-find, N-restore, N-state),
  but minwine has no message-only windows, so the nine checks after that
  fail and are listed as xfail.
- Behind the message-only window, minwine also lacks
  `ChangeWindowMessageFilterEx`, `OpenProcessToken`, `GetTokenInformation`,
  `GetSidSubAuthority`, `GetSidSubAuthorityCount` and
  `QueryFullProcessImageNameW`.
- **Native run r1** (46134229772, built from 5487955,
  `docs/m9-evidence/second-instance-r1-windows`): every check passed but
  one. `N-msgonly-hidden` failed: on Windows, `FindWindow` from the first
  finds the second's message-only window. So D543 item 1 is wrong there.
  The fixture now checks each lookup instead (`N-msgonly-find`, `-findex`,
  `-desktop`, `-message`, `-enum`, `-parent`), as Windows is expected to
  answer them. A run r2 confirms them before an entry amends D543.
- **D543 built** (2026-11-28): message-only windows, the no-op message
  filter, read-only tokens (syscalls 149 to 151) and
  `QueryFullProcessImageNameW` with the members' image paths (region
  layout 4). Under minwine both hand-overs now pass; only
  `N-msgonly-parent` stays xfail, since minwine has no message root for
  `GetAncestor` to give. `FindWindow` already searches message-only windows
  after the top-level ones, as run r1 shows; `FindWindowEx` with the desktop
  window and with `HWND_MESSAGE` follow the r2 expectations until that run
  confirms them.
- **Native run r2** (46138080600, built from d316a0e,
  `docs/m9-evidence/second-instance-r2-windows`): all 23 checks passed,
  so every lookup is as minwine already does it. D544 records them,
  amending D543; the message root stays a difference.

What this changes:
- The second-instance scripts amend D242 (Draft D, §8; recorded as D542).
- Notepad++ needs D543 (Draft E, §8) before its hand-over can pass, and
  Task 45 plus the M9 ledger work before the program itself runs.

### 6.4 Phase 5: launcher titles for the M10 target set (2026-11-28)

Plan §5.2 asks for 64-bit, freely obtainable titles, and §4 above for one
game started by its launcher as a child (B1 to B4, B6) and one that needs a
single-instance hand-over or a running store client (B5). The candidates
were downloaded and their binaries inspected (architecture, imports,
hashes); none was run. The behaviours come from their sources.

| Candidate | Processes | Behaviours | Tier | Blocker or open point |
|---|---|---|---|---|
| **Unvanquished 0.56.2** (`daemon.exe`) | the engine starts `nacl_loader.exe` for each game VM (sgame, cgame) and `crash_server.exe` | B1: a child made `CREATE_SUSPENDED` in a job object with `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`, with an inherited IMC socket and stderr handle. B3: shared memory passed between them as handles. B5 and B6: a second copy finds the first through `\\.\pipe\Unvanquished-<md5 of homepath>` (`FILE_FLAG_FIRST_PIPE_INSTANCE`), writes its command line to it and exits | gl | the NaCl x86-64 sandbox's needs from the host are unknown; script details to confirm natively |
| **Unvanquished dedicated server** (`daemonded.exe`) | the same VM children, no graphics | B1, B3, B5, B6 as above | console | can run before the gl tier exists |
| **OpenMW 0.51.0** with the Example Suite | `openmw-launcher.exe` starts `openmw.exe` and `openmw-wizard.exe` | B1 partly: the game is started detached and the launcher closes; only the wizard is waited for and its exit code read | gl | Windows build is only an NSIS installer (to unpack with 7-Zip, not run); the Example Suite (CC0) has no release |

Not usable:
- **Unvanquished's updater** (`UnvanquishedUpdater.exe`, which starts
  `daemon.exe` with `QProcess::startDetached`) is i386.
- **Veloren's Airshipper** (`airshipper-win.exe` is i386) also downloads the
  game from the network at each start.
- **Beyond All Reason's launcher** ships only as an installer (an Electron
  NSIS build) and fetches the game over the network.
- **GZDoom** has no launcher of its own, and Doomseeker's download site is
  not reachable from this environment.

No free 64-bit store client was found that a free game requires. Unvanquished
covers B5 by itself, so the "store client" role of §4 is not filled.

## 7. Open questions for the user

1. *(Answered 2026-11-26, D532: phase 3a as an M9 follow-up, 3b and 4 as the first M10 work.)* **Milestone.** Should phases 3 and 4 be done as M9 follow-ups (the area of
   Tasks 13 and 23) or in M11, as plan §5 has it now?
2. *(Answered 2026-11-26, D532: the whole prefix.)* **Scope of sharing.** Should the shared namespace (3b, 4) cover the whole
   prefix, as named pipes do (D284), or should it stay with families and treat
   independent roots as Windows sessions? The prefix is the Windows behaviour
   for one user. The cost is that one shared region serves every program in the
   prefix.
3. *(Answered 2026-11-26, D533: `xfail` in `case.txt`.)* **Expected failures.** Should a self-checking case be able to declare
   expected failures, or should the fixture skip the behaviours that are not
   supported and print `skip <reason>`?

## 8. Draft decision entries

Both drafts were recorded on 2026-11-26. Draft A is D532
(`docs/decisions/D532-one-shared-object-region-for-each-prefix-instead-of-one-for-each-family.md`)
and Draft B is D533
(`docs/decisions/D533-expected-failures-in-self-checking-conformance-cases.md`).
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

### Draft D. Second-instance steps in the scripts of Notepad++ and SumatraPDF (recorded as D542, amends D242)

**Decision.** Two D242 scripts get a second-instance step after their
current ones. The program is started again, with no options, in the same
prefix, while the first copy runs:

| Target | Added step | Added end state |
|---|---|---|
| Notepad++ 8.9.9 | after the first copy has opened fixture A, start `notepad++.exe` with fixture B | the second process exits 0 within 5 s; the first copy has both files open (its `session.xml` lists A and B after it closes) |
| SumatraPDF 3.6.1 | after the first copy shows fixture PDF A, start `SumatraPDF-3.6.1-64.exe` with fixture PDF B, without `-reuse-instance` | the second process exits 0 within 5 s; the first copy opened B (its `SumatraPDF-settings.txt` lists both in `FileStates` after it closes) |

- Both end states are files the programs write themselves (Task 45 item 3).
  That they list both files is from the programs' defaults ("remember
  current session", `RememberOpenedFiles`), still to be confirmed by the
  first scripted run on Windows.
- Neither step changes a pinned hash.
- `-reuse-instance` is not used, because it forces DDE (§6.3).

### Draft E. What Notepad++'s hand-over needs (recorded as D543)

The pieces, each smallest first:
1. **Message-only windows.** `CreateWindowEx` with `HWND_MESSAGE`. Its
   window is in the region's table like any other, so another process can
   send to it. It is never shown, and `FindWindow`, `FindWindowEx` with a
   parent of 0 and `EnumWindows` skip it.
2. **`ChangeWindowMessageFilterEx`.** It returns TRUE and changes nothing,
   since minwine has no integrity levels between windows (D541).
3. **Process tokens, read-only.** `OpenProcessToken` on the process itself
   or a family member (D534 access rules). `GetTokenInformation` for
   `TokenIntegrityLevel` gives the medium label (S-1-16-8192), and
   `GetSidSubAuthority` / `GetSidSubAuthorityCount` read it. Other classes
   are not part of this entry.
4. **`QueryFullProcessImageNameW`** for the process itself and family
   members. Each member's image path, as the guest sees it, goes into the
   region's member table.

### Draft F. Launcher titles in the M10 target set (recorded as D545)

**Decision (proposed).** Select `unvanquished` (tier gl) and
`unvanquished-server` (tier console) from the manifest as the launcher
titles of the M10 target set, with the scripts and end states their entries
propose. `openmw` stays a candidate until the user agrees to unpack an
installer without running it.

- **The gl tier.** Selecting `unvanquished` adds a target that needs
  OpenGL (`opengl32`, WGL), which plan M10 provides "only if a target needs
  it". `unvanquished-server` needs no graphics and can be scripted first.
- **Before the first run.** The commands, the bot setup and a fixed scene
  or demo for frame times are to be confirmed by a native scripted run; the
  hashes are pinned in the manifest.
- **Not covered.** A store client that a game needs running (§4's second
  role) has no free 64-bit candidate; Unvanquished's own single-instance
  pipe stands in for B5.

## 9. Phase 4 design: windows across processes (Draft C, recorded as D538; inboxes D539, sends D540)

The draft is for the user's review. When accepted it becomes a D entry
amending D234 (HWND identities), D334 (message scope) and D537 (the
region's layout).

### What it must make pass

- `m9_launcher`: B4-find, B4-copydata, B4-post, B4-nested, B5.
- `m9_cross_launch`: X-find, X-copydata.
- The probe's native lines (§6.2):
  - `FindWindow` by class and title, `FindWindowEx`, `EnumWindows`;
  - `GetWindowThreadProcessId`, `IsWindow`, `GetWindowText` and
    `GetClassName` of another process's window;
  - sent, posted and `SendMessageTimeout` messages, `WM_COPYDATA` with its
    data intact, and a registered message posted to `HWND_BROADCAST`;
  - a send back to a sender that is itself waiting in a cross-process
    `SendMessage` (the nesting of §6.2).

### 1. One HWND namespace for the prefix

HWNDs today are 64-bit values, `0x4d57…` plus a generation and a slot,
unique only within a process (D234). Two things change:
- **Windows HWNDs fit in 32 bits.** A program may keep one in a `DWORD`,
  pass it in a 32-bit message parameter, or print it, and it must mean the
  same window in every process.
- **They come from the region.** A process in a region allocates every
  HWND from a window table in the prefix region. The value is the table
  slot plus 1 in the low 16 bits and a 16-bit generation in the high bits,
  like Windows' own handles. `0` stays "no window".

A process without a region (unit tests) keeps a local allocator of the
same format. The value change is internal: no golden output prints an
HWND (probes print relations), and the decode is in one place,
`windows.rs`.

### 2. The window table (in the region, layout version 3)

| Field | Entry kind | Notes |
|---|---|---|
| state, generation | every window | |
| owner member, Windows pid, tid | every window | |
| parent HWND, style bits (visible, top-level, child) | every window | |
| class atom (local) and class name, up to 256 UTF-16 units | top-level only | |
| title, up to 256 UTF-16 units | top-level only | longer titles are cut for other processes (Windows keeps them whole; recorded as a difference) |

- **Capacity.** 16,384 windows and 4,096 top-level text entries, about
  4.5 MB. The region grows from about 6 MB.
- **Updates.** The owner process writes its entries under the region lock
  at create, destroy, `SetWindowText`, show/hide and reparent. Local state
  stays authoritative for everything else (rectangles, procedures, long
  values). Other processes read only the table.
- **Death.** A dead member's entries are freed by the sweep, as its objects
  are (D272).
- **Layout version 3.** The bump makes a region of version 2, still in use
  by an older minwine, refuse the newer one, as D537 says.

### 3. What another process's HWND can do (v1)

| Call | Answer |
|---|---|
| `IsWindow`, `GetWindowThreadProcessId`, `IsWindowVisible`, `GetParent` | from the table |
| `GetWindowText`, `GetClassName` of a top-level window | from the table, with no message, as Windows does for another process |
| `FindWindow(Ex)`, `EnumWindows` | local and table windows, top-level ones by class and title |
| `PostMessage`, `SendMessage`, `SendMessageTimeout`, `SendNotifyMessage` | across processes (§4) |
| `PostMessage(HWND_BROADCAST)` | every top-level window of the prefix |
| anything that changes or reads another process's window state (`SetWindowLongPtr`, `MoveWindow`, `SetWindowText`, `DestroyWindow`, `SetForegroundWindow`, ...) | `ERROR_ACCESS_DENIED`, with one diagnostic per call kind |

Changing another process's window is refused so that only the owner ever
writes its windows. A program that needs one of these gets a visible
refusal, not a silent success.

### 4. Messages across processes

- **An inbox per thread.** Every thread that owns a window has one in the
  region: a ring of message records plus a family event (D272) that its
  message waits (GetMessage, MsgWait, a sender's own wait) include, as D331
  includes the queue's readiness source. Mixed waits already exist (D272),
  so no new wait mechanism is needed.
- **A post** writes a record (HWND, message, wParam, lParam) and sets the
  inbox event. The receiver moves records into its local queue when it
  next looks at its queue, so posted order is kept per sender.
- **A send** writes a record with a reply slot and sets the receiver's
  inbox event. It then waits on its own inbox event while still serving
  its own incoming sends, which gives the nesting Windows shows. The
  receiver delivers the record as a local sent message (D329). Its reply
  goes to the slot, and it sets the sender's event.
- **`SendMessageTimeout`** gives up after its time and frees the slot.
  `SMTO_ABORTIFHUNG` uses Windows' 5-second "hung" rule against the
  receiver's last queue look.
- **Message data:**
  - Message numbers whose parameters are plain values pass as they are:
    `WM_USER` and above, registered messages, and system messages with no
    pointer.
  - `WM_COPYDATA`'s `COPYDATASTRUCT` and data are copied into a data pool
    in the region, at most 64 KiB per message (4 MiB in all). The receiver
    gets a copy valid during the call, as on Windows.
  - Other pointer messages across processes (`WM_SETTEXT`, `WM_GETTEXT`,
    and the rest of Windows' marshaled list) are `ERROR_MESSAGE_SYNC_ONLY`
    in v1, with a diagnostic, until a program needs one.
- **Death:**
  - A send to a process that dies completes with 0 and
    `ERROR_INVALID_WINDOW_HANDLE` when the sweep frees its windows.
  - A record whose sender died is discarded: its reply slot's generation
    no longer matches.
- **Order and security.** No process ever calls into another. Every
  procedure runs on its own window's thread, as on Windows (D234).

### 5. What it does not do (v1)

- Hooks across processes (`SetWindowsHookEx` with another thread).
- DDE.
- Focus or activation across processes.
- Changing or subclassing another process's window.
- Text of child windows of another process.
- Pointer messages other than `WM_COPYDATA`.

Each one fails visibly and gets a task when a target program needs it.

### 6. Order of work

1. HWND format and region allocation, local behaviour unchanged. All
   window cases must stay `ok`.
2. The window table and the lookups of §3. B4-find and X-find pass.
3. Inboxes, posts and broadcast. B4-post passes.
4. Sends, `SendMessageTimeout`, nesting and `WM_COPYDATA`. B4-copydata,
   B4-nested, B5 and X-copydata pass.
5. A native run of the extended probe for any rule not yet observed, for
   example `SMTO_ABORTIFHUNG`'s timing.

### Points for the user to decide

1. **The 32-bit, prefix-wide HWND format** (§1). It touches every window
   path, but it is what lets an HWND mean the same window in every
   process.
2. **Refusing changes to another process's window** (§3), rather than
   allowing them through messages.
3. **The v1 message scope** (§4): plain-value messages and `WM_COPYDATA`,
   with other pointer messages refused.
4. **The table limits**: 256-unit titles for other processes, 16,384
   windows per prefix, top-level text only.
