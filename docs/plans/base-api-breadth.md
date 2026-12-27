# Plan: broad Windows API support, built by several agents (M11)

- **Written:** 2026-12-24, at master `7d0e934b` (highest decision D1154, highest call number 205).
- **Asked by the user (2026-12-24):** raise support in general, starting from the base system; not
  ranked by what games need. Several agents, most of it done, one pull request at the end.
- **Status:** done on 2026-12-27 (D1270 to D1329, D1400 to D1419). Of the 3,955 functions in the ledger 3,772
  exist, at least 85 % of each package; each package's decision names the others with the reason.
  The ledger files, the hand-off and the agents' scripts are deleted; the Git history has them. The
  text below is the plan as it was carried out.
- **Not in this plan:** 32-bit Direct3D, `vulkan-1`, `xaudio2_9` and `msvcp140`. Someone else has
  that work. No agent edits `guest-dlls/vulkan-1`, `crates/vulkan`, `guest-dlls/msvcp140` or
  `guest-dlls/xaudio2_9`.

## 1. Goal

| | functions |
|---|---:|
| missing in the eleven DLLs below, `wontfix` not counted | 6,150 |
| **in this plan, in 19 packages** | **3,954** |
| left out, each with a reason | 2,196 |

The DLLs are ntdll, kernel32, ucrtbase, msvcrt, advapi32, user32, gdi32, ole32, oleaut32, shlwapi
and ws2_32. Of the core tier's 1,657 missing functions (ntdll, kernel32, ucrtbase), 1,217 are in.

`Nt*` and `Zw*` names are counted separately, as the coverage report does. Left out are Windows'
private IPC (ALPC, CSRSS), trace sessions, app containers, enclaves, driver entry points, COM proxy
stubs and other undocumented names. Neither shell32, setupapi nor gdiplus is in this plan.

**Done means:** at least 85 % of each package exists and passes its tests, and every function that
does not is listed with its reason in the package's decision. The count is never raised with a
function that reports success and does nothing (invariant 5). A function that cannot work here
fails with the error Windows documents, and is `stub` or `partial` in `api/status.txt`.

### Who owns which function

- `base-api-rules.tsv`: the rules, by DLL and name. First match wins.
- `base-api-ledger.tsv`: the result, one package per function. Generated; an agent's work list.
- `base-api-ledger.py`: writes the ledger. `--left` counts what each package still lacks, and
  `--left P03` names it, after `cargo xtask api-status --write`.

The ledger is written once, before wave 1, and then stays fixed. All three files are deleted at
close-out.

## 2. Packages and waves

Three agents work at a time: the container has 4 cores and 15 GB of memory. A wave starts when the
one before it is merged and green.

| Wave | Package | Functions | What it is | Needs |
|---|---|---:|---|---|
| 1 | P01 | 245 | ntdll's C runtime names; what ucrtbase lacks | |
| 1 | P02 | 108 | ntdll: SIDs, ACLs, security descriptors, privileges | |
| 1 | P03 | 159 | ntdll: bitmaps, tables, trees, hash tables, atoms, resource locks, compression | |
| 2 | P04 | 265 | ntdll: IP, OEM and GUID text, registry helpers, time, paths, loader, heap, pool | |
| 2 | P06 | 53 | kernel32: calendars, date and time formats, locales | |
| 2 | P08 | 133 | advapi32: security, tokens, account and privilege names | P02 |
| 3 | P05 | 176 | new NT calls: tokens, object directories, namespaces, atoms, process suspend | P02, P03 |
| 3 | P10 | 148 | gdi32: device contexts, transforms, regions, paths, fonts, ANSI text | |
| 3 | P16 | 404 | msvcrt: strings, characters, multibyte, number text | P01 |
| 4 | P12 | 192 | user32: MDI, layered windows, menus, dialogs' lists, input, ANSI names | |
| 4 | P18 | 80 | debugging another process, debug output, process snapshots | P05 |
| 4 | P19 | 544 | msvcrt: stdio, files, processes, time, maths | P16 |
| 5 | P07 | 131 | kernel32: volumes, serial ports, mailslots, LZ files, computer names | P05 |
| 5 | P09 | 231 | advapi32: services, event log, credentials, LSA, CryptoAPI | P08 |
| 5 | P11 | 67 | gdi32: metafiles, print jobs, colour spaces | P10 |
| 6 | P13 | 119 | user32: DDE, desktops, hooks; touch calls as on a PC without a touch screen | P12 |
| 6 | P14 | 150 | ole32: monikers, running objects, structured storage, OLE clipboard | |
| 6 | P17 | 402 | shlwapi's strings, paths, URLs and registry; the rest of Winsock | |
| 7 | P15 | 347 | oleaut32: variant arithmetic and formatting, arrays, type libraries, pictures | P14 |

Running totals after each wave: 512, 963, 1,691, 2,507, 2,936, 3,607, 3,954. The base system comes
first, so stopping after any wave still leaves a branch worth merging.

Notes per package:

- **P01:** the logic is in `crates/crt`; ntdll's versions have no locale, no `errno` and no invalid
  parameter handler (D987). `memcpy` and its relatives are aliases of guest-common's assembly, as
  D972 did for `memcmp`; a `#[no_mangle]` one would be exported by every DLL (D11).
- **P02, P08:** `crates/rtl` has `acl`, `sid`, `sidstr`, `secdesc`, `sddl`, `access` and
  `privilege` already, and kernelbase exports some of the Win32 forms. Move shared logic there; do
  not write a second copy.
- **P03:** several structures are public and programs read them in place (`RTL_BITMAP`,
  `RTL_AVL_TABLE`, `RTL_RB_TREE`). Their layouts in both widths go in `docs/abi.md`.
- **P05:** the only package that changes the NT layer widely. `Zw*` stubs are numbered (D1029), so
  prove with the raw-syscall cases that no existing number moved.
- **P09:** there is no service manager. First let a service started from a console and
  `CreateService`'s database work; starting services in the background needs a design of its own.
- **P15:** type libraries come first. `regsvr32` fails on DLLs that register one (D1139).
- **P16, P19:** msvcrt differs from ucrtbase in places (D107, D115). Share logic through
  `crates/crt`, and check each family against msvcrt's own documentation.
- **P18:** debugging works only between minwine processes of one prefix.

## 3. Wave 0: preparation (the lead alone)

1. **Tools.** Checked on 2026-12-24: the container has Rust 1.100.1 but no llvm-mingw, Wine or
   codegraph; all three downloads answer. Install llvm-mingw 20261006 (the pin of `ci.yml`), Wine
   from WineHQ for the oracle, and codegraph 1.6.2 from npm. Build SDL and FAudio.
2. **Baseline.** Build the guest DLLs in both widths, then run the workspace tests and all
   conformance cases, and write down what already fails. PR 28 names five such tests.
3. **codegraph.** `CLAUDE.md` requires its MCP tools, which this session does not have. The same
   questions go through its command line: `codegraph query`, `explore`, `node`, `callers`,
   `callees`, `impact`, `files`, `status`. Each worktree has its own index.
4. **D1270** records the scope: these 3,954 functions move from `later` to M11 in `api/scope.txt`.
   The user's yes to this plan is that decision.
5. **Shared lists.** `exports.def`, `api/status.txt`, `docs/abi.md` and `docs/status.md` merge with
   git's `union` driver, set in the lead's checkout only: an agent appends one commented block to
   each, and both sides are kept. `api/scope.txt` is the lead's.
6. **Numbers,** reserved so that agents never compete:

   | | |
   |---|---|
   | decisions | waves 1 and 2 have D1271 to D1284; package *n* of waves 3 to 7 has D(1290+2*n*) and D(1291+2*n*): P05 D1300 and D1301, P19 D1328 and D1329 |
   | NT calls | P05 220 to 259, P18 260 to 279, P07 280 to 289, P08 290 to 299 |

   D1155 to D1159 and calls 206 to 219 stay free for the 32-bit graphics work. Unused numbers stay
   unused.

## 4. How the agents work

**The lead** (the main session) prepares, briefs, merges and verifies, and writes no package itself.
It works on `claude/pensive-lamport-cnuqrr`, the only branch that is pushed.

**A package agent** has one package, in its own worktree on a local branch `wp/Pnn` made from the
lead's branch, with its own `CARGO_TARGET_DIR`. It:

1. reads `CLAUDE.md`, this plan, its ledger rows and the decisions they touch;
2. groups the rows into slices of 20 to 60 related functions;
3. for each slice, writes the logic in a host-tested crate, then the export, its status line, its
   tests and a commit;
4. runs the slice checks (section 5);
5. records its decision, and reports.

It edits only its own modules, and appends its own block to a shared list. If it needs a change to code that another package
owns, it says so in its report. It never regenerates `api/STATUS.md`, `docs/m9-api-scope.tsv` or the
decision index, never pushes, starts no native run, and starts no agents.

**A review agent** reads each merged wave with fresh eyes, before the next wave starts. It looks for
wrong signatures and structure layouts, false success, missing bad-argument handling, `unsafe`
outside its allowed files, a claimed status above what the tests show, and anything that resembles
copied Wine code. The lead fixes what it confirms or sends it back to the package's agent.

### Brief for a package agent

> You have package **Pnn** of `docs/plans/base-api-breadth.md`, in the worktree `<path>`. Your
> functions are the `Pnn` rows of `docs/plans/base-api-ledger.tsv`. Your numbers are in section 3.
>
> - Follow `CLAUDE.md`. Its section "MANDATORY: codegraph for all code, every agent, every task"
>   applies in full; use the codegraph command line as section 3 of the plan says.
> - Take behaviour from Microsoft Learn. Wine and ReactOS may be read for behaviour and never
>   copied (D1). Label what you infer as inferred.
> - A function works, or fails with the documented error. No success stubs.
> - 32-bit programs get the same functions: build and check both widths.
> - Edit only your modules, and append one commented block per shared list.
> - Stop and report if a function needs a new dependency, a new architecture or another package's
>   code.
>
> Report: functions done, partial and not done with reasons; tests and their results; decisions;
> callers that `codegraph impact` found for each changed function; the codegraph commands used and
> for what; anything unverified.

## 5. Checks

| When | Who | What |
|---|---|---|
| each slice | package agent | `fmt`; clippy for host, x64 and i686; `check-lints`; `check-guest-unsafe`; the touched crates' tests; `guest-dlls`; `check-guest-binaries`; `api-status --check`; its own conformance cases |
| each wave | lead | merge; regenerate the generated files; `api-status --strict`; `decisions --check`; all conformance cases against the baseline; `--left`; then the review agent |
| the end | lead | `cargo xtask ci`, once, and the `nt_decode` fuzzer for 10 minutes, because P05 adds calls |

- Each NT handler has unit tests for bad arguments. Each family has a guest program and a
  conformance case, with goldens from `cargo xtask oracle`, never written by hand. Where Wine lacks
  a function or disagrees with Windows, the case is self-checking (D49).
- **Native Windows runs:** two, after wave 3 and after wave 7, each with one probe for what the
  packages inferred. Each needs the user's yes. Until then such rules stay labelled inferred.
- A test that already failed in the baseline is reported, not hidden or skipped.

## 6. Commits and the pull request

- One commit per slice, merged by package. The lead pushes after every wave, since the container
  does not outlive the session.
- Before the pull request: merge master, renumber decisions or calls if the other work took ours,
  delete the ledger files, update `docs/status.md` and `docs/plan.md`, run section 5's
  last row.
- One pull request to master: functions added per DLL, what stayed missing and why, the decisions to
  review, test results with every failure named, and what no native run has confirmed.

## 7. Risks

| Risk | Answer |
|---|---|
| Breadth without correctness | the 85 % rule, the review agent, statuses that follow the tests |
| Agents break each other's code | separate worktrees, one block per package, three packages at a time |
| Conflicts with the 32-bit graphics work | no shared crates, reserved numbers, master merged after each wave |
| The container ends in the middle | a push after every wave; a package in progress can be lost |
| P05, P09, P14 or P15 grows too large | its agent stops at a finished slice; the rest is listed, not rushed |
| The pull request is too big to read | commits by package; waves 1 to 3 can go first if the user prefers two |
