# Handoff: broad Windows API support, waves 3 to 7

For the session that continues `base-api-breadth.md`. Written on 2026-12-25 by the session that did
waves 1 and 2. Deleted at close-out with the ledger files and `base-api-tools/`.

## State

| Wave | Packages | State |
|---|---|---|
| 0 | tools, baseline, D1160 | done |
| 1 | P01 (245 of 245), P02 (107 of 108), P03 (157 of 160) | merged |
| 2 | P06 (46 of 53) | merged |
| 2 | P08 (124 of 133), P04 (265) | look at `git log --oneline`: each merged package is one commit named `(Pnn, D...)`. If either is missing, wave 2 is not finished: ask the user before you go on |
| 3 | P05, P10, P16 | started and paused, not merged. See "Work begun" |
| 4 to 7 | the rest | not started |

`python3 docs/plans/base-api-ledger.py --left` counts what each package lacks. Do not run the script
without `--left`: it would rewrite the ledger, which is fixed.

Decision numbers: package *n* has D(1159+2*n*) and D(1160+2*n*). D1199 is used (P01), so P20 does not
exist. D1200 is used (P08), so the next free number after the packages is D1201. NT calls: P05 220 to 259, P18 260 to 279,
P07 280 to 289. D1155 to D1159 and calls 206 to 219 belong to the 32-bit graphics work.

## Branches

- `claude/pensive-lamport-cnuqrr` holds waves 1 and 2.
- Waves 3 to 7 get a branch of their own, made from it, and a pull request of their own (the user, 2026-12-25). Where
  `base-api-breadth.md` says that everything goes to one branch and one pull request, this replaces it.
- The pull request goes to master once waves 1 and 2 are in master (merge master into the branch first), otherwise to
  `claude/pensive-lamport-cnuqrr`, so that it shows waves 3 to 7 only.

## Set-up

`docs/plans/base-api-tools/setup.sh`, once, in the background. It copies the scripts to `/opt/tools`,
installs Wine, llvm-mingw, codegraph and the compositor, and builds everything once. Its steps ran one
by one in the first session; the script as a whole has not been run. The scripts expect the
repository at `/home/user/minwine`. After a container restart run
`rm -f /opt/tools/wayland/wayland-1*; /opt/tools/sway.sh`.

| Script | Use |
|---|---|
| `BRIEF.md` | what every package agent reads first |
| `new-wt.sh Pnn` | worktree `/home/user/wt/Pnn`, branch `wp/Pnn`, warm build. The main checkout must hold a finished build of its HEAD |
| `verify-wave.sh <out>` | the lead's checks on the main checkout, about 30 minutes; failing tests in `<out>/tests.fail` |
| `conf.sh <repo> <shards> <out> [case...]`, `conf-diff.sh <out>` | conformance cases; failures that are not in `base-fail.txt` |
| `merge.sh Pnn "<subject>" "<body>"` | one squashed commit, generated files made anew; needs `TRAILERS` |
| `heavy <command>` | one of two slots for memory-hungry builds |

Never run one conformance case twice at once in the same checkout: the runs share its folder.

## Process per package

1. `new-wt.sh`, then a package agent with: read `/opt/tools/BRIEF.md`, its worktree, decision and call
   numbers, its ledger rows, what is special about the package, what others are building.
2. An independent, read-only review agent: provenance against Wine's and ReactOS's sources and tests,
   correctness against Learn and phnt, both widths, honesty of `api/status.txt`, changed callers.
3. The confirmed findings go back to the package's agent; a second look at the risky ones.
4. `merge.sh`, `verify-wave.sh`, the package's and its neighbours' cases, push, remove the worktree.
5. After the last package of a wave, the whole conformance suite and `conf-diff.sh`.

Squash every package. P01 and P03 had test data in Wine's selection and order in early commits; that must
not reach published history.

At most three building agents, and at most five worktrees: each takes 7 to 11 GB and the disk held about
70 GB in all. The account's 5-hour usage limit stops all agents at once. Their work stays in the worktree, and
SendMessage resumes them. Have them commit after every family.

## Known failures, not from this work

- **Conformance:** `base-api-tools/base-fail.txt`. Most need a GPU, sound or the corpus programs. `m9_bcrypt_config`
  fails in about 3 of 4 runs at the baseline too: bcrypt's watcher (`guest-dlls/bcrypt/src/config.rs`, `watcher`)
  loses another process's change that falls into the 50 ms quiet time after an own write.
- **Host tests, always or often:** `entry_point_return_value_is_the_exit_code`,
  `the_dll_set_beside_the_binary_is_the_system32_of_an_ordinary_run`,
  `reports_full_guest_status_and_fatal_faults_on_a_separate_channel`,
  `a_named_pipe_write_larger_than_the_quota_pends_until_the_reader_drains_it`,
  `input_steps_reach_the_tools_with_the_run_session_and_launches_are_timed`.
- **Failed once in a full run on a busy machine, passed three times alone:**
  `a_run_that_ends_by_its_timeout_is_stopped_whole_and_judged_by_its_checks`,
  `a_member_slot_that_was_reused_gives_no_code`, `a_set_with_a_later_deadline_makes_no_wake_and_still_fires`.

## Work begun

Pushed with the user's yes as `wp/P05`, `wp/P10` and `wp/P16`: neither reviewed nor compared with Wine. `new-wt.sh Pnn`
merges them into the package's new worktree. Each package still goes to the pull request's branch as one squashed commit.

- **P10 (gdi32), 0 of 148 functions.** Only layouts in `crates/nt-types`. What its agent found:
  - Shapes, clipping and blits map through `gdi::xform::Mapping` (`device_rect`, `device_area`, `device_path`).
    Ellipse, RoundRect, arcs and blits use the bounds of a rotated rectangle.
  - Text (`crates/runtime/src/text.rs`) maps only the point and the rectangle in `ext_text_out`. Font size, metrics,
    extents and `lpDx` are not scaled, and usp10 is the same. Plan: realize the LOGFONT scaled in `dc_font`, scale
    `lpDx`, divide metrics back, and only when the scale is not 1, so that today's pixels stay.
  - New DC state goes in one field of `Dc`, built in `new_dc`. Order: mapping, regions, paths and curves, object queries,
    fonts and metrics, ANSI forms, palettes and bitmaps.
- **P05 (NT calls), 49 of 176 names written** (D1169): tokens (calls 220 to 228), object directories, links, private
  namespaces and `NtCompareObjects` (229 to 237), eleven kernel32 functions.
  - No P05 guest program or case has run yet. Its `tested` lines, and the P02 lines it raised to `tested`, claim more than is
    shown until these pass: `m11_b_p05_token`, `m11_b_p05_names`, their `wow64` twins, `m11_b_p02_token`,
    `m11_b_p02_sd_checks`, and every case that opens tokens or named objects. Run them before the review.
  - Rebuild xtask in the worktree first: an older one reports the new call numbers as unknown.
  - Atoms, `NtSuspendProcess`, `NtResumeProcess` and state change objects (238 to 243) were begun on `wp/P05-wip`, if it was pushed:
    no ntdll stubs, tests, status lines or D1170 yet. Otherwise write them anew.
  - Then EA files, mailslots, reserve objects, `NtExtendSection`, sessions and the activity reference (numbers from 244 on), the
    calls that ntdll can do without a number, and `AddResourceAttributeAce`.
  - It opens the own token with `TOKEN_ALL_ACCESS` (amends D798), so that limit of P02 and P08 goes with it.
  - `rtl::access`'s `entries` changed in P08 (D1176, D1200): expect a conflict there.
- **P16 (msvcrt), all 404 names written, 78 tested** (D1191). ucrtbase's text functions moved to the shared guest crate
  `guest-dlls/crt-text`; msvcrt's side is in `guest-dlls/msvcrt/src/text/`. 91 existing CRT cases pass.
  - Still to write, each with a 32-bit twin: cases for classes, numbers, multibyte, conversions, wide formatting, scanning
    and dates. Start with what only msvcrt has: the ten `swprintf*`/`swscanf*` thunks, the old float grammar, the
    `_mbctype`/`_mbcasemap` tables. Existing functions that changed without a case: `strtol` and its kin in 32-bit programs, `is*`,
    `tolower` and `toupper` above 0x7F, `sscanf`.
  - A self-checking case for what Wine lacks or does otherwise (`_strerror_s`, `_strset_s`, `_strnset`'s result, `errno`).
  - Double-byte pages go through ucrtbase's `_setmbcp`; msvcrt's own comes with P19, which needs storage behind `Crt::mbcp` and a
    call to `crt_text::mbcs::refresh`.
  - `docs/status.md` says "begun".

## Left for later packages and the close-out

- **After P05:** nine functions of P08 wait for it: `DuplicateToken`, `DuplicateTokenEx`, `SetTokenInformation`,
  `PrivilegeCheck`, `AdjustTokenGroups`, `CreateRestrictedToken`, `ImpersonateAnonymousToken`, `AccessCheckByType`,
  `AccessCheckByTypeResultList`. P02's gaps too: query-only tokens, and `RtlNewInstanceSecurityObject` (D1163, D1164).
- **For the user to decide:** the Um Al Qura calendar (P06) needs a month-length table, from ICU or .NET.
- **For the pull request:** `CLAUDE.md`'s list of generated files should name `crates/rtl/src/script_data.rs`
  (`cargo xtask unicode-tables`).
- **Native Windows runs,** after wave 3 and after wave 7, each only with the user's yes. Each decision from D1161 on
  lists what is inferred.
- **Close-out:** `base-api-breadth.md`, section 6.
